//! Back and forward, also after a tab has slept. The engine neither gives its history away
//! nor takes one back, so what was before and after the sleep is kept here.

use super::calls::{tried, value};
use super::view::{Core, WebView};
use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use windows::core::HSTRING;

/// The history of a page that sleeps, and how far it was scrolled.
#[derive(Debug, Clone)]
pub struct WebViewSessionState {
    places: Vec<String>,
    here: usize,
    scroll: (f64, f64),
}

#[derive(Default)]
pub struct Trail {
    /// What the engine does not know, in front of and behind what it does.
    before: RefCell<Vec<String>>,
    after: RefCell<Vec<String>>,
    /// What it knows, and where in that it is.
    known: RefCell<(Vec<String>, usize)>,
    /// On the way to a place it does not know.
    jumps: Cell<bool>,
    scroll: Cell<(f64, f64)>,
    /// Where to scroll to once the page is there.
    goal: Cell<Option<(f64, f64)>>,
    /// The address to begin with again.
    start: RefCell<Option<String>>,
}

impl Trail {
    pub fn state(&self) -> Option<WebViewSessionState> {
        let known = self.known.borrow();
        let mut places = self.before.borrow().clone();
        let here = places.len() + known.1;
        places.extend(known.0.iter().cloned());
        places.extend(self.after.borrow().iter().cloned());
        (!known.0.is_empty()).then(|| WebViewSessionState {
            places,
            here,
            scroll: self.scroll.get(),
        })
    }

    pub fn restore(&self, state: &WebViewSessionState) {
        let (before, rest) = state.places.split_at(state.here.min(state.places.len()));
        self.before.replace(before.to_vec());
        self.after.replace(rest.iter().skip(1).cloned().collect());
        self.start.replace(rest.first().cloned());
        self.goal.set(Some(state.scroll));
        self.jumps.set(true);
    }

    pub fn start(&self) -> Option<String> {
        self.start.borrow().clone()
    }

    pub fn scrolled(&self, place: &Value) {
        let at = |index: usize| place[index].as_f64().unwrap_or_default();
        self.scroll.set((at(0), at(1)));
    }

    /// The page goes to a new place, from where nothing leads forward.
    pub fn set_out(&self) {
        if !self.jumps.get() {
            self.after.borrow_mut().clear();
        }
        self.start.take();
    }
}

pub fn can_go(view: &WebView, is_back: bool) -> bool {
    let trail = &view.imp().trail;
    let more = if is_back { &trail.before } else { &trail.after };
    let knows = |core: &Core| engine_can_go(core, is_back);
    !more.borrow().is_empty() || view.core().is_some_and(knows)
}

fn engine_can_go(core: &Core, is_back: bool) -> bool {
    let can = value(|can| {
        if is_back {
            com!(core.view.CanGoBack(can))
        } else {
            com!(core.view.CanGoForward(can))
        }
    });
    can.as_bool()
}

pub fn go(view: &WebView, is_back: bool) {
    view.with_core(move |view, core| {
        if engine_can_go(core, is_back) {
            let gone = if is_back {
                com!(core.view.GoBack())
            } else {
                com!(core.view.GoForward())
            };
            tried(gone, "go there");
            return;
        }
        let trail = &view.imp().trail;
        let known = trail.known.take().0;
        let goal = if is_back {
            trail.after.borrow_mut().splice(0..0, known);
            trail.before.borrow_mut().pop()
        } else {
            trail.before.borrow_mut().extend(known);
            let mut after = trail.after.borrow_mut();
            (!after.is_empty()).then(|| after.remove(0))
        };
        if let Some(goal) = goal {
            trail.jumps.set(true);
            tried(com!(core.view.Navigate(&HSTRING::from(goal))), "go there");
        }
    });
}

/// A page has arrived. The engine forgets the one it left when both are in the trail here.
pub fn arrived(view: &WebView) {
    if let Some(core) = view.core()
        && view.imp().trail.jumps.take()
    {
        core.protocol
            .tell("Page.resetNavigationHistory", &json!({}));
    }
    learn(view);
}

/// Asks the engine where it has been.
pub fn learn(view: &WebView) {
    let Some(core) = view.core() else { return };
    let (page, protocol) = (view.downgrade(), core.protocol.clone());
    glib::spawn_future_local(async move {
        let history = protocol.ask("Page.getNavigationHistory", &json!({})).await;
        let (Some(view), Ok(history)) = (page.upgrade(), history) else {
            return;
        };
        let entries = history["entries"].as_array().into_iter().flatten();
        let places = entries.filter_map(|entry| entry["url"].as_str().map(str::to_owned));
        let here = history["currentIndex"].as_u64().unwrap_or_default() as usize;
        view.imp().trail.known.replace((places.collect(), here));
        // The buttons for back and forward follow the address.
        view.notify("uri");
    });
}

/// Goes on where a page was when it fell asleep. It may take a moment to be that long again.
pub fn scroll_back(view: &WebView) {
    let goal = view.imp().trail.goal.take();
    if let Some((x, y)) = goal.filter(|goal| *goal != (0.0, 0.0)) {
        let source = format!(
            "(() => {{ let left = 20; const go = () => {{ scrollTo({{left: {x}, top: {y}, behavior: 'instant'}}); \
             if (Math.abs(scrollY - {y}) > 1 && left-- > 0) setTimeout(go, 100); }}; go(); }})()"
        );
        view.with_core(move |_, core| {
            core.protocol
                .tell("Runtime.evaluate", &json!({"expression": source}));
        });
    }
}
