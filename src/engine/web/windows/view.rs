//! A page in the window: a GTK widget with a window of its own, in which the engine draws.
//!
//! The engine starts and answers later, so what is asked of a page before is kept and done
//! as soon as it is there.

use super::asking::{AuthenticationRequest, FileChooserRequest, OptionMenu, ScriptDialog};
use super::calls::{Hooks, tried};
use super::channel::UserContentManager;
use super::context::{TlsCertificate, WebContext};
use super::finding::FindController;
use super::history::{self, Trail, WebViewSessionState};
use super::inspector::WebInspector;
use super::permission::PermissionRequest;
use super::policy::{PolicyDecision, PolicyDecisionType};
use super::protocol::Protocol;
use super::settings::Settings;
use super::traffic::{URIRequest, WebResource};
use super::{failing, input, keys, loading, over, picture, start};
use base64::Engine as _;
use base64::prelude::BASE64_STANDARD as BASE64;
use gtk::cairo::{ImageSurface, Surface};
use gtk::gio::TlsCertificateFlags;
use gtk::glib::{self, ParamSpec, ParamSpecBoolean, Propagation, Value};
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{cairo, gdk};
use serde_json::json;
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::sync::OnceLock;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC, ICoreWebView2, ICoreWebView2_8, ICoreWebView2_19,
    ICoreWebView2Controller,
};
use windows::Win32::Foundation::{HWND, RECT};
use windows::core::{HSTRING, Interface};

/// The engine at work on one page.
pub struct Core {
    pub controller: ICoreWebView2Controller,
    pub view: ICoreWebView2,
    pub protocol: Protocol,
}

type Waiting = RefCell<Vec<Box<dyn FnOnce(&WebView, &Core)>>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadEvent {
    Started,
    Redirected,
    Committed,
    Finished,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MediaCaptureState {
    #[default]
    None,
    Active,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotRegion {
    Visible,
    FullDocument,
}

pub struct SnapshotOptions;

impl SnapshotOptions {
    pub const NONE: Self = Self;
}

/// Everyone who wants to know what happens to a page.
#[derive(Default)]
pub struct Told {
    pub load_changed: Hooks<dyn Fn(&WebView, LoadEvent)>,
    pub load_failed: Hooks<dyn Fn(&WebView, LoadEvent, &str, &glib::Error) -> bool>,
    pub tls_failed: Hooks<dyn Fn(&WebView, &str, &TlsCertificate, TlsCertificateFlags) -> bool>,
    pub resource: Hooks<dyn Fn(&WebView, &WebResource, &URIRequest)>,
    pub crashed: Hooks<dyn Fn(&WebView, ())>,
    pub silent: Hooks<dyn Fn(&WebView, ())>,
    pub decide: Hooks<dyn Fn(&WebView, &PolicyDecision, PolicyDecisionType) -> bool>,
    pub dialog: Hooks<dyn Fn(&WebView, &ScriptDialog) -> bool>,
    pub files: Hooks<dyn Fn(&WebView, &FileChooserRequest) -> bool>,
    pub sign_in: Hooks<dyn Fn(&WebView, &AuthenticationRequest) -> bool>,
    pub options: Hooks<dyn Fn(&WebView, &OptionMenu, (), ()) -> bool>,
    pub permission: Hooks<dyn Fn(&WebView, &PermissionRequest) -> bool>,
    pub create: Hooks<dyn Fn(&WebView, ()) -> Option<gtk::Widget>>,
    pub close: Hooks<dyn Fn(&WebView)>,
    pub menu: Hooks<dyn Fn(&WebView, (), (), ()) -> bool>,
    pub enter_full: Hooks<dyn Fn(&WebView) -> bool>,
    pub leave_full: Hooks<dyn Fn(&WebView) -> bool>,
    pub focus: Hooks<dyn Fn(&WebView)>,
    pub key: Hooks<dyn Fn(gdk::ModifierType, &str) -> bool>,
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct WebView {
        pub core: OnceCell<Core>,
        pub waiting: Waiting,
        /// Something covers all of it, and this is how it looked before that.
        pub is_back: Cell<bool>,
        pub still: RefCell<Option<Surface>>,
        /// The process of the page is on its way out, and what is asked of the page waits.
        pub is_ending: Cell<bool>,
        pub context: OnceCell<WebContext>,
        pub manager: OnceCell<UserContentManager>,
        pub settings: OnceCell<Settings>,
        pub told: Told,
        /// Where the engine is going, and where it is.
        pub uri: RefCell<String>,
        pub shown: RefCell<String>,
        pub title: RefCell<String>,
        pub icon: RefCell<Option<Surface>>,
        pub main: RefCell<Option<WebResource>>,
        pub is_loading: Cell<bool>,
        pub is_playing: Cell<bool>,
        pub is_muted: Cell<bool>,
        pub camera: Cell<MediaCaptureState>,
        pub microphone: Cell<MediaCaptureState>,
        pub screen: Cell<MediaCaptureState>,
        pub zoom: Cell<f64>,
        pub loading: loading::State,
        pub trail: Trail,
        pub hand: input::Hand,
        pub inspector: OnceCell<WebInspector>,
        pub neighbours: keys::Neighbours,
        /// The person looks for words in it.
        pub is_searched: Cell<bool>,
        /// Closed for good.
        pub is_over: Cell<bool>,
        /// The person's mouse and keys do not reach the page, as the AI drives it.
        pub is_alone: Rc<Cell<bool>>,
        /// The engine told that it has the keyboard, so it is not to be given it again.
        pub is_told: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for WebView {
        const NAME: &'static str = "BrowaiWebView";
        type Type = super::WebView;
        type ParentType = gtk::DrawingArea;
    }

    impl ObjectImpl for WebView {
        fn properties() -> &'static [ParamSpec] {
            static ALL: OnceLock<Vec<ParamSpec>> = OnceLock::new();
            // Only there to be told about. What they are is asked with the calls below.
            ALL.get_or_init(|| {
                let one = |name: &&str| ParamSpecBoolean::builder(name).read_only().build();
                PROPERTIES.iter().map(one).collect()
            })
        }

        fn property(&self, _: usize, _: &ParamSpec) -> Value {
            true.to_value()
        }

        fn constructed(&self) {
            self.parent_constructed();
            self.zoom.set(1.0);
            let view = self.obj();
            view.set_can_focus(true);
            view.add_events(input::EVENTS);
        }

        fn dispose(&self) {
            self.obj().end();
        }
    }

    impl WidgetImpl for WebView {
        fn realize(&self) {
            self.parent_realize();
            let view = self.obj();
            if let Some(window) = view.window() {
                // Refused in a hidden browser, whose pages stay out of sight.
                window.ensure_native();
            }
            view.place();
        }

        fn unrealize(&self) {
            // The window of the widget goes, and would take the page with it.
            if let Some(core) = self.core.get() {
                tried(
                    com!(core.controller.SetParentWindow(aside())),
                    "move a page",
                );
            }
            self.parent_unrealize();
        }

        fn map(&self) {
            self.parent_map();
            self.obj().show_core(true);
            over::watch(&self.obj());
        }

        fn unmap(&self) {
            self.obj().show_core(false);
            self.parent_unmap();
        }

        fn size_allocate(&self, area: &gtk::Allocation) {
            self.parent_size_allocate(area);
            self.obj().fill();
            over::changed();
        }

        fn hierarchy_changed(&self, before: Option<&gtk::Widget>) {
            self.parent_hierarchy_changed(before);
            self.neighbours.meet(&self.obj());
        }

        /// The window has the keyboard, and the page is its part that is to have it.
        fn focus_in_event(&self, event: &gdk::EventFocus) -> Propagation {
            self.give_keyboard();
            self.parent_focus_in_event(event)
        }

        fn grab_focus(&self) {
            self.parent_grab_focus();
            self.give_keyboard();
        }

        fn draw(&self, context: &cairo::Context) -> Propagation {
            over::draw_ground(&self.obj(), context);
            Propagation::Proceed
        }

        fn button_press_event(&self, event: &gdk::EventButton) -> Propagation {
            input::button(&self.obj(), event, true)
        }

        fn button_release_event(&self, event: &gdk::EventButton) -> Propagation {
            input::button(&self.obj(), event, false)
        }

        fn motion_notify_event(&self, event: &gdk::EventMotion) -> Propagation {
            input::motion(&self.obj(), event)
        }

        fn scroll_event(&self, event: &gdk::EventScroll) -> Propagation {
            input::wheel(&self.obj(), event)
        }

        fn touch_event(&self, event: &gdk::EventTouch) -> Propagation {
            input::touch(&self.obj(), event)
        }

        fn key_press_event(&self, event: &gdk::EventKey) -> Propagation {
            input::key(&self.obj(), event, true)
        }

        fn key_release_event(&self, event: &gdk::EventKey) -> Propagation {
            input::key(&self.obj(), event, false)
        }
    }

    impl DrawingAreaImpl for WebView {}

    impl WebView {
        fn give_keyboard(&self) {
            if self.is_told.get() || self.is_alone.get() {
                return;
            }
            self.obj().with_core(|_, core| {
                let moved = com!(
                    core.controller
                        .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC)
                );
                // Only a page that is in the window can have it.
                drop(moved);
            });
        }
    }
}

const PROPERTIES: [&str; 8] = [
    "title",
    "favicon",
    "uri",
    "is-loading",
    "is-playing-audio",
    "camera-capture-state",
    "microphone-capture-state",
    "display-capture-state",
];

glib::wrapper! {
    pub struct WebView(ObjectSubclass<imp::WebView>)
        @extends gtk::DrawingArea, gtk::Widget, @implements gtk::Buildable;
}

/// What a new page is made with.
#[derive(Default)]
pub struct Builder {
    settings: Option<Settings>,
    context: Option<WebContext>,
    manager: Option<UserContentManager>,
}

impl Builder {
    pub fn settings(mut self, settings: &Settings) -> Self {
        self.settings = Some(settings.clone());
        self
    }

    pub fn web_context(mut self, context: &WebContext) -> Self {
        self.context = Some(context.clone());
        self
    }

    pub fn user_content_manager(mut self, manager: &UserContentManager) -> Self {
        self.manager = Some(manager.clone());
        self
    }

    /// A page that another one opened has its site data and its scripts.
    pub fn related_view(mut self, opener: &WebView) -> Self {
        self.context = opener.imp().context.get().cloned();
        self.manager = opener.user_content_manager();
        self
    }

    pub fn build(self) -> WebView {
        let view: WebView = glib::Object::new();
        let inside = view.imp();
        // A page is made with all three; see `page::Page::new`.
        if let (Some(settings), Some(context), Some(manager)) =
            (self.settings, self.context, self.manager)
        {
            settings.belong_to(&view);
            // Set once, here, as the object is new.
            let _ = inside.settings.set(settings);
            let _ = inside.manager.set(manager);
            let _ = inside.context.set(context.clone());
            loading::begin(&view, &context);
        }
        view
    }
}

/// Where pages are that no window shows. The engine needs one for them.
pub fn aside() -> HWND {
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, SW_SHOWNA, ShowWindow, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
    };
    use windows::core::w;
    const FAR: i32 = -32_000;
    thread_local! {
        static WINDOW: OnceCell<HWND> = const { OnceCell::new() };
    }
    WINDOW.with(|window| {
        *window.get_or_init(|| {
            // SAFETY: an ordinary window of a class of the system, which lives as long as
            // the program does. All pointers are to constants or left out.
            unsafe {
                let made = CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    w!("Static"),
                    w!("Browai"),
                    WS_POPUP,
                    FAR,
                    FAR,
                    4096,
                    4096,
                    None,
                    None,
                    None,
                    None,
                );
                let window = made.unwrap_or_default();
                if start::is_hidden() {
                    // The engine only draws for a window that is open, wherever it is.
                    let _ = ShowWindow(window, SW_SHOWNA);
                }
                window
            }
        })
    })
}

pub fn handle(window: &gdk::Window) -> HWND {
    use gtk::glib::translate::ToGlibPtr;
    unsafe extern "C" {
        fn gdk_win32_window_get_handle(window: *mut gdk::ffi::GdkWindow) -> *mut std::ffi::c_void;
    }
    // SAFETY: a call of GDK for Windows that its bindings leave out; the window is alive.
    HWND(unsafe { gdk_win32_window_get_handle(window.to_glib_none().0) })
}

impl WebView {
    pub fn builder() -> Builder {
        Builder::default()
    }

    /// Does something with the engine, now or as soon as it is there.
    pub(super) fn with_core(&self, run: impl FnOnce(&Self, &Core) + 'static) {
        match self.core() {
            Some(core) if !self.imp().is_ending.get() => run(self, core),
            None if self.imp().is_over.get() => {}
            _ => self.imp().waiting.borrow_mut().push(Box::new(run)),
        }
    }

    pub(super) fn core(&self) -> Option<&Core> {
        self.imp().core.get().filter(|_| !self.imp().is_over.get())
    }

    pub(super) fn told(&self) -> &Told {
        &self.imp().told
    }

    /// The engine is there. Everything that waited for it goes on.
    pub(super) fn meet(&self, core: Core) {
        if self.imp().is_over.get() {
            core.protocol.close();
            tried(com!(core.controller.Close()), "close a page");
            return;
        }
        let core = self.imp().core.get_or_init(|| core);
        self.place();
        self.show_core(self.is_mapped());
        self.catch_up(core);
    }

    /// Does what had to wait. Returns whether there was something.
    pub(super) fn catch_up(&self, core: &Core) -> bool {
        let waiting = self.imp().waiting.take();
        let is_some = !waiting.is_empty();
        for run in waiting {
            run(self, core);
        }
        is_some
    }

    /// The window of this widget, when it has one of its own that the desktop knows.
    pub(super) fn own_window(&self) -> Option<HWND> {
        let window = self.window().filter(gdk::Window::has_native)?;
        Some(handle(&window))
    }

    /// Leaves a still in its place while something lies over all of it. What is behind the
    /// page shows through that; the page itself, in a window of its own, cannot.
    pub(super) fn step_back(&self, is_back: bool) {
        if self.imp().is_back.replace(is_back) == is_back {
            return;
        }
        self.queue_draw();
        if !is_back {
            self.imp().still.take();
        } else if self.imp().still.borrow().is_none() {
            picture::take(self, |view, still| {
                if view.imp().is_back.get() {
                    view.keep(still);
                    view.queue_draw();
                }
            });
        }
    }

    /// Keeps how it looks for `step_back`, from which nobody can have it once a question has
    /// stopped the page.
    pub(super) fn before_question(&self) {
        if self.imp().is_back.get() || start::is_hidden() {
            return;
        }
        if let Some(window) = self.own_window() {
            let scale = self.scale_factor();
            let size = (self.allocated_width(), self.allocated_height());
            let still = picture::print(window, (size.0 * scale, size.1 * scale));
            still.into_iter().for_each(|still| self.keep(still));
        }
    }

    /// The question is answered.
    pub(super) fn after_question(&self) {
        if !self.imp().is_back.get() {
            self.imp().still.take();
        }
    }

    fn keep(&self, still: Surface) {
        let scale = f64::from(self.scale_factor());
        still.set_device_scale(scale, scale);
        self.imp().still.replace(Some(still));
    }

    /// Puts the page into the window of the widget.
    fn place(&self) {
        let Some(core) = self.core() else { return };
        let place = self.own_window().unwrap_or_else(aside);
        tried(com!(core.controller.SetParentWindow(place)), "move a page");
        self.fill();
        self.lock(self.imp().is_alone.get());
    }

    /// Makes the page as large as the widget.
    fn fill(&self) {
        let Some(core) = self.core() else { return };
        let (area, scale) = (self.allocation(), self.scale_factor());
        let bounds = RECT {
            left: 0,
            top: 0,
            right: area.width() * scale,
            bottom: area.height() * scale,
        };
        tried(com!(core.controller.SetBounds(bounds)), "fit a page");
    }

    /// A page out of sight draws nothing and gives back what memory it can.
    fn show_core(&self, is_seen: bool) {
        self.with_core(move |_, core| {
            tried(com!(core.controller.SetIsVisible(is_seen)), "show a page");
            let level = if is_seen {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
            } else {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
            };
            if let Ok(view) = core.view.cast::<ICoreWebView2_19>() {
                tried(com!(view.SetMemoryUsageTargetLevel(level)), "save memory");
            }
        });
    }

    /// The window the engine has put into the one of the widget.
    fn inner_window(&self) -> Option<HWND> {
        use windows::Win32::UI::WindowsAndMessaging::{GW_CHILD, GetWindow};
        let window = self.own_window()?;
        // SAFETY: only asks; the window belongs to this widget as long as it says so.
        unsafe { GetWindow(window, GW_CHILD) }.ok()
    }

    /// Keeps the person's mouse and keys from the page, or lets them in. They then go to the
    /// widget, as if the page were not there.
    pub(super) fn lock(&self, is_alone: bool) {
        use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
        self.imp().is_alone.set(is_alone);
        if let Some(window) = self.inner_window() {
            // SAFETY: a call about a window of this program. The answer only says how it was.
            let _ = unsafe { EnableWindow(window, !is_alone) };
        }
        if is_alone {
            keys::take_back(self);
        }
    }

    /// Ends the page of the engine. Whoever still holds the widget finds it empty.
    pub(super) fn end(&self) {
        if let Some(manager) = self.imp().manager.get() {
            manager.leave(&self.imp().is_alone);
        }
        if let Some(core) = self.core() {
            core.protocol.close();
            tried(com!(core.controller.Close()), "close a page");
        }
        self.imp().is_over.set(true);
        self.imp().waiting.take();
    }

    pub(super) fn engine_context(&self) -> Option<&WebContext> {
        self.imp().context.get()
    }

    pub(super) fn set_uri(&self, uri: &str) {
        if *self.imp().uri.borrow() != uri {
            self.imp().uri.replace(uri.to_owned());
            self.notify("uri");
        }
    }

    pub(super) fn set_loading(&self, is_loading: bool) {
        if self.imp().is_loading.replace(is_loading) != is_loading {
            self.notify("is-loading");
        }
    }

    pub fn load_uri(&self, uri: &str) {
        let uri = uri.to_owned();
        self.set_uri(&uri);
        self.set_loading(true);
        self.with_core(move |view, core| {
            // How the one before it ends says nothing about this one.
            loading::abandon(view);
            if let Err(error) = com!(core.view.Navigate(&HSTRING::from(uri.as_str()))) {
                loading::refused(view, &uri, &error);
            }
        });
    }

    pub fn uri(&self) -> Option<glib::GString> {
        let uri = self.imp().uri.borrow();
        (!uri.is_empty()).then(|| uri.as_str().into())
    }

    pub fn title(&self) -> Option<glib::GString> {
        Some(self.imp().title.borrow().as_str().into())
    }

    pub fn favicon(&self) -> Option<Surface> {
        self.imp().icon.borrow().clone()
    }

    pub fn is_loading(&self) -> bool {
        self.imp().is_loading.get()
    }

    pub fn is_playing_audio(&self) -> bool {
        self.imp().is_playing.get()
    }

    pub fn is_muted(&self) -> bool {
        self.imp().is_muted.get()
    }

    pub fn set_is_muted(&self, is_muted: bool) {
        self.imp().is_muted.set(is_muted);
        self.with_core(move |_, core| {
            let muted = core
                .view
                .cast::<ICoreWebView2_8>()
                .and_then(|view| com!(view.SetIsMuted(is_muted)));
            tried(muted, "mute a page");
        });
    }

    pub fn reload(&self) {
        self.with_core(|_, core| tried(com!(core.view.Reload()), "reload a page"));
    }

    pub fn reload_bypass_cache(&self) {
        self.with_core(|_, core| {
            core.protocol
                .tell("Page.reload", &json!({"ignoreCache": true}));
        });
    }

    pub fn stop_loading(&self) {
        self.with_core(|_, core| tried(com!(core.view.Stop()), "stop loading"));
    }

    pub fn can_go_back(&self) -> bool {
        history::can_go(self, true)
    }

    pub fn can_go_forward(&self) -> bool {
        history::can_go(self, false)
    }

    pub fn go_back(&self) {
        history::go(self, true);
    }

    pub fn go_forward(&self) {
        history::go(self, false);
    }

    /// Only knows the page that is shown, or the one to begin with again.
    pub fn back_forward_list(&self) -> Option<BackForwardList> {
        let start = self.imp().trail.start();
        let here = start.unwrap_or_else(|| self.imp().shown.borrow().clone());
        Some(BackForwardList(here))
    }

    pub fn session_state(&self) -> Option<WebViewSessionState> {
        self.imp().trail.state()
    }

    pub fn restore_session_state(&self, state: &WebViewSessionState) {
        self.imp().trail.restore(state);
    }

    /// Ends the process of the page.
    pub fn terminate_web_process(&self) {
        self.with_core(failing::end_process);
    }

    pub fn go_to_back_forward_list_item(&self, item: &BackForwardListItem) {
        self.load_uri(&item.0);
    }

    pub fn zoom_level(&self) -> f64 {
        self.imp().zoom.get()
    }

    pub fn set_zoom_level(&self, zoom: f64) {
        self.imp().zoom.set(zoom);
        self.with_core(move |_, core| {
            tried(com!(core.controller.SetZoomFactor(zoom)), "zoom a page");
        });
    }

    pub fn camera_capture_state(&self) -> MediaCaptureState {
        self.imp().camera.get()
    }

    pub fn microphone_capture_state(&self) -> MediaCaptureState {
        self.imp().microphone.get()
    }

    pub fn display_capture_state(&self) -> MediaCaptureState {
        self.imp().screen.get()
    }

    pub fn user_content_manager(&self) -> Option<UserContentManager> {
        self.imp().manager.get().cloned()
    }

    pub fn main_resource(&self) -> Option<WebResource> {
        self.imp().main.borrow().clone()
    }

    pub fn find_controller(&self) -> Option<FindController> {
        Some(FindController(self.clone()))
    }

    pub fn inspector(&self) -> Option<WebInspector> {
        let inspector = &self.imp().inspector;
        Some(inspector.get_or_init(|| WebInspector::of(self)).clone())
    }

    /// Asks the page whether it can be left, and closes it if so.
    pub fn try_close(&self) {
        loading::leave(self);
    }

    /// A picture of what is in sight or of all of the page, with a point for every point of
    /// the screen.
    pub async fn snapshot_future(
        &self,
        region: SnapshotRegion,
        _: SnapshotOptions,
    ) -> Result<Surface, glib::Error> {
        let failed = |why: &str| glib::Error::new(gtk::gio::IOErrorEnum::Failed, why);
        let core = self
            .core()
            .ok_or_else(|| failed("the page is not there yet"))?;
        let mut how = json!({"format": "png", "optimizeForSpeed": true});
        if region == SnapshotRegion::FullDocument {
            let layout = core.protocol.ask("Page.getLayoutMetrics", &json!({})).await;
            let layout = layout.map_err(|error| failed(&error))?;
            // It is told in pixels and has to be asked for in points.
            let density = super::scale::density(self);
            let points =
                |side: &str| layout["contentSize"][side].as_f64().unwrap_or_default() / density;
            let (width, height) = (points("width"), points("height"));
            how["captureBeyondViewport"] = true.into();
            how["clip"] = json!({"x": 0, "y": 0, "width": width, "height": height, "scale": 1});
        }
        let answer = core.protocol.ask("Page.captureScreenshot", &how).await;
        let answer = answer.map_err(|error| failed(&error))?;
        let picture = BASE64.decode(answer["data"].as_str().unwrap_or_default());
        let picture = picture.map_err(|error| failed(&error.to_string()))?;
        let picture = ImageSurface::create_from_png(&mut picture.as_slice());
        let picture = picture.map_err(|error| failed(&error.to_string()))?;
        Ok((*picture).clone())
    }
}

/// Called by its name in one place, because GTK widgets have settings as well.
pub trait WebViewExt {
    fn settings(&self) -> Option<Settings>;
}

impl WebViewExt for WebView {
    fn settings(&self) -> Option<Settings> {
        self.imp().settings.get().cloned()
    }
}

pub struct BackForwardList(String);
pub struct BackForwardListItem(String);

impl BackForwardList {
    pub fn current_item(&self) -> Option<BackForwardListItem> {
        (!self.0.is_empty()).then(|| BackForwardListItem(self.0.clone()))
    }
}

impl BackForwardListItem {
    pub fn uri(&self) -> Option<glib::GString> {
        Some(self.0.as_str().into())
    }
}

/// The ways to be told of something, each with the name it has on Linux.
macro_rules! tell_of {
    ($($name:ident, $list:ident, ($($argument:ty),*) $(-> $answer:ty)?;)*) => {
        impl WebView {
            $(pub fn $name(&self, hook: impl Fn($($argument),*) $(-> $answer)? + 'static) {
                self.imp().told.$list.add(Rc::new(hook));
            })*
        }
    };
}
tell_of! {
    connect_load_changed, load_changed, (&Self, LoadEvent);
    connect_load_failed, load_failed, (&Self, LoadEvent, &str, &glib::Error) -> bool;
    connect_load_failed_with_tls_errors, tls_failed,
        (&Self, &str, &TlsCertificate, TlsCertificateFlags) -> bool;
    connect_resource_load_started, resource, (&Self, &WebResource, &URIRequest);
    connect_web_process_terminated, crashed, (&Self, ());
    connect_silence, silent, (&Self, ());
    connect_decide_policy, decide, (&Self, &PolicyDecision, PolicyDecisionType) -> bool;
    connect_script_dialog, dialog, (&Self, &ScriptDialog) -> bool;
    connect_run_file_chooser, files, (&Self, &FileChooserRequest) -> bool;
    connect_authenticate, sign_in, (&Self, &AuthenticationRequest) -> bool;
    connect_show_option_menu, options, (&Self, &OptionMenu, (), ()) -> bool;
    connect_permission_request, permission, (&Self, &PermissionRequest) -> bool;
    connect_create, create, (&Self, ()) -> Option<gtk::Widget>;
    connect_close, close, (&Self);
    connect_context_menu, menu, (&Self, (), (), ()) -> bool;
    connect_enter_fullscreen, enter_full, (&Self) -> bool;
    connect_leave_fullscreen, leave_full, (&Self) -> bool;
    connect_got_focus, focus, (&Self);
    connect_shortcut, key, (gdk::ModifierType, &str) -> bool;
}

impl WebView {
    pub fn connect_is_loading_notify(&self, hook: impl Fn(&Self) + 'static) {
        self.connect_notify_local(Some("is-loading"), move |view, _| hook(view));
    }

    /// Ends the use of the camera, the microphone or the screen, or notes that it began.
    pub(super) fn note_capture(&self, camera: bool, microphone: bool, screen: bool) {
        let inside = self.imp();
        let active = MediaCaptureState::Active;
        for (uses, state, name) in [
            (camera, &inside.camera, "camera-capture-state"),
            (microphone, &inside.microphone, "microphone-capture-state"),
            (screen, &inside.screen, "display-capture-state"),
        ] {
            if uses && state.replace(active) != active {
                self.notify(name);
            }
        }
    }

    pub(super) fn forget_capture(&self) {
        let inside = self.imp();
        for (state, name) in [
            (&inside.camera, "camera-capture-state"),
            (&inside.microphone, "microphone-capture-state"),
            (&inside.screen, "display-capture-state"),
        ] {
            if state.take() != MediaCaptureState::None {
                self.notify(name);
            }
        }
    }

    pub fn set_camera_capture_state(&self, _: MediaCaptureState) {
        super::permission::take_back(self);
    }

    pub fn set_microphone_capture_state(&self, _: MediaCaptureState) {}

    pub fn set_display_capture_state(&self, _: MediaCaptureState) {}
}
