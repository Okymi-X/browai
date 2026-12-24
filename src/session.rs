//! The one way actions reach the browser: checks who is in control, runs the action,
//! waits for the page to settle and reports what the page looks like afterwards.

use crate::actions::{self as a, Action, MouseButton, Place, SaveAs, Show, TabAction, Topic};
use crate::browser::Browser;
use crate::control::{self, At, Click, Typing};
use crate::input::{self, Button};
use crate::observe::{self, Reply};
use crate::page::Page;
use crate::prompt::Answer;

use crate::{memory, perceive, policy};
use anyhow::{Context as _, Result, anyhow, bail};
use futures_channel::oneshot;
use futures_util::future::{Either, select};
use gtk::gdk::ModifierType;
use gtk::{gio, glib};
use std::fmt::Write as _;
use std::path::PathBuf;
use std::pin::pin;
use std::rc::Rc;
use std::time::{Duration, Instant};
use webkit2gtk::{
    PrintOperation, PrintOperationExt, SaveMode, URIResponseExt, WebResourceExt, WebViewExt,
};

const PAGE_OF_TEXT: usize = 14_000;
const MAX_RESULT: usize = 20_000;
const MAX_WAIT: f64 = 30.0;
const SCRIPT_LIMIT: Duration = Duration::from_secs(30);
/// Shorter than the usual limit MCP clients put on one call.
const HANDOFF_WAIT: Duration = Duration::from_secs(45);
const POLL: Duration = Duration::from_millis(100);

const CLOSED: &str = "the person closed the window and its tabs. Ask them before you go on; the next action opens the browser again";

/// Work for the browser thread. Dropping the receiver of `done` cancels it.
pub struct Job {
    pub steps: Vec<Action>,
    pub done: oneshot::Sender<Finished>,
}

#[derive(Default)]
pub struct Finished {
    pub reply: Reply,
    pub failed: bool,
}

/// What an action did, and how much to show of the page now.
enum Done {
    /// It changed the page: settle, then observe.
    Acted(String, Show),
    /// It only read something; this is the full answer.
    Told(Reply),
}

pub struct Session {
    browser: Rc<Browser>,
}

impl Session {
    pub fn new(browser: Rc<Browser>) -> Self {
        Self { browser }
    }

    /// Runs the steps of one call and answers it, unless the caller gives up first.
    pub async fn work(&self, job: Job) {
        let Job { steps, mut done } = job;
        let finished = {
            let work = pin!(self.perform_all(steps));
            match select(work, done.cancellation()).await {
                Either::Left((finished, _)) => finished,
                Either::Right(_) => return,
            }
        };
        // The caller may have left in the meantime; then nobody needs the answer.
        let _ = done.send(finished);
    }

    async fn perform_all(&self, steps: Vec<Action>) -> Finished {
        let (count, mut finished) = (steps.len(), Finished::default());
        for (index, action) in steps.into_iter().enumerate() {
            let last = index + 1 == count;
            match self.perform(action, !last).await {
                Ok(reply) => {
                    finished.reply.text.push_str(&reply.text);
                    finished.reply.jpeg = reply.jpeg.or(finished.reply.jpeg);
                }
                Err(error) => {
                    let step = if count > 1 {
                        format!("Step {} failed: ", index + 1)
                    } else {
                        String::new()
                    };
                    let _ = write!(finished.reply.text, "{step}{error:#}");
                    finished.failed = true;
                    break;
                }
            }
            if !last {
                finished.reply.text.push('\n');
            }
        }
        finished
    }

    /// Runs one action. With `quiet`, the page afterwards is not described.
    pub async fn perform(&self, action: Action, quiet: bool) -> Result<Reply> {
        if self.browser.take_closed() {
            bail!("{CLOSED}");
        }
        if let Action::Handoff(handoff) = action {
            return self.hand_off(&handoff.reason).await;
        }
        if self.browser.person_in_control() {
            bail!(
                "the person is driving right now. Call handoff to wait until they give control back"
            );
        }
        self.browser.shell.show();
        let work = pin!(self.run(action, quiet));
        let interrupted = pin!(self.interrupted());
        match select(work, interrupted).await {
            Either::Left((reply, _)) => reply,
            Either::Right((reason, _)) => bail!(reason),
        }
    }

    /// Completes when the person steps in while an action runs.
    async fn interrupted(&self) -> &'static str {
        loop {
            if self.browser.take_closed() {
                return CLOSED;
            }
            if self.browser.person_in_control() {
                return "stopped: the person took over. Call handoff to wait until they give control back";
            }
            glib::timeout_future(POLL).await;
        }
    }

    async fn run(&self, action: Action, quiet: bool) -> Result<Reply> {
        let page = self.browser.page();
        if let Some(prompt) = page.prompt().filter(|prompt| prompt.freezes_page())
            && !matches!(
                action,
                Action::Answer(_) | Action::Tabs(_) | Action::Inspect(_)
            )
        {
            bail!("the page is waiting for an answer - {}", prompt.describe());
        }
        match self.dispatch(&page, action).await? {
            Done::Told(reply) => Ok(reply),
            Done::Acted(what, show) => {
                self.browser.set_status(&what);
                let page = self.browser.page();
                let loaded = page.settle().await;
                if quiet && page.prompt().is_none() {
                    return Ok(format!("Done: {what}").into());
                }
                let mut reply = observe::page(&self.browser, &page, show, loaded).await?;
                reply.text.insert_str(0, &format!("Done: {what}\n"));
                Ok(reply)
            }
        }
    }

    async fn dispatch(&self, page: &Rc<Page>, action: Action) -> Result<Done> {
        let browser = &self.browser;
        let acted = |what: String, show| Ok(Done::Acted(what, show));
        match action {
            Action::Navigate(go) => {
                browser.navigate(page, &go.to)?;
                acted(format!("opened {}", go.to), go.show)
            }
            Action::Look(look) => self.look(page, look).await,
            Action::Read(read) => self.read(page, read.offset).await,
            Action::Find(find) => self.find(page, &find.text).await,
            Action::Click(click) => {
                let what = control::click(browser, page, at(click.place)?, how(&click)?).await?;
                acted(what, click.show)
            }
            Action::Hover(hover) => acted(
                control::hover(browser, page, at(hover.place)?).await?,
                hover.show,
            ),
            Action::Drag(drag) => {
                let path = drag.path.into_iter().map(at).collect::<Result<Vec<_>>>()?;
                acted(control::drag(browser, page, &path).await?, drag.show)
            }
            Action::Scroll(scroll) => {
                let down = scroll.down.unwrap_or(if scroll.right.is_some() {
                    0.0
                } else {
                    page.size().1 * 0.85
                });
                let by = (scroll.right.unwrap_or(0.0), down);
                acted(
                    control::scroll(browser, page, optional(scroll.place)?, by).await?,
                    scroll.show,
                )
            }
            Action::Type(typing) => {
                let into = optional(typing.place)?;
                let show = typing.show;
                let typing = Typing {
                    text: typing.text,
                    into,
                    replace: typing.replace,
                    submit: typing.submit,
                };
                acted(control::type_text(browser, page, &typing).await?, show)
            }
            Action::Press(press) => {
                let hold = Duration::from_millis(press.hold_ms.unwrap_or(0));
                for _ in 0..press.times.unwrap_or(1).clamp(1, 100) {
                    control::press(page, &press.keys, hold).await?;
                }
                acted(format!("pressed {}", press.keys), press.show)
            }
            Action::Select(choice) => acted(
                control::choose(browser, page, choice.number, &choice.options).await?,
                choice.show,
            ),
            other => self.dispatch_browser(page, other).await,
        }
    }

    /// Actions about the browser rather than the content of the page.
    async fn dispatch_browser(&self, page: &Rc<Page>, action: Action) -> Result<Done> {
        match action {
            Action::Answer(answer) => {
                let show = answer.show;
                self.browser.answer(page, &self.checked(answer)?)?;
                Ok(Done::Acted("answered".into(), show))
            }
            Action::Tabs(tabs) => self.tabs(tabs),
            Action::Wait(wait) => Self::wait(page, wait).await,
            Action::Evaluate(script) => evaluate(page, &script.script).await,
            Action::Inspect(inspect) => self.inspect(page, &inspect).await,
            Action::Save(save) => self.save(page, save.format).await,
            Action::Settings(settings) => {
                self.browser.configure(settings).await?;
                Ok(Done::Acted(
                    "settings changed; reload the page to apply them to it".into(),
                    Show::Brief,
                ))
            }
            _ => bail!("this action cannot run here"),
        }
    }

    async fn look(&self, page: &Page, look: a::Look) -> Result<Done> {
        let marks = look.marks.unwrap_or(true);
        if let Some(region) = look.region {
            return Ok(Done::Told(
                observe::region(&self.browser, page, region, marks).await?,
            ));
        }
        let loaded = page.settle().await;
        let mut reply = observe::page(
            &self.browser,
            page,
            if marks { Show::Image } else { Show::Text },
            loaded,
        )
        .await?;
        if !marks && !page.is_frozen() {
            reply.jpeg = Some(observe::image(page, control::whole_view(page), &[]).await?);
        }
        Ok(Done::Told(reply))
    }

    async fn read(&self, page: &Page, offset: usize) -> Result<Done> {
        page.settle().await;
        let text = perceive::outline(page, &self.browser.refs).await?;
        let total = text.chars().count();
        if offset > 0 && offset >= total {
            bail!("the page has only {total} characters");
        }
        let mut part: String = text.chars().skip(offset).take(PAGE_OF_TEXT).collect();
        let end = offset + part.chars().count();
        if end < total {
            let _ = write!(
                part,
                "\n(characters {offset}-{end} of {total}; read again with offset {end})"
            );
        }
        Ok(Done::Told(
            format!("\"{}\" {}\n\n{part}", page.title(), page.address()).into(),
        ))
    }

    async fn find(&self, page: &Page, text: &str) -> Result<Done> {
        page.settle().await;
        let found = perceive::find(page, &self.browser.refs, text).await?;
        if found.is_empty() {
            return Ok(Done::Told(format!("\"{text}\" is not on this page").into()));
        }
        let mut list = String::new();
        for item in found {
            let place = if item.on_screen {
                "visible"
            } else {
                "off screen"
            };
            let _ = writeln!(
                list,
                "[{}] {} \"{}\" ({place}): {}",
                item.number, item.about.role, item.about.name, item.text
            );
        }
        Ok(Done::Told(list.into()))
    }

    /// Checks the files of an answer before anything reaches the site.
    fn checked(&self, answer: a::Answer) -> Result<Answer> {
        let roots = &self.browser.config.upload_roots;
        let files = answer
            .files
            .iter()
            .map(|file| policy::upload(file, roots))
            .collect::<Result<Vec<PathBuf>>>()?;
        Ok(Answer {
            accept: answer.accept,
            text: answer.text,
            user: answer.user,
            password: answer.password,
            files,
            option: answer.option,
        })
    }

    fn tabs(&self, tabs: a::Tabs) -> Result<Done> {
        let id = || tabs.id.context("give the id of the tab");
        let what = match tabs.act {
            TabAction::List => {
                let mut list = String::new();
                for tab in self.browser.tabs() {
                    let marker = if tab.active { "*" } else { " " };
                    let asleep = if tab.asleep { " (asleep)" } else { "" };
                    let _ = writeln!(
                        list,
                        "{marker} {}: \"{}\" {}{asleep}",
                        tab.id, tab.title, tab.address
                    );
                }
                return Ok(Done::Told(list.into()));
            }
            TabAction::New => {
                let address = tabs.to.as_deref().map(policy::destination).transpose()?;
                let page = self.browser.new_tab();
                if let Some(address) = address {
                    page.view.load_uri(&address);
                }
                "opened a new tab".into()
            }
            TabAction::Switch => {
                self.browser.select_tab(id()?)?;
                format!("switched to tab {}", id()?)
            }
            TabAction::Close => {
                self.browser.close_tab(id()?)?;
                format!("closed tab {}", id()?)
            }
        };
        Ok(Done::Acted(what, tabs.show))
    }

    async fn wait(page: &Page, wait: a::Wait) -> Result<Done> {
        let limit = Duration::from_secs_f64(wait.seconds.unwrap_or(10.0).clamp(0.0, MAX_WAIT));
        let what = match &wait.text {
            Some(text) => control::wait_for(page, text, wait.gone, limit).await?,
            None => {
                glib::timeout_future(limit).await;
                format!("waited {:.1}s", limit.as_secs_f64())
            }
        };
        Ok(Done::Acted(what, wait.show))
    }

    async fn inspect(&self, page: &Page, inspect: &a::Inspect) -> Result<Done> {
        let lines = match inspect.what {
            Topic::Console if self.browser.config.profile_dir.is_none() => {
                bail!(
                    "the engine records no console messages in a private session; without --private it does"
                )
            }
            Topic::Console => self.browser.console.lines(),
            Topic::Network => page
                .network
                .entries()
                .iter()
                .map(|r| {
                    format!(
                        "{} {} {} {}",
                        r.id,
                        r.method,
                        r.status(),
                        shorten(&r.address, 200)
                    )
                })
                .collect(),
            Topic::Response => {
                vec![response(page, inspect.id.context("give the id of the request")?).await?]
            }
            Topic::Downloads => self
                .browser
                .downloads
                .files()
                .iter()
                .map(|file| file.describe())
                .collect(),
            Topic::Memory => memory_report(),
        };
        let wanted = inspect.filter.as_deref().unwrap_or_default().to_lowercase();
        let lines: Vec<_> = lines
            .into_iter()
            .filter(|line| line.to_lowercase().contains(&wanted))
            .collect();
        let text = if lines.is_empty() {
            "nothing recorded".into()
        } else {
            lines.join("\n")
        };
        Ok(Done::Told(shorten(&text, MAX_RESULT).into()))
    }

    async fn save(&self, page: &Page, format: SaveAs) -> Result<Done> {
        let folder = &self.browser.config.downloads;
        std::fs::create_dir_all(folder)
            .with_context(|| format!("cannot create {}", folder.display()))?;
        let title = page.title().replace(['/', '\\'], "-");
        let extension = match format {
            SaveAs::Pdf => "pdf",
            SaveAs::Mhtml => "mhtml",
            SaveAs::Jpeg => "jpg",
        };
        let path = policy::save_path(folder, &format!("{title}.{extension}"));
        match format {
            SaveAs::Jpeg => std::fs::write(
                &path,
                observe::image(page, control::whole_view(page), &[]).await?,
            )?,
            SaveAs::Mhtml => {
                let file = gio::File::for_path(&path);
                page.view
                    .save_to_file_future(&file, SaveMode::Mhtml)
                    .await?;
            }
            SaveAs::Pdf => print_to(page, &path).await?,
        }
        Ok(Done::Told(format!("saved {}", path.display()).into()))
    }

    /// Lets the person drive and waits until they give control back.
    async fn hand_off(&self, reason: &str) -> Result<Reply> {
        if self.browser.shell.hidden {
            bail!("there is no window to hand over; start browai without --hidden");
        }
        self.browser.shell.show();
        if !self.browser.person_in_control() {
            self.browser.page();
            self.browser
                .hand_over(true, &format!("The AI asks: {}", shorten(reason, 300)));
            self.browser.shell.raise();
        }
        let started = Instant::now();
        while self.browser.person_in_control() {
            if started.elapsed() > HANDOFF_WAIT {
                return Ok(String::from(
                    "The person still has control. Tell them what to do and that \"Give back to AI\" in the window returns control, then call handoff again to keep waiting.",
                )
                .into());
            }
            glib::timeout_future(POLL).await;
        }
        if self.browser.take_closed() {
            bail!("{CLOSED}");
        }
        let page = self.browser.page();
        let loaded = page.settle().await;
        let mut reply = observe::page(&self.browser, &page, Show::Image, loaded).await?;
        reply.text.insert_str(0, "The person gave control back.\n");
        Ok(reply)
    }
}

fn optional(place: Place) -> Result<Option<At>> {
    match (place.number, place.x, place.y) {
        (Some(number), None, None) => Ok(Some(At::Ref(number))),
        (None, Some(x), Some(y)) => Ok(Some(At::Image(x, y))),
        (None, None, None) => Ok(None),
        _ => bail!("give either ref, or both x and y"),
    }
}

fn at(place: Place) -> Result<At> {
    optional(place)?.ok_or_else(|| anyhow!("say where: ref, or x and y"))
}

fn how(click: &a::Click) -> Result<Click> {
    let mut modifiers = ModifierType::empty();
    for name in &click.modifiers {
        modifiers |=
            input::modifier(name).with_context(|| format!("unknown modifier \"{name}\""))?;
    }
    Ok(Click {
        button: match click.button {
            MouseButton::Left => Button::Left,
            MouseButton::Middle => Button::Middle,
            MouseButton::Right => Button::Right,
        },
        count: click.count.unwrap_or(1),
        modifiers,
        hold: Duration::from_millis(click.hold_ms.unwrap_or(0)),
    })
}

/// Runs a script in the page. A dialog it opens is reported instead of its result.
async fn evaluate(page: &Page, script: &str) -> Result<Done> {
    let run = page
        .view
        .call_async_javascript_function_future(script, None, None, None);
    let started = Instant::now();
    let interrupted = async {
        while !page.is_frozen() && started.elapsed() < SCRIPT_LIMIT {
            glib::timeout_future(POLL).await;
        }
    };
    match select(run, pin!(interrupted)).await {
        Either::Left((result, _)) => {
            let value =
                result.map_err(|error| anyhow!("the script failed: {}", error.message()))?;
            let text = javascriptcore::ValueExt::to_json(&value, 0)
                .map_or_else(|| "undefined".into(), |json| shorten(&json, MAX_RESULT));
            Ok(Done::Told(text.into()))
        }
        Either::Right(_) if page.is_frozen() => Ok(Done::Acted(
            "the script opened a dialog".into(),
            Show::Brief,
        )),
        Either::Right(_) => bail!("the script did not finish in {}s", SCRIPT_LIMIT.as_secs()),
    }
}

async fn response(page: &Page, id: u32) -> Result<String> {
    let entries = page.network.entries();
    let request = entries
        .iter()
        .find(|entry| entry.id == id)
        .context("no such request in this tab")?;
    let mut text = format!(
        "{} {}\n{}\n",
        request.method,
        request.address,
        request.status()
    );
    if let Some(headers) = request
        .resource
        .response()
        .and_then(|response| response.http_headers())
    {
        headers.foreach(|name, value| {
            let value = if policy::is_secret_header(name) {
                "(hidden)"
            } else {
                value
            };
            let _ = writeln!(text, "{name}: {value}");
        });
    }
    let body = request
        .resource
        .data_future()
        .await
        .map_err(|error| anyhow!("the body is not available: {}", error.message()))?;
    // The engine keeps bodies of the page and its scripts, styles and images. For
    // fetch calls and frames it returns a single zero byte instead.
    if body == [0] {
        text.push_str(
            "\n(the engine did not keep this body; use evaluate with fetch to request it again)",
        );
        return Ok(text);
    }
    let _ = match std::str::from_utf8(&body) {
        Ok(body) => write!(text, "\n{body}"),
        Err(_) => write!(text, "\n({} bytes of binary data)", body.len()),
    };
    Ok(text)
}

fn memory_report() -> Vec<String> {
    let megabytes = |kilobytes: u64| kilobytes as f64 / 1024.0;
    let processes = memory::processes();
    let total = processes.iter().map(|process| process.kilobytes).sum();
    let lines = processes
        .iter()
        .map(|p| format!("{:.0} MB {} ({})", megabytes(p.kilobytes), p.name, p.id));
    std::iter::once(format!("{:.0} MB in total", megabytes(total)))
        .chain(lines)
        .collect()
}

async fn print_to(page: &Page, path: &std::path::Path) -> Result<()> {
    let settings = gtk::PrintSettings::new();
    settings.set_printer("Print to File");
    settings.set(gtk::PRINT_SETTINGS_OUTPUT_FILE_FORMAT, Some("pdf"));
    settings.set(
        gtk::PRINT_SETTINGS_OUTPUT_URI,
        Some(&glib::filename_to_uri(path, None)?),
    );
    let print = PrintOperation::new(&page.view);
    print.set_print_settings(&settings);
    let (sender, receiver) = oneshot::channel();
    let sender = Rc::new(std::cell::Cell::new(Some(sender)));
    let report = move |result: Result<(), String>| {
        if let Some(sender) = sender.take() {
            // Nobody waits any more when the action was stopped.
            let _ = sender.send(result);
        }
    };
    let failed = report.clone();
    print.connect_failed(move |_, error| failed(Err(error.message().to_owned())));
    print.connect_finished(move |_| report(Ok(())));
    print.print();
    glib::future_with_timeout(SCRIPT_LIMIT, receiver)
        .await
        .map_err(|_| anyhow!("printing did not finish in time"))??
        .map_err(|error| anyhow!("printing failed: {error}"))
}

fn shorten(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((end, _)) => format!(
            "{}... ({} characters in total)",
            &text[..end],
            text.chars().count()
        ),
        None => text.to_owned(),
    }
}
