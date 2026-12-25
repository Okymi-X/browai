//! What the person chooses in the settings. It is remembered, unlike what the AI sets for
//! the whole browser, and it is put to use at the next start.

use super::Browser;
use crate::settings::options::{PageOptions, Permission, Scope};
use crate::settings::policy;
use gtk::glib;
use gtk::prelude::*;
use webkit2gtk::{WebContextExt, WebsiteDataManagerExt};

/// Two are enough to go back and forth, and each one costs memory.
const AWAKE: usize = 2;

impl Browser {
    /// Puts the choices of earlier runs to use. The command line goes before them.
    pub(super) fn recall_choices(&self) {
        let chosen = self.options.preferences();
        let awake = self.config.live_tabs.or(chosen.awake_tabs);
        self.awake_tabs.set(awake.unwrap_or(AWAKE).max(1));
        self.shell.cursor.set_fast(chosen.fast_cursor);
        self.shell.drawer.set_compact(chosen.compact);
        show_dark(chosen.dark);
        if let Some(is_on) = chosen.tracking_protection {
            self.protect(is_on);
        }
        let languages = self.options.languages();
        if !languages.is_empty() {
            self.speak(&languages);
        }
    }

    /// The address of the website in front, if there is one.
    pub(crate) fn site(&self) -> Option<String> {
        let address = self.current()?.address();
        policy::host(&address).map(|_| address)
    }

    pub(crate) fn chosen(&self, scope: Scope) -> PageOptions {
        match self.site().filter(|_| scope == Scope::Site) {
            Some(address) => self.options.at(&address),
            None => self.options.everywhere(),
        }
    }

    pub(crate) fn choose(&self, scope: Scope, change: PageOptions) {
        let address = self.site().unwrap_or_default();
        self.tell(self.options.choose(scope, &address, change));
        self.dress_all();
    }

    /// Refuses this for a site from now on. It can be taken back in the settings.
    pub(crate) fn refuse_for_site(&self, address: &str, kinds: &[Permission]) {
        let mut refuse = self.options.at(address).refuse.unwrap_or_default();
        refuse.retain(|known| !kinds.contains(known));
        refuse.extend(kinds);
        let change = PageOptions {
            refuse: Some(refuse),
            ..PageOptions::default()
        };
        self.tell(self.options.choose(Scope::Site, address, change));
        self.dress_all();
    }

    pub(crate) fn forget_site(&self) {
        let address = self.site().unwrap_or_default();
        self.tell(self.options.reset(Scope::Site, &address));
        self.dress_all();
    }

    pub(crate) fn forget_site_data(&self) {
        let owner = self.weak();
        glib::spawn_future_local(async move {
            if let Some(browser) = owner.upgrade() {
                browser.tell(browser.clear_data().await);
            }
        });
    }

    /// `None` follows the desktop.
    pub(crate) fn prefer_dark(&self, dark: Option<bool>) {
        self.options.prefer(|chosen| chosen.dark = dark);
        show_dark(dark);
    }

    pub(crate) fn prefer_compact(&self, compact: bool) {
        self.options.prefer(|chosen| chosen.compact = compact);
        self.shell.drawer.set_compact(compact);
    }

    /// Hides or shows the sidebar. In a narrow window it only slides over the page.
    pub(crate) fn toggle_sidebar(&self) {
        let drawer = &self.shell.drawer;
        if !drawer.is_narrow() {
            self.prefer_compact(!drawer.is_compact());
        } else if !self.slide_sidebar_back() {
            drawer.focus();
        }
    }

    /// Takes the sidebar away that lies over the page. Returns false if there is none.
    pub(crate) fn slide_sidebar_back(&self) -> bool {
        let was_out = self.shell.drawer.slide_back();
        if was_out {
            self.shell.focus_page(self);
        }
        was_out
    }

    pub(crate) fn prefer_pace(&self, is_fast: bool) {
        self.options.prefer(|chosen| chosen.fast_cursor = is_fast);
        self.shell.cursor.set_fast(is_fast);
    }

    pub(crate) fn prefer_awake(&self, count: usize) {
        self.options
            .prefer(|chosen| chosen.awake_tabs = Some(count));
        self.awake_tabs.set(count);
    }

    pub(crate) fn awake_tabs(&self) -> usize {
        self.awake_tabs.get()
    }

    pub(crate) fn prefer_protection(&self, is_on: bool) {
        self.options
            .prefer(|chosen| chosen.tracking_protection = Some(is_on));
        self.protect(is_on);
    }

    pub(super) fn protect(&self, is_on: bool) {
        if let Some(data) = self.context.website_data_manager() {
            data.set_itp_enabled(is_on);
        }
    }

    pub(crate) fn is_protected(&self) -> bool {
        let data = self.context.website_data_manager();
        data.is_some_and(|data| data.is_itp_enabled())
    }

    /// Takes languages as they are typed: separated by commas or spaces.
    pub(crate) fn prefer_languages(&self, typed: &str) {
        let names = typed.split([',', ' ']).filter(|name| !name.is_empty());
        let names: Vec<String> = names.map(str::to_owned).collect();
        if names == self.options.languages() {
            return;
        }
        if let Err(error) = policy::languages(&names) {
            self.set_status(&error.to_string());
            return;
        }
        self.speak(&names);
        self.options.set_languages(names);
    }
}

fn show_dark(dark: Option<bool>) {
    let Some(desktop) = gtk::Settings::default() else {
        return;
    };
    match dark {
        Some(dark) => desktop.set_gtk_application_prefer_dark_theme(dark),
        None => desktop.reset_property("gtk-application-prefer-dark-theme"),
    }
}
