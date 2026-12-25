//! How pages are shown and loaded: normally, on every site, or on one. What is kept for
//! good lies in the profile folder.

use crate::browser::library;
use crate::settings::policy;
use anyhow::{Result, bail};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

const FILE: &str = "settings.json";
pub const ZOOM: std::ops::RangeInclusive<f64> = 0.25..=5.0;
const LARGEST_FONT: u32 = 40;
const LONGEST_STYLE: usize = 20_000;
const MOST_HOSTS: usize = 200;
/// The name of the built-in list in `block`.
pub const ADS: &str = "ads";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Autoplay {
    /// Also with sound.
    Allow,
    Muted,
    Never,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    Location,
    Notifications,
    Camera,
    Microphone,
}

/// Which pages a change is for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// Every site, until the browser closes.
    #[default]
    Now,
    /// Every site, remembered.
    Always,
    /// The site of the current page, remembered.
    Site,
}

/// What can differ from site to site. Nothing set means the normal way.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PageOptions {
    /// Page zoom: 1 is normal, 0.5 fits more on screen, 2 is larger.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zoom: Option<f64>,
    /// Smallest text size in pixels; 0 is normal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimum_font: Option<u32>,
    /// Load images. Turning them off saves memory and time on text-only work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub javascript: Option<bool>,
    /// Videos that start by themselves. Normally only muted ones do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub autoplay: Option<Autoplay>,
    /// Your own CSS on top of the page's, for example to hide what is in the way. Empty for none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    /// Hosts whose content pages may not load; opening them yourself still works. "ads" stands for common advertising and tracking hosts. Empty for none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block: Option<Vec<String>>,
    /// Permissions to refuse without asking.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refuse: Option<Vec<Permission>>,
    /// Voice and video calls. The engine tells a page that can call every address of this
    /// computer, so this is off, and only the person can switch it on for a site.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub calls: Option<bool>,
    /// Whether to offer to keep what the person signs in with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub keep_sign_ins: Option<bool>,
    /// Whether the AI may sign in with what is kept. Only the person can say so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub ai_signs_in: Option<bool>,
    /// Whether the AI may show the site a picture or a film as the camera. Pages of this
    /// computer need no permission for that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub simulated_camera: Option<bool>,
}

impl PageOptions {
    /// These, and where nothing is set those of `base`.
    fn over(self, base: &Self) -> Self {
        Self {
            zoom: self.zoom.or(base.zoom),
            minimum_font: self.minimum_font.or(base.minimum_font),
            images: self.images.or(base.images),
            javascript: self.javascript.or(base.javascript),
            autoplay: self.autoplay.or(base.autoplay),
            style: self.style.or_else(|| base.style.clone()),
            block: self.block.or_else(|| base.block.clone()),
            refuse: self.refuse.or_else(|| base.refuse.clone()),
            calls: self.calls.or(base.calls),
            keep_sign_ins: self.keep_sign_ins.or(base.keep_sign_ins),
            ai_signs_in: self.ai_signs_in.or(base.ai_signs_in),
            simulated_camera: self.simulated_camera.or(base.simulated_camera),
        }
    }

    /// Whether it changes what only the person decides.
    pub fn is_for_the_person(&self) -> bool {
        [
            self.calls,
            self.keep_sign_ins,
            self.ai_signs_in,
            self.simulated_camera,
        ]
        .iter()
        .any(Option::is_some)
    }

    pub fn check(&self) -> Result<()> {
        if self.zoom.is_some_and(|zoom| !ZOOM.contains(&zoom)) {
            bail!("zoom must be between {} and {}", ZOOM.start(), ZOOM.end());
        }
        if self.minimum_font.is_some_and(|size| size > LARGEST_FONT) {
            bail!("minimum_font can be at most {LARGEST_FONT}");
        }
        if self.style.as_ref().is_some_and(|s| s.len() > LONGEST_STYLE) {
            bail!("style can have at most {LONGEST_STYLE} characters");
        }
        let hosts = self.block.as_deref().unwrap_or_default();
        if hosts.len() > MOST_HOSTS {
            bail!("block can name at most {MOST_HOSTS} hosts");
        }
        if let Some(host) = hosts.iter().find(|h| *h != ADS && !is_host(h)) {
            bail!("\"{host}\" is not a host name such as example.com");
        }
        Ok(())
    }

    fn describe(&self) -> String {
        let mut parts = Vec::new();
        // Never fails: every field is a plain value.
        let fields = serde_json::to_value(self).unwrap_or_default();
        for (name, value) in fields.as_object().into_iter().flatten() {
            let text = value.to_string();
            parts.push(format!("{name}={}", crate::devtools::shorten(&text, 120)));
        }
        if parts.is_empty() {
            "nothing set".into()
        } else {
            parts.join(", ")
        }
    }
}

fn is_host(name: &str) -> bool {
    let is_part = |part: &str| {
        !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    };
    name.len() <= 253 && name.split('.').all(is_part)
}

/// What the person chose for the whole browser. Nothing set means the normal way.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    /// Nothing set follows the desktop.
    pub dark: Option<bool>,
    pub tracking_protection: Option<bool>,
    /// Nothing set checks the spelling of what the person writes.
    pub spelling: Option<bool>,
    pub awake_tabs: Option<usize>,
    pub fast_cursor: bool,
    pub compact: bool,
    pub developer_bar: DeveloperBar,
    /// The web inspector opens in a window of its own.
    pub inspector_apart: bool,
    /// The devices used last, by name.
    pub phone: Option<String>,
    pub tablet: Option<String>,
    /// Devices higher than the window are cut off and not shown smaller.
    pub cut_devices: bool,
}

/// On which pages the person wants the tools for building websites.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeveloperBar {
    /// On pages of this computer.
    #[default]
    Local,
    Always,
    Never,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    always: PageOptions,
    languages: Vec<String>,
    /// Set by the person in the window, never by the AI.
    bring_checks: bool,
    #[serde(flatten)]
    preferences: Preferences,
    sites: BTreeMap<String, PageOptions>,
}

#[derive(Default)]
pub struct Options {
    file: Option<PathBuf>,
    now: RefCell<PageOptions>,
    saved: RefCell<Saved>,
}

impl Options {
    pub fn open(folder: Option<&Path>) -> Self {
        let file = folder.map(|folder| folder.join(FILE));
        let saved = file.as_deref().map(library::read).unwrap_or_default();
        Self {
            file,
            now: RefCell::default(),
            saved: RefCell::new(saved),
        }
    }

    /// What applies to a page: its site's options, then this run's, then the lasting ones.
    pub fn at(&self, address: &str) -> PageOptions {
        let saved = self.saved.borrow();
        let site = site(address).and_then(|site| saved.sites.get(&site).cloned());
        site.unwrap_or_default()
            .over(&self.now.borrow())
            .over(&saved.always)
    }

    /// What applies to every site that has no options of its own.
    pub fn everywhere(&self) -> PageOptions {
        let now = self.now.borrow().clone();
        now.over(&self.saved.borrow().always)
    }

    /// A choice of the person, which also replaces what was set for this run only.
    pub fn choose(&self, scope: Scope, address: &str, change: PageOptions) -> Result<()> {
        if scope == Scope::Always {
            self.set(Scope::Now, address, change.clone())?;
        }
        self.set(scope, address, change)
    }

    pub fn preferences(&self) -> Preferences {
        self.saved.borrow().preferences.clone()
    }

    pub fn prefer(&self, change: impl FnOnce(&mut Preferences)) {
        change(&mut self.saved.borrow_mut().preferences);
        self.save();
    }

    pub fn developer_bar(&self) -> DeveloperBar {
        self.saved.borrow().preferences.developer_bar
    }

    pub fn inspector_apart(&self) -> bool {
        self.saved.borrow().preferences.inspector_apart
    }

    pub fn dark(&self) -> Option<bool> {
        self.saved.borrow().preferences.dark
    }

    pub fn set(&self, scope: Scope, address: &str, change: PageOptions) -> Result<()> {
        change.check()?;
        self.edit(scope, address, |known| *known = change.over(known))
    }

    /// Goes back to normal.
    pub fn reset(&self, scope: Scope, address: &str) -> Result<()> {
        self.edit(scope, address, |known| *known = PageOptions::default())
    }

    fn edit(&self, scope: Scope, address: &str, edit: impl FnOnce(&mut PageOptions)) -> Result<()> {
        if scope == Scope::Now {
            edit(&mut self.now.borrow_mut());
            return Ok(());
        }
        {
            let mut saved = self.saved.borrow_mut();
            if scope == Scope::Always {
                edit(&mut saved.always);
            } else {
                let Some(site) = site(address) else {
                    bail!("this page belongs to no site; open one first");
                };
                edit(saved.sites.entry(site).or_default());
                saved
                    .sites
                    .retain(|_, options| *options != PageOptions::default());
            }
        }
        self.save();
        Ok(())
    }

    pub fn languages(&self) -> Vec<String> {
        self.saved.borrow().languages.clone()
    }

    pub fn set_languages(&self, languages: Vec<String>) {
        self.saved.borrow_mut().languages = languages;
        self.save();
    }

    pub fn brings_checks(&self) -> bool {
        self.saved.borrow().bring_checks
    }

    pub fn set_brings_checks(&self, bring: bool) {
        self.saved.borrow_mut().bring_checks = bring;
        self.save();
    }

    /// The scope in which a value for this page already lies, so a small step stays there.
    pub fn zoom_scope(&self, address: &str) -> Scope {
        let saved = self.saved.borrow();
        let site = site(address).and_then(|site| saved.sites.get(&site)?.zoom);
        if site.is_some() {
            Scope::Site
        } else {
            Scope::Now
        }
    }

    fn save(&self) {
        if let Some(file) = &self.file {
            library::report(library::write(file, &*self.saved.borrow()));
        }
    }

    pub fn describe(&self) -> String {
        let saved = self.saved.borrow();
        let mut text = format!(
            "On every site now: {}\nOn every site always: {}\n",
            self.now.borrow().describe(),
            saved.always.describe()
        );
        for (site, options) in &saved.sites {
            let _ = writeln!(text, "On {site}: {}", options.describe());
        }
        text
    }
}

fn site(address: &str) -> Option<String> {
    let host = policy::host(address)?;
    Some(host.strip_prefix("www.").unwrap_or(&host).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zoom(zoom: f64) -> PageOptions {
        PageOptions {
            zoom: Some(zoom),
            ..PageOptions::default()
        }
    }

    #[test]
    fn a_site_goes_before_this_run_and_that_before_always() {
        let options = Options::default();
        let page = "https://www.a.test/x?y";
        options.set(Scope::Always, page, zoom(2.0)).unwrap();
        assert_eq!(options.at("https://b.test/"), zoom(2.0));
        options.set(Scope::Now, page, zoom(1.5)).unwrap();
        options.set(Scope::Site, page, zoom(0.5)).unwrap();
        assert_eq!(options.at("https://a.test/"), zoom(0.5));
        assert_eq!(options.at("https://b.test/"), zoom(1.5));
        options.reset(Scope::Site, page).unwrap();
        assert_eq!(options.at(page), zoom(1.5));
        assert!(options.set(Scope::Site, "about:blank", zoom(1.0)).is_err());
    }

    #[test]
    fn choices_of_the_person_replace_those_of_this_run_and_last() {
        let folder = std::env::temp_dir().join(format!("browai-options-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let options = Options::open(Some(&folder));
        let page = "https://a.test/";
        options.set(Scope::Now, page, zoom(3.0)).unwrap();
        options.choose(Scope::Always, page, zoom(1.25)).unwrap();
        assert_eq!(options.at(page), zoom(1.25));
        options.prefer(|chosen| chosen.dark = Some(true));
        let again = Options::open(Some(&folder));
        assert_eq!(again.everywhere(), zoom(1.25));
        assert_eq!(again.dark(), Some(true));
        assert_eq!(again.preferences().awake_tabs, None);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn refuses_values_the_engine_cannot_use() {
        assert!(zoom(9.0).check().is_err());
        let block = |host: &str| PageOptions {
            block: Some(vec![host.into()]),
            ..PageOptions::default()
        };
        assert!(block("ads").check().is_ok() && block("cdn.a-b.test").check().is_ok());
        for wrong in ["", "a..b", "a.test/x", ".*", "A.test"] {
            assert!(block(wrong).check().is_err(), "{wrong}");
        }
    }
}
