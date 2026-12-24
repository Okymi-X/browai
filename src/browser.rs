//! The browser: who is in control, engine options, and everything the tabs share.

mod tabbing;

use crate::actions::{Pace, Settings};
use crate::config::Config;
use crate::console::Console;
use crate::downloads::Downloads;
use crate::engine;
use crate::format::Format;
use crate::hand;
use crate::library::{Library, SavedTab};
use crate::page::Page;
use crate::policy;
use crate::prompt::{Answer, Prompt};
use crate::refs::Refs;
use crate::shell::Shell;
use crate::tabs::{Closed, Space, Tab};
use anyhow::{Context as _, Result, anyhow, bail};
use gtk::gdk::ModifierType;
use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::fs::File;
use std::rc::{Rc, Weak};
use std::time::Duration;
use webkit2gtk::{
    WebContext, WebContextExt, WebViewExt, WebsiteDataManagerExtManual, WebsiteDataTypes,
};

const PROFILE_IN_USE: &str = "another Browai window uses the profile, so this one is private: it has no saved sign-ins and forgets everything when it closes";
const ZOOM: std::ops::RangeInclusive<f64> = 0.25..=5.0;
const ZOOM_STEP: f64 = 1.1;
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
    options: RefCell<Settings>,
    format: Cell<Format>,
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
            format: Cell::default(),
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
        if !to_person {
            self.shell.lend(false);
            // What the person did is not told.
            for page in self.tabs.borrow().iter().filter_map(Tab::page) {
                page.timeline.restart();
            }
        }
        for page in self.tabs.borrow().iter().filter_map(Tab::page) {
            // Nobody inherits a button that is held down. A page that is gone needs no release.
            let _ = hand::let_go(&page, ModifierType::empty());
        }
        self.set_status(status);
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
        if change.zoom.is_some_and(|zoom| !ZOOM.contains(&zoom)) {
            bail!("zoom must be between {} and {}", ZOOM.start(), ZOOM.end());
        }
        let exact = change.size.as_deref().filter(|size| *size != "auto");
        let exact = exact.map(crate::config::parse_size).transpose()?;
        let mut format = self.format.get();
        format.device = change.device.unwrap_or(format.device);
        format.sideways = change.sideways.unwrap_or(format.sideways);
        let new_device = self.set_format(format);
        if change.size.is_some() {
            self.shell.set_page_size(exact.or(format.size()));
        }
        if let (Some(dark), Some(desktop)) = (change.dark, gtk::Settings::default()) {
            desktop.set_gtk_application_prefer_dark_theme(dark);
        }
        if let Some(pace) = change.cursor {
            self.shell.cursor.set_fast(pace == Pace::Fast);
        }
        self.adopt(&change);
        if new_device {
            self.reload_current();
        }
        if change.clear_data {
            self.clear_data().await?;
        }
        Ok(())
    }

    /// Shows pages as on another device and reloads the current one for it.
    pub fn show_as(&self, format: Format) {
        if self.set_format(format) {
            self.reload_current();
        }
    }

    /// Returns whether the kind of device changed, which sites only notice on a reload.
    fn set_format(&self, format: Format) -> bool {
        let before = self.format.replace(format);
        if before == format {
            return false;
        }
        self.shell.set_page_size(format.size());
        // Positions in the last image no longer fit the page.
        if let Some(page) = self.current() {
            page.seen.set(None);
        }
        self.adopt(&Settings {
            device: Some(format.device),
            user_agent: Some(format.device.user_agent().to_owned()),
            ..Settings::default()
        });
        self.refresh();
        before.device != format.device
    }

    fn reload_current(&self) {
        if let Some(page) = self.current() {
            page.view.reload();
        }
    }

    /// Applies engine options to every tab and remembers them for new ones.
    fn adopt(&self, change: &Settings) {
        for page in self.tabs.borrow().iter().filter_map(Tab::page) {
            apply(change, &page);
        }
        let mut options = self.options.borrow_mut();
        options.device = change.device.or(options.device);
        options.zoom = change.zoom.or(options.zoom);
        options.images = change.images.or(options.images);
        options.javascript = change.javascript.or(options.javascript);
        if change.user_agent.is_some() {
            options.user_agent.clone_from(&change.user_agent);
        }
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

    /// Changes the zoom one step up or down; zero goes back to normal.
    pub(crate) fn zoom_by(&self, steps: i32) {
        let now = self.options.borrow().zoom.unwrap_or(1.0);
        let zoom = if steps == 0 {
            1.0
        } else {
            (now * ZOOM_STEP.powi(steps)).clamp(*ZOOM.start(), *ZOOM.end())
        };
        self.adopt(&Settings {
            zoom: Some(zoom),
            ..Settings::default()
        });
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
    if let Some(device) = options.device {
        page.touch.set(device.is_touch());
    }
    if let Some(zoom) = options.zoom {
        page.view.set_zoom_level(zoom);
    }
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
