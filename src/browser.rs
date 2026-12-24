//! The browser: session storage, tabs and downloads.

use crate::actions::Settings;
use crate::config::Config;
use crate::console::Console;
use crate::downloads::Downloads;
use crate::page::{Origin, Page};
use crate::policy;
use crate::prompt::{Answer, Prompt};
use crate::refs::Refs;
use crate::shell::Shell;
use anyhow::{Context as _, Result, anyhow, bail};
use gtk::glib;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::fs::{File, TryLockError};
use std::path::Path;
use std::rc::{Rc, Weak};
use std::time::Instant;
use webkit2gtk::{
    CacheModel, CookieManagerExt, CookiePersistentStorage, MemoryPressureSettings, WebContext,
    WebContextExt, WebView, WebViewExt, WebViewSessionState, WebsiteDataManager,
    WebsiteDataManagerExtManual, WebsiteDataTypes,
};

const PROFILE_IN_USE: &str = "another Browai window uses the profile, so this one is private: it has no saved sign-ins and forgets everything when it closes";

pub struct Browser {
    pub config: Config,
    pub refs: Refs,
    pub shell: Shell,
    pub downloads: Rc<Downloads>,
    pub console: Console,
    context: WebContext,
    tabs: RefCell<Vec<Tab>>,
    active: Cell<u32>,
    next_tab: Cell<u32>,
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

struct Tab {
    id: u32,
    used: Instant,
    body: Body,
}

enum Body {
    Awake(Rc<Page>),
    Asleep {
        title: String,
        address: String,
        state: WebViewSessionState,
    },
}

#[derive(Debug, Clone)]
pub struct TabInfo {
    pub id: u32,
    pub title: String,
    pub address: String,
    pub active: bool,
    pub asleep: bool,
}

impl Browser {
    pub fn new(mut config: Config, shell: Shell) -> Result<Rc<Self>> {
        let mut notices = Vec::new();
        let profile = config
            .profile_dir
            .as_deref()
            .map(claim_profile)
            .transpose()?
            .flatten();
        if profile.is_none() && config.profile_dir.take().is_some() {
            notices.push(PROFILE_IN_USE.to_owned());
        }
        let context = web_context(&config)?;
        let browser = Rc::new_cyclic(|this| Self {
            downloads: Downloads::collect(&context, &config.downloads),
            console: Console::default(),
            refs: Refs::default(),
            shell,
            context,
            tabs: RefCell::default(),
            active: Cell::default(),
            next_tab: Cell::new(1),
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
            }
        });
    }

    /// Closes every tab; the next action starts with an empty one.
    pub fn close_all(&self) {
        for tab in self.tabs.take() {
            if let Body::Awake(page) = tab.body {
                self.discard(&page);
            }
        }
        self.active.set(0);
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

    /// Creates a tab and brings it to the front.
    pub fn open_tab(&self, origin: &Origin<'_>) -> Rc<Page> {
        let page = self.build_page(origin);
        let id = self.next_tab.replace(self.next_tab.get() + 1);
        self.tabs.borrow_mut().push(Tab {
            id,
            used: Instant::now(),
            body: Body::Awake(page.clone()),
        });
        self.show(id, &page);
        self.rest_idle_tabs();
        page
    }

    fn build_page(&self, origin: &Origin<'_>) -> Rc<Page> {
        let page = Page::new(origin, self.shell.hidden, &self.this);
        apply(&self.options.borrow(), &page);
        page.view.show();
        self.shell.pages.add(&page.view);
        page
    }

    fn show(&self, id: u32, page: &Page) {
        self.active.set(id);
        self.shell.pages.set_visible_child(&page.view);
        page.view.grab_focus();
        self.refresh();
    }

    /// The active page if there is one, without creating it.
    pub fn current(&self) -> Option<Rc<Page>> {
        let id = self.active.get();
        self.tabs
            .borrow()
            .iter()
            .find(|tab| tab.id == id)
            .and_then(Tab::page)
    }

    /// The page in front; opens an empty one when there is none.
    pub fn page(&self) -> Rc<Page> {
        self.current().unwrap_or_else(|| self.new_tab())
    }

    pub fn new_tab(&self) -> Rc<Page> {
        self.open_tab(&Origin::Context(&self.context))
    }

    pub fn select_tab(&self, id: u32) -> Result<Rc<Page>> {
        let awake = {
            let mut tabs = self.tabs.borrow_mut();
            let tab = tabs
                .iter_mut()
                .find(|tab| tab.id == id)
                .ok_or_else(|| no_tab(id))?;
            tab.used = Instant::now();
            tab.page()
        };
        let page = awake.map_or_else(|| self.wake(id), Ok)?;
        self.show(id, &page);
        self.rest_idle_tabs();
        Ok(page)
    }

    pub fn close_tab(&self, id: u32) -> Result<()> {
        let removed = {
            let mut tabs = self.tabs.borrow_mut();
            let index = tabs
                .iter()
                .position(|tab| tab.id == id)
                .ok_or_else(|| no_tab(id))?;
            tabs.remove(index)
        };
        if let Body::Awake(page) = removed.body {
            self.discard(&page);
        }
        let newest = self
            .tabs
            .borrow()
            .iter()
            .max_by_key(|tab| tab.used)
            .map(|tab| tab.id);
        if let (true, Some(next)) = (self.active.get() == id, newest) {
            self.select_tab(next)?;
        }
        self.refresh();
        Ok(())
    }

    pub(crate) fn close_view(&self, view: &WebView) {
        let owner = self
            .tabs
            .borrow()
            .iter()
            .find_map(|tab| tab.page().filter(|page| page.view == *view).map(|_| tab.id));
        if let Some(id) = owner {
            self.remove_tab(id);
        }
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

    pub(crate) fn show_tab(&self, id: u32) {
        if let Err(error) = self.select_tab(id) {
            self.set_status(&error.to_string());
        }
    }

    pub(crate) fn remove_tab(&self, id: u32) {
        if let Err(error) = self.close_tab(id) {
            self.set_status(&error.to_string());
        }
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

    pub(crate) fn remove_active_tab(&self) {
        self.remove_tab(self.active.get());
    }

    pub fn tabs(&self) -> Vec<TabInfo> {
        let active = self.active.get();
        self.tabs
            .borrow()
            .iter()
            .map(|tab| tab.info(active))
            .collect()
    }

    fn discard(&self, page: &Page) {
        self.shell.pages.remove(&page.view);
        page.view.try_close();
    }

    /// Frees the memory of the least recently used tabs beyond the limit.
    fn rest_idle_tabs(&self) {
        if self.awake().len() <= self.config.live_tabs || self.resting.replace(true) {
            return;
        }
        let browser = self.weak();
        glib::spawn_future_local(async move {
            if let Some(browser) = browser.upgrade() {
                browser.rest_unused().await;
                browser.resting.set(false);
            }
        });
    }

    async fn rest_unused(&self) {
        let mut idle = self.awake();
        idle.sort_unstable_by_key(|(used, ..)| *used);
        for (_, id, page) in idle {
            if self.awake().len() <= self.config.live_tabs {
                return;
            }
            if self.is_needed(id, &page) || page.holds_input().await || self.is_needed(id, &page) {
                continue;
            }
            let rested = self
                .tabs
                .borrow_mut()
                .iter_mut()
                .find(|tab| tab.id == id)
                .and_then(Tab::rest);
            if let Some(page) = rested {
                self.discard(&page);
                self.refresh();
            }
        }
    }

    fn awake(&self) -> Vec<(Instant, u32, Rc<Page>)> {
        let tabs = self.tabs.borrow();
        tabs.iter()
            .filter_map(|tab| Some((tab.used, tab.id, tab.page()?)))
            .collect()
    }

    /// Whether a tab is in front, busy, or still connected to a tab it opened.
    fn is_needed(&self, id: u32, page: &Page) -> bool {
        let linked = |(_, other, open): &(Instant, u32, Rc<Page>)| {
            *other != id && Rc::ptr_eq(&open.frames, &page.frames)
        };
        id == self.active.get() || page.is_busy() || self.awake().iter().any(linked)
    }

    fn wake(&self, id: u32) -> Result<Rc<Page>> {
        let page = self.build_page(&Origin::Context(&self.context));
        let mut tabs = self.tabs.borrow_mut();
        let tab = tabs
            .iter_mut()
            .find(|tab| tab.id == id)
            .ok_or_else(|| no_tab(id))?;
        if let Body::Asleep { address, state, .. } = &tab.body {
            page.view.restore_session_state(state);
            match page
                .view
                .back_forward_list()
                .and_then(|list| webkit2gtk::BackForwardListExt::current_item(&list))
            {
                Some(item) => page.view.go_to_back_forward_list_item(&item),
                None => page.view.load_uri(address),
            }
        }
        tab.body = Body::Awake(page.clone());
        Ok(page)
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

impl Tab {
    fn page(&self) -> Option<Rc<Page>> {
        match &self.body {
            Body::Awake(page) => Some(page.clone()),
            Body::Asleep { .. } => None,
        }
    }

    fn rest(&mut self) -> Option<Rc<Page>> {
        let page = self.page()?;
        let state = page.view.session_state()?;
        self.body = Body::Asleep {
            title: page.title(),
            address: page.address(),
            state,
        };
        Some(page)
    }

    fn info(&self, active: u32) -> TabInfo {
        let (title, address, asleep) = match &self.body {
            Body::Awake(page) => (page.title(), page.address(), false),
            Body::Asleep { title, address, .. } => (title.clone(), address.clone(), true),
        };
        TabInfo {
            id: self.id,
            title,
            address,
            active: self.id == active,
            asleep,
        }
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

/// Two browsers writing one profile would damage it. `None` means it is in use.
fn claim_profile(folder: &Path) -> Result<Option<File>> {
    private_folder(folder)?;
    let path = folder.join("lock");
    let lock = File::create(&path).with_context(|| format!("cannot write {}", path.display()))?;
    match lock.try_lock() {
        Ok(()) => Ok(Some(lock)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error).context("cannot lock the profile"),
    }
}

/// The engine drops caches and collects garbage when one of its processes passes 150 MB,
/// and does so thoroughly from 250 MB. Nothing is ever killed for its size.
fn memory_limits() -> MemoryPressureSettings {
    const LIMIT_MB: u32 = 500;
    let mut limits = MemoryPressureSettings::new();
    limits.set_memory_limit(LIMIT_MB);
    limits.set_conservative_threshold(0.3);
    limits.set_strict_threshold(0.5);
    limits
}

fn web_context(config: &Config) -> Result<WebContext> {
    let data = match &config.profile_dir {
        Some(folder) => {
            let folder = folder
                .to_str()
                .context("the profile path is not valid UTF-8")?;
            WebsiteDataManager::builder()
                .base_data_directory(folder)
                .base_cache_directory(format!("{folder}/cache"))
                .build()
        }
        None => WebsiteDataManager::new_ephemeral(),
    };
    let mut pressure = memory_limits();
    WebsiteDataManager::set_memory_pressure_settings(&mut pressure);
    let context = WebContext::builder()
        .website_data_manager(&data)
        .memory_pressure_settings(&pressure)
        .build();
    if let (Some(folder), Some(cookies)) = (&config.profile_dir, context.cookie_manager()) {
        let file = folder.join("cookies.sqlite");
        cookies.set_persistent_storage(&file.to_string_lossy(), CookiePersistentStorage::Sqlite);
    }
    context.set_cache_model(CacheModel::DocumentViewer);
    for root in &config.upload_roots {
        context.add_path_to_sandbox(root, true);
    }
    context.set_sandbox_enabled(sandbox_tools_exist());
    Ok(context)
}

fn private_folder(folder: &Path) -> Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)
        .with_context(|| format!("cannot create the profile folder {}", folder.display()))
}

fn sandbox_tools_exist() -> bool {
    let exists = |tool: &str| {
        std::env::var_os("PATH")
            .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(tool).is_file()))
    };
    let available = exists("bwrap") && exists("xdg-dbus-proxy");
    if !available {
        eprintln!("browai: bwrap or xdg-dbus-proxy is missing, so pages run without a sandbox");
    }
    available
}
