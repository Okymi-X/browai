//! Developer tools: scripts, console, network, saving pages and memory use.

pub mod audit;
pub mod camera;
pub mod console;
pub mod resizing;

use crate::ai::actions::{Inspect, SaveAs, Topic};
use crate::ai::observe;
use crate::browser::Browser;
use crate::control;
use crate::engine::memory;
use crate::engine::web::{self, URIResponseExt, WebResourceExt};
use crate::page::Page;
use crate::settings::policy;
use crate::sight::overview::Long;
use anyhow::{Context as _, Result, anyhow, bail};
use futures_util::future::{Either, select};
use gtk::glib;
use std::fmt::Write as _;
use std::pin::pin;
use std::rc::Rc;
use std::time::{Duration, Instant};

const MAX_RESULT: usize = 20_000;
pub const SCRIPT_LIMIT: Duration = Duration::from_secs(30);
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

pub async fn save(browser: &Browser, page: &Rc<Page>, format: SaveAs) -> Result<String> {
    let folder = &browser.config.downloads;
    std::fs::create_dir_all(folder)
        .with_context(|| format!("cannot create {}", folder.display()))?;
    let title = page.title().replace(['/', '\\'], "-");
    let extension = match format {
        SaveAs::Pdf => "pdf",
        SaveAs::Mhtml => "mhtml",
        SaveAs::Jpeg | SaveAs::View => "jpg",
    };
    let path = policy::save_path(folder, &format!("{title}.{extension}"));
    match format {
        SaveAs::Jpeg => std::fs::write(&path, Long::capture(page).await?.at_once()?)?,
        SaveAs::View => std::fs::write(
            &path,
            observe::image(page, control::whole_view(page), &[]).await?,
        )?,
        SaveAs::Mhtml => web::save_page(&page.view, &path).await?,
        SaveAs::Pdf => glib::future_with_timeout(SCRIPT_LIMIT, web::print_to(&page.view, &path))
            .await
            .map_err(|_| anyhow!("printing did not finish in time"))??,
    }
    Ok(format!("saved {}", path.display()))
}

/// Runs a script in the page. `None` means it opened a dialog and waits for the answer.
pub async fn evaluate(page: &Rc<Page>, script: &str, limit: Duration) -> Result<Option<String>> {
    let _at_work = page.at_work();
    let run = pin!(web::run_script(&page.view, script));
    let started = Instant::now();
    let interrupted = async {
        while !page.is_frozen() && started.elapsed() < limit {
            glib::timeout_future(POLL).await;
        }
    };
    match select(run, pin!(interrupted)).await {
        Either::Left((result, _)) => {
            let value = result.map_err(|error| anyhow!("the script failed: {error}"))?;
            let text = value.map_or_else(|| "undefined".into(), |json| shorten(&json, MAX_RESULT));
            Ok(Some(text))
        }
        Either::Right(_) if page.is_frozen() => Ok(None),
        Either::Right(_) => {
            // It may still wait for something, or keep the page from doing anything else.
            page.nudge().await;
            bail!("the script did not finish in {} s", limit.as_secs_f64())
        }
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
