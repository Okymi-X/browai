//! Handing the browser to the person and waiting for it to come back.

use super::{CLOSED, POLL, Session};
use crate::ai::actions::{self as a, Show};
use crate::ai::observe::{self, Reply};
use crate::browser::notify;
use crate::control::human::{self, Check};
use crate::settings::policy;
use anyhow::{Result, bail};
use gtk::glib;
use std::time::{Duration, Instant};

/// Shorter than the usual limit MCP clients put on one call.
pub const PATIENCE: Duration = Duration::from_secs(45);
/// The longest request. The person sees all of it, so a longer one goes back to the AI.
const REQUEST: usize = 500;
const CALM: Duration = Duration::from_millis(1200);

/// A request as the person gets to see it: whole, with its lines, without control characters.
fn readable(request: &str) -> Result<String> {
    let lines = request.lines().map(|line| {
        let words: Vec<_> = line.split_whitespace().collect();
        words.join(" ").replace(char::is_control, "")
    });
    let lines: Vec<_> = lines.filter(|line| !line.is_empty()).collect();
    let text = lines.join("\n");
    let length = text.chars().count();
    if length == 0 {
        bail!("say in reason what the person should do");
    }
    if length > REQUEST {
        bail!(
            "the reason has {length} characters. Say it in at most {REQUEST}, so that the person reads it: first what to do, in one short sentence"
        );
    }
    Ok(text)
}

impl Session {
    /// Lets the person drive and waits until they give control back.
    pub(super) async fn hand_off(&self, ask: &a::Handoff) -> Result<Reply> {
        let reason = readable(&ask.reason)?;
        let is_driving = self.browser.person_in_control();
        if ask.check && !is_driving && !self.check_is_open().await {
            return Ok(
                String::from("There is no human check on this page (any more). Go on.").into(),
            );
        }
        self.browser.shell.show();
        if is_driving {
            self.browser.request_of_ai(&reason);
        } else {
            self.lend(&reason);
        }
        if !self.wait_for_person(ask.check, self.patience).await? {
            return Ok(String::from(
                "The person still has control. Tell them what to do and that \"Give back to AI\" in the window returns control, then call handoff again to keep waiting.",
            )
            .into());
        }
        self.show_again("You are in control again.\n").await
    }

    /// With the person's standing permission, a check that stopped the AI goes to them at
    /// once. The person passes it and the AI goes on.
    pub(super) async fn bring_check(&self, outcome: Result<Reply>) -> Result<Reply> {
        let Some(check) = self.check_to_bring(&outcome).await else {
            return outcome;
        };
        let address = self.browser.page().address();
        self.lend(&format!(
            "Please pass the human check by {}. Then the AI goes on by itself.",
            check.by
        ));
        // The action has already waited for the check to pass by itself.
        let limit = self.patience.saturating_sub(human::PATIENCE);
        let is_back = self.wait_for_person(true, limit).await?;
        let done = match &outcome {
            Ok(reply) => reply.text.lines().next().filter(|l| l.starts_with("Done:")),
            Err(_) => Some("Not done: a human check was in the way."),
        };
        let done = done.unwrap_or_default();
        if is_back {
            let passed = format!(
                "{done}\nThe person passed the human check by {}.\n",
                check.by
            );
            return self.show_again(passed.trim_start()).await;
        }
        if self.browser.person_is_here() {
            bail!(
                "{done}\nThe person is working on the human check by {}. Call handoff with check true to keep waiting",
                check.by
            );
        }
        self.ignored.replace(address);
        self.browser.hand_over(false, "Nobody passed the check.");
        bail!(
            "{done}\nThe human check by {} was shown to the person, but nobody came. Go on with something else, or call handoff with check true to wait again",
            check.by
        )
    }

    /// The check that keeps the AI from going on, if it may be brought to the person.
    async fn check_to_bring(&self, outcome: &Result<Reply>) -> Option<Check> {
        if !self.browser.brings_checks() || self.browser.person_in_control() {
            return None;
        }
        let page = self.browser.current()?;
        if page.address() == *self.ignored.borrow() {
            return None;
        }
        let was_refused = matches!(outcome, Err(error) if error.is::<human::InTheWay>());
        // A page that cannot be asked has no known check.
        let check = human::look(&page).await.ok().flatten()?;
        (was_refused || check.whole).then_some(check)
    }

    fn lend(&self, request: &str) {
        let page = self.browser.page();
        let was_looking = self.browser.shell.is_active();
        self.browser.ask_person(request);
        self.browser.shell.lend(true);
        self.browser.shell.raise();
        if self.browser.config.notify && !was_looking {
            // The host only. What a page or the AI says does not belong on the desktop.
            let host = policy::host(&page.address()).unwrap_or_default();
            notify::show("The AI needs you in Browai", &host);
        }
    }

    /// Returns whether control came back in time.
    async fn wait_for_person(&self, is_check: bool, limit: Duration) -> Result<bool> {
        let started = Instant::now();
        while self.browser.person_in_control() {
            if started.elapsed() > limit {
                return Ok(false);
            }
            glib::timeout_future(POLL).await;
            if is_check && self.check_was_passed().await {
                self.browser.hand_over(false, "The check is passed.");
            }
        }
        if self.browser.take_closed() {
            bail!("{CLOSED}");
        }
        Ok(true)
    }

    async fn show_again(&self, what: &str) -> Result<Reply> {
        let page = self.browser.page();
        let loaded = page.settle().await;
        let mut reply = observe::page(&self.browser, &page, Show::Image, loaded).await?;
        reply.text.insert_str(0, what);
        Ok(reply)
    }

    /// A page that cannot be asked right now counts as still checking.
    async fn check_is_open(&self) -> bool {
        match self.browser.current() {
            Some(page) => human::look(&page)
                .await
                .map_or(true, |check| check.is_some()),
            None => false,
        }
    }

    /// Asks twice, because a check also disappears for a moment while it changes.
    async fn check_was_passed(&self) -> bool {
        if self.check_is_open().await {
            return false;
        }
        glib::timeout_future(CALM).await;
        !self.check_is_open().await
    }
}

#[cfg(test)]
mod tests {
    use super::{REQUEST, readable};

    #[test]
    fn requests_reach_the_person_whole_or_not_at_all() {
        let steps = "Please do this:\n\n\n  1. Sign  in\r\n2. Open\u{7} the orders\n";
        assert_eq!(
            readable(steps).unwrap(),
            "Please do this:\n1. Sign in\n2. Open the orders"
        );
        assert!(readable(" \n ").is_err());
        assert!(readable(&"a".repeat(REQUEST)).is_ok());
        assert!(readable(&"a".repeat(REQUEST + 1)).is_err());
    }
}
