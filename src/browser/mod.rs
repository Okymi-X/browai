//! The browser: who is in control, engine options, and everything the tabs share.

mod configuring;
mod developing;
pub mod downloads;
mod leaving;
pub mod library;
pub mod links;
mod notify;
mod preferring;
pub mod signing;
mod tabbing;
pub mod tabs;
mod trusting;

use crate::ai::activity::Activity;
use crate::control::hand;
use crate::devtools::camera::Camera;
use crate::devtools::console::Console;
use crate::engine;
use crate::engine::blocking::Blocker;
use crate::engine::web::{self, WebContext, WebViewExt};
use crate::format::Format;
use crate::keys::vault::Vault;
use crate::page::Page;
use crate::page::prompt::{Answer, Prompt};
use crate::settings::config::Config;
use crate::settings::options::Options;
use crate::settings::policy;
use crate::shell::Shell;
use crate::sight::refs::Refs;
use anyhow::{Result, anyhow, bail};
use downloads::Downloads;
use gtk::gdk::ModifierType;
use gtk::glib;
use gtk::prelude::*;
use leaving::Leaving;
use library::{Library, SavedTab};
use notify::Notice;
use std::cell::{Cell, RefCell};
use std::fs::File;
use std::rc::{Rc, Weak};
use std::time::Duration;
use tabs::{Closed, Space, Tab};
use trusting::Doubts;

const PROFILE_IN_USE: &str = "another Browai window uses the profile, so this one is private: it has no saved sign-ins and forgets everything when it closes";
const HINT: Duration = Duration::from_secs(8);
const FIRST_SPACE: &str = "Home";

pub struct Browser {
    pub config: Config,
    pub refs: Refs,
    pub shell: Shell,
    pub downloads: Rc<Downloads>,
    pub console: Console,
    context: WebContext,
    pub library: Library,
    tabs: RefCell<Vec<Tab>>,
    active: Cell<u32>,
    /// The two tabs shown side by side, left and right.
    split: Cell<Option<(u32, u32)>>,
    next_id: Cell<u32>,
    spaces: RefCell<Vec<Space>>,
    space: Cell<u32>,
    closed_tabs: RefCell<Vec<Closed>>,
    /// Tabs of the person that an AI session leaves alone.
    kept: RefCell<Vec<SavedTab>>,
    pub(crate) options: Options,
    blocker: Blocker,
    /// How sites see the browser; empty is the normal way.
    agent: RefCell<String>,
    awake_tabs: Cell<usize>,
    format: Cell<Format>,
    /// The width the person chose while building a page.
    width: Cell<Option<i32>>,
    person: Cell<bool>,
    /// The person used the browser since they got control.
    is_here: Cell<bool>,
    status: RefCell<String>,
    /// What the AI asks the person to do.
    request: RefCell<String>,
    pub activity: Activity,
    redraw: Cell<bool>,
    resting: Cell<bool>,
    /// An AI is connected, so control can change hands.
    ai: Cell<bool>,
    /// When the AI got control, in milliseconds since 1970.
    driven_since: Cell<u64>,
    /// The person closed the window and the AI does not know it yet.
    closed: Cell<bool>,
    leaving: RefCell<Option<Leaving>>,
    /// Dictionaries were looked for. The AI does not need them.
    can_spell: Cell<bool>,
    /// Held while this browser uses the profile.
    _profile: Option<File>,
    /// Certificates that were refused.
    doubts: Doubts,
    pub(crate) vault: Vault,
    /// Wrong PINs in a row.
    wrong_pins: Cell<u32>,
    /// Passwords that were entered for the AI, which is not to see them.
    hidden: RefCell<Vec<String>>,
    /// What pages get in the place of the camera.
    camera: RefCell<Option<Rc<Camera>>>,
    /// Tells the person on the desktop that they are needed.
    notice: Notice,
    /// Things to tell the AI that no page is responsible for.
    notices: RefCell<Vec<String>>,
    this: Weak<Self>,
}

impl Browser {
    pub fn new(mut config: Config, shell: Shell) -> Result<Rc<Self>> {
        let mut notices = Vec::new();
        let profile = config
            .profile_dir
            .as_deref()
            .map(engine::claim_profile)
            .transpose()?
            .flatten();
        if profile.is_none() && config.profile_dir.take().is_some() {
            notices.push(PROFILE_IN_USE.to_owned());
        }
        if config.profile_dir.is_none() {
            engine::forget_recent_files();
        }
        let context = engine::web_context(&config)?;
        let browser = Rc::new_cyclic(|this| Self {
            downloads: Downloads::collect(&context, &config.downloads),
            console: Console::default(),
            refs: Refs::default(),
            shell,
            context,
            library: Library::open(config.profile_dir.as_deref()),
            tabs: RefCell::default(),
            active: Cell::default(),
            split: Cell::default(),
            next_id: Cell::new(1),
            spaces: RefCell::new(vec![Space {
                id: 0,
                name: FIRST_SPACE.to_owned(),
            }]),
            space: Cell::new(0),
            closed_tabs: RefCell::default(),
            kept: RefCell::default(),
            options: Options::open(config.profile_dir.as_deref()),
            blocker: Blocker::new(config.profile_dir.as_deref()),
            agent: RefCell::default(),
            awake_tabs: Cell::new(1),
            format: Cell::default(),
            width: Cell::default(),
            person: Cell::new(false),
            is_here: Cell::default(),
            status: RefCell::default(),
            request: RefCell::default(),
            activity: Activity::default(),
            redraw: Cell::default(),
            resting: Cell::default(),
            ai: Cell::default(),
            driven_since: Cell::default(),
            closed: Cell::default(),
            leaving: RefCell::default(),
            can_spell: Cell::default(),
            doubts: Doubts::default(),
            vault: Vault::open(config.profile_dir.as_deref()),
            wrong_pins: Cell::default(),
            hidden: RefCell::default(),
            camera: RefCell::default(),
            notice: Notice::default(),
            _profile: profile,
            notices: RefCell::new(notices),
            this: this.clone(),
            config,
        });
        browser.recall_choices();
        browser.shell.connect(&browser);
        Ok(browser)
    }

    /// Gives control to the person or back to the AI, and says why in the window.
    pub fn hand_over(&self, to_person: bool, status: &str) {
        self.person.set(to_person);
        self.is_here.set(false);
        self.request.take();
        self.shell.cursor.rest();
        self.notice.withdraw();
        if !to_person {
            self.activity.rest();
            self.driven_since.set(crate::sight::timeline::now());
            self.shell.lend(false);
            // What the person did is not told.
            for page in self.tabs.borrow().iter().filter_map(Tab::page) {
                page.timeline.restart();
                page.take_notes();
                page.withdraw(|prompt| matches!(prompt, Prompt::Keep(_)));
            }
        }
        for page in self.tabs.borrow().iter().filter_map(Tab::page) {
            web::let_person_in(&page.view, to_person);
            if to_person && matches!(page.prompt().as_deref(), Some(Prompt::Options(_))) {
                // The person opens the list again with a click and has the usual one then.
                self.tell(self.answer(&page, &Answer::default()));
            }
            // Nobody inherits a button that is held down. A page that is gone needs no release.
            let _ = hand::let_go(&page, ModifierType::empty());
        }
        self.check_spelling();
        self.set_status(status);
    }

    /// Gives control to the person and tells them what the AI needs from them.
    pub fn ask_person(&self, request: &str) {
        self.hand_over(true, "");
        self.request_of_ai(request);
    }

    /// Brings the window to the person, who does something else, and leaves a notice for them.
    pub fn call_person(&self) {
        let is_looking = self.shell.is_active();
        self.shell.lend(true);
        self.shell.raise();
        if !self.config.notify || is_looking {
            return;
        }
        // The host only. What a page or the AI says does not belong on the desktop.
        let address = self.current().map(|page| page.address());
        let host = address.and_then(|address| policy::host(&address));
        let owner = self.weak();
        self.notice.show(
            "The AI needs you in Browai",
            &host.unwrap_or_default(),
            move |token| {
                if let Some(browser) = owner.upgrade() {
                    browser.shell.come_forward(token);
                }
            },
        );
    }

    /// Shows a request to the person, who may be driving already.
    pub fn request_of_ai(&self, request: &str) {
        self.request.replace(request.to_owned());
        self.refresh();
    }

    pub(crate) fn request(&self) -> String {
        self.request.borrow().clone()
    }

    /// Marks the start of a step of the AI. It is over when the result is dropped, also
    /// when the person or the caller cut it off.
    pub(crate) fn begin_step(self: &Rc<Self>) -> impl Drop + use<> {
        struct Under(Rc<Browser>);
        impl Drop for Under {
            fn drop(&mut self) {
                self.0.activity.rest();
                self.0.refresh();
            }
        }
        self.activity.begin();
        self.set_status("");
        Under(self.clone())
    }

    /// Whether the person did something since they got control.
    pub fn person_is_here(&self) -> bool {
        self.is_here.get()
    }

    pub(crate) fn person_acts(&self) {
        self.shell.spot.hide();
        self.notice.withdraw();
        self.is_here.set(true);
    }

    /// Whether human checks go to the person without the AI asking. Only they can say so.
    pub fn brings_checks(&self) -> bool {
        self.config.bring_checks || self.options.brings_checks()
    }

    /// Tells the person watching the window what is going on.
    pub fn set_status(&self, status: &str) {
        self.status.replace(status.to_owned());
        self.refresh();
        if self.has_ai() || status.is_empty() {
            return;
        }
        // Without an AI the message is only a hint, and the page gets its room back.
        let (browser, shown) = (self.weak(), status.to_owned());
        glib::timeout_add_local_once(HINT, move || {
            if let Some(browser) = browser.upgrade().filter(|b| b.status() == shown) {
                browser.set_status("");
            }
        });
    }

    pub fn status(&self) -> String {
        self.status.borrow().clone()
    }

    /// Redraws the window's own controls soon. Not at once: the engine reports changes
    /// in the middle of tab operations, and several changes need only one redraw.
    pub fn refresh(&self) {
        if self.redraw.replace(true) {
            return;
        }
        let browser = self.weak();
        glib::idle_add_local_once(move || {
            if let Some(browser) = browser.upgrade() {
                browser.redraw.set(false);
                browser.shell.update(&browser);
                browser.save_tabs();
            }
        });
    }

    /// Only what happened after this may be told to the AI.
    pub fn driven_since(&self) -> u64 {
        self.driven_since.get()
    }

    pub fn attach_ai(&self) {
        self.ai.set(true);
        self.refresh();
    }

    pub fn has_ai(&self) -> bool {
        self.ai.get()
    }

    pub fn person_closed_window(&self) {
        self.close_all();
        self.closed.set(true);
        self.hand_over(false, "");
    }

    /// Whether the person closed the window since the last time this was asked.
    pub fn take_closed(&self) -> bool {
        self.closed.replace(false)
    }

    pub fn take_notices(&self) -> Vec<String> {
        self.notices.take()
    }

    pub fn person_in_control(&self) -> bool {
        self.person.get()
    }

    pub(crate) fn toggle_bookmark(&self) {
        if let Some(page) = self.current() {
            let (address, title) = (page.address(), page.title());
            let kept = self.library.is_bookmarked(&address);
            self.library.bookmark(&address, &title, !kept);
            self.refresh();
        }
    }

    /// Goes somewhere for the person and tells them when that does not work.
    pub(crate) fn go(&self, to: &str) {
        let page = self.page();
        self.tell(self.navigate(&page, to));
        page.view.grab_focus();
    }

    pub fn format(&self) -> Format {
        self.format.get()
    }

    pub(crate) fn weak(&self) -> Weak<Self> {
        self.this.clone()
    }

    /// The person's answer to a question they have seen. By now the page may ask another.
    /// Returns what was wrong with the answer, if the question stays.
    pub(crate) fn answer_for_person(
        &self,
        page: &Page,
        asked: &Rc<Prompt>,
        answer: &Answer,
    ) -> Option<String> {
        if !page.prompt().is_some_and(|now| Rc::ptr_eq(&now, asked)) {
            return None;
        }
        self.person_acts();
        let problem = self.answer(page, answer).err();
        if problem.is_none() {
            page.view.grab_focus();
        }
        self.refresh();
        problem.map(|problem| problem.to_string())
    }

    pub fn navigate(&self, page: &Page, to: &str) -> Result<()> {
        if page.is_stuck() && to.trim() != "stop" {
            // It would keep the next one from arriving.
            page.end();
        } else if page.is_frozen() {
            // Who leaves a page does not answer its dialog first.
            self.answer(page, &Answer::default())?;
        }
        match to.trim() {
            "back" if page.view.can_go_back() => page.view.go_back(),
            "forward" if page.view.can_go_forward() => page.view.go_forward(),
            "back" | "forward" => bail!("there is no page to go {to} to"),
            "reload" => page.view.reload(),
            "hard_reload" => page.view.reload_bypass_cache(),
            "stop" => page.view.stop_loading(),
            address => page.visit(&policy::destination(address)?),
        }
        Ok(())
    }

    /// Resolves whatever the page is asking.
    pub fn answer(&self, page: &Page, answer: &Answer) -> Result<()> {
        let prompt = page
            .prompt()
            .ok_or_else(|| anyhow!("nothing is waiting for an answer"))?;
        self.settle_keys(page, &prompt, answer)?;
        prompt.resolve(answer)?;
        page.next_prompt();
        if matches!(*prompt, Prompt::Stuck) && answer.accept {
            page.end();
            page.view.reload();
        }
        if prompt.is_about_leaving() && !answer.accept {
            page.stay();
            self.stay_open(self.tab_of(&page.view));
        }
        if let (
            Prompt::Certificate {
                address,
                host,
                certificate,
                ..
            },
            true,
        ) = (&*prompt, answer.accept)
        {
            self.trust(page, address, host, certificate);
        }
        Ok(())
    }
}

fn no_tab(id: u32) -> anyhow::Error {
    anyhow!("there is no tab {id}; list the tabs to see the open ones")
}
