//! The one way actions reach the browser: checks who is in control, runs the action,
//! waits for the page to settle and reports what the page looks like afterwards.

mod aiming;
mod handing;
mod telling;

use crate::ai::actions::{self as a, Action, MouseButton, Shelf, Show, TabAction};
use crate::ai::observe::{self, Reply};
use crate::browser::Browser;
use crate::control::human;
use crate::control::input::{self, Button};
use crate::control::{self, At, Click, Typing};
use crate::page::Page;
use crate::page::prompt::{Answer, Prompt};

use crate::devtools;
use crate::settings::policy;
use crate::sight::perceive::{self, Seeking};
use crate::sight::timeline;
use crate::sight::watch;
use anyhow::{Context as _, Result, bail};
use futures_channel::oneshot;
use futures_util::future::{Either, select};
use gtk::gdk::ModifierType;
use gtk::glib;
use serde::Deserialize;
use serde_json::json;
use std::cell::RefCell;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::pin::pin;
use std::rc::Rc;
use std::time::{Duration, Instant};

const PAGE_OF_TEXT: usize = 14_000;
const MAX_WAIT: f64 = 30.0;
/// How much of an error the person sees in the list of steps.
const PROBLEM: usize = 160;

const POLL: Duration = Duration::from_millis(100);

/// How long a page may slide into place, and how long its new title may take.
const ARRIVAL: Duration = Duration::from_millis(1200);
const NAMING: Duration = Duration::from_millis(700);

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
    /// How long one call waits for the person.
    pub patience: Duration,
    /// Where nobody came to pass a check, so that it is not brought again.
    ignored: RefCell<String>,
}

impl Session {
    pub fn new(browser: Rc<Browser>) -> Self {
        Self {
            browser,
            patience: handing::PATIENCE,
            ignored: RefCell::default(),
        }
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
        let mut finished = finished;
        self.browser.blank_out(&mut finished.reply.text);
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
                    if !reply.images.is_empty() {
                        finished.reply.images = reply.images;
                    }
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
            return self.hand_off(&handoff).await;
        }
        if self.browser.person_in_control() {
            bail!(
                "the person is driving right now. Call handoff to wait until they give control back"
            );
        }
        self.browser.shell.show();
        let work = pin!(self.run(action, quiet));
        let interrupted = pin!(self.interrupted());
        let outcome = match select(work, interrupted).await {
            Either::Left((outcome, _)) => outcome,
            Either::Right((reason, _)) => bail!(reason),
        };
        self.bring_check(outcome).await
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
        self.can_start(&page, &action).await?;
        let is_act = !matches!(action, Action::Wait(_));
        let is_going = matches!(action, Action::Navigate(_));
        let before = (page.address(), page.title());
        timeline::begin(&page, &self.browser.refs).await;
        let started = timeline::now();
        let _step = self.browser.begin_step();
        page.cursor.does(&telling::doing(&action));
        if telling::only_reads(&action) {
            page.cursor.read();
        }
        let told = telling::done(&action);
        let done = self.dispatch(&page, action).await;
        page.cursor.rest();
        match &done {
            Ok(Done::Told(_)) => self.browser.activity.did(&told),
            Ok(Done::Acted(what, _)) => self.browser.activity.did(&telling::plainly(what)),
            Err(error) => {
                page.cursor.fail();
                let why = devtools::shorten(&error.to_string(), PROBLEM);
                self.browser.activity.failed(&why);
            }
        }
        self.browser.refresh();
        if let Err(error) = &done
            && !page.answers().await
        {
            bail!("{error:#}. {}", self.stuck());
        }
        match done? {
            Done::Told(reply) => Ok(reply),
            Done::Acted(what, show) => {
                if is_act {
                    page.timeline.acted(started, &what);
                }
                let page = self.browser.page();
                let mut loaded = page.settle().await;
                arrive(&page, &before).await;
                if !page.answers().await {
                    bail!("{what}. {}", self.stuck());
                }
                if let Some(why) = page.take_failure().filter(|_| is_going) {
                    self.browser.activity.failed("The page did not open");
                    bail!("{} did not open: {why}", page.coming_address());
                }
                if human::look(&page)
                    .await
                    .is_ok_and(|check| check.is_some_and(|c| c.whole))
                {
                    human::wait_out(&page).await;
                    loaded = page.settle().await;
                }
                if quiet && page.prompt().is_none() {
                    return Ok(format!("Done: {what}").into());
                }
                let mut reply = observe::page(&self.browser, &page, show, loaded).await?;
                reply.text.insert_str(0, &format!("Done: {what}\n"));
                Ok(reply)
            }
        }
    }

    /// Whether the page can take the action now. If it cannot, the answer says what to do.
    async fn can_start(&self, page: &Rc<Page>, action: &Action) -> Result<()> {
        if matches!(
            action,
            Action::Answer(_) | Action::Tabs(_) | Action::Inspect(_)
        ) {
            return Ok(());
        }
        if !page.is_frozen() {
            page.nudge().await;
            page.answers().await;
        }
        match page.prompt().filter(|prompt| prompt.freezes_page()) {
            // Going somewhere else ends it.
            Some(_) if page.is_stuck() && matches!(action, Action::Navigate(_)) => Ok(()),
            Some(prompt) => bail!("the page is waiting for an answer - {}", prompt.describe()),
            None => Ok(()),
        }
    }

    /// What to do about a page that stopped answering.
    fn stuck(&self) -> String {
        self.browser.activity.failed("The page stopped answering");
        Prompt::Stuck.describe()
    }

    async fn dispatch(&self, page: &Rc<Page>, action: Action) -> Result<Done> {
        let browser = &self.browser;
        let acted = |what: String, show| Ok(Done::Acted(what, show));
        match action {
            Action::Navigate(go) => {
                let what = self.navigate(page, &go.to).await?;
                acted(what, go.show)
            }
            Action::Look(look) => self.look(page, look).await,
            Action::Read(read) => self.read(page, read.offset).await,
            Action::Find(find) => self.find(page, &find.text).await,
            Action::Type(typing) => {
                let into = self.optional(page, typing.place, Seeking::Field).await?;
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
            Action::Select(choice) => {
                let At::Ref(number) = self.at(page, choice.place, Seeking::List).await? else {
                    bail!("say which list by its name or ref");
                };
                acted(
                    control::choose(browser, page, number, &choice.options).await?,
                    choice.show,
                )
            }
            other => self.dispatch_pointer(page, other).await,
        }
    }

    /// Opens an address. A page that goes somewhere by itself at the same moment, as checks
    /// do once they are passed, takes the place of the new one; then it is asked for again.
    async fn navigate(&self, page: &Rc<Page>, to: &str) -> Result<String> {
        page.take_failure();
        self.browser.navigate(page, to)?;
        page.answered().await;
        // The page in front stood in the way; asking for the next one again ends it.
        if page.is_stuck() || page.take_missed() {
            self.browser.navigate(page, to)?;
            page.answered().await;
        }
        let to = policy::without_sign_in(to);
        if page.take_missed() {
            let front = page.address();
            let place = if policy::host(&front) == policy::host(&policy::destination(&to)?) {
                String::new()
            } else {
                format!(" {front} is still in front.")
            };
            bail!(
                "{to} did not open, twice: the connection was dropped, or the page before it loaded itself again at the same moment.{place} Try again in a moment"
            );
        }
        if page
            .prompt()
            .is_some_and(|prompt| prompt.is_about_leaving())
        {
            return Ok(format!(
                "asked for {to}. It opens once the page in front may be left"
            ));
        }
        Ok(format!("opened {to}"))
    }

    /// Actions of the mouse or finger.
    async fn dispatch_pointer(&self, page: &Rc<Page>, action: Action) -> Result<Done> {
        let browser = &self.browser;
        let acted = |what: String, show| Ok(Done::Acted(what, show));
        match action {
            Action::Click(click) => {
                let how = how(&click)?;
                let at = self.at(page, click.place, Seeking::Anything).await?;
                let what = control::click(browser, page, at, how).await?;
                acted(what, click.show)
            }
            Action::Hover(hover) => {
                let at = self.at(page, hover.place, Seeking::Anything).await?;
                acted(control::hover(browser, page, at).await?, hover.show)
            }
            Action::Drag(drag) => {
                let mut path = Vec::with_capacity(drag.path.len());
                for place in drag.path {
                    path.push(self.at(page, place, Seeking::Anything).await?);
                }
                acted(control::drag(browser, page, &path).await?, drag.show)
            }
            Action::Mouse(mouse) => {
                let time = mouse
                    .seconds
                    .map(|s| Duration::from_secs_f64(s.clamp(0.0, 10.0)));
                let at = self.optional(page, mouse.place, Seeking::Anything).await?;
                let button = which(mouse.button);
                acted(
                    control::mouse(browser, page, mouse.act, at, button, time).await?,
                    mouse.show,
                )
            }
            Action::Scroll(scroll) => {
                let down = scroll.down.unwrap_or(if scroll.right.is_some() {
                    0.0
                } else {
                    page.size().1 * 0.85
                });
                let by = (scroll.right.unwrap_or(0.0), down);
                let at = self.optional(page, scroll.place, Seeking::Anything).await?;
                acted(control::scroll(browser, page, at, by).await?, scroll.show)
            }
            other => self.dispatch_browser(page, other).await,
        }
    }

    /// Actions about the browser rather than the content of the page.
    async fn dispatch_browser(&self, page: &Rc<Page>, action: Action) -> Result<Done> {
        match action {
            Action::Answer(answer) => {
                let show = answer.show;
                self.browser.answer(page, &self.checked(page, answer)?)?;
                Ok(Done::Acted("answered".into(), show))
            }
            Action::Tabs(tabs) => self.tabs(tabs),
            Action::Library(ask) => Ok(Done::Told(self.library(page, &ask).into())),
            Action::Watch(ask) => Ok(Done::Told(watch::watch(&self.browser, page, &ask).await?)),
            Action::Wait(wait) => Self::wait(page, wait).await,
            Action::SignIn(ask) => {
                let what = self.browser.sign_in_for_ai(page, ask.account.as_deref());
                Ok(Done::Acted(what.await?, ask.show))
            }
            Action::Evaluate(script) => Self::evaluate(page, script).await,
            Action::Inspect(inspect) => Ok(Done::Told(
                devtools::inspect(&self.browser, page, &inspect)
                    .await?
                    .into(),
            )),
            Action::Save(save) => Ok(Done::Told(
                devtools::save(&self.browser, page, save.format)
                    .await?
                    .into(),
            )),
            Action::Settings(settings) => {
                if settings == a::Settings::default() {
                    return Ok(Done::Told(self.browser.describe_settings().into()));
                }
                self.browser.configure(settings).await?;
                Ok(Done::Acted(
                    "changed the settings; pages that are open follow after the next load".into(),
                    Show::Brief,
                ))
            }
            _ => bail!("this action cannot run here"),
        }
    }

    async fn evaluate(page: &Rc<Page>, script: a::Evaluate) -> Result<Done> {
        if page.signing.holds_password.get() {
            bail!(
                "a saved password was entered in this page, so no script of yours runs here until it is loaded again"
            );
        }
        page.signing.scripted.set(true);
        page.timeline.ran_script();
        let seconds = script.seconds.map(|seconds| seconds.clamp(0.1, 600.0));
        let limit = seconds.map_or(devtools::SCRIPT_LIMIT, Duration::from_secs_f64);
        Ok(
            match devtools::evaluate(page, &script.script, limit).await? {
                Some(value) => Done::Told(value.into()),
                None => Done::Acted("the script opened a dialog".into(), Show::Brief),
            },
        )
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
            reply.images = vec![observe::image(page, control::whole_view(page), &[]).await?];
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
    fn checked(&self, page: &Page, answer: a::Answer) -> Result<Answer> {
        let is_theirs = page
            .prompt()
            .is_some_and(|prompt| prompt.is_for_the_person());
        if answer.accept && is_theirs {
            bail!(
                "only the person can allow a site to see or hear them, or vouch for them with a passkey; hand off, or answer accept=false"
            );
        }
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
            TabAction::List => return Ok(Done::Told(self.tab_list().into())),
            TabAction::New => {
                let address = tabs.to.as_deref().map(policy::destination).transpose()?;
                let page = self.browser.new_tab();
                if let Some(address) = address {
                    page.visit(&address);
                }
                "opened a new tab".into()
            }
            TabAction::Reopen => {
                self.browser.reopen_tab()?;
                "opened the last closed tab again".into()
            }
            TabAction::Pin => {
                self.browser.pin_tab(id()?, true)?;
                format!("pinned tab {}", id()?)
            }
            TabAction::Unpin => {
                self.browser.pin_tab(id()?, false)?;
                format!("unpinned tab {}", id()?)
            }
            TabAction::Split => {
                self.browser.split_with(id()?)?;
                format!("tab {} is next to the current one", id()?)
            }
            TabAction::Unsplit => {
                self.browser.end_split();
                "back to one page".into()
            }
            TabAction::Space => {
                let name = tabs
                    .to
                    .as_deref()
                    .context("give the name of the space in to")?;
                self.browser.open_space(name)?;
                format!("in space \"{name}\"")
            }
            TabAction::Switch => {
                self.browser.select_tab(id()?)?;
                format!("switched to tab {}", id()?)
            }
            TabAction::Close => {
                let id = tabs.id.unwrap_or_else(|| self.browser.active_tab());
                self.browser.close_tab(id)?;
                format!("closed tab {id}")
            }
        };
        Ok(Done::Acted(what, tabs.show))
    }

    fn tab_list(&self) -> String {
        let (mut list, spaces) = (String::new(), self.browser.spaces());
        for space in &spaces {
            if spaces.len() > 1 {
                let _ = writeln!(list, "Space \"{}\"", space.name);
            }
            for tab in self.browser.tabs() {
                if tab.space != space.id {
                    continue;
                }
                let flags = [
                    (tab.pinned, " (pinned)"),
                    (tab.beside, " (next to the current tab)"),
                    (tab.playing, " (playing sound)"),
                ];
                let marker = if tab.active { "*" } else { " " };
                let flags: String = flags
                    .iter()
                    .filter(|(on, _)| *on)
                    .map(|(_, t)| *t)
                    .collect();
                let _ = writeln!(
                    list,
                    "{marker} {}: \"{}\" {}{flags}{}",
                    tab.id,
                    tab.title,
                    tab.address,
                    tab.states()
                );
            }
        }
        list
    }

    fn library(&self, page: &Page, ask: &a::Library) -> String {
        const LISTED: usize = 40;
        let library = &self.browser.library;
        let line = |title: &str, address: &str| format!("\"{title}\" {address}\n");
        let keep = ask.what == Shelf::Keep;
        let list: String = match ask.what {
            Shelf::History => {
                let visits = library.history(&ask.filter, false, LISTED);
                visits.iter().map(|v| line(&v.title, &v.address)).collect()
            }
            Shelf::Bookmarks => {
                let marks = library.bookmarks(&ask.filter);
                marks.iter().map(|m| line(&m.title, &m.address)).collect()
            }
            Shelf::Keep | Shelf::Drop => {
                let changed = library.bookmark(&page.address(), &page.title(), keep);
                self.browser.refresh();
                return match (keep, changed) {
                    (true, true) => "bookmarked this page",
                    (true, false) => "this page was bookmarked already",
                    (false, true) => "removed the bookmark",
                    (false, false) => "this page is not bookmarked",
                }
                .into();
            }
        };
        if list.is_empty() {
            "nothing found".into()
        } else {
            list
        }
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
}

fn which(button: MouseButton) -> Button {
    match button {
        MouseButton::Left => Button::Left,
        MouseButton::Middle => Button::Middle,
        MouseButton::Right => Button::Right,
    }
}

fn how(click: &a::Click) -> Result<Click> {
    let mut modifiers = ModifierType::empty();
    for name in &click.modifiers {
        modifiers |=
            input::modifier(name).with_context(|| format!("unknown modifier \"{name}\""))?;
    }
    Ok(Click {
        button: which(click.button),
        count: click.count.unwrap_or(1),
        modifiers,
        hold: Duration::from_millis(click.hold_ms.unwrap_or(0)),
    })
}

/// Gives a page that moves on without loading the time to finish: to slide or fade into
/// place, and to name itself after its new address.
async fn arrive(page: &Page, before: &(String, String)) {
    #[derive(Deserialize)]
    struct Busy {
        busy: bool,
    }
    let started = Instant::now();
    while started.elapsed() < ARRIVAL && !page.is_frozen() {
        let Some(main) = page.frames.main() else {
            return;
        };
        let ask = page.frames.call::<Busy>(&main.token, "busy", json!({}));
        let is_busy = ask.await.is_ok_and(|answer| answer.busy);
        let path = |address: &str| address.split('#').next().map(str::to_owned);
        let is_unnamed = path(&page.address()) != path(&before.0)
            && page.title() == before.1
            && started.elapsed() < NAMING;
        if !is_busy && !is_unnamed {
            return;
        }
        glib::timeout_future(POLL).await;
    }
}
