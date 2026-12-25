//! Developer tools: scripts, console, network, saving pages and memory use.

pub mod audit;
pub mod console;

use crate::ai::actions::{Inspect, SaveAs, Topic};
use crate::ai::observe;
use crate::browser::Browser;
use crate::control;
use crate::engine::memory;
use crate::engine::web::{
    PrintOperation, PrintOperationExt, SaveMode, URIResponseExt, WebResourceExt, WebViewExt,
};
use crate::page::Page;
use crate::settings::policy;
use anyhow::{Context as _, Result, anyhow, bail};
use futures_channel::oneshot;
use futures_util::future::{Either, select};
use gtk::{gio, glib};
use std::fmt::Write as _;
use std::pin::pin;
use std::rc::Rc;
use std::time::{Duration, Instant};

const MAX_RESULT: usize = 20_000;
const SCRIPT_LIMIT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(100);

pub async fn inspect(browser: &Browser, page: &Rc<Page>, inspect: &Inspect) -> Result<String> {
    let lines = match inspect.what {
        Topic::Console if browser.config.profile_dir.is_none() => {
            bail!(
                "the engine records no console messages in a private session; without --private it does"
            )
        }
        Topic::Console => browser.console.lines(),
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
        Topic::Timeline => crate::sight::timeline::report(page, None),
        Topic::Audit => {
            let audit = audit::check(browser, page, browser.driven_since()).await?;
            audit.describe(&browser.refs)
        }
        Topic::Downloads => browser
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
    Ok(shorten(&text, MAX_RESULT))
}

pub async fn save(browser: &Browser, page: &Page, format: SaveAs) -> Result<String> {
    let folder = &browser.config.downloads;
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
    Ok(format!("saved {}", path.display()))
}

/// Runs a script in the page. `None` means it opened a dialog and waits for the answer.
pub async fn evaluate(page: &Page, script: &str) -> Result<Option<String>> {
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
            Ok(Some(text))
        }
        Either::Right(_) if page.is_frozen() => Ok(None),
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

pub fn shorten(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((end, _)) => format!(
            "{}... ({} characters in total)",
            &text[..end],
            text.chars().count()
        ),
        None => text.to_owned(),
    }
}
