//! The person's keyboard between the window and a page. A page has a window of its own on
//! Windows, so the keyboard is in one or the other, and shortcuts have to be asked for.

use super::calls::{tried, value};
use super::start::is_hidden;
use super::view::{Core, WebView, handle};
use gtk::gdk::{self, ModifierType};
use gtk::glib::{self, SignalHandlerId};
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use std::cell::RefCell;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN, COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN,
    ICoreWebView2AcceleratorKeyPressedEventArgs,
};
use webview2_com::{AcceleratorKeyPressedEventHandler, FocusChangedEventHandler};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetFocus, GetKeyState, SetFocus, VIRTUAL_KEY, VK_CONTROL, VK_LBUTTON, VK_MENU, VK_RMENU,
    VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::IsChild;
use windows::core::Result;

pub fn connect(view: &WebView, core: &Core) -> Result<()> {
    let mut token = 0;
    let page = view.downgrade();
    let comes = FocusChangedEventHandler::create(Box::new(move |_, _| {
        if let Some(view) = page.upgrade() {
            let inside = view.imp();
            // Going to a match takes the keyboard as well, in the middle of a word.
            if inside.is_searched.get() && !view.is_focus() && !is_down(VK_LBUTTON) {
                take_back(&view);
                return Ok(());
            }
            inside.is_told.set(true);
            view.grab_focus();
            inside.is_told.set(false);
            view.told().focus.all().iter().for_each(|told| told(&view));
        }
        Ok(())
    }));
    com!(core.controller.add_GotFocus(&comes, &mut token))?;
    let page = view.downgrade();
    let pressed = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, key| {
        match page.upgrade().zip(key) {
            Some((view, key)) => press(&view, &key),
            None => Ok(()),
        }
    }));
    com!(
        core.controller
            .add_AcceleratorKeyPressed(&pressed, &mut token)
    )
}

/// The window a page is in, which says who has its keyboard.
#[derive(Default)]
pub struct Neighbours(RefCell<Option<(glib::WeakRef<gtk::Window>, SignalHandlerId)>>);

impl Neighbours {
    /// Has the keyboard leave the page when another part of the window it is in now gets it.
    /// GTK only knows its own window, and the engine keeps what it has.
    pub fn meet(&self, view: &WebView) {
        let before = self.0.take();
        if let Some((window, told)) = before.and_then(|(at, told)| Some((at.upgrade()?, told))) {
            window.disconnect(told);
        }
        let Some(window) = view.toplevel().and_downcast::<gtk::Window>() else {
            return;
        };
        let page = view.downgrade();
        // After GTK has changed who has it.
        let told = window.connect_local("set-focus", true, move |values| {
            let next = values[1].get::<Option<gtk::Widget>>().ok()??;
            if let Some(view) = page.upgrade().filter(|_| !next.is::<WebView>()) {
                take_back(&view);
            }
            None
        });
        self.0.replace(Some((window.downgrade(), told)));
    }
}

fn is_down(key: VIRTUAL_KEY) -> bool {
    // SAFETY: takes a number and only asks. A key that is down makes the answer negative.
    unsafe { GetKeyState(i32::from(key.0)) < 0 }
}

fn press(view: &WebView, key: &ICoreWebView2AcceleratorKeyPressedEventArgs) -> Result<()> {
    let kind = value(|kind| com!(key.KeyEventKind(kind)));
    let is_press = kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
        || kind == COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN;
    // The right Alt key writes letters on many keyboards and looks like Ctrl and Alt.
    if !is_press || is_down(VK_RMENU) {
        return Ok(());
    }
    let mut state = ModifierType::empty();
    for (key, modifier) in [
        (VK_CONTROL, ModifierType::CONTROL_MASK),
        (VK_SHIFT, ModifierType::SHIFT_MASK),
        (VK_MENU, ModifierType::MOD1_MASK),
    ] {
        state.set(modifier, is_down(key));
    }
    let code = value(|code| com!(key.VirtualKey(code)));
    let Some(name) = name(code, state) else {
        return Ok(());
    };
    let all = view.told().key.all();
    if all.iter().any(|told| told(state, &name)) {
        com!(key.SetHandled(true))?;
    }
    Ok(())
}

/// What GTK calls this key, on the person's keyboard.
fn name(code: u32, state: ModifierType) -> Option<String> {
    let keymap = gdk::Keymap::for_display(&gdk::Display::default()?)?;
    let shift = state & ModifierType::SHIFT_MASK;
    let (symbol, ..) = keymap.translate_keyboard_state(code, shift, 0)?;
    let name = gdk::keys::Key::from(symbol).name()?;
    Some(name.to_ascii_lowercase())
}

/// Tells when the person presses keys in the page that may be a shortcut of the browser. The
/// page gets those that are none.
pub fn on_shortcut(view: &WebView, told: impl Fn(ModifierType, &str) -> bool + 'static) {
    view.connect_shortcut(told);
}

/// Gives the keyboard back to the window if the page has it, so that its own parts can have it.
pub fn take_back(view: &WebView) {
    if is_hidden() {
        return;
    }
    let window = view.toplevel().and_then(|top| top.window());
    if let Some((window, page)) = window.zip(view.own_window()) {
        // SAFETY: calls about windows of this thread and the engine's in them.
        unsafe {
            if IsChild(page, GetFocus()).as_bool() {
                tried(
                    SetFocus(Some(handle(&window))).map(drop),
                    "give the keyboard back",
                );
            }
        }
    }
}
