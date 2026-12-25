//! Closing the window. Every page is asked first, so what somebody has written is not lost.

use super::Browser;
use super::tabs::Tab;
use crate::page::Page;
use std::rc::Rc;

/// The window is being closed.
pub(super) struct Leaving {
    /// The tabs that have not agreed yet.
    waits: Vec<u32>,
    done: Rc<dyn Fn()>,
}

impl Browser {
    /// Runs `done` when no page objects. A page that wants to keep the person asks them, and
    /// one "Stay" keeps the whole window. Asked a second time, it closes at once.
    pub fn leave(&self, done: impl Fn() + 'static) {
        let awake: Vec<(u32, Rc<Page>)> = self
            .tabs
            .borrow()
            .iter()
            .filter_map(|tab: &Tab| Some((tab.id, tab.page()?)))
            .collect();
        if self.leaving.take().is_some() || awake.is_empty() || !self.person_in_control() {
            done();
            return;
        }
        let waits = awake.iter().map(|(id, _)| *id).collect();
        let done = Rc::new(done);
        self.leaving.replace(Some(Leaving { waits, done }));
        for (_, page) in awake {
            page.close();
        }
    }

    /// Whether this tab only agreed that the window closes, so that it stays in the list of
    /// tabs for the next start.
    pub(super) fn agrees(&self, id: u32) -> bool {
        let mut leaving = self.leaving.borrow_mut();
        let Some(state) = leaving.as_mut() else {
            return false;
        };
        state.waits.retain(|waiting| *waiting != id);
        if !state.waits.is_empty() {
            return true;
        }
        let done = state.done.clone();
        leaving.take();
        drop(leaving);
        done();
        true
    }

    /// The person stays on a page.
    pub(super) fn stay_open(&self) {
        self.leaving.take();
    }
}
