//! What the browser does with a page as a whole.

use anyhow::{Result, anyhow};
use futures_channel::oneshot;
use gtk::gdk::{self, ModifierType};
use gtk::gio;
use gtk::glib::{self, Propagation};
use gtk::prelude::*;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;
use webkit2gtk::{PrintOperation, PrintOperationExt, SaveMode, WebResource, WebView, WebViewExt};

/// Runs a script in the page, in a function that may wait. The answer is JSON, or nothing
/// when that has no word for it.
pub async fn run_script(view: &WebView, script: &str) -> Result<Option<String>, String> {
    let value = view
        .call_async_javascript_function_future(script, None, None, None)
        .await
        .map_err(|error| error.message().to_owned())?;
    Ok(javascriptcore::ValueExt::to_json(&value, 0).map(Into::into))
}

/// Saves the page with everything in it as one file.
pub async fn save_page(view: &WebView, path: &Path) -> Result<()> {
    let file = gio::File::for_path(path);
    view.save_to_file_future(&file, SaveMode::Mhtml).await?;
    Ok(())
}

pub async fn print_to(view: &WebView, path: &Path) -> Result<()> {
    let settings = gtk::PrintSettings::new();
    settings.set_printer("Print to File");
    settings.set(gtk::PRINT_SETTINGS_OUTPUT_FILE_FORMAT, Some("pdf"));
    settings.set(
        gtk::PRINT_SETTINGS_OUTPUT_URI,
        Some(&glib::filename_to_uri(path, None)?),
    );
    let print = PrintOperation::new(view);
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
    receiver
        .await?
        .map_err(|error| anyhow!("printing failed: {error}"))
}

/// So long the engine waits for a page before it says so.
const SILENCE: Duration = Duration::from_secs(3);

/// Tells when a page took no input for so long.
pub fn on_silence(view: &WebView, told: impl Fn(Duration) + 'static) {
    view.connect_is_web_process_responsive_notify(move |view| {
        if !view.is_web_process_responsive() {
            told(SILENCE);
        }
    });
}

/// Tells when the keyboard comes to a page.
pub fn on_focus(view: &WebView, told: impl Fn(&WebView) + 'static) {
    view.connect_focus_in_event(move |view, _| {
        told(view);
        Propagation::Proceed
    });
}

/// Whether the person's mouse and keys may reach the page. Here every event passes the
/// browser first, which decides about each.
pub fn let_person_in(_: &WebView, _: bool) {}

/// Says that a part of the window can lie over pages. Here the window is one surface, and
/// every part of it lies where it is put.
pub fn lie_over_pages(_: &impl IsA<gtk::Widget>) {}

/// Says that a part of the window is only drawn over pages, and nobody uses it with the mouse.
pub fn float_over_pages(_: &impl IsA<gtk::Widget>) {}

/// Draws such a part again, or a piece of it.
pub fn redraw(widget: &impl IsA<gtk::Widget>, area: Option<&gdk::Rectangle>) {
    match area {
        Some(area) => widget.queue_draw_area(area.x(), area.y(), area.width(), area.height()),
        None => widget.queue_draw(),
    }
}

/// Tells when the person presses keys in the page that may be a shortcut of the browser. Here
/// the window hears of every key by itself.
pub fn on_shortcut(_: &WebView, _: impl Fn(ModifierType, &str) -> bool + 'static) {}

/// Whether anyone can have a site below this name, as with "co.uk".
pub fn is_public_suffix(host: &str) -> bool {
    soup::tld_domain_is_public_suffix(host)
}

/// How far one step of the wheel moves a page of this height.
pub fn notch_length(height: f64) -> f64 {
    height.powf(2.0 / 3.0)
}

/// How long ago that happened to a resource which the engine tells of now.
pub fn lag(_: &WebResource) -> Duration {
    Duration::ZERO
}
