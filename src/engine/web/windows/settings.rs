//! How pages behave.

use super::calls::{text, tried};
use super::context::WebContext;
use super::protocol::{Protocol, Session};
use super::view::{Core, WebView, WebViewExt};
use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Settings2, ICoreWebView2Settings3, ICoreWebView2Settings4, ICoreWebView2Settings8,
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
    /// Pages run no scripts of their own.
    is_still: Cell<bool>,
    /// Pages find a finger instead of a mouse.
    is_touched: Cell<bool>,
    /// The scripts that take calls away.
    no_calls: Rc<RefCell<Vec<(Session, String)>>>,
}

/// How pages are to behave, before anything is set for their site.
pub fn new_settings() -> Settings {
    Settings::default()
}

/// Lets a page find a finger instead of a mouse, or the mouse again.
pub fn be_touched(view: &WebView, by_finger: bool) {
    if let Some(settings) = WebViewExt::settings(view) {
        settings.set_touched(by_finger);
    }
}

/// Every page is told by itself here. Returns whether they need a new process as well.
pub fn point_by_finger(_: bool) -> bool {
    false
}

impl Inside {
    fn quieten(&self, protocol: &Protocol, session: &Session) {
        let what = json!({"value": self.is_still.get()});
        drop(protocol.send(session, "Emulation.setScriptExecutionDisabled", &what));
    }

    fn touch(&self, protocol: &Protocol, session: &Session) {
        let what = json!({"enabled": self.is_touched.get(), "maxTouchPoints": 5});
        drop(protocol.send(session, "Emulation.setTouchEmulationEnabled", &what));
        // The bars of a phone lie over the page, and are only there while it moves. Those of
        // Windows would take a piece of its width away.
        let bars = json!({"hidden": self.is_touched.get()});
        drop(protocol.send(session, "Emulation.setScrollbarsHidden", &bars));
    }

    /// Tells sites languages that were chosen after the engine had started. They are only to
    /// be had together with the name.
    fn speak(&self, protocol: &Protocol, session: &Session, languages: &str) {
        if !languages.is_empty() {
            let agent = self.agent.borrow().clone();
            let agent = agent.unwrap_or_else(|| self.own_agent.borrow().clone());
            let what = json!({"userAgent": agent, "acceptLanguage": languages});
            drop(protocol.send(session, "Emulation.setUserAgentOverride", &what));
        }
    }
}

/// Lets a page find a dark or a light screen.
fn shade(protocol: &Protocol, session: &Session, is_dark: bool) {
    let scheme = if is_dark { "dark" } else { "light" };
    let what = json!({"features": [{"name": "prefers-color-scheme", "value": scheme}]});
    drop(protocol.send(session, "Emulation.setEmulatedMedia", &what));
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
    pub(super) fn begin(&self, core: &Core, context: &WebContext) -> Result<()> {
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
        // It would send the addresses the person visits to Microsoft.
        let checks = settings.cast::<ICoreWebView2Settings8>()?;
        com!(checks.SetIsReputationCheckingRequired(false))?;
        let named = settings.cast::<ICoreWebView2Settings2>()?;
        self.0
            .own_agent
            .replace(text(|agent| com!(named.UserAgent(agent))));
        self.forbid_calls(core);
        let (inside, wishes) = (Rc::downgrade(&self.0), context.clone());
        core.protocol.everywhere(move |protocol, session| {
            if let Some(inside) = inside.upgrade() {
                inside.speak(protocol, session, &wishes.later_languages());
                shade(protocol, session, wishes.is_dark());
                inside.quieten(protocol, session);
                if inside.is_touched.get() {
                    inside.touch(protocol, session);
                }
            }
        });
        let inside = Rc::downgrade(&self.0);
        context.connect_wishes(move || {
            if let Some(inside) = inside.upgrade() {
                Self(inside).tell_everywhere();
            }
        });
        Ok(())
    }

    /// What the browser wishes of all its pages.
    fn tell_everywhere(&self) {
        self.with_core(|settings, view, core| {
            if let Some(context) = view.engine_context() {
                let languages = context.later_languages();
                for session in core.protocol.sessions() {
                    settings.0.speak(&core.protocol, &session, &languages);
                    shade(&core.protocol, &session, context.is_dark());
                }
            }
        });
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
            settings.tell_everywhere();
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

    /// The switch of the engine itself only counts from some page on, which may be the next
    /// one or the one after it.
    pub fn set_enable_javascript_markup(&self, runs: bool) {
        if self.0.is_still.replace(!runs) == !runs {
            return;
        }
        self.with_core(|settings, _, core| {
            for session in core.protocol.sessions() {
                settings.0.quieten(&core.protocol, &session);
            }
        });
    }

    fn set_touched(&self, by_finger: bool) {
        if self.0.is_touched.replace(by_finger) == by_finger {
            return;
        }
        self.with_core(|settings, _, core| {
            for session in core.protocol.sessions() {
                settings.0.touch(&core.protocol, &session);
            }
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
