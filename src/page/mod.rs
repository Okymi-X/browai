//! One live page: a web view, its frames, its network log and whatever it is asking.

pub mod frames;
pub mod network;
pub mod prompt;
pub mod pulse;

use crate::browser::Browser;
use crate::browser::signing::Signing;
use crate::control::input::{self, Button};
use crate::settings::config::Config;
use crate::settings::options::{Autoplay, PageOptions};
use crate::settings::policy;
use crate::shell::driving::cursor::Cursor;
use frames::{Frames, News};
use network::Network;
use prompt::Prompt;
use pulse::Pulse;

use crate::devtools::camera::Camera;
use crate::engine::web::{
    self, AutoplayPolicy, BackForwardListExt, BackForwardListItemExt, Filter, FirstScript,
    LoadEvent, NavigationAction, NavigationPolicyDecision, NavigationPolicyDecisionExt,
    NavigationType, PermissionRequest, PermissionRequestExt, PolicyDecision, PolicyDecisionExt,
    PolicyDecisionType, ResponsePolicyDecision, ResponsePolicyDecisionExt, SettingsExt,
    SnapshotOptions, SnapshotRegion, URIRequestExt, URIResponseExt, UserContentInjectedFrames,
    UserContentManagerExt, UserStyleLevel, UserStyleSheet, WebContext, WebResourceExt, WebView,
    WebViewExt, WebsitePolicies, Wish,
};
use crate::sight::timeline::Timeline;
use crate::sight::vision::View;
use gtk::cairo::ImageSurface;
use gtk::gio;
use gtk::glib::{self, prelude::*};
use gtk::prelude::*;
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

/// Where a view is that shows nothing.
const NOWHERE: &str = "about:blank";
const FIRST_LOOK: Duration = Duration::from_millis(80);
/// A page that crashes twice within this time is left alone.
const CRASH_PAUSE: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(20);
/// So often a page that is still loading is asked for a sign of life.
const NUDGE: Duration = Duration::from_millis(1500);
const QUIET: Duration = Duration::from_millis(220);
const LOAD_LIMIT: Duration = Duration::from_secs(10);
/// How long a site gets to answer at all. Before that there is nothing to show.
const ANSWER_LIMIT: Duration = Duration::from_secs(25);
const BUSY_LIMIT: Duration = Duration::from_millis(2500);

#[derive(PartialEq)]
enum Awaited {
    Asked,
    Coming(String),
}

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
    options: RefCell<PageOptions>,
    simulated: RefCell<Option<Simulated>>,
    /// The AI may operate human checks on pages of this computer.
    pub owns_checks: bool,
    /// Calls go from computer to computer and would show the address that a proxy hides.
    is_proxied: bool,
    /// What is asked, the first in front.
    prompts: RefCell<VecDeque<Rc<Prompt>>>,
    notes: RefCell<Vec<String>>,
    /// Where the browser has sent this page, until something arrives.
    goal: RefCell<String>,
    /// The page did not want to be left, and whoever drives stayed.
    stays: Cell<bool>,
    /// What was asked for and has no answer yet: first as it was given, and from when the
    /// engine sets out for it, as the engine names it.
    awaited: RefCell<Option<Awaited>>,
    /// What was last asked for did not come: the page before it went somewhere by itself at
    /// that moment, or the connection was dropped.
    missed: Cell<bool>,
    /// The person has asked to close the tab.
    closes: Cell<bool>,
    pub signing: Signing,
    pulse: Pulse,
    /// The size on the screen, and since when it has it.
    sized: Cell<((i32, i32), Instant)>,
    /// Says that the last address did not open, and why.
    failure: RefCell<Option<String>>,
}

/// A camera that is none, and the site it is for.
struct Simulated {
    camera: Rc<Camera>,
    origin: String,
    script: FirstScript,
}

/// What a new page is created from.
pub enum Origin<'a> {
    Context(&'a WebContext),
    /// A page opened by another page shares its process and session.
    Opener(&'a Page),
}

impl Page {
    pub fn new(
        origin: &Origin<'_>,
        cursor: Rc<Cursor>,
        browser: &Weak<Browser>,
        config: &Config,
    ) -> Rc<Self> {
        let builder = WebView::builder().settings(&web::new_settings());
        let (view, frames) = match *origin {
            Origin::Context(context) => {
                let (manager, frames) = Frames::install(config.profile_dir.is_some());
                let builder = builder.web_context(context).user_content_manager(&manager);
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
            options: RefCell::default(),
            simulated: RefCell::default(),
            owns_checks: config.own_checks,
            is_proxied: config.proxy.is_some(),
            prompts: RefCell::default(),
            notes: RefCell::default(),
            goal: RefCell::default(),
            stays: Cell::default(),
            awaited: RefCell::default(),
            missed: Cell::default(),
            closes: Cell::default(),
            signing: Signing::default(),
            pulse: Pulse::default(),
            sized: Cell::new(((0, 0), Instant::now())),
            failure: RefCell::default(),
        });
        page.connect_size();
        page.connect_silence(browser);
        page.connect_loading(browser);
        page.connect_policy(browser);
        page.connect_prompts(browser);
        page.connect_windows(browser);
        page.connect_display(browser);
        page.connect_guard(browser);
        page.connect_tools(browser);
        page.connect_news(browser);
        page
    }

    /// Tools for people who build the page.
    fn connect_tools(&self, browser: &Weak<Browser>) {
        let (owner, view) = (browser.clone(), self.view.clone());
        // The browser itself may still be in the making.
        glib::idle_add_local_once(move || {
            if let Some(browser) = owner.upgrade() {
                browser.shell.inspectors.serve(&view);
            }
        });
    }

    fn connect_news(&self, browser: &Weak<Browser>) {
        let (owner, frames) = (browser.clone(), Rc::downgrade(&self.frames));
        self.frames.on_news(move |token, news| {
            let Some((browser, frames)) = owner.upgrade().zip(frames.upgrade()) else {
                return;
            };
            match news {
                News::Errors => browser.refresh(),
                News::Silence => {
                    // Pages that opened each other share the channel, and this one may be closed.
                    let page = browser.current();
                    if let Some(page) = page.filter(|page| Rc::ptr_eq(&page.frames, &frames)) {
                        page.doubt(&owner, frames::TIMEOUT);
                    }
                }
                news => browser.told(&frames, token, news),
            }
        });
    }

    /// The engine notices as well when a page takes no input.
    fn connect_silence(self: &Rc<Self>, browser: &Weak<Browser>) {
        let (page, owner) = (Rc::downgrade(self), browser.clone());
        web::on_silence(&self.view, move |silent| {
            if let Some(page) = page.upgrade() {
                page.doubt(&owner, silent);
            }
        });
    }

    /// Puts on the options of a site. Returns false when nothing is different.
    pub fn wear(&self, options: PageOptions) -> bool {
        if *self.options.borrow() == options {
            return false;
        }

        if let Some(settings) = WebViewExt::settings(&self.view) {
            settings.set_minimum_font_size(options.minimum_font.unwrap_or(0));
            settings.set_auto_load_images(options.images.unwrap_or(true));
            settings.set_enable_javascript_markup(options.javascript.unwrap_or(true));
            settings.set_enable_webrtc(options.calls == Some(true) && !self.is_proxied);
        }
        if let Some(manager) = self.view.user_content_manager() {
            manager.remove_all_style_sheets();
            if let Some(style) = options.style.as_deref().filter(|style| !style.is_empty()) {
                manager.add_style_sheet(&UserStyleSheet::new(
                    style,
                    UserContentInjectedFrames::AllFrames,
                    UserStyleLevel::Author,
                    &[],
                    &[],
                ));
            }
        }
        self.options.replace(options);
        true
    }

    /// Gives the site at this origin another camera than the real one, or that one again.
    pub fn simulate(&self, camera: Option<(Rc<Camera>, String)>) {
        let mut simulated = self.simulated.borrow_mut();
        let is_same = match (&*simulated, &camera) {
            (Some(old), Some((camera, origin))) => {
                Rc::ptr_eq(&old.camera, camera) && old.origin == *origin
            }
            (None, None) => true,
            _ => false,
        };
        if is_same {
            return;
        }
        if let Some(old) = simulated.take() {
            old.script.take(&self.view);
        }
        *simulated = camera.map(|(camera, origin)| Simulated {
            script: FirstScript::give(&self.view, &camera.script(&origin)),
            camera,
            origin,
        });
    }

    /// Tells sites what kind of browser this is; empty is the normal way.
    pub fn identify(&self, agent: &str) {
        if let Some(settings) = WebViewExt::settings(&self.view) {
            settings.set_user_agent((!agent.is_empty()).then_some(agent));
        }
    }

    pub fn block(&self, filter: Option<&Filter>) {
        if let Some(manager) = self.view.user_content_manager() {
            web::set_filter(&manager, filter);
        }
    }

    pub fn note(&self, text: impl Into<String>) {
        let text = text.into();
        self.timeline.noted(&text);
        self.notes.borrow_mut().push(text);
    }

    pub fn take_notes(&self) -> Vec<String> {
        self.notes.take()
    }

    /// The question to answer first.
    pub fn prompt(&self) -> Option<Rc<Prompt>> {
        self.prompts.borrow().front().cloned()
    }

    /// The first question has its answer; the next one is up.
    pub fn next_prompt(&self) {
        self.prompts.borrow_mut().pop_front();
    }

    /// The page that asked is gone. The engine takes that as a no.
    fn clear_prompts(&self) {
        // What the browser itself asks outlives the page it is about.
        self.withdraw(|prompt| !matches!(prompt, Prompt::Keep(_)));
    }

    /// Takes questions away that nobody needs to answer any more.
    pub fn withdraw(&self, is_over: impl Fn(&Prompt) -> bool) {
        self.prompts.borrow_mut().retain(|prompt| !is_over(prompt));
    }

    pub fn is_frozen(&self) -> bool {
        self.prompt().is_some_and(|prompt| prompt.freezes_page())
    }

    /// Loads an address the person or the AI has given.
    pub fn visit(&self, address: &str) {
        self.missed.set(false);
        self.awaited.replace(Some(Awaited::Asked));
        self.goal.replace(policy::without_sign_in(address));
        self.view.load_uri(address);
    }

    /// Notes the address by which the engine knows what was asked for.
    fn set_out(&self, is_start: bool) {
        let mut awaited = self.awaited.borrow_mut();
        let is_ours = match *awaited {
            Some(Awaited::Asked) => is_start,
            Some(Awaited::Coming(_)) => !is_start,
            None => false,
        };
        if is_ours {
            awaited.replace(Awaited::Coming(self.coming_address()));
        }
    }

    /// Waits until the site asked for last answers, or until it is clear that it will not.
    pub async fn answered(&self) {
        let started = Instant::now();
        let mut nudged = started;
        while started.elapsed() < ANSWER_LIMIT {
            glib::timeout_future(FIRST_LOOK).await;
            if self.awaited.borrow().is_none() || !self.is_loading() || self.is_frozen() {
                return;
            }
            // A page that hangs keeps the next one from arriving.
            if nudged.elapsed() > NUDGE {
                self.nudge().await;
                nudged = Instant::now();
            }
        }
    }

    /// Whether the address asked for last was given up without an answer. Only true once.
    pub fn take_missed(&self) -> bool {
        self.missed.take()
    }

    /// What was asked for last did not open, and why. Whoever takes it tells it.
    pub fn take_failure(&self) -> Option<String> {
        let failure = self.failure.take()?;
        self.notes.borrow_mut().retain(|told| *told != failure);
        Some(failure)
    }

    fn did_not_open(&self, address: &str, why: &str) {
        let failure = format!("{address} did not open: {why}");
        self.failure.replace(Some(failure.clone()));
        self.note(failure);
    }

    /// Nothing comes after all, as the page was not to be left.
    pub fn stay(&self) {
        self.goal.take();
        self.awaited.take();
        self.stays.set(true);
    }

    /// Whether something is on its way. The engine goes on saying so when it was told to stay.
    pub fn is_loading(&self) -> bool {
        (self.view.is_loading() && !self.stays.get()) || self.is_moving()
    }

    /// Closes the page unless it asks whether to leave it and the person stays. The engine
    /// does not wait for a page that hangs.
    pub fn close(&self) {
        self.closes.set(true);
        self.view.try_close();
    }

    /// The address of the page that is shown.
    pub fn address(&self) -> String {
        shown_address(&self.view)
    }

    /// What lists and the address field say: where the browser has sent the page, and once
    /// something has arrived, where it is.
    pub fn place(&self) -> String {
        let goal = self.goal.borrow().clone();
        if goal.is_empty() {
            self.address()
        } else {
            goal
        }
    }

    /// The address the engine is working on. It may not have arrived yet.
    pub fn coming_address(&self) -> String {
        policy::without_sign_in(&self.view.uri().unwrap_or_default())
    }

    pub fn title(&self) -> String {
        self.view.title().unwrap_or_default().into()
    }

    /// The zoom that is set for this page. The window decides how much of it there is room for.
    pub fn zoom(&self) -> f64 {
        self.options.borrow().zoom.unwrap_or(1.0)
    }

    /// The size on the screen, in points. The engine takes a part of one for a whole one.
    pub fn size(&self) -> (f64, f64) {
        let points = |pixels: i32| (f64::from(pixels) / web::scale()).ceil();
        (
            points(self.view.allocated_width()),
            points(self.view.allocated_height()),
        )
    }

    /// The size in the pixels the page itself counts in.
    pub fn own_size(&self) -> (i32, i32) {
        let ((width, height), zoom) = (self.size(), self.view.zoom_level());
        ((width / zoom) as i32, (height / zoom) as i32)
    }

    /// Waits until the page has loaded and stopped requesting things. Returns false when
    /// it was still loading at the limit.
    pub async fn settle(&self) -> bool {
        glib::timeout_future(FIRST_LOOK).await;
        let started = Instant::now();
        let (mut idle_since, mut nudged) = (started, started);
        loop {
            if self.is_frozen() {
                return true;
            }
            let loading = self.is_loading();
            if loading && nudged.elapsed() > NUDGE {
                self.nudge().await;
                nudged = Instant::now();
            }
            if loading {
                idle_since = Instant::now();
            } else if self.sized.get().1.elapsed() < QUIET {
                // A window that is only just opening still finds its size.
            } else if self.network.is_quiet(QUIET, BUSY_LIMIT) || idle_since.elapsed() > BUSY_LIMIT
            {
                return true;
            }
            if started.elapsed() > LOAD_LIMIT {
                return !loading;
            }
            glib::timeout_future(POLL).await;
        }
    }

    pub async fn capture(&self) -> anyhow::Result<ImageSurface> {
        self.snapshot(SnapshotRegion::Visible).await
    }

    /// Like `capture`, with what is above and below the part in sight.
    pub async fn capture_whole(&self) -> anyhow::Result<ImageSurface> {
        self.snapshot(SnapshotRegion::FullDocument).await
    }

    async fn snapshot(&self, region: SnapshotRegion) -> anyhow::Result<ImageSurface> {
        let snapshot = self.view.snapshot_future(region, SnapshotOptions::NONE);
        let surface = glib::future_with_timeout(Duration::from_secs(10), snapshot)
            .await
            .map_err(|_| anyhow::anyhow!("the page did not draw in time"))??;
        ImageSurface::try_from(surface).map_err(|_| anyhow::anyhow!("unexpected kind of capture"))
    }

    fn connect_size(self: &Rc<Self>) {
        let page = Rc::downgrade(self);
        self.view.connect_size_allocate(move |_, area| {
            let size = (area.width(), area.height());
            if let Some(page) = page.upgrade().filter(|page| page.sized.get().0 != size) {
                page.sized.set((size, Instant::now()));
            }
        });
    }

    fn connect_loading(self: &Rc<Self>, browser: &Weak<Browser>) {
        let (page, owner) = (Rc::downgrade(self), browser.clone());
        self.view.connect_load_changed(move |_, event| {
            let Some(page) = page.upgrade() else { return };
            match event {
                LoadEvent::Started => {
                    page.network.page_started();
                    page.stays.set(false);
                    page.set_out(true);
                    page.move_on(page.awaited.borrow().is_some());
                    page.clear_prompts();
                    refresh(&owner);
                }
                LoadEvent::Redirected => page.set_out(false),
                LoadEvent::Committed => {
                    let awaited = page.awaited.take();
                    page.pulse.renew();
                    // The page before it could still ask while this one was coming.
                    page.clear_prompts();
                    page.signing.page_left();
                    let address = page.coming_address();
                    // WebKitGTK before 2.54 shows an empty page for ports it refuses, and
                    // does not say that anything failed.
                    if let Some(Awaited::Coming(wanted)) = awaited
                        && address == NOWHERE
                        && wanted != NOWHERE
                    {
                        page.did_not_open(&wanted, "the web engine refuses this address");
                    }
                    page.goal.take();
                    page.timeline.opened(&address);
                    dress(&owner, &page, &address);
                }
                LoadEvent::Finished => {
                    // What did not arrive leaves the page before it, with what that needs.
                    dress(&owner, &page, &page.address());
                    page.network.page_finished();
                    page.timeline.loaded();
                    page.remember_visit(&owner);
                    if let Some(browser) = owner.upgrade() {
                        browser.recall_names(&page);
                    }
                }
                _ => {}
            }
        });
        let page = Rc::downgrade(self);
        // Also after a jump within the page, which loads nothing.
        self.view.connect_is_loading_notify(move |view| {
            if let Some(page) = page.upgrade().filter(|_| !view.is_loading()) {
                page.goal.take();
                page.stays.set(false);
            }
        });
        let page = Rc::downgrade(self);
        let owner = browser.clone();
        self.view.connect_load_failed(move |_, _, address, error| {
            let pair = page.upgrade().zip(owner.upgrade());
            pair.is_some_and(|(page, browser)| page.load_failed(&browser, address, error))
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

    /// Notes why a load ended early. True when a question about it is asked instead.
    fn load_failed(&self, browser: &Rc<Browser>, address: &str, error: &glib::Error) -> bool {
        if self.is_moving() {
            return true;
        }
        if error.matches(gio::IOErrorEnum::Cancelled)
            && let Some(prompt) = browser.doubted(address)
        {
            self.ask(prompt, browser);
            return true;
        }
        let was_dropped = error.matches(web::NetworkError::Cancelled)
            || error.matches(gio::IOErrorEnum::Cancelled);
        // Loading of the page before it also ends like this, when the next one is asked for.
        let address = policy::without_sign_in(address);
        let was_awaited = Some(Awaited::Coming(address.clone()));
        let is_awaited = *self.awaited.borrow() == was_awaited;
        let is_missed = is_awaited && was_dropped;
        if is_awaited {
            self.awaited.take();
            self.missed.set(is_missed);
        }
        // Whoever asked for the page tries again and tells about it.
        if !is_missed
            && !error.matches(web::NetworkError::Cancelled)
            // A video or sound opened directly loads in the engine's own player.
            && !error.matches(web::PluginError::WillHandleLoad)
            && !error.matches(web::PolicyError::FrameLoadInterruptedByPolicyChange)
        {
            self.did_not_open(&address, error.message());
        }
        false
    }

    /// Loads a crashed page again, unless it only just crashed before.
    fn recover(&self, browser: &Weak<Browser>) {
        self.frames.forget();
        self.pulse.renew();
        if self.pulse.take_ended() {
            return;
        }
        let before = self.crashed.replace(Some(Instant::now()));
        let text = if before.is_some_and(|before| before.elapsed() < CRASH_PAUSE) {
            "The page crashed again. Reload it to try once more."
        } else {
            self.view.reload();
            "The page crashed and was loaded again; anything typed there is gone."
        };
        self.clear_prompts();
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

    /// Whether this page is only a check of Cloudflare in front of the real one. Cloudflare
    /// says so in the answer, for programs that have to know.
    pub fn is_challenge(&self) -> bool {
        let response = self.view.main_resource().and_then(|main| main.response());
        let headers = response.and_then(|response| response.http_headers());
        headers.is_some_and(|headers| headers.one("cf-mitigated").as_deref() == Some("challenge"))
    }

    /// The HTTP status the page itself was answered with.
    pub fn status(&self) -> Option<u32> {
        let response = self.view.main_resource()?.response()?;
        Some(response.status_code()).filter(|status| *status > 0)
    }

    /// Playing, loading or asking something.
    pub fn is_busy(&self) -> bool {
        self.view.is_playing_audio() || self.is_loading() || self.prompt().is_some()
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
        for property in [
            "title",
            "favicon",
            "uri",
            "is-loading",
            "is-playing-audio",
            "camera-capture-state",
            "microphone-capture-state",
            "display-capture-state",
        ] {
            let owner = browser.clone();
            self.view
                .connect_notify_local(Some(property), move |_, _| refresh(&owner));
        }
        let owner = browser.clone();
        web::on_focus(&self.view, move |view| {
            if let Some(browser) = owner.upgrade() {
                browser.view_focused(view);
            }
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
    }

    /// While the AI drives, the person's mouse and keys do not reach the page.
    fn connect_guard(&self, browser: &Weak<Browser>) {
        let owner = browser.clone();
        web::on_shortcut(&self.view, move |state, key| {
            let browser = owner.upgrade();
            browser.is_some_and(|browser| browser.shell.key_in_page(&browser, state, key))
        });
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
            let Some(browser) = owner.upgrade() else {
                return glib::Propagation::Proceed;
            };
            let ai_drives = !browser.person_in_control();
            if is_input && !ai_drives && event.event_type() != MotionNotify {
                browser.person_acts();
            }
            if is_input && ai_drives && !input::is_ours(event) {
                if matches!(event.event_type(), ButtonPress | KeyPress | TouchBegin) {
                    browser.shell.rail.remind(&browser);
                }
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
                PolicyDecisionType::Response => {
                    let is_download = download_if_not_shown(decision);
                    if let Some(address) = arrival(decision).filter(|_| !is_download) {
                        dress(&owner, &page, &address);
                    }
                    is_download
                }
                _ => {
                    page.refuse_local_address(decision)
                        || page.open_behind(decision, &owner)
                        || load_with_policies(decision, &owner)
                }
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
        let address = destination(decision).unwrap_or_default();
        let allowed = address.is_empty() || policy::page_may_open(&address);
        if !allowed {
            self.note(format!(
                "the page tried to open {address}, which this browser does not allow"
            ));
            decision.ignore();
        }
        !allowed
    }

    pub(crate) fn ask(&self, prompt: Prompt, browser: &Browser) {
        self.timeline
            .noted(&format!("asked: {}", prompt.question()));
        let is_last = prompt.is_about_leaving() && self.closes.take();
        let mut prompts = self.prompts.borrow_mut();
        if prompt.freezes_page() {
            // Nothing else can go on before this is answered.
            prompts.push_front(Rc::new(prompt));
        } else {
            prompts.push_back(Rc::new(prompt));
        }
        drop(prompts);
        if is_last {
            browser.show_page(self);
        }
        browser.refresh();
    }

    /// Questions go to whoever drives: to the AI as data, to the person as a card over the
    /// page. Only for files and lists of options the person has the usual ones.
    fn connect_prompts(self: &Rc<Self>, browser: &Weak<Browser>) {
        let handler = {
            let (page, browser) = (Rc::downgrade(self), browser.clone());
            move |prompt: Prompt| {
                let Some((page, browser)) = page.upgrade().zip(browser.upgrade()) else {
                    return false;
                };
                let is_usual = matches!(prompt, Prompt::Files(_) | Prompt::Options(_));
                if is_usual && browser.person_in_control() {
                    return false;
                }
                page.ask(prompt, &browser);
                true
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
        let (page, owner) = (Rc::downgrade(self), browser.clone());
        self.view
            .connect_load_failed_with_tls_errors(move |_, address, certificate, flaws| {
                let both = page.upgrade().zip(owner.upgrade());
                if let Some((page, browser)) = &both {
                    page.ask(browser.doubt(address, certificate, flaws), browser);
                }
                both.is_some()
            });
        let (page, owner) = (Rc::downgrade(self), browser.clone());
        self.view.connect_permission_request(move |_, request| {
            let Some((page, browser)) = page.upgrade().zip(owner.upgrade()) else {
                return false;
            };
            match page.decide(request, &browser) {
                Some(true) => request.allow(),
                Some(false) => request.deny(),
                None => return handler(Prompt::permission(request)),
            }
            true
        });
    }

    /// Whether to allow what a site asks for, if that needs no question.
    fn decide(&self, request: &PermissionRequest, browser: &Browser) -> Option<bool> {
        let is_person = browser.person_in_control();
        if matches!(web::wish(request), Wish::Pointer) {
            // Games hold the pointer. It is the person's, so the AI cannot give it away.
            if is_person {
                browser.set_status("Escape gives you the mouse pointer back");
            }
            return Some(is_person);
        }
        let Prompt::Permission { kinds, wants, .. } = Prompt::permission(request) else {
            return None;
        };
        let refuse = self.options.borrow().refuse.clone().unwrap_or_default();
        let is_refused = kinds.iter().any(|kind| refuse.contains(kind));
        is_refused.then(|| {
            self.note(format!("the site wanted {wants}; refused, as set"));
            false
        })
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

/// The address of what a view shows, as its history has it. The engine's own answer may be
/// the next address already, and a site that never arrives could lend out its name.
pub fn shown_address(view: &WebView) -> String {
    let list = view.back_forward_list();
    let here = list.and_then(|list| list.current_item()?.uri());
    policy::without_sign_in(&here.unwrap_or_default())
}

fn navigation(decision: &PolicyDecision) -> Option<NavigationAction> {
    decision
        .downcast_ref::<NavigationPolicyDecision>()?
        .navigation_action()
}

/// The address a page is about to be shown for, after all redirects.
fn arrival(decision: &PolicyDecision) -> Option<glib::GString> {
    let response = decision.downcast_ref::<ResponsePolicyDecision>()?;
    let is_page = response.is_main_frame_main_resource();
    response.request().filter(|_| is_page)?.uri()
}

fn refresh(browser: &Weak<Browser>) {
    if let Some(browser) = browser.upgrade() {
        browser.refresh();
    }
}

/// Puts on what is set for the site a page belongs to.
fn dress(browser: &Weak<Browser>, page: &Rc<Page>, address: &str) {
    if let Some(browser) = browser.upgrade() {
        browser.dress(page, address);
    }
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

/// Lets a page load with the rule its site has for videos that start by themselves. This
/// is asked before the page has the new address.
fn load_with_policies(decision: &PolicyDecision, browser: &Weak<Browser>) -> bool {
    let rule = destination(decision)
        .zip(browser.upgrade())
        .and_then(|(address, browser)| browser.options.at(&address).autoplay);
    let policy = match rule {
        Some(Autoplay::Allow) => AutoplayPolicy::Allow,
        Some(Autoplay::Muted) => AutoplayPolicy::AllowWithoutSound,
        Some(Autoplay::Never) => AutoplayPolicy::Deny,
        None => return false,
    };
    decision.use_with_policies(&WebsitePolicies::builder().autoplay(policy).build());
    true
}

fn destination(decision: &PolicyDecision) -> Option<glib::GString> {
    navigation(decision)?.request()?.uri()
}
