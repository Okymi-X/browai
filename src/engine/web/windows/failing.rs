//! What is shown instead of a page that did not load or that broke.

use super::calls::value;
use super::view::{Core, WebView};
use gtk::prelude::*;
use serde_json::json;
use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED;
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
            if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED {
                let all = view.told().crashed.all();
                all.iter().for_each(|told| told(&view, ()));
            }
        }
        Ok(())
    }));
    let mut token = 0;
    com!(core.view.add_ProcessFailed(&broke, &mut token))
}

pub fn explain(view: &WebView, address: &str, why: &str) {
    let source = format!("({PAGE})({}, {})", json!(address), json!(why));
    view.with_core(move |_, core| {
        core.protocol
            .tell("Runtime.evaluate", &json!({"expression": source}));
    });
}
