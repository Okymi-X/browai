//! What the browser does with a page as a whole.

use super::calls::tried;
use super::protocol::{Protocol, Session};
use super::view::WebView;
use anyhow::{Context as _, Result, anyhow};
use base64::Engine as _;
use base64::prelude::BASE64_STANDARD as BASE64;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::path::Path;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_PRINT_DIALOG_KIND_SYSTEM, ICoreWebView2_16,
};
use windows::core::Interface;

const NOT_YET: &str = "the page is not there yet";

fn line(view: &WebView) -> Option<Protocol> {
    view.core().map(|core| core.protocol.clone())
}

/// Runs a script in the page, in a function that may wait. The answer is JSON, or nothing
/// when that has no word for it.
pub async fn run_script(view: &WebView, script: &str) -> Result<Option<String>, String> {
    let line = line(view).ok_or(NOT_YET)?;
    let what = json!({
        "expression": format!("(async () => {{ {script}\n}})()"),
        "awaitPromise": true,
        "returnByValue": true,
    });
    let answer = line.ask("Runtime.evaluate", &what).await?;
    if let Some(problem) = answer.get("exceptionDetails") {
        return Err(problem_words(problem));
    }
    Ok(answer["result"].get("value").map(Value::to_string))
}

/// The first line of what went wrong; the rest says where in the engine.
fn problem_words(problem: &Value) -> String {
    let thrown = &problem["exception"];
    let words = thrown["description"].as_str().map(str::to_owned);
    let words = words.or_else(|| thrown.get("value").map(Value::to_string));
    let words = words.or_else(|| problem["text"].as_str().map(str::to_owned));
    let words = words.unwrap_or_default();
    words.lines().next().unwrap_or_default().to_owned()
}

/// Saves the page with everything in it as one file.
pub async fn save_page(view: &WebView, path: &Path) -> Result<()> {
    let line = line(view).context(NOT_YET)?;
    let what = json!({"format": "mhtml"});
    let page = line.ask("Page.captureSnapshot", &what).await;
    let page = page.map_err(|error| anyhow!(error))?;
    let page = page["data"].as_str().context("the engine saved nothing")?;
    Ok(std::fs::write(path, page)?)
}

pub async fn print_to(view: &WebView, path: &Path) -> Result<()> {
    let line = line(view).context(NOT_YET)?;
    let what = json!({"printBackground": true, "preferCSSPageSize": true});
    let page = line.ask("Page.printToPDF", &what).await;
    let page = page.map_err(|error| anyhow!("printing failed: {error}"))?;
    let page = BASE64.decode(page["data"].as_str().unwrap_or_default())?;
    Ok(std::fs::write(path, page)?)
}

/// Prints with the dialog of the desktop.
pub struct PrintOperation(WebView);

impl PrintOperation {
    pub fn new(view: &WebView) -> Self {
        Self(view.clone())
    }

    pub fn run_dialog(&self, _: Option<&gtk::Window>) {
        self.0.with_core(|_, core| {
            let kind = COREWEBVIEW2_PRINT_DIALOG_KIND_SYSTEM;
            let opened = core.view.cast::<ICoreWebView2_16>();
            let opened = opened.and_then(|view| com!(view.ShowPrintUI(kind)));
            tried(opened, "print");
        });
    }
}

/// Tells when the keyboard comes to a page.
pub fn on_focus(view: &WebView, told: impl Fn(&WebView) + 'static) {
    view.connect_got_focus(told);
}

/// Whether the person's mouse and keys may reach the page. The engine gets them before the
/// browser does, so they are kept away for as long as the AI drives.
pub fn let_person_in(view: &WebView, is_in: bool) {
    view.lock(!is_in);
    view.with_core(move |view, core| {
        if let Some(manager) = view.imp().manager.get() {
            manager.tell_alone(&view.imp().is_alone);
        }
        for session in core.protocol.sessions() {
            alone(&core.protocol, &session, !is_in);
        }
    });
}

/// The AI works in a page that nobody may be looking at, and answers its question for files.
fn alone(protocol: &Protocol, session: &Session, is_alone: bool) {
    for (method, name) in [
        ("Emulation.setFocusEmulationEnabled", "enabled"),
        ("Page.setInterceptFileChooserDialog", "enabled"),
    ] {
        drop(protocol.send(session, method, &json!({name: is_alone})));
    }
}

/// Whether anyone can have a site below this name, as with "co.uk".
pub fn is_public_suffix(host: &str) -> bool {
    psl::suffix_str(host) == Some(host)
}

type Listener = Box<dyn Fn(String)>;

thread_local! {
    static CONSOLE: RefCell<Option<Listener>> = const { RefCell::new(None) };
}

/// Hands over what pages say to their developers, one line at a time.
pub fn on_console(told: impl Fn(String) + 'static) {
    CONSOLE.set(Some(Box::new(told)));
}

/// Listens to one page and its frames.
pub fn listen(view: &WebView, protocol: &Protocol) -> windows::core::Result<()> {
    protocol.on("Runtime.consoleAPICalled", |_, event| {
        let kind = event["type"].as_str().unwrap_or("log").to_uppercase();
        let words: Vec<_> = event["args"]
            .as_array()
            .into_iter()
            .flatten()
            .map(said)
            .collect();
        let place = &event["stackTrace"]["callFrames"][0];
        say(place, &format!("CONSOLE {kind} {}", words.join(" ")));
    })?;
    protocol.on("Runtime.exceptionThrown", |_, event| {
        let problem = &event["exceptionDetails"];
        say(
            problem,
            &format!("CONSOLE JS ERROR {}", problem_words(problem)),
        );
    })?;
    protocol.on("Log.entryAdded", |_, event| {
        let entry = &event["entry"];
        let kind = match entry["source"].as_str() {
            Some("network") => "NETWORK",
            Some("security") => "SECURITY",
            Some("rendering") => "RENDERING",
            _ => "CONSOLE",
        };
        let level = entry["level"].as_str().unwrap_or("info").to_uppercase();
        let words = entry["text"].as_str().unwrap_or_default();
        say(entry, &format!("{kind} {level} {words}"));
    })?;
    let page = view.downgrade();
    protocol.everywhere(move |protocol, session| {
        drop(protocol.send(session, "Log.enable", &json!({})));
        let is_alone = page.upgrade().is_some_and(|view| view.imp().is_alone.get());
        alone(protocol, session, is_alone);
    });
    Ok(())
}

fn said(argument: &Value) -> String {
    let value = argument.get("value").map(|value| match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    });
    let words = value.or_else(|| argument["description"].as_str().map(str::to_owned));
    words.unwrap_or_else(|| argument["type"].as_str().unwrap_or_default().to_owned())
}

/// In the form the engine on Linux prints: the place, and then what was said.
fn say(place: &Value, words: &str) {
    let address = place["url"].as_str().unwrap_or_default();
    let at = |name: &str| place[name].as_u64().unwrap_or_default() + 1;
    let line = if address.is_empty() {
        words.to_owned()
    } else {
        format!(
            "{address}:{}:{}: {words}",
            at("lineNumber"),
            at("columnNumber")
        )
    };
    CONSOLE.with_borrow(|told| {
        if let Some(told) = told {
            told(line.replace('\n', " "));
        }
    });
}
