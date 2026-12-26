//! The tools for developers that belong to the engine. It only knows them in a window of its
//! own, which is taken out of the desktop and put where the browser wants them.

use super::calls::{Hooks, tried, value};
use super::view::{Core, WebView, aside, handle};
use gtk::gdk;
use gtk::glib::{self, ControlFlow};
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use std::cell::{Cell, OnceCell};
use std::rc::Rc;
use std::time::Duration;
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GWL_STYLE, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsWindow,
    MoveWindow, PostMessageW, SW_HIDE, SW_SHOW, SetParent, SetWindowLongPtrW, ShowWindow, WM_CLOSE,
    WS_CHILD, WS_CLIPCHILDREN,
};
use windows::core::w;

/// What the tools are in: a part of the window with a place for theirs.
pub type WebViewBase = gtk::DrawingArea;

const LOOK: Duration = Duration::from_millis(60);
/// A slow computer takes a while to open them.
const LOOKS: u32 = 250;
const WATCH: Duration = Duration::from_millis(400);

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct WebInspector {
        pub page: glib::WeakRef<WebView>,
        pub tools: OnceCell<WebViewBase>,
        /// The window of the engine, while it is open.
        pub window: Cell<Option<HWND>>,
        pub is_coming: Cell<bool>,
        /// How much of that window is title and frame, on each side.
        pub edge: Cell<RECT>,
        pub opened: Hooks<dyn Fn(&super::WebInspector) -> bool>,
        pub wanted: Hooks<dyn Fn(&super::WebInspector) -> bool>,
        pub closed: Hooks<dyn Fn(&super::WebInspector)>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for WebInspector {
        const NAME: &'static str = "BrowaiWebInspector";
        type Type = super::WebInspector;
    }

    impl ObjectImpl for WebInspector {}
}

glib::wrapper! {
    pub struct WebInspector(ObjectSubclass<imp::WebInspector>);
}

impl WebInspector {
    pub(super) fn of(view: &WebView) -> Self {
        let inspector: Self = glib::Object::new();
        inspector.imp().page.set(Some(view));
        inspector
    }

    /// The engine has no place of its own for them, so it never asks for one in its window.
    pub fn connect_attach(&self, _: impl Fn(&Self) -> bool + 'static) {}

    pub fn connect_detach(&self, _: impl Fn(&Self) -> bool + 'static) {}

    pub fn connect_open_window(&self, hook: impl Fn(&Self) -> bool + 'static) {
        self.imp().opened.add(Rc::new(hook));
    }

    pub fn connect_bring_to_front(&self, hook: impl Fn(&Self) -> bool + 'static) {
        self.imp().wanted.add(Rc::new(hook));
    }

    pub fn connect_closed(&self, hook: impl Fn(&Self) + 'static) {
        self.imp().closed.add(Rc::new(hook));
    }

    pub fn web_view(&self) -> Option<WebViewBase> {
        self.imp().tools.get().cloned()
    }

    pub fn show(&self) {
        if self.imp().window.get().is_some() {
            let _ = self.imp().wanted.all().iter().any(|told| told(self));
            return;
        }
        let page = self.imp().page.upgrade();
        if let Some(view) = page.filter(|_| !self.imp().is_coming.replace(true)) {
            let inspector = self.clone();
            view.with_core(move |_, core| inspector.open(core));
        }
    }

    pub fn close(&self) {
        if let Some(window) = self.imp().window.get() {
            // SAFETY: a message without pointers, to a window that may be gone already.
            let asked = unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
            tried(asked, "close its tools");
        }
    }

    /// Opens the window of the engine and waits until it is there.
    fn open(&self, core: &Core) {
        let process = value(|id| com!(core.view.BrowserProcessId(id)));
        let before = windows_of(process);
        tried(com!(core.view.OpenDevToolsWindow()), "open its tools");
        let (inspector, looks) = (self.clone(), Cell::new(0));
        glib::timeout_add_local(LOOK, move || {
            let new = windows_of(process);
            let new = new.into_iter().find(|window| !before.contains(window));
            if let Some(window) = new {
                inspector.imp().is_coming.set(false);
                inspector.take_in(window);
                return ControlFlow::Break;
            }
            looks.set(looks.get() + 1);
            if looks.get() > LOOKS {
                inspector.imp().is_coming.set(false);
                return ControlFlow::Break;
            }
            ControlFlow::Continue
        });
    }

    /// Takes the window out of the desktop and shows it as a part of the browser.
    fn take_in(&self, window: HWND) {
        // SAFETY: calls about a window that was just found; if it is gone they do nothing.
        unsafe {
            let _ = ShowWindow(window, SW_HIDE);
            let style = (WS_CHILD | WS_CLIPCHILDREN).0 as isize;
            SetWindowLongPtrW(window, GWL_STYLE, style);
            tried(
                SetParent(window, Some(aside())).map(drop),
                "take its tools in",
            );
        }
        self.imp().window.set(Some(window));
        let tools = self.imp().tools.get_or_init(|| place_for_tools(self));
        tools.show();
        let _ = self.imp().opened.all().iter().any(|told| told(self));
        let (inspector, is_new) = (self.downgrade(), Cell::new(true));
        glib::timeout_add_local(WATCH, move || {
            // When its window went, the page got the keyboard, and with it came the browser.
            if let Some(inspector) = inspector.upgrade().filter(|_| is_new.take()) {
                let _ = inspector
                    .imp()
                    .wanted
                    .all()
                    .iter()
                    .any(|told| told(&inspector));
            }
            // SAFETY: only asks.
            if unsafe { IsWindow(Some(window)) }.as_bool() {
                if let (Some(inspector), Some(edge)) = (inspector.upgrade(), edge_of(window)) {
                    inspector.hide_edge(edge);
                }
                return ControlFlow::Continue;
            }
            if let Some(inspector) = inspector.upgrade() {
                inspector.imp().window.set(None);
                inspector
                    .imp()
                    .closed
                    .all()
                    .iter()
                    .for_each(|told| told(&inspector));
            }
            ControlFlow::Break
        });
    }

    /// The title and the frame of the window stay outside of the place for the tools.
    fn hide_edge(&self, edge: RECT) {
        if self.imp().edge.replace(edge) != edge
            && let Some(tools) = self.imp().tools.get()
        {
            self.settle(tools, true);
        }
    }

    /// Puts the tools into their place, or out of a place that goes.
    fn settle(&self, tools: &WebViewBase, stays: bool) {
        let Some(window) = self.imp().window.get() else {
            return;
        };
        let place = tools.window().filter(gdk::Window::has_native);
        let place = place.filter(|_| stays && tools.is_mapped());
        let (area, scale) = (tools.allocation(), tools.scale_factor());
        let edge = self.imp().edge.get();
        // SAFETY: as in `take_in`; the place is there as long as the widget says so.
        unsafe {
            let parent = place.as_ref().map_or_else(aside, handle);
            tried(SetParent(window, Some(parent)).map(drop), "move its tools");
            let width = area.width() * scale + edge.left + edge.right;
            let height = area.height() * scale + edge.top + edge.bottom;
            tried(
                MoveWindow(window, -edge.left, -edge.top, width, height, true),
                "fit its tools",
            );
            let is_seen = if place.is_some() { SW_SHOW } else { SW_HIDE };
            let _ = ShowWindow(window, is_seen);
        }
    }
}

fn place_for_tools(inspector: &WebInspector) -> WebViewBase {
    let tools = WebViewBase::new();
    tools.set_can_focus(true);
    tools.connect_realize(|tools| {
        if let Some(window) = tools.window() {
            window.ensure_native();
        }
    });
    let owner = inspector.downgrade();
    let settle = Rc::new(move |tools: &WebViewBase, stays: bool| {
        if let Some(inspector) = owner.upgrade() {
            inspector.settle(tools, stays);
        }
    });
    let settles = settle.clone();
    tools.connect_map(move |tools| settles(tools, true));
    let settles = settle.clone();
    tools.connect_size_allocate(move |tools, _| settles(tools, true));
    let settles = settle.clone();
    tools.connect_unmap(move |tools| settles(tools, false));
    tools.connect_unrealize(move |tools| settle(tools, false));
    tools
}

/// How far what a window shows is from its edges.
fn edge_of(window: HWND) -> Option<RECT> {
    let (mut whole, mut shown) = (RECT::default(), RECT::default());
    let content = w!("Chrome_RenderWidgetHostHWND");
    // SAFETY: only asks; what is written fits.
    unsafe {
        let content = FindWindowExW(Some(window), None, content, None).ok()?;
        GetWindowRect(window, &mut whole).ok()?;
        GetWindowRect(content, &mut shown).ok()?;
    }
    let edge = RECT {
        left: shown.left - whole.left,
        top: shown.top - whole.top,
        right: whole.right - shown.right,
        bottom: whole.bottom - shown.bottom,
    };
    let is_sound = |part: i32| (0..200).contains(&part);
    let all = [edge.left, edge.top, edge.right, edge.bottom];
    all.into_iter().all(is_sound).then_some(edge)
}

/// The windows with tools that the engine has open.
fn windows_of(process: u32) -> Vec<HWND> {
    let (mut found, mut last) = (Vec::new(), None);
    // SAFETY: only asks. The search starts from the last window found, and ends when that is
    // gone in the meantime.
    while let Ok(window) = unsafe { FindWindowExW(None, last, w!("Chrome_WidgetWin_1"), None) } {
        last = Some(window);
        let (mut owner, mut name) = (0, [0_u16; 32]);
        // SAFETY: both write into what they are given, no further than its length.
        let length = unsafe {
            GetWindowThreadProcessId(window, Some(&mut owner));
            GetWindowTextW(window, &mut name)
        };
        let name = String::from_utf16_lossy(&name[..length.max(0) as usize]);
        if owner == process && name.starts_with("DevTools") {
            found.push(window);
        }
    }
    found
}
