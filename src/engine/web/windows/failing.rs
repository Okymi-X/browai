//! What is shown instead of a page that did not load or that broke.

use super::calls::value;
use super::view::{Core, WebView};
use gtk::prelude::*;
use serde_json::json;
use std::time::Duration;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE,
};
use webview2_com::ProcessFailedEventHandler;
use windows::core::Result;

/// Fills the empty page the engine leaves. The words are set as text, never as markup: an
/// address can contain anything.
const PAGE: &str = include_str!("failing.js");

pub fn connect(view: &WebView, core: &Core) -> Result<()> {
    let page = view.downgrade();
    let broke = ProcessFailedEventHandler::create(Box::new(move |_, what| {
        if let Some((view, what)) = page.upgrade().zip(what) {
            let kind = value(|kind| com!(what.ProcessFailedKind(kind)));
            // The engine starts its other helpers again by itself.
            let told = match kind {
                COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED => &view.told().crashed,
                COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE => &view.told().silent,
                _ => return Ok(()),
            };
            for told in told.all() {
                told(&view, ());
            }
        }
        Ok(())
    }));
    let mut token = 0;
    com!(core.view.add_ProcessFailed(&broke, &mut token))
}

/// So long the engine waits for a page before it says so.
const SILENCE: Duration = Duration::from_secs(5);

/// Tells when a page took no input for so long.
pub fn on_silence(view: &WebView, told: impl Fn(Duration) + 'static) {
    view.connect_silence(move |_, ()| told(SILENCE));
}

pub fn explain(view: &WebView, address: &str, why: &str) {
    let source = format!("({PAGE})({}, {})", json!(address), json!(why));
    view.with_core(move |_, core| {
        core.protocol
            .tell("Runtime.evaluate", &json!({"expression": source}));
    });
}
