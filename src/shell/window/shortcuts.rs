//! Keyboard shortcuts of the person. While the AI drives there is only Escape, to take over.

use crate::browser::Browser;
use crate::shell::Shell;

use crate::control::input;
use gtk::gdk::ModifierType;
use gtk::glib::Propagation;
use gtk::prelude::*;
use std::rc::Weak;

const CTRL: ModifierType = ModifierType::CONTROL_MASK;
const ALT: ModifierType = ModifierType::MOD1_MASK;
const SHIFT: ModifierType = ModifierType::SHIFT_MASK;

pub fn connect(window: &gtk::Window, browser: &Weak<Browser>) {
    let owner = browser.clone();
    window.connect_key_press_event(move |_, event| {
        // The engine hands keys of the AI on to the window when the page has no use for them.
        let Some(browser) = owner.upgrade().filter(|_| !input::is_ours(event)) else {
            return Propagation::Proceed;
        };
        let state = event.state() & (CTRL | ALT | SHIFT);
        let name = event.keyval().name().unwrap_or_default();
        if !browser.person_in_control() {
            if name == "Escape" && state.is_empty() && !browser.shell.rail.is_open() {
                browser.hand_over(true, "");
                return Propagation::Stop;
            }
            return Propagation::Proceed;
        }
        if run(&browser, &browser.shell, state, &name.to_ascii_lowercase()) {
            Propagation::Stop
        } else {
            Propagation::Proceed
        }
    });
}

/// The same for a key that was pressed in a page, where the window does not hear of it.
pub fn in_page(browser: &Browser, state: ModifierType, key: &str) -> bool {
    browser.person_acts();
    browser.person_in_control() && run(browser, &browser.shell, state, key)
}

fn run(browser: &Browser, shell: &Shell, state: ModifierType, key: &str) -> bool {
    if shell.has_settings_open() {
        return on_settings(shell, state, key);
    }
    if state == CTRL {
        return on_window(browser, shell, key)
            || on_tab(browser, key)
            || zoom(browser, key)
            || number(browser, key);
    }
    if state == CTRL | SHIFT {
        // Plus needs shift on many keyboards.
        return with_shift(browser, key) || zoom(browser, key);
    }
    if state == CTRL | ALT && key == "c" {
        browser.toggle_sidebar();
        return true;
    }
    if key == "f6" {
        shell.step_part(browser, state == SHIFT);
        return true;
    }
    if state.is_empty() {
        return alone(browser, key);
    }
    state == ALT && history(browser, key)
}

/// Keys without any other key.
fn alone(browser: &Browser, key: &str) -> bool {
    match key {
        // A name being typed there is dropped first.
        "escape" if browser.shell.sidebar.space.is_open() => return false,
        "escape" => return browser.slide_sidebar_back(),
        "f11" => browser.shell.toggle_whole_screen(),
        "f12" => browser.inspect(),
        _ => return false,
    }
    true
}

/// The page and its tabs are behind the sheet, so their shortcuts wait.
fn on_settings(shell: &Shell, state: ModifierType, key: &str) -> bool {
    let closes = (state.is_empty() && key == "escape") || (state == CTRL && key == "comma");
    if closes {
        shell.close_settings();
    }
    closes
}

fn on_window(browser: &Browser, shell: &Shell, key: &str) -> bool {
    match key {
        "t" => shell.ask_address(browser, true),
        "l" => shell.ask_address(browser, false),
        "f" => shell.find(),
        "comma" => shell.open_settings(browser),
        "p" => shell.print(browser),
        _ => return false,
    }
    true
}

fn on_tab(browser: &Browser, key: &str) -> bool {
    match key {
        "r" => browser.go("reload"),
        "w" => browser.remove_tab(browser.active_tab()),
        "m" => browser.toggle_mute(browser.active_tab()),
        "d" => browser.toggle_bookmark(),
        "tab" => browser.step_tab(true),
        _ => return false,
    }
    true
}

fn zoom(browser: &Browser, key: &str) -> bool {
    browser.zoom_by(match key {
        "plus" | "equal" | "kp_add" => 1,
        "minus" | "kp_subtract" => -1,
        "0" | "kp_0" => 0,
        _ => return false,
    });
    true
}

fn with_shift(browser: &Browser, key: &str) -> bool {
    match key {
        "t" => browser.tell(browser.reopen_tab()),
        "tab" | "iso_left_tab" => browser.step_tab(false),
        "i" => browser.inspect(),
        "r" => browser.reload_fresh(),
        "d" => browser.toggle_developer_bar(),
        "m" => {
            let format = browser.format();
            let phone = (!format.is_touch()).then(|| browser.last_device(false));
            browser.show_as(format.on(phone));
        }
        _ => return false,
    }
    true
}

fn history(browser: &Browser, key: &str) -> bool {
    match key {
        "left" => browser.go("back"),
        "right" => browser.go("forward"),
        _ => return false,
    }
    true
}

/// Ctrl and a digit goes to the tab at that place in the list.
fn number(browser: &Browser, key: &str) -> bool {
    let place = key.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
    let tab = place.and_then(|place| browser.listed().get(place).map(|tab| tab.id));
    tab.map(|id| browser.show_tab(id)).is_some()
}
