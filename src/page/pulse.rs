//! Notices when a page stops answering, because one of its scripts does not come to an end.

use super::Page;
use super::prompt::Prompt;
use crate::browser::Browser;
use crate::engine::web::WebViewExt;
use gtk::glib;
use serde_json::{Value, json};
use std::cell::Cell;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

/// So long may a page be silent. Large ones need a few seconds for their scripts.
const PATIENCE: Duration = Duration::from_secs(6);
/// So long after somebody chose to wait the question comes again.
const MORE_PATIENCE: Duration = Duration::from_secs(20);
const POLL: Duration = Duration::from_millis(100);

#[derive(Default)]
pub struct Pulse {
    /// Counts the pages that arrived here. What was found out about one is not about the next.
    page: Cell<u32>,
    /// The page did not answer, and it is being found out whether it still will.
    is_doubted: Cell<bool>,
    /// A script that was given to the page is at work, and may take its time.
    is_at_work: Cell<bool>,
    /// The page was ended on purpose, and is not to be loaded again for that.
    is_ended: Cell<bool>,
    /// The next load is to get a process of its own.
    is_outdated: Cell<bool>,
    /// The old process is on its way out, and the load begins again in a new one.
    is_moving: Cell<bool>,
}

impl Pulse {
    /// Another page is there.
    pub(super) fn renew(&self) {
        self.page.set(self.page.get().wrapping_add(1));
        self.is_doubted.set(false);
    }

    /// Whether the page was ended on purpose. Only true once.
    pub(super) fn take_ended(&self) -> bool {
        self.is_ended.take()
    }
}

/// Lets a script take its time for as long as this is kept.
pub struct AtWork(Rc<Page>);

impl Drop for AtWork {
    fn drop(&mut self) {
        self.0.pulse.is_at_work.set(false);
    }
}

impl Page {
    pub fn at_work(self: &Rc<Self>) -> AtWork {
        self.pulse.is_at_work.set(true);
        AtWork(self.clone())
    }

    /// Whether it is known that the page does not answer.
    pub fn is_stuck(&self) -> bool {
        self.prompt()
            .is_some_and(|prompt| matches!(*prompt, Prompt::Stuck))
    }

    /// Asks the page for a sign of life. Whoever gives none is doubted from then on.
    pub async fn nudge(&self) -> bool {
        let Some(main) = self.frames.main() else {
            return false;
        };
        let sign = self
            .frames
            .call::<Value>(&main.token, "busy", json!({}))
            .await;
        sign.is_ok()
    }

    /// Whether the page answers. Where that is in doubt, it waits until it is clear.
    pub async fn answers(&self) -> bool {
        while self.pulse.is_doubted.get() && !self.is_frozen() {
            glib::timeout_future(POLL).await;
        }
        !self.is_stuck()
    }

    /// The page was silent for some time already. If it stays so, whoever drives is asked.
    pub(super) fn doubt(self: &Rc<Self>, browser: &Weak<Browser>, silent: Duration) {
        if self.pulse.is_doubted.replace(true) {
            return;
        }
        let (page, browser) = (Rc::downgrade(self), browser.clone());
        glib::spawn_future_local(watch(page, browser, self.pulse.page.get(), silent));
    }

    /// What is loaded from now on needs a new process, to find what has changed.
    pub fn outdate(&self) {
        self.pulse.is_outdated.set(true);
    }

    pub(super) fn is_moving(&self) -> bool {
        self.pulse.is_moving.get()
    }

    /// Begins a load that has just started once more in a new process, where that is needed.
    /// By now nothing is lost with the old one: the page before it agreed to be left.
    pub(super) fn move_on(self: &Rc<Self>, is_ours: bool) {
        let address = self.coming_address();
        let is_reload = !is_ours && address == self.address();
        if !(is_ours || is_reload) || !self.pulse.is_outdated.take() {
            return;
        }
        self.pulse.is_moving.set(true);
        let page = self.clone();
        // Not inside the engine's own callback, which is in the middle of the load.
        glib::idle_add_local_once(move || {
            page.end();
            page.pulse.is_moving.set(false);
            if is_ours {
                page.visit(&address);
            } else {
                page.view.reload();
            }
        });
    }

    /// Ends every script of the page. It takes the page with it.
    pub fn end(&self) {
        self.pulse.is_ended.set(true);
        self.withdraw(|prompt| matches!(prompt, Prompt::Stuck));
        self.view.terminate_web_process();
    }
}

/// Goes on until the page answers, or another one took its place.
async fn watch(page: Weak<Page>, browser: Weak<Browser>, which: u32, silent: Duration) {
    let (mut since, mut patience) = (Instant::now(), PATIENCE.saturating_sub(silent));
    loop {
        glib::timeout_future(POLL).await;
        let Some((page, browser)) = page.upgrade().zip(browser.upgrade()) else {
            return;
        };
        let answers = page.nudge().await;
        if page.pulse.page.get() != which {
            return;
        }
        if answers {
            page.pulse.is_doubted.set(false);
            page.withdraw(|prompt| matches!(prompt, Prompt::Stuck));
            browser.refresh();
            return;
        }
        // A dialog stops a page as well, and so does whoever looks for faults in it.
        let is_examined =
            browser.person_in_control() && browser.shell.inspectors.is_open(&page.view);
        if page.is_frozen() || page.pulse.is_at_work.get() || is_examined {
            since = Instant::now();
        } else if since.elapsed() > patience {
            page.ask(Prompt::Stuck, &browser);
            (since, patience) = (Instant::now(), MORE_PATIENCE);
        }
    }
}
