//! Hosts that pages may not load anything from. The engine stops before it sends something to
//! an address that may belong to one of them, and is told whether to go on.

use super::channel::UserContentManager;
use super::protocol::{Protocol, Session};
use super::view::WebView;
use crate::engine::blocking::Rule;
use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

/// The rules of a list of hosts. There is nothing to compile here.
pub struct Filter(Vec<(String, bool)>);

impl Filter {
    pub async fn compile(_: &Path, _: &str, rules: &[Rule]) -> Result<Self, glib::Error> {
        let rules = rules.iter();
        Ok(Self(
            rules
                .map(|rule| (rule.host.clone(), rule.only_for_others))
                .collect(),
        ))
    }
}

/// Applies these rules to the pages of `manager` instead of any earlier ones.
pub fn set_filter(manager: &UserContentManager, filter: Option<&Filter>) {
    manager.set_filter(filter);
}

/// What the pages of one manager may not load.
#[derive(Clone, Default)]
pub struct Fence(Rc<Inside>);

#[derive(Default)]
struct Inside {
    rules: RefCell<Vec<(String, bool)>>,
    no_pictures: Cell<bool>,
    pages: RefCell<Vec<Protocol>>,
}

impl Fence {
    /// Has the engine ask for one more page.
    pub fn guard(&self, view: &WebView, protocol: &Protocol) -> windows::core::Result<()> {
        let (fence, page) = (Rc::downgrade(&self.0), view.downgrade());
        let line = protocol.clone();
        protocol.on("Fetch.requestPaused", move |session, request| {
            let guards = fence.upgrade().zip(page.upgrade());
            let refuses = guards.is_some_and(|(fence, page)| fence.refuses(&page, request));
            let number = &request["requestId"];
            let (method, what) = if refuses {
                let what = json!({"requestId": number, "errorReason": "BlockedByClient"});
                ("Fetch.failRequest", what)
            } else {
                ("Fetch.continueRequest", json!({"requestId": number}))
            };
            drop(line.send(session, method, &what));
        })?;
        let fence = Rc::downgrade(&self.0);
        protocol.everywhere(move |protocol, session| {
            if let Some(fence) = fence.upgrade().filter(|fence| fence.has_rules()) {
                fence.ask(protocol, session);
            }
        });
        let mut pages = self.0.pages.borrow_mut();
        pages.retain(|page| !page.is_closed());
        pages.push(protocol.clone());
        Ok(())
    }

    pub fn set(&self, filter: Option<&Filter>) {
        let rules = filter.map(|filter| filter.0.clone()).unwrap_or_default();
        if self.0.rules.replace(rules.clone()) != rules {
            self.0.ask_everywhere();
        }
    }

    pub fn refuse_pictures(&self, refuses: bool) {
        if self.0.no_pictures.replace(refuses) != refuses {
            self.0.ask_everywhere();
        }
    }
}

impl Inside {
    fn has_rules(&self) -> bool {
        self.no_pictures.get() || !self.rules.borrow().is_empty()
    }

    fn ask_everywhere(&self) {
        let pages = self.pages.borrow();
        for page in pages.iter().filter(|page| !page.is_closed()) {
            for session in page.sessions() {
                self.ask(page, &session);
            }
        }
    }

    /// Has the engine ask about every address with the name of such a host in it. Whether it
    /// is the host itself is seen then.
    fn ask(&self, protocol: &Protocol, session: &Session) {
        if !self.has_rules() {
            drop(protocol.send(session, "Fetch.disable", &json!({})));
            return;
        }
        let rules = self.rules.borrow();
        let hosts = rules
            .iter()
            .map(|(host, _)| json!({"urlPattern": format!("*{host}*")}));
        let mut patterns: Vec<Value> = hosts.collect();
        if self.no_pictures.get() {
            patterns.push(json!({"urlPattern": "*", "resourceType": "Image"}));
        }
        let what = json!({"patterns": patterns});
        drop(protocol.send(session, "Fetch.enable", &what));
    }

    fn refuses(&self, page: &WebView, request: &Value) -> bool {
        if request["resourceType"] == "Image" && self.no_pictures.get() {
            return true;
        }
        // Going to such a host oneself always works.
        let frame = request["frameId"].as_str();
        if request["resourceType"] == "Document" && page.imp().loading.is_main(frame) {
            return false;
        }
        let there = host(request["request"]["url"].as_str().unwrap_or_default());
        let here = page.uri().unwrap_or_default();
        let is_below = |host: &str, above: &str| {
            host.strip_suffix(above)
                .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
        };
        let rules = self.rules.borrow();
        rules.iter().any(|(blocked, only_for_others)| {
            is_below(there, blocked) && !(*only_for_others && is_below(host(&here), blocked))
        })
    }
}

/// Only what is between the slashes and before a port, without anyone's name.
fn host(address: &str) -> &str {
    let place = address.split('/').nth(2).unwrap_or_default();
    let place = place.rsplit('@').next().unwrap_or_default();
    place.split(':').next().unwrap_or_default()
}
