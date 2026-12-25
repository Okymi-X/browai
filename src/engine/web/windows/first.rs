//! Scripts that run in a page itself, before any of its own.

use super::protocol::{Protocol, Session};
use super::view::{WebView, WebViewExt};
use gtk::glib;
use serde_json::json;
use std::cell::RefCell;
use std::rc::Rc;

/// One that a page has until it is taken away.
pub struct FirstScript(Rc<RefCell<State>>);

enum State {
    Coming,
    /// What the engine calls it.
    There(String),
    Gone,
}

impl FirstScript {
    /// Counts from the next load on, and not for the frames in the page.
    pub fn give(view: &WebView, source: &str) -> Self {
        let state = Rc::new(RefCell::new(State::Coming));
        let what = json!({"source": format!("if (window === top) {{ {source} }}")});
        let known = state.clone();
        view.with_core(move |_, core| {
            let protocol = core.protocol.clone();
            glib::spawn_future_local(async move {
                let method = "Page.addScriptToEvaluateOnNewDocument";
                let added = protocol.ask_in(&Session::from(""), method, &what).await;
                let Some(name) = added
                    .ok()
                    .and_then(|added| added["identifier"].as_str().map(str::to_owned))
                else {
                    return;
                };
                let is_gone = matches!(*known.borrow(), State::Gone);
                if is_gone {
                    remove(&protocol, &name);
                } else {
                    known.replace(State::There(name));
                }
            });
        });
        Self(state)
    }

    pub fn take(self, view: &WebView) {
        if let State::There(name) = self.0.replace(State::Gone) {
            view.with_core(move |_, core| remove(&core.protocol, &name));
        }
    }
}

fn remove(protocol: &Protocol, name: &str) {
    protocol.tell(
        "Page.removeScriptToEvaluateOnNewDocument",
        &json!({"identifier": name}),
    );
}
