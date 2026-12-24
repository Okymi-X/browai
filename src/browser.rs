//! The browser: who is in control, engine options, and everything the tabs share.

mod tabbing;

use crate::actions::Settings;
use crate::config::Config;
use crate::console::Console;
use crate::downloads::Downloads;
use crate::engine;
use crate::library::{Library, SavedTab};
use crate::page::Page;
use crate::policy;
use crate::prompt::{Answer, Prompt};
use crate::refs::Refs;
use crate::shell::Shell;
use crate::tabs::{Closed, Space, Tab};
use anyhow::{Context as _, Result, anyhow, bail};
use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::fs::File;
use std::rc::{Rc, Weak};
use webkit2gtk::{
    WebContext, WebContextExt, WebViewExt, WebsiteDataManagerExtManual, WebsiteDataTypes,
};

const PROFILE_IN_USE: &str = "another Browai window uses the profile, so this one is private: it has no saved sign-ins and forgets everything when it closes";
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
    options: RefCell<Settings>,
    person: Cell<bool>,
    status: RefCell<String>,
    redraw: Cell<bool>,
    resting: Cell<bool>,
    /// An AI is connected, so control can change hands.
    ai: Cell<bool>,
    /// The person closed the window and the AI does not know it yet.
    closed: Cell<bool>,
    /// Held while this browser uses the profile.
    _profile: Option<File>,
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
            options: RefCell::default(),
            person: Cell::new(false),
            status: RefCell::default(),
            redraw: Cell::default(),
            resting: Cell::default(),
            ai: Cell::default(),
            closed: Cell::default(),
            _profile: profile,
            notices: RefCell::new(notices),
            this: this.clone(),
            config,
        });
        browser.shell.connect(&browser);
        Ok(browser)
    }

    /// Gives control to the person or back to the AI, and says why in the window.
    pub fn hand_over(&self, to_person: bool, status: &str) {
        self.person.set(to_person);
        self.set_status(status);
    }

    /// Tells the person watching the window what is going on.
    pub fn set_status(&self, status: &str) {
        self.status.replace(status.to_owned());
        self.refresh();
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

    /// Changes engine options for all tabs and keeps them for new ones.
    pub async fn configure(&self, change: Settings) -> Result<()> {
        if let Some(size) = &change.size {
            self.shell.set_page_size(match size.as_str() {
                "auto" => None,
                size => Some(crate::config::parse_size(size)?),
            });
        }
        if let (Some(dark), Some(desktop)) = (change.dark, gtk::Settings::default()) {
            desktop.set_gtk_application_prefer_dark_theme(dark);
        }
        for page in self.tabs.borrow().iter().filter_map(Tab::page) {
            apply(&change, &page);
        }
        if change.clear_data {
            self.clear_data().await?;
        }
        let mut options = self.options.borrow_mut();
        options.user_agent = change.user_agent.or(options.user_agent.take());
        options.images = change.images.or(options.images);
        options.javascript = change.javascript.or(options.javascript);
        Ok(())
    }

    async fn clear_data(&self) -> Result<()> {
        let data = self
            .context
            .website_data_manager()
            .context("there is no site data")?;
        let nothing = None::<&gtk::gio::Cancellable>;
        let (sender, receiver) = futures_channel::oneshot::channel();
        let all = WebsiteDataTypes::ALL;
        data.clear(all, glib::TimeSpan::from_days(0), nothing, move |result| {
            // Nobody waits any more when the action was stopped.
            let _ = sender.send(result);
        });
        Ok(receiver.await??)
    }

    pub(crate) fn weak(&self) -> Weak<Self> {
        self.this.clone()
    }

    pub(crate) fn answer_for_person(&self, accept: bool) {
        let Some(page) = self.current() else { return };
        let answer = Answer {
            accept,
            ..Answer::default()
        };
        match self.answer(&page, &answer) {
            Ok(()) => self.refresh(),
            Err(error) => self.set_status(&error.to_string()),
        }
    }

    pub fn navigate(&self, page: &Page, to: &str) -> Result<()> {
        match to.trim() {
            "back" if page.view.can_go_back() => page.view.go_back(),
            "forward" if page.view.can_go_forward() => page.view.go_forward(),
            "back" | "forward" => bail!("there is no page to go {to} to"),
            "reload" => page.view.reload(),
            "stop" => page.view.stop_loading(),
            address => page.view.load_uri(&policy::destination(address)?),
        }
        Ok(())
    }

    /// Resolves whatever the page is asking.
    pub fn answer(&self, page: &Page, answer: &Answer) -> Result<()> {
        let prompt = page
            .prompt()
            .ok_or_else(|| anyhow!("nothing is waiting for an answer"))?;
        prompt.resolve(answer)?;
        page.clear_prompt();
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
            self.context
                .allow_tls_certificate_for_host(certificate, host);
            page.view.load_uri(address);
        }
        Ok(())
    }
}

fn no_tab(id: u32) -> anyhow::Error {
    anyhow!("there is no tab {id}; list the tabs to see the open ones")
}

/// Engine options that apply to every tab, also ones opened later.
fn apply(options: &Settings, page: &Page) {
    use webkit2gtk::SettingsExt;
    let Some(settings) = WebViewExt::settings(&page.view) else {
        return;
    };
    if let Some(agent) = &options.user_agent {
        settings.set_user_agent((!agent.is_empty()).then_some(agent.as_str()));
    }
    if let Some(images) = options.images {
        settings.set_auto_load_images(images);
    }
    if let Some(javascript) = options.javascript {
        settings.set_enable_javascript_markup(javascript);
    }
}
