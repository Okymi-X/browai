//! Settings: the ones of the whole browser, and handing pages the options of their site.

use super::Browser;
use crate::actions::{Pace, Settings};
use crate::format::Format;
use crate::options::{PageOptions, Scope, ZOOM};
use crate::page::Page;
use crate::tabs::Tab;
use anyhow::{Context as _, Result, bail};
use gtk::glib;
use gtk::prelude::*;
use std::fmt::Write as _;
use std::rc::Rc;
use webkit2gtk::{
    WebContextExt, WebViewExt, WebsiteDataManagerExt, WebsiteDataManagerExtManual, WebsiteDataTypes,
};

const ZOOM_STEP: f64 = 1.1;
const MOST_AWAKE: usize = 20;

impl Browser {
    /// Changes what is given and leaves the rest.
    pub async fn configure(&self, change: Settings) -> Result<()> {
        change.page.check()?;
        let exact = change.size.as_deref().filter(|size| *size != "auto");
        let exact = exact.map(crate::config::parse_size).transpose()?;
        if change
            .awake_tabs
            .is_some_and(|n| !(1..=MOST_AWAKE).contains(&n))
        {
            bail!("awake_tabs must be between 1 and {MOST_AWAKE}");
        }
        if let Some(hosts) = change
            .page
            .block
            .as_deref()
            .filter(|hosts| !hosts.is_empty())
        {
            // Now, so that mistakes are told and the next page is already covered.
            self.blocker.prepare(hosts).await?;
        }
        let address = self.current().map(|page| page.address());
        let address = address.unwrap_or_default();
        if change.reset {
            self.options.reset(change.scope, &address)?;
        }
        self.options
            .set(change.scope, &address, change.page.clone())?;
        if let Some(agent) = &change.user_agent {
            self.agent.replace(agent.clone());
        }
        let new_device = self.change_view(&change, exact);
        self.change_engine(&change)?;
        self.dress_all();
        if new_device {
            self.reload_current();
        }
        if change.clear_data {
            self.clear_data().await?;
        }
        Ok(())
    }

    /// Returns whether pages are shown on another kind of device now.
    fn change_view(&self, change: &Settings, exact: Option<(i32, i32)>) -> bool {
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
        new_device
    }

    fn change_engine(&self, change: &Settings) -> Result<()> {
        if let Some(count) = change.awake_tabs {
            self.awake_tabs.set(count);
        }
        if let Some(languages) = &change.languages {
            crate::policy::languages(languages)?;
            self.options.set_languages(languages.clone());
            self.speak(languages);
        }
        if let (Some(on), Some(data)) = (
            change.tracking_protection,
            self.context.website_data_manager(),
        ) {
            data.set_itp_enabled(on);
        }
        Ok(())
    }

    /// Tells sites which languages to answer in; none means those of the desktop.
    pub(super) fn speak(&self, languages: &[String]) {
        let desktop: Vec<String> = glib::language_names()
            .iter()
            .filter(|name| !name.contains('.') && *name != "C")
            .map(|name| name.replace('_', "-"))
            .collect();
        let wanted = if languages.is_empty() {
            &desktop
        } else {
            languages
        };
        let wanted: Vec<&str> = wanted.iter().map(String::as_str).collect();
        self.context.set_preferred_languages(&wanted);
    }

    /// Everything that can be set, as it is now.
    pub fn describe_settings(&self) -> String {
        let format = self.format.get();
        let size = match self.current().map(|page| page.size()) {
            Some((width, height)) if width > 1.0 => format!("{width:.0}x{height:.0}"),
            // Before a page is open.
            _ => "auto".into(),
        };
        let is_dark = gtk::Settings::default()
            .is_some_and(|desktop| desktop.is_gtk_application_prefer_dark_theme());
        let is_protected = self
            .context
            .website_data_manager()
            .is_some_and(|data| data.is_itp_enabled());
        let languages = self.options.languages();
        let mut text = format!(
            "device={}, sideways={}, page size {size},  dark={is_dark}, awake_tabs={}, \
             tracking_protection={is_protected}, languages={}, cursor={}\n",
            format.device.name(),
            format.sideways,
            self.awake_tabs.get(),
            if languages.is_empty() {
                "those of the desktop".into()
            } else {
                languages.join(" ")
            },
            if self.shell.cursor.is_followed() {
                "shown"
            } else {
                "fast"
            },
        );
        let agent = self.agent.borrow();
        if !agent.is_empty() {
            let _ = writeln!(text, "user_agent={agent}");
        }
        text.push_str(&self.options.describe());
        text.push_str(if self.brings_checks() {
            "Human checks: brought to the person by themselves, as the person allowed.\n"
        } else {
            "Human checks: only with handoff. The person can allow more in the window or with --checks auto.\n"
        });
        text
    }

    /// Shows pages as on another device and reloads the current one for it.
    pub fn show_as(&self, format: Format) {
        if self.set_format(format) {
            self.dress_all();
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
        self.agent.replace(format.device.user_agent().to_owned());
        self.refresh();
        before.device != format.device
    }

    fn reload_current(&self) {
        if let Some(page) = self.current() {
            page.view.reload();
        }
    }

    pub(super) fn dress_all(&self) {
        let pages: Vec<Rc<Page>> = self.tabs.borrow().iter().filter_map(Tab::page).collect();
        for page in pages {
            self.dress(&page);
        }
    }

    /// Gives a page what is set for its site, before the site's content arrives.
    pub(crate) fn dress(&self, page: &Rc<Page>) {
        page.touch.set(self.format.get().device.is_touch());
        page.identify(&self.agent.borrow());
        let options = self.options.at(&page.address());
        let hosts = options.block.clone().unwrap_or_default();
        if !page.wear(options) {
            return;
        }
        if hosts.is_empty() {
            page.block(None);
        } else if let Some(filter) = self.blocker.ready(&hosts) {
            page.block(Some(&filter));
        } else {
            // Only once after a start, for options from an earlier run.
            let (browser, page) = (self.weak(), page.clone());
            glib::spawn_future_local(async move {
                let Some(browser) = browser.upgrade() else {
                    return;
                };
                match browser.blocker.prepare(&hosts).await {
                    Ok(filter) => page.block(Some(&filter)),
                    Err(error) => page.note(format!("nothing is blocked: {error:#}")),
                }
            });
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
        let address = self.current().map(|page| page.address());
        let address = address.unwrap_or_default();
        let now = self.options.at(&address).zoom.unwrap_or(1.0);
        let zoom = if steps == 0 {
            1.0
        } else {
            (now * ZOOM_STEP.powi(steps)).clamp(*ZOOM.start(), *ZOOM.end())
        };
        let change = PageOptions {
            zoom: Some(zoom),
            ..PageOptions::default()
        };
        let scope: Scope = self.options.zoom_scope(&address);
        self.tell(self.options.set(scope, &address, change));
        self.dress_all();
    }
}
