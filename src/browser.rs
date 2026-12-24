//! The browser: session storage, tabs and downloads.

use crate::config::Config;
use crate::page::{Origin, Page};
use crate::policy;
use crate::prompt::{Answer, Prompt};
use crate::refs::Refs;
use crate::shell::Shell;
use anyhow::{Context as _, Result, anyhow, bail};
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::{Rc, Weak};
use std::time::Instant;
use webkit2gtk::{
    CacheModel, CookieManagerExt, CookiePersistentStorage, WebContext, WebContextExt, WebView,
    WebViewExt, WebViewSessionState, WebsiteDataManager,
};

pub struct Browser {
    pub config: Config,
    pub refs: Refs,
    pub shell: Shell,
    context: WebContext,
    tabs: RefCell<Vec<Tab>>,
    active: Cell<u32>,
    next_tab: Cell<u32>,
    person: Cell<bool>,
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
    pub fn new(config: Config, shell: Shell) -> Result<Rc<Self>> {
        let context = web_context(&config)?;
        Ok(Rc::new_cyclic(|this| Self {
            refs: Refs::default(),
            shell,
            context,
            tabs: RefCell::default(),
            active: Cell::default(),
            next_tab: Cell::new(1),
            person: Cell::new(false),
            this: this.clone(),
            config,
        }))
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
        page.view.show();
        self.shell.pages.add(&page.view);
        page
    }

    fn show(&self, id: u32, page: &Page) {
        self.active.set(id);
        self.shell.pages.set_visible_child(&page.view);
        page.view.grab_focus();
    }

    /// The page in front; opens an empty one when there is none.
    pub fn page(&self) -> Rc<Page> {
        let id = self.active.get();
        let awake = self
            .tabs
            .borrow()
            .iter()
            .find(|tab| tab.id == id)
            .and_then(Tab::page);
        awake.unwrap_or_else(|| self.open_tab(&Origin::Context(&self.context)))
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
        Ok(())
    }

    pub(crate) fn close_view(&self, view: &WebView) {
        let owner = self
            .tabs
            .borrow()
            .iter()
            .find_map(|tab| tab.page().filter(|page| page.view == *view).map(|_| tab.id));
        if let Some(Err(error)) = owner.map(|id| self.close_tab(id)) {
            eprintln!("browai: could not close a tab: {error}");
        }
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
        let mut retired = Vec::new();
        {
            let mut tabs = self.tabs.borrow_mut();
            let mut awake: Vec<_> = tabs
                .iter()
                .filter(|tab| tab.may_rest())
                .map(|tab| (tab.used, tab.id))
                .collect();
            let total = tabs.iter().filter(|tab| tab.page().is_some()).count();
            awake.retain(|(_, id)| *id != self.active.get());
            awake.sort_unstable();
            for (_, id) in awake
                .into_iter()
                .take(total.saturating_sub(self.config.live_tabs))
            {
                if let Some(tab) = tabs.iter_mut().find(|tab| tab.id == id) {
                    retired.extend(tab.rest());
                }
            }
        }
        for page in retired {
            self.discard(&page);
        }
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

    /// A tab that is playing, loading or asking something stays awake.
    fn may_rest(&self) -> bool {
        self.page().is_some_and(|page| {
            !page.view.is_playing_audio() && !page.view.is_loading() && page.prompt().is_none()
        })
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

fn web_context(config: &Config) -> Result<WebContext> {
    let data = match &config.profile_dir {
        Some(folder) => {
            private_folder(folder)?;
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
    let context = WebContext::with_website_data_manager(&data);
    if let (Some(folder), Some(cookies)) = (&config.profile_dir, context.cookie_manager()) {
        let file = folder.join("cookies.sqlite");
        cookies.set_persistent_storage(&file.to_string_lossy(), CookiePersistentStorage::Sqlite);
    }
    context.set_cache_model(CacheModel::DocumentBrowser);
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
