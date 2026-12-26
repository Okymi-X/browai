//! What all pages share: the running engine, its site data and the certificates to trust.

use super::calls::{Hooks, tried};
use super::download::Download;
use super::protocol::Protocol;
use anyhow::{Context as _, Result};
use futures_channel::oneshot;
use gtk::gio::Cancellable;
use gtk::glib;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashSet;
use std::fs::File;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK, COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT,
    COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_BALANCED, COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_NONE,
    CreateCoreWebView2EnvironmentWithOptions, GetAvailableCoreWebView2BrowserVersionString,
    ICoreWebView2Environment, ICoreWebView2EnvironmentOptions, ICoreWebView2Profile,
    ICoreWebView2Profile2, ICoreWebView2Profile3,
};
use webview2_com::{
    ClearBrowsingDataCompletedHandler, CoTaskMemPWSTR, CoreWebView2EnvironmentOptions,
    CreateCoreWebView2EnvironmentCompletedHandler,
};
use windows::core::{HSTRING, Interface, PCWSTR, PWSTR};

type Waiting<T> = RefCell<Vec<Box<dyn FnOnce(&T)>>>;

#[derive(Clone)]
pub struct WebContext(Rc<Shared>);

struct Shared {
    /// The folder and the arguments to start the engine with. It starts with the first page,
    /// because it only learns then which languages sites should answer in.
    start: Cell<Option<(PathBuf, String)>>,
    engine: OnceCell<ICoreWebView2Environment>,
    for_engine: Waiting<ICoreWebView2Environment>,
    /// Every page brings the same one, which it takes away again when it is closed.
    profiles: RefCell<Vec<(Protocol, ICoreWebView2Profile)>>,
    for_profile: Waiting<ICoreWebView2Profile>,
    private: Option<Private>,
    downloads: Hooks<dyn Fn(&WebContext, &Download)>,
    /// Separated by commas, the first one is wanted most.
    languages: RefCell<String>,
    /// Chosen when the engine was running already, so that pages have to be told.
    later_languages: RefCell<String>,
    is_dark: Cell<bool>,
    /// To be told when something changes that every page is told.
    for_wishes: Hooks<dyn Fn()>,
    prevents_tracking: Cell<bool>,
    /// Sites whose media may start by itself with sound.
    playing: RefCell<HashSet<String>>,
    /// Hosts and the certificates they may have in spite of everything.
    trusted: RefCell<HashSet<(String, TlsCertificate)>>,
}

/// The folder of a private window, which is gone after it.
struct Private {
    folder: PathBuf,
    lock: Option<File>,
}

/// A certificate as text (PEM).
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct TlsCertificate(pub(super) String);

impl WebContext {
    /// Prepares the engine. It starts with the first page and answers some time later.
    pub(super) fn new(folder: &Path, arguments: String, is_private: bool) -> Result<Self> {
        let private = is_private.then(|| Private {
            folder: folder.to_owned(),
            // Nobody else may even remove it, which tells that the folder is in use.
            lock: File::options()
                .write(true)
                .create(true)
                .truncate(false)
                .share_mode(0)
                .open(folder.join("lock"))
                .ok(),
        });
        let mut version = PWSTR::null();
        com!(GetAvailableCoreWebView2BrowserVersionString(
            PCWSTR::null(),
            &mut version
        ))
        .context(
            "Windows has no web engine for Browai (WebView2). Windows 11 brings it along; for \
             Windows 10 it is at https://go.microsoft.com/fwlink/p/?LinkId=2124703",
        )?;
        // Taking the text over also frees it.
        drop(CoTaskMemPWSTR::from(version));
        Ok(Self(Rc::new(Shared {
            start: Cell::new(Some((folder.to_owned(), arguments))),
            engine: OnceCell::new(),
            for_engine: RefCell::default(),
            profiles: RefCell::default(),
            for_profile: RefCell::default(),
            private,
            downloads: Hooks::default(),
            languages: RefCell::default(),
            later_languages: RefCell::default(),
            is_dark: Cell::default(),
            for_wishes: Hooks::default(),
            prevents_tracking: Cell::default(),
            playing: RefCell::default(),
            trusted: RefCell::default(),
        })))
    }

    fn start(&self, folder: &Path, mut arguments: String) -> windows::core::Result<()> {
        let languages = self.0.languages.borrow();
        if !languages.is_empty() {
            arguments.push_str(&format!(" --accept-lang={languages}"));
        }
        let options = CoreWebView2EnvironmentOptions::default();
        com!(options.set_additional_browser_arguments(arguments));
        // The sign-in of the person at Windows is not for sites.
        com!(options.set_allow_single_sign_on_using_os_primary_account(false));
        // What goes wrong is not told to Microsoft either.
        com!(options.set_is_custom_crash_reporting_enabled(true));
        let options = ICoreWebView2EnvironmentOptions::from(options);
        let owner = Rc::downgrade(&self.0);
        let ready =
            CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |code, engine| {
                match (code, engine) {
                    (Ok(()), Some(engine)) => ready(&owner, engine),
                    (code, _) => eprintln!("browai: the web engine did not start: {code:?}"),
                }
                Ok(())
            }));
        let folder = HSTRING::from(folder);
        com!(CreateCoreWebView2EnvironmentWithOptions(
            PCWSTR::null(),
            &folder,
            &options,
            &ready
        ))
    }

    pub(super) fn is_private(&self) -> bool {
        self.0.private.is_some()
    }

    pub(super) fn with_engine(&self, run: impl FnOnce(&ICoreWebView2Environment) + 'static) {
        match self.0.engine.get() {
            Some(engine) => run(engine),
            None => self.0.for_engine.borrow_mut().push(Box::new(run)),
        }
        if let Some((folder, arguments)) = self.0.start.take() {
            tried(self.start(&folder, arguments), "start");
        }
    }

    pub(super) fn engine(&self) -> Option<&ICoreWebView2Environment> {
        self.0.engine.get()
    }

    /// Does something with what all pages share. Without a page it waits for the next one.
    pub(super) fn with_profile(&self, run: impl FnOnce(&ICoreWebView2Profile) + 'static) {
        let mut profiles = self.0.profiles.borrow_mut();
        profiles.retain(|(page, _)| !page.is_closed());
        let profile = profiles.last().map(|(_, profile)| profile.clone());
        drop(profiles);
        match profile {
            Some(profile) => run(&profile),
            None => self.0.for_profile.borrow_mut().push(Box::new(run)),
        }
    }

    pub(super) fn meet_profile(&self, page: &Protocol, profile: ICoreWebView2Profile) {
        for run in self.0.for_profile.take() {
            run(&profile);
        }
        let mut profiles = self.0.profiles.borrow_mut();
        profiles.retain(|(page, _)| !page.is_closed());
        profiles.push((page.clone(), profile));
    }

    /// Notes whether media may play there. True when that is new.
    pub(super) fn changes_playing(&self, origin: &str, may: bool) -> bool {
        let mut playing = self.0.playing.borrow_mut();
        if may {
            playing.insert(origin.to_owned())
        } else {
            playing.remove(origin)
        }
    }

    pub(super) fn announce(&self, download: &Download) {
        for hook in self.0.downloads.all() {
            hook(self, download);
        }
    }

    pub fn connect_download_started(&self, hook: impl Fn(&Self, &Download) + 'static) {
        self.0.downloads.add(Rc::new(hook));
    }

    /// The first one is wanted most. The engine takes them when it starts, and pages later.
    pub fn set_preferred_languages(&self, languages: &[&str]) {
        // One with other signs would end up as an argument of its own.
        let is_name = |c: char| c.is_ascii_alphanumeric() || c == '-';
        let languages = languages.iter().copied();
        let languages: Vec<_> = languages.filter(|name| name.chars().all(is_name)).collect();
        let languages = languages.join(",");
        let has_started = self.0.engine.get().is_some();
        if has_started && *self.0.languages.borrow() != languages {
            self.0.later_languages.replace(languages.clone());
        }
        self.0.languages.replace(languages);
        self.tell_wishes();
    }

    pub(super) fn later_languages(&self) -> String {
        self.0.later_languages.borrow().clone()
    }

    pub(super) fn is_dark(&self) -> bool {
        self.0.is_dark.get()
    }

    fn tell_wishes(&self) {
        self.0.for_wishes.all().iter().for_each(|told| told());
    }

    /// For the languages and for light and dark.
    pub(super) fn connect_wishes(&self, told: impl Fn() + 'static) {
        self.0.for_wishes.add(Rc::new(told));
    }

    pub fn allow_tls_certificate_for_host(&self, certificate: &TlsCertificate, host: &str) {
        let known = (host.to_owned(), certificate.clone());
        self.0.trusted.borrow_mut().insert(known);
    }

    pub(super) fn trusts(&self, host: &str, certificate: &TlsCertificate) -> bool {
        let known = (host.to_owned(), certificate.clone());
        self.0.trusted.borrow().contains(&known)
    }

    // The engine checks the spelling with the dictionaries of Windows, in the languages set
    // there, and has no switch for it.
    pub fn set_spell_checking_languages(&self, _: &[&str]) {}

    pub fn set_spell_checking_enabled(&self, _: bool) {}

    pub fn spell_checking_languages(&self) -> Vec<glib::GString> {
        Vec::new()
    }

    pub fn website_data_manager(&self) -> Option<WebsiteDataManager> {
        Some(WebsiteDataManager(self.clone()))
    }
}

fn ready(owner: &Weak<Shared>, engine: ICoreWebView2Environment) {
    if let Some(shared) = owner.upgrade() {
        let engine = shared.engine.get_or_init(|| engine);
        for run in shared.for_engine.take() {
            run(engine);
        }
    }
}

impl Drop for Private {
    fn drop(&mut self) {
        drop(self.lock.take());
        // The engine may still hold it for a moment. Then the next private window does this.
        if std::fs::remove_dir_all(&self.folder).is_err() {
            let _ = std::fs::remove_file(self.folder.join("lock"));
        }
    }
}

pub struct WebsiteDataManager(WebContext);

pub struct WebsiteDataTypes;

impl WebsiteDataTypes {
    pub const ALL: Self = Self;
}

/// Lets pages find a dark or a light screen.
pub fn show_dark(context: &WebContext, dark: bool) {
    context.0.is_dark.set(dark);
    context.tell_wishes();
    // For what the engine shows of itself. Pages stay dark on a dark desktop whatever this says.
    let scheme = if dark {
        COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK
    } else {
        COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT
    };
    context.with_profile(move |profile| {
        let set = com!(profile.SetPreferredColorScheme(scheme));
        tried(set, "show pages in light or dark");
    });
}

impl WebsiteDataManager {
    pub fn is_itp_enabled(&self) -> bool {
        self.0.0.prevents_tracking.get()
    }

    /// Keeps sites from following the person to other sites.
    pub fn set_itp_enabled(&self, is_on: bool) {
        self.0.0.prevents_tracking.set(is_on);
        let level = if is_on {
            COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_BALANCED
        } else {
            COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_NONE
        };
        self.0.with_profile(move |profile| {
            let set = profile
                .cast::<ICoreWebView2Profile3>()
                .and_then(|profile| com!(profile.SetPreferredTrackingPreventionLevel(level)));
            tried(set, "change the protection from tracking");
        });
    }

    /// Forgets everything sites have kept here.
    pub fn clear(
        &self,
        _: WebsiteDataTypes,
        _: glib::TimeSpan,
        _: Option<&Cancellable>,
        done: impl FnOnce(Result<(), glib::Error>) + 'static,
    ) {
        self.0.with_profile(move |profile| {
            let (sender, receiver) = oneshot::channel();
            let told = RefCell::new(Some(sender));
            let cleared = ClearBrowsingDataCompletedHandler::create(Box::new(move |code| {
                if let Some(sender) = told.take() {
                    // Whoever asked may have stopped waiting.
                    let _ = sender.send(code);
                }
                Ok(())
            }));
            let asked = profile
                .cast::<ICoreWebView2Profile2>()
                .and_then(|profile| com!(profile.ClearBrowsingDataAll(&cleared)));
            glib::spawn_future_local(async move {
                let result = match asked {
                    Ok(()) => receiver.await.unwrap_or(Ok(())),
                    refused => refused,
                };
                done(result.map_err(|error| {
                    glib::Error::new(gtk::gio::IOErrorEnum::Failed, &error.message())
                }));
            });
        });
    }
}
