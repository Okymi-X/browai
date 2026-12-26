//! Closing the window. Every page is asked first, so what somebody has written is not lost.

use super::Browser;
use super::tabs::Tab;
use crate::page::Page;
use std::rc::Rc;

/// The window is being closed, or was to be.
pub(super) struct Leaving {
    /// The tabs that have not answered yet.
    waits: Vec<u32>,
    /// None once the person stays. Pages that agree after that stay as well.
    done: Option<Rc<dyn Fn()>>,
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
        let is_second = self
            .leaving
            .take()
            .is_some_and(|state| state.done.is_some());
        if is_second || awake.is_empty() || !self.person_in_control() {
            done();
            return;
        }
        let waits = awake.iter().map(|(id, _)| *id).collect();
        let done: Option<Rc<dyn Fn()>> = Some(Rc::new(done));
        self.leaving.replace(Some(Leaving { waits, done }));
        for (_, page) in awake {
            page.close();
        }
    }

    /// Whether this tab only agreed that the window closes, so that it stays in the list of
    /// tabs for the next start.
    pub(super) fn agrees(&self, id: u32) -> bool {
        let was_asked = self.answered(id);
        let mut leaving = self.leaving.borrow_mut();
        match leaving.as_ref() {
            Some(Leaving {
                waits,
                done: Some(done),
            }) => {
                if waits.is_empty() {
                    let done = done.clone();
                    leaving.take();
                    drop(leaving);
                    done();
                }
                true
            }
            _ => was_asked,
        }
    }

    /// The person stays on this page.
    pub(super) fn stay_open(&self, id: Option<u32>) {
        if let Some(state) = self.leaving.borrow_mut().as_mut() {
            state.done = None;
        }
        if let Some(id) = id {
            self.answered(id);
        }
    }

    /// Notes that a tab has answered. Returns whether an answer was still to come.
    pub(super) fn answered(&self, id: u32) -> bool {
        let mut leaving = self.leaving.borrow_mut();
        let Some(state) = leaving.as_mut() else {
            return false;
        };
        let before = state.waits.len();
        state.waits.retain(|waiting| *waiting != id);
        state.waits.len() < before
    }
}
