//! One live page: a web view, its frames, its network log and whatever it is asking.

use crate::browser::Browser;
use crate::frames::Frames;
use crate::input::{self, Button};
use crate::network::Network;
use crate::policy;
use crate::prompt::Prompt;
use crate::shell::cursor::Cursor;
use crate::timeline::Timeline;
use crate::vision::View;
use gtk::cairo::ImageSurface;
use gtk::glib::{self, prelude::*};
use gtk::prelude::*;
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};
use webkit2gtk::{
    DeviceInfoPermissionRequest, GeolocationPermissionRequest, LoadEvent, NavigationAction,
    NavigationPolicyDecision, NavigationPolicyDecisionExt, NavigationType,
    NotificationPermissionRequest, PermissionRequest, PermissionRequestExt, PolicyDecision,
    PolicyDecisionExt, PolicyDecisionType, ResponsePolicyDecision, ResponsePolicyDecisionExt,
    Settings, SettingsExt, SnapshotOptions, SnapshotRegion, URIRequestExt, URIResponseExt,
    UserMediaPermissionRequest, UserMediaPermissionRequestExt, WebContext, WebResourceExt, WebView,
    WebViewExt,
};

const FIRST_LOOK: Duration = Duration::from_millis(80);
/// A page that crashes twice within this time is left alone.
const CRASH_PAUSE: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(20);
const QUIET: Duration = Duration::from_millis(220);
const LOAD_LIMIT: Duration = Duration::from_secs(10);
const BUSY_LIMIT: Duration = Duration::from_millis(2500);

pub struct Page {
    pub view: WebView,
    pub frames: Rc<Frames>,
    pub network: Rc<Network>,
    pub timeline: Timeline,
    pub pointer: Cell<Option<(f64, f64)>>,
    /// The mouse button that is held down across actions.
    pub held: Cell<Option<Button>>,
    /// Shows the person what the AI's hand does.
    pub cursor: Rc<Cursor>,
    /// Used with a finger instead of a mouse.
    pub touch: Cell<bool>,
    /// What the last image showed, so positions in it can be mapped to the page.
    pub seen: Cell<Option<View>>,
    crashed: Cell<Option<Instant>>,
    prompt: RefCell<Option<Rc<Prompt>>>,
    notes: RefCell<Vec<String>>,
}

/// What a new page is created from.
pub enum Origin<'a> {
    Context(&'a WebContext),
    /// A page opened by another page shares its process and session.
    Opener(&'a Page),
}

impl Page {
    pub fn new(origin: &Origin<'_>, cursor: Rc<Cursor>, browser: &Weak<Browser>) -> Rc<Self> {
        let builder = WebView::builder().settings(&settings());
        let (view, frames) = match origin {
            Origin::Context(context) => {
                let (manager, frames) = Frames::install();
                let builder = builder.web_context(*context).user_content_manager(&manager);
                (builder.build(), frames)
            }
            // The engine keeps using the opener's script channel for such a page.
            Origin::Opener(opener) => {
                opener.frames.share();
                (
                    builder.related_view(&opener.view).build(),
                    opener.frames.clone(),
                )
            }
        };
        let page = Rc::new(Self {
            view,
            frames,
            network: Rc::default(),
            timeline: Timeline::default(),
            pointer: Cell::default(),
            held: Cell::default(),
            cursor,
            touch: Cell::default(),
            seen: Cell::default(),
            crashed: Cell::default(),
            prompt: RefCell::default(),
            notes: RefCell::default(),
        });
        page.connect_loading(browser);
        page.connect_policy(browser);
        page.connect_prompts(browser);
        page.connect_windows(browser);
        page.connect_display(browser);
        page.connect_guard(browser);
        page
    }

    pub fn note(&self, text: impl Into<String>) {
        let text = text.into();
        self.timeline.noted(&text);
        self.notes.borrow_mut().push(text);
    }

    pub fn take_notes(&self) -> Vec<String> {
        self.notes.take()
    }

    pub fn prompt(&self) -> Option<Rc<Prompt>> {
        self.prompt.borrow().clone()
    }

    pub fn clear_prompt(&self) {
        self.prompt.replace(None);
    }

    pub fn is_frozen(&self) -> bool {
        self.prompt
            .borrow()
            .as_ref()
            .is_some_and(|prompt| prompt.freezes_page())
    }

    pub fn address(&self) -> String {
        self.view.uri().unwrap_or_default().into()
    }

    pub fn title(&self) -> String {
        self.view.title().unwrap_or_default().into()
    }

    pub fn size(&self) -> (f64, f64) {
        (
            f64::from(self.view.allocated_width()),
            f64::from(self.view.allocated_height()),
        )
    }

    /// Waits until the page has loaded and stopped requesting things. Returns false when
    /// it was still loading at the limit.
    pub async fn settle(&self) -> bool {
        glib::timeout_future(FIRST_LOOK).await;
        let started = Instant::now();
        let mut idle_since = started;
        loop {
            if self.is_frozen() {
                return true;
            }
            let loading = self.view.is_loading();
            if loading {
                idle_since = Instant::now();
            } else if self.network.is_quiet(QUIET) || idle_since.elapsed() > BUSY_LIMIT {
                return true;
            }
            if started.elapsed() > LOAD_LIMIT {
                return !loading;
            }
            glib::timeout_future(POLL).await;
        }
    }

    pub async fn capture(&self) -> anyhow::Result<ImageSurface> {
        let snapshot = self
            .view
            .snapshot_future(SnapshotRegion::Visible, SnapshotOptions::NONE);
        let surface = glib::future_with_timeout(Duration::from_secs(10), snapshot)
            .await
            .map_err(|_| anyhow::anyhow!("the page did not draw in time"))??;
        ImageSurface::try_from(surface).map_err(|_| anyhow::anyhow!("unexpected kind of capture"))
    }

    fn connect_loading(self: &Rc<Self>, browser: &Weak<Browser>) {
        let (page, owner) = (Rc::downgrade(self), browser.clone());
        self.view.connect_load_changed(move |_, event| {
            let Some(page) = page.upgrade() else { return };
            match event {
                LoadEvent::Started => {
                    page.network.page_started();
                    page.clear_prompt();
                }
                LoadEvent::Committed => page.timeline.opened(&page.address()),
                LoadEvent::Finished => {
                    page.timeline.loaded();
                    page.remember_visit(&owner);
                }
                _ => {}
            }
        });
        let page = Rc::downgrade(self);
        self.view.connect_load_failed(move |_, _, address, error| {
            if let Some(page) = page.upgrade()
                                && !error.matches(webkit2gtk::NetworkError::Cancelled)
                // A video or sound opened directly loads in the engine's own player.
                && !error.matches(webkit2gtk::PluginError::WillHandleLoad)
                && !error.matches(webkit2gtk::PolicyError::FrameLoadInterruptedByPolicyChange)
            {
                page.note(format!("loading {address} failed: {}", error.message()));
            }
            false
        });
        let page = Rc::downgrade(self);
        self.view
            .connect_load_failed_with_tls_errors(move |_, address, certificate, problem| {
                let Some(page) = page.upgrade() else {
                    return false;
                };
                let host = address.split('/').nth(2).unwrap_or_default();
                page.ask(Prompt::Certificate {
                    address: address.to_owned(),
                    host: host.split(':').next().unwrap_or_default().to_owned(),
                    certificate: certificate.clone(),
                    problem: format!("{problem:?}"),
                });
                true
            });
        let (network, owner) = (self.network.clone(), browser.clone());
        self.view
            .connect_resource_load_started(move |_, resource, request| {
                let watched = owner
                    .upgrade()
                    .is_some_and(|browser| !browser.person_in_control());
                network.track(resource, request, watched);
            });
        let (page, owner) = (Rc::downgrade(self), browser.clone());
        self.view.connect_web_process_terminated(move |_, _| {
            if let Some(page) = page.upgrade() {
                page.recover(&owner);
            }
        });
    }

    /// Loads a crashed page again, unless it only just crashed before.
    fn recover(&self, browser: &Weak<Browser>) {
        let before = self.crashed.replace(Some(Instant::now()));
        let text = if before.is_some_and(|before| before.elapsed() < CRASH_PAUSE) {
            "The page crashed again. Reload it to try once more."
        } else {
            self.view.reload();
            "The page crashed and was loaded again; anything typed there is gone."
        };
        self.clear_prompt();
        self.note(text);
        if let Some(browser) = browser.upgrade() {
            browser.set_status(text);
        }
    }

    /// Adds the page to the history, unless it was an error or not from the web.
    fn remember_visit(&self, browser: &Weak<Browser>) {
        let address = self.address();
        let arrived = self.status().is_some_and(|status| status < 400);
        if let (true, Some(browser)) = (arrived && address.starts_with("http"), browser.upgrade()) {
            let person = browser.person_in_control();
            browser.library.visited(&address, &self.title(), person);
        }
    }

    /// The HTTP status the page itself was answered with.
    pub fn status(&self) -> Option<u32> {
        let response = self.view.main_resource()?.response()?;
        Some(response.status_code()).filter(|status| *status > 0)
    }

    /// Playing, loading or asking something.
    pub fn is_busy(&self) -> bool {
        self.view.is_playing_audio() || self.view.is_loading() || self.prompt().is_some()
    }

    /// Whether something was typed or chosen here that sleeping would lose. A page that
    /// does not answer counts as holding input.
    pub async fn holds_input(&self) -> bool {
        for frame in self.frames.every() {
            let edited = self
                .frames
                .call::<bool>(&frame.token, "edited", json!({}))
                .await;
            if edited.unwrap_or(true) {
                return true;
            }
        }
        false
    }

    /// Keeps the window's address bar, tab names and buttons current.
    fn connect_display(&self, browser: &Weak<Browser>) {
        let refresh = {
            let browser = browser.clone();
            move || {
                if let Some(browser) = browser.upgrade() {
                    browser.refresh();
                }
            }
        };
        let changed = refresh.clone();
        self.view.connect_title_notify(move |_| changed());
        let changed = refresh.clone();
        self.view.connect_favicon_notify(move |_| changed());
        let changed = refresh.clone();
        self.view
            .connect_is_playing_audio_notify(move |_| changed());
        let owner = browser.clone();
        self.view.connect_focus_in_event(move |view, _| {
            if let Some(browser) = owner.upgrade() {
                browser.view_focused(view);
            }
            glib::Propagation::Proceed
        });
        for (full, connect) in [
            (
                true,
                WebView::connect_enter_fullscreen as fn(&WebView, _) -> _,
            ),
            (false, WebView::connect_leave_fullscreen),
        ] {
            let owner = browser.clone();
            connect(
                &self.view,
                Box::new(move |_: &WebView| {
                    if let Some(browser) = owner.upgrade() {
                        browser.shell.fill_screen(full);
                    }
                    false
                }) as Box<dyn Fn(&WebView) -> bool>,
            );
        }
        let changed = refresh.clone();
        self.view.connect_uri_notify(move |_| changed());
        self.view.connect_is_loading_notify(move |_| refresh());
    }

    /// While the AI drives, the person's mouse and keys do not reach the page.
    fn connect_guard(&self, browser: &Weak<Browser>) {
        let owner = browser.clone();
        self.view.connect_event(move |_, event| {
            use gtk::gdk::EventType::{
                ButtonPress, ButtonRelease, KeyPress, KeyRelease, MotionNotify, Scroll, TouchBegin,
                TouchCancel, TouchEnd, TouchUpdate,
            };
            let is_input = matches!(
                event.event_type(),
                ButtonPress
                    | ButtonRelease
                    | KeyPress
                    | KeyRelease
                    | MotionNotify
                    | Scroll
                    | TouchBegin
                    | TouchCancel
                    | TouchEnd
                    | TouchUpdate
            );
            let ai_drives = owner
                .upgrade()
                .is_some_and(|browser| !browser.person_in_control());
            if is_input && ai_drives && !input::is_ours(event) {
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
    }

    fn connect_policy(self: &Rc<Self>, browser: &Weak<Browser>) {
        let (page, owner) = (Rc::downgrade(self), browser.clone());
        self.view.connect_decide_policy(move |_, decision, kind| {
            let Some(page) = page.upgrade() else {
                return false;
            };
            match kind {
                PolicyDecisionType::Response => download_if_not_shown(decision),
                _ => page.refuse_local_address(decision) || page.open_behind(decision, &owner),
            }
        });
    }

    /// A middle click or Ctrl and a click opens a link in a new tab behind this one.
    fn open_behind(self: &Rc<Self>, decision: &PolicyDecision, browser: &Weak<Browser>) -> bool {
        const MIDDLE: u32 = 2;
        let wanted = navigation(decision).filter(|action| {
            let ctrl = action.modifiers() & gtk::gdk::ModifierType::CONTROL_MASK.bits() != 0;
            action.navigation_type() == NavigationType::LinkClicked
                && (action.mouse_button() == MIDDLE || ctrl)
        });
        let Some(address) = wanted.and_then(|action| action.request()?.uri()) else {
            return false;
        };
        decision.ignore();
        let (page, browser) = (Rc::downgrade(self), browser.clone());
        // Not inside the engine's own callback, which may be in the middle of a tab change.
        glib::idle_add_local_once(move || {
            if let (Some(page), Some(browser)) = (page.upgrade(), browser.upgrade()) {
                let id = browser.open_behind(&address);
                page.note(format!("opened {address} in tab {id}, behind this one"));
            }
        });
        true
    }

    fn refuse_local_address(&self, decision: &PolicyDecision) -> bool {
        let address = navigation(decision)
            .and_then(|action| action.request())
            .and_then(|request| request.uri())
            .unwrap_or_default();
        let allowed = address.is_empty() || policy::page_may_open(&address);
        if !allowed {
            self.note(format!(
                "the page tried to open {address}, which this browser does not allow"
            ));
            decision.ignore();
        }
        !allowed
    }

    fn ask(&self, prompt: Prompt) {
        self.timeline
            .noted(&format!("asked: {}", prompt.question()));
        self.prompt.replace(Some(Rc::new(prompt)));
    }

    /// Prompts go to the AI while it has control and to the normal dialogs otherwise.
    fn connect_prompts(self: &Rc<Self>, browser: &Weak<Browser>) {
        let handler = {
            let (page, browser) = (Rc::downgrade(self), browser.clone());
            move |prompt: Prompt| {
                let person = browser
                    .upgrade()
                    .is_none_or(|browser| browser.person_in_control());
                match page.upgrade() {
                    Some(page) if !person => {
                        page.ask(prompt);
                        true
                    }
                    _ => false,
                }
            }
        };
        let ask = handler.clone();
        self.view
            .connect_script_dialog(move |_, dialog| ask(Prompt::Dialog(dialog.clone())));
        let ask = handler.clone();
        self.view
            .connect_run_file_chooser(move |_, request| ask(Prompt::Files(request.clone())));
        let ask = handler.clone();
        self.view
            .connect_authenticate(move |_, request| ask(Prompt::SignIn(request.clone())));
        let ask = handler.clone();
        self.view
            .connect_show_option_menu(move |_, menu, _, _| ask(Prompt::Options(menu.clone())));
        self.view.connect_permission_request(move |_, request| {
            let wants = permission_name(request);
            if !handler(Prompt::Permission {
                wants,
                request: request.clone(),
            }) {
                request.deny();
            }
            true
        });
    }

    fn connect_windows(self: &Rc<Self>, browser: &Weak<Browser>) {
        let (owner, opener) = (browser.clone(), Rc::downgrade(self));
        self.view.connect_create(move |_, _| {
            let page = owner
                .upgrade()?
                .open_tab(&Origin::Opener(&*opener.upgrade()?));
            Some(page.view.clone().upcast())
        });
        let owner = browser.clone();
        self.view.connect_close(move |view| {
            if let Some(browser) = owner.upgrade() {
                browser.close_view(view);
            }
        });
        let owner = browser.clone();
        self.view.connect_context_menu(move |_, _, _, _| {
            owner
                .upgrade()
                .is_some_and(|browser| !browser.person_in_control())
        });
    }
}

fn navigation(decision: &PolicyDecision) -> Option<NavigationAction> {
    decision
        .downcast_ref::<NavigationPolicyDecision>()?
        .navigation_action()
}

fn download_if_not_shown(decision: &PolicyDecision) -> bool {
    let is_file = decision
        .downcast_ref::<ResponsePolicyDecision>()
        .is_some_and(|response| !response.is_mime_type_supported());
    if is_file {
        decision.download();
    }
    is_file
}

fn permission_name(request: &PermissionRequest) -> String {
    if request.is::<GeolocationPermissionRequest>() {
        "to know your location".into()
    } else if request.is::<NotificationPermissionRequest>() {
        "to show notifications".into()
    } else if request.is::<DeviceInfoPermissionRequest>() {
        "to list cameras and microphones".into()
    } else if let Some(media) = request.downcast_ref::<UserMediaPermissionRequest>() {
        if media.is_for_video_device() {
            "to use the camera"
        } else {
            "to use the microphone"
        }
        .into()
    } else {
        format!("a permission ({})", request.type_().name())
    }
}

fn settings() -> Settings {
    let settings = Settings::new();
    // Pages kept for the back button cost memory and would answer with stale content.
    settings.set_enable_page_cache(false);
    settings.set_enable_write_console_messages_to_stdout(true);
    settings.set_enable_smooth_scrolling(false);
    settings.set_enable_media_stream(true);
    settings.set_javascript_can_access_clipboard(true);

    settings
}
