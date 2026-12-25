//! Hosts that pages may not load anything from. The engine asks before it sends something to
//! one of them, and gets an empty answer.

use super::calls::{text, tried};
use super::channel::UserContentManager;
use super::view::WebView;
use crate::engine::blocking::Rule;
use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE,
    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL, ICoreWebView2, ICoreWebView2_22,
    ICoreWebView2WebResourceRequestedEventArgs,
};
use webview2_com::WebResourceRequestedEventHandler;
use windows::core::{HSTRING, Interface, w};

/// Pictures, when a page is to load none.
const EVERY: &str = "*";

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
    views: RefCell<Vec<(glib::WeakRef<WebView>, ICoreWebView2)>>,
}

impl Fence {
    /// Has the engine ask for one more page.
    pub fn guard(&self, view: &WebView, engine: &ICoreWebView2) -> windows::core::Result<()> {
        let (fence, page) = (Rc::downgrade(&self.0), view.downgrade());
        let asked = WebResourceRequestedEventHandler::create(Box::new(move |_, request| {
            if let Some(request) = request
                && let Some(fence) = fence.upgrade()
                && let Some(page) = page.upgrade()
                && fence.refuses(&page, &request)
            {
                let maker = page.engine_context().and_then(|context| context.engine());
                let Some(maker) = maker else { return Ok(()) };
                let empty =
                    com!(maker.CreateWebResourceResponse(None, 403, w!("Blocked"), w!("")))?;
                com!(request.SetResponse(&empty))?;
            }
            Ok(())
        }));
        let mut token = 0;
        com!(engine.add_WebResourceRequested(&asked, &mut token))?;
        self.0.ask_for(engine, true);
        let mut views = self.0.views.borrow_mut();
        views.retain(|(view, _)| view.upgrade().is_some());
        views.push((view.downgrade(), engine.clone()));
        Ok(())
    }

    pub fn set(&self, filter: Option<&Filter>) {
        self.0.change(|inside| {
            inside
                .rules
                .replace(filter.map(|filter| filter.0.clone()).unwrap_or_default());
        });
    }

    pub fn refuse_pictures(&self, refuses: bool) {
        if self.0.no_pictures.get() != refuses {
            self.0.change(|inside| inside.no_pictures.set(refuses));
        }
    }
}

impl Inside {
    fn change(&self, change: impl FnOnce(&Self)) {
        self.in_every_view(false);
        change(self);
        self.in_every_view(true);
    }

    fn in_every_view(&self, asks: bool) {
        for (view, engine) in self.views.borrow().iter() {
            if view.upgrade().is_some() {
                self.ask_for(engine, asks);
            }
        }
    }

    /// Only for these addresses the engine waits for an answer of the browser.
    fn ask_for(&self, engine: &ICoreWebView2, asks: bool) {
        let all = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
        let mut wanted: Vec<(String, COREWEBVIEW2_WEB_RESOURCE_CONTEXT)> = Vec::new();
        for (host, _) in self.rules.borrow().iter() {
            wanted.push((format!("*://{host}/*"), all));
            wanted.push((format!("*://*.{host}/*"), all));
        }
        if self.no_pictures.get() {
            wanted.push((EVERY.to_owned(), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE));
        }
        for (address, kind) in wanted {
            let address = HSTRING::from(address);
            // Also for frames of other sites.
            let from = COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL;
            let done =
                engine.cast::<ICoreWebView2_22>().and_then(|engine| {
                    if asks {
                        com!(engine.AddWebResourceRequestedFilterWithRequestSourceKinds(
                            &address, kind, from
                        ))
                    } else {
                        com!(
                            engine.RemoveWebResourceRequestedFilterWithRequestSourceKinds(
                                &address, kind, from
                            )
                        )
                    }
                });
            tried(done, "note what to block");
        }
    }

    fn refuses(
        &self,
        page: &WebView,
        request: &ICoreWebView2WebResourceRequestedEventArgs,
    ) -> bool {
        let mut kind = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
        if com!(request.ResourceContext(&mut kind)).is_err() {
            return false;
        }
        if kind == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE && self.no_pictures.get() {
            return true;
        }
        let Ok(asked) = com!(request.Request()) else {
            return false;
        };
        let address = text(|t| com!(asked.Uri(t)));
        // Going to such a host oneself always works.
        let goes_there = kind == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT
            && page.uri().as_deref() == Some(address.as_str());
        let (there, here) = (host(&address), page.uri().unwrap_or_default());
        let is_below = |host: &str, above: &str| {
            host.strip_suffix(above)
                .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
        };
        !goes_there
            && self
                .rules
                .borrow()
                .iter()
                .any(|(blocked, only_for_others)| {
                    is_below(there, blocked)
                        && !(*only_for_others && is_below(host(&here), blocked))
                })
    }
}

/// Only what is between the slashes and before a port, without anyone's name.
fn host(address: &str) -> &str {
    let place = address.split('/').nth(2).unwrap_or_default();
    let place = place.rsplit('@').next().unwrap_or_default();
    place.split(':').next().unwrap_or_default()
}
