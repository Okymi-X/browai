//! How pages behave.

use super::calls::{text, tried};
use super::view::{Core, WebView};
use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Settings2, ICoreWebView2Settings3, ICoreWebView2Settings4,
};
use windows::core::{HSTRING, Interface, Result};

/// Calls are off unless the person allows them for a site; a page then does not find them.
const NO_CALLS: &str = "for (const name of ['RTCPeerConnection', 'webkitRTCPeerConnection', \
    'RTCDataChannel', 'RTCSessionDescription', 'RTCIceCandidate']) delete globalThis[name];";

#[derive(Clone, Default)]
pub struct Settings(Rc<Inside>);

#[derive(Default)]
struct Inside {
    view: glib::WeakRef<WebView>,
    agent: RefCell<Option<String>>,
    /// The name the engine gives itself.
    own_agent: RefCell<String>,
    calls: Cell<bool>,
    /// The scripts that take calls away.
    no_calls: Rc<RefCell<Vec<(super::protocol::Session, String)>>>,
}

/// How pages are to behave, before anything is set for their site.
pub fn new_settings() -> Settings {
    Settings::default()
}

impl Settings {
    pub(super) fn belong_to(&self, view: &WebView) {
        self.0.view.set(Some(view));
    }

    fn with_core(&self, run: impl FnOnce(&Self, &WebView, &Core) + 'static) {
        if let Some(view) = self.0.view.upgrade() {
            let settings = self.clone();
            view.with_core(move |view, core| run(&settings, view, core));
        }
    }

    /// Leaves out what the engine would show of itself, as the browser has its own.
    pub(super) fn begin(&self, core: &Core) -> Result<()> {
        let settings = com!(core.view.Settings())?;
        com!(settings.SetAreDefaultScriptDialogsEnabled(false))?;
        com!(settings.SetIsStatusBarEnabled(false))?;
        com!(settings.SetIsBuiltInErrorPageEnabled(false))?;
        com!(settings.SetIsZoomControlEnabled(false))?;
        com!(settings.SetAreHostObjectsAllowed(false))?;
        com!(settings.SetIsWebMessageEnabled(false))?;
        let keys = settings.cast::<ICoreWebView2Settings3>()?;
        com!(keys.SetAreBrowserAcceleratorKeysEnabled(false))?;
        let forms = settings.cast::<ICoreWebView2Settings4>()?;
        com!(forms.SetIsPasswordAutosaveEnabled(false))?;
        com!(forms.SetIsGeneralAutofillEnabled(false))?;
        let named = settings.cast::<ICoreWebView2Settings2>()?;
        self.0
            .own_agent
            .replace(text(|agent| com!(named.UserAgent(agent))));
        self.forbid_calls(core);
        Ok(())
    }

    pub fn set_user_agent(&self, agent: Option<&str>) {
        let agent = agent.map(str::to_owned);
        if self.0.agent.replace(agent.clone()) == agent {
            return;
        }
        self.with_core(move |settings, _, core| {
            let agent = agent.unwrap_or_else(|| settings.0.own_agent.borrow().clone());
            let set = com!(core.view.Settings())
                .and_then(|all| all.cast::<ICoreWebView2Settings2>())
                .and_then(|all| com!(all.SetUserAgent(&HSTRING::from(agent))));
            tried(set, "change its name");
        });
    }

    /// The engine only takes this when it starts, so the page is asked to.
    pub fn set_minimum_font_size(&self, size: u32) {
        self.with_core(move |_, _, core| {
            let what = json!({"fontSizes": {"standard": size.max(16), "fixed": size.max(13)}});
            core.protocol.tell("Page.setFontSizes", &what);
        });
    }

    pub fn set_auto_load_images(&self, loads: bool) {
        self.with_core(move |_, view, _| {
            if let Some(manager) = view.imp().manager.get() {
                manager.fence().refuse_pictures(!loads);
            }
        });
    }

    pub fn set_enable_javascript_markup(&self, runs: bool) {
        self.with_core(move |_, _, core| {
            let set = com!(core.view.Settings())
                .and_then(|settings| com!(settings.SetIsScriptEnabled(runs)));
            tried(set, "change whether scripts run");
        });
    }

    pub fn set_enable_webrtc(&self, is_on: bool) {
        if self.0.calls.replace(is_on) == is_on {
            return;
        }
        self.with_core(move |settings, _, core| {
            if !is_on {
                settings.forbid_calls(core);
                return;
            }
            for (session, script) in settings.0.no_calls.take() {
                let method = "Page.removeScriptToEvaluateOnNewDocument";
                let what = json!({"identifier": script});
                drop(core.protocol.send(&session, method, &what));
            }
        });
    }

    fn forbid_calls(&self, core: &Core) {
        let known = self.0.no_calls.clone();
        let calls = Rc::downgrade(&self.0);
        core.protocol.everywhere(move |protocol, session| {
            if calls.upgrade().is_none_or(|inside| inside.calls.get()) {
                return;
            }
            let (protocol, session, known) = (protocol.clone(), session.clone(), known.clone());
            glib::spawn_future_local(async move {
                let method = "Page.addScriptToEvaluateOnNewDocument";
                let what = json!({"source": NO_CALLS, "runImmediately": true});
                let added = protocol.ask_in(&session, method, &what).await;
                if let Some(script) = added
                    .ok()
                    .and_then(|a| a["identifier"].as_str().map(str::to_owned))
                {
                    known.borrow_mut().push((session, script));
                }
            });
        });
    }
}

pub struct UserContentInjectedFrames;

impl UserContentInjectedFrames {
    #[allow(non_upper_case_globals)]
    pub const AllFrames: Self = Self;
}

pub struct UserStyleLevel;

impl UserStyleLevel {
    #[allow(non_upper_case_globals)]
    pub const Author: Self = Self;
}

pub struct UserStyleSheet(pub(super) String);

impl UserStyleSheet {
    pub fn new(
        style: &str,
        _: UserContentInjectedFrames,
        _: UserStyleLevel,
        _: &[&str],
        _: &[&str],
    ) -> Self {
        Self(style.to_owned())
    }
}
