//! What the AI is doing and what it did, in words for the person watching the window.

use gtk::glib;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const KEPT: usize = 50;
/// A pause this short is not worth a word.
const BREATH: Duration = Duration::from_secs(2);
/// After this long without a step the AI may well be done.
const LONG: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// The time of day.
    pub time: String,
    pub what: String,
    /// Why it was not done.
    pub problem: Option<String>,
}

#[derive(Default)]
pub struct Activity {
    doing: RefCell<String>,
    is_working: Cell<bool>,
    /// When the last step ended.
    rested: Cell<Option<Instant>>,
    /// The newest step comes first.
    steps: RefCell<VecDeque<Step>>,
    count: Cell<u64>,
}

impl Activity {
    pub fn begin(&self) {
        self.is_working.set(true);
    }

    /// Says what is being done now, more precisely each time.
    pub fn does(&self, what: &str) {
        if self.is_working.get() && !what.is_empty() {
            self.doing.replace(sentence(what));
        }
    }

    pub fn did(&self, what: &str) {
        self.doing.take();
        self.add(sentence(what), None);
    }

    pub fn failed(&self, why: &str) {
        let what = self.doing.take();
        if !what.is_empty() {
            self.add(what, Some(why.to_owned()));
        }
    }

    /// The step is over, one way or the other.
    pub fn rest(&self) {
        self.failed("stopped halfway");
        self.is_working.set(false);
        self.rested.set(Some(Instant::now()));
    }

    pub fn is_working(&self) -> bool {
        self.is_working.get()
    }

    /// What the bar says: the step under way, or else the last one.
    pub fn now(&self) -> String {
        let doing = self.doing.borrow();
        if !doing.is_empty() {
            return doing.clone();
        }
        match self.steps.borrow().front() {
            Some(step) if step.problem.is_some() => {
                let mut letters = step.what.chars();
                let first = letters.next().map(char::to_lowercase);
                let what: String = first.into_iter().flatten().chain(letters).collect();
                format!("Did not work: {what}")
            }
            Some(step) => step.what.clone(),
            None => "Ready for its first step".into(),
        }
    }

    /// How long nothing has happened, once that is worth a word.
    pub fn pause(&self) -> String {
        match self.rested.get() {
            Some(rested) if !self.is_working.get() => pause(rested.elapsed()),
            _ => String::new(),
        }
    }

    pub fn steps(&self) -> Vec<Step> {
        self.steps.borrow().iter().cloned().collect()
    }

    /// How many steps there were, also those that are forgotten.
    pub fn count(&self) -> u64 {
        self.count.get()
    }

    fn add(&self, what: String, problem: Option<String>) {
        self.count.set(self.count.get() + 1);
        let now = glib::DateTime::now_local().and_then(|now| now.format("%H:%M:%S"));
        let mut steps = self.steps.borrow_mut();
        steps.push_front(Step {
            // A clock that cannot be read costs the time of day, not the step.
            time: now.map(Into::into).unwrap_or_default(),
            what,
            problem,
        });
        steps.truncate(KEPT);
    }
}

fn pause(time: Duration) -> String {
    if time < BREATH {
        String::new()
    } else if time < LONG {
        format!("thinking {} s", time.as_secs())
    } else {
        format!("no new step for {} min", time.as_secs() / 60)
    }
}

/// One line that starts with a capital letter.
pub fn sentence(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut letters = line.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_follows_the_steps() {
        let activity = Activity::default();
        assert_eq!(activity.now(), "Ready for its first step");
        activity.begin();
        activity.does("clicking \"Sign\n in\"");
        activity.does("");
        assert_eq!(activity.now(), "Clicking \"Sign in\"");
        activity.did("clicked button \"Sign in\"");
        assert_eq!(activity.now(), "Clicked button \"Sign in\"");
        activity.rest();
        assert_eq!(activity.steps().len(), 1);

        activity.begin();
        activity.does("typing");
        activity.failed("no field has the focus");
        activity.rest();
        assert_eq!(activity.now(), "Did not work: typing");
        assert_eq!(
            activity.steps()[0].problem.as_deref(),
            Some("no field has the focus")
        );
    }

    #[test]
    fn a_step_cut_off_is_kept() {
        let activity = Activity::default();
        activity.begin();
        activity.does("dragging");
        activity.rest();
        assert_eq!(
            activity.steps()[0].problem.as_deref(),
            Some("stopped halfway")
        );
        activity.does("moving");
        assert_eq!(activity.steps().len(), 1);
        assert_eq!(activity.now(), "Did not work: dragging");
    }

    #[test]
    fn pauses_are_told_in_words() {
        assert_eq!(pause(Duration::from_millis(1900)), "");
        assert_eq!(pause(Duration::from_secs(7)), "thinking 7 s");
        assert_eq!(pause(Duration::from_secs(150)), "no new step for 2 min");
    }
}
