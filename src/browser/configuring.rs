//! Settings: the ones of the whole browser, and handing pages the options of their site.

use super::Browser;
use crate::ai::actions::{Pace, Settings};
use crate::browser::tabs::Tab;
use crate::devtools::camera::Camera;
use crate::engine::web::{
    self, WebContextExt, WebViewExt, WebsiteDataManagerExtManual, WebsiteDataTypes,
};
use crate::format::devices::{Device, Kind};
use crate::format::{Format, PageSize};
use crate::page::Page;
use crate::settings::options::{PageOptions, Scope, ZOOM};
use crate::settings::policy;
use anyhow::{Context as _, Result, bail};
use gtk::glib;
use gtk::prelude::*;
use std::fmt::Write as _;
use std::rc::Rc;

const ZOOM_STEP: f64 = 1.1;

impl Browser {
    pub(crate) const MOST_AWAKE: usize = 20;
    /// Changes what is given and leaves the rest.
    pub async fn configure(&self, change: Settings) -> Result<()> {
        change.page.check()?;
        if change.page.is_for_the_person() {
            bail!(
                "only the person can allow calls, sign-ins and a simulated camera, in the settings of the site; hand off"
            );
        }
        let exact = change.size.as_deref().filter(|size| *size != "auto");
        let exact = exact.map(crate::settings::config::parse_size).transpose()?;
        if change
            .awake_tabs
            .is_some_and(|n| !(1..=Self::MOST_AWAKE).contains(&n))
        {
            bail!("awake_tabs must be between 1 and {}", Self::MOST_AWAKE);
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
        if let Some(file) = &change.camera {
            self.set_camera(file)?;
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
        let device = change.device.as_deref().map(Format::parse).transpose()?;
        let format = self.format.get();
        let new_device = self.set_format(Format {
            device: device.unwrap_or(format.device),
            sideways: change.sideways.unwrap_or(format.sideways),
            unfolded: change.unfolded.unwrap_or(format.unfolded),
        });
        self.change_view(&change, exact);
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

    fn set_camera(&self, file: &str) -> Result<()> {
        let camera = if file.is_empty() {
            None
        } else {
            let file = policy::upload(file, &self.config.upload_roots)?;
            Some(Rc::new(Camera::open(&file)?))
        };
        self.camera.replace(camera);
        Ok(())
    }

    /// Whether a site gets the simulated camera when there is one.
    fn may_simulate(&self, address: &str) -> bool {
        policy::is_this_computer(address) || self.options.at(address).simulated_camera == Some(true)
    }

    /// Which camera pages get. Empty for the real one.
    pub(crate) fn describe_camera(&self) -> String {
        let Some(camera) = self.camera.borrow().clone() else {
            return String::new();
        };
        let site = self.site().filter(|site| !self.may_simulate(site));
        let missing = site.and_then(|site| policy::host(&site)).map(|host| {
            format!(
                " {host} does not get it: only the person can allow that, in the settings of the site."
            )
        });
        format!(
            "Simulated camera: {}, for pages of this computer and sites the person allows.{}",
            camera.name,
            missing.unwrap_or_default()
        )
    }

    fn change_view(&self, change: &Settings, exact: Option<(i32, i32)>) {
        if change.size.is_some() {
            self.width.set(None);
            let exact = exact.map(PageSize::exact);
            self.shell.set_page_size(exact.or(self.format.get().size()));
        }
        if let (Some(dark), Some(desktop)) = (change.dark, gtk::Settings::default()) {
            desktop.set_gtk_application_prefer_dark_theme(dark);
        }
        if let Some(pace) = change.cursor {
            self.shell.cursor.set_fast(pace == Pace::Fast);
        }
    }

    fn change_engine(&self, change: &Settings) -> Result<()> {
        if let Some(count) = change.awake_tabs {
            self.awake_tabs.set(count);
        }
        if let Some(languages) = &change.languages {
            policy::languages(languages)?;
            self.options.set_languages(languages.clone());
            self.speak(languages);
        }
        if let Some(is_on) = change.tracking_protection {
            self.protect(is_on);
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
        let size = match self.current().map(|page| page.own_size()) {
            Some((width, height)) if width > 1 => format!("{width}x{height}"),
            // Before a page is open.
            _ => "auto".into(),
        };
        let is_dark = gtk::Settings::default()
            .is_some_and(|desktop| desktop.is_gtk_application_prefer_dark_theme());
        let is_protected = self.is_protected();
        let languages = self.options.languages();
        let mut text = format!(
            "device={}, sideways={}, unfolded={}, page size {size}, dark={is_dark}, awake_tabs={}, \
             tracking_protection={is_protected}, languages={}, cursor={}\n",
            format.device.map_or("desktop", |device| device.name),
            format.sideways,
            format.unfolded,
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
        let camera = self.describe_camera();
        if !camera.is_empty() {
            let _ = writeln!(text, "{camera}");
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

    /// Shows pages on a device the person picked, and remembers it for its button.
    pub(crate) fn pick_device(&self, device: Device) {
        let is_tablet = device.model.kind == Kind::Tablet;
        self.options.prefer(|chosen| {
            let last = if is_tablet {
                &mut chosen.tablet
            } else {
                &mut chosen.phone
            };
            *last = Some(device.name.to_owned());
        });
        self.show_as(self.format().on(Some(device)));
    }

    /// The device the person used last, of those that are tablets or are not.
    pub(crate) fn last_device(&self, is_tablet: bool) -> Device {
        let chosen = self.options.preferences();
        let (last, kind) = if is_tablet {
            (chosen.tablet, Kind::Tablet)
        } else {
            (chosen.phone, Kind::Phone)
        };
        last.and_then(|name| Device::find(&name))
            .unwrap_or_else(|| kind.standard())
    }

    pub(crate) fn cuts_devices(&self) -> bool {
        self.options.preferences().cut_devices
    }

    /// Whether devices higher than the window are cut off instead of shown smaller.
    pub(crate) fn cut_devices(&self, cuts: bool) {
        self.options.prefer(|chosen| chosen.cut_devices = cuts);
        self.shell.cut_pages(cuts);
        self.refresh();
    }

    /// Returns whether sites are told of another device, which they only notice on a reload.
    fn set_format(&self, format: Format) -> bool {
        let before = self.format.replace(format);
        if before == format {
            return false;
        }
        self.width.set(None);
        self.shell.set_page_size(format.size());
        // Positions in the last image no longer fit the page.
        if let Some(page) = self.current() {
            page.seen.set(None);
        }
        let is_told = before.user_agent() != format.user_agent();
        if is_told {
            self.agent.replace(format.user_agent().to_owned());
        }
        if before.is_touch() != format.is_touch() && web::point_by_finger(format.is_touch()) {
            let tabs = self.tabs.borrow();
            for page in tabs.iter().filter_map(Tab::page) {
                page.outdate();
            }
        }
        self.refresh();
        is_told
    }

    fn reload_current(&self) {
        if let Some(page) = self.current() {
            page.view.reload();
        }
    }

    pub(super) fn dress_all(&self) {
        let pages: Vec<Rc<Page>> = self.tabs.borrow().iter().filter_map(Tab::page).collect();
        for page in pages {
            self.dress(&page, &page.address());
        }
    }

    /// Gives a page what is set for its site, before the site's content arrives.
    pub(crate) fn dress(&self, page: &Rc<Page>, address: &str) {
        let is_touch = self.format.get().is_touch();
        page.touch.set(is_touch);
        web::be_touched(&page.view, is_touch);
        page.identify(&self.agent.borrow());
        let camera = self.camera.borrow().clone();
        let camera = camera.filter(|_| self.may_simulate(address));
        page.simulate(camera.zip(policy::safe_origin(address)));
        let options = self.options.at(address);
        let hosts = options.block.clone().unwrap_or_default();
        if !page.wear(options) {
            return;
        }
        self.shell.fit();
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

    pub(super) async fn clear_data(&self) -> Result<()> {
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
