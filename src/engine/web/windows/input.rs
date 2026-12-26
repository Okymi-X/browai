//! The mouse, finger and keyboard of the AI. `control::input` gives them to the widget like
//! those of a person; here they go on to the engine, which hands them to the page as trusted.

use super::scale::scale;
use super::view::WebView;
use gtk::gdk::{self, EventMask, ModifierType};
use gtk::glib::Propagation;
use gtk::subclass::prelude::*;
use serde_json::{Value, json};
use std::cell::Cell;
use std::time::{Duration, Instant};

pub const EVENTS: EventMask = EventMask::BUTTON_PRESS_MASK
    .union(EventMask::BUTTON_RELEASE_MASK)
    .union(EventMask::POINTER_MOTION_MASK)
    .union(EventMask::SCROLL_MASK)
    .union(EventMask::SMOOTH_SCROLL_MASK)
    .union(EventMask::TOUCH_MASK)
    .union(EventMask::KEY_PRESS_MASK)
    .union(EventMask::KEY_RELEASE_MASK)
    .union(EventMask::FOCUS_CHANGE_MASK);

/// Presses that follow each other this soon and near belong together.
const TOGETHER: Duration = Duration::from_millis(500);
const NEAR: f64 = 5.0;

/// The last press, to know a double click.
#[derive(Default)]
pub struct Hand {
    last: Cell<Option<Press>>,
}

#[derive(Clone, Copy)]
struct Press {
    button: u32,
    place: (f64, f64),
    at: Instant,
    count: u32,
}

impl Hand {
    fn press(&self, button: u32, place: (f64, f64)) -> u32 {
        let before = self.last.get().filter(|last| {
            last.button == button
                && last.at.elapsed() < TOGETHER
                && (last.place.0 - place.0).hypot(last.place.1 - place.1) < NEAR
        });
        let count = before.map_or(1, |last| last.count + 1);
        self.last.set(Some(Press {
            button,
            place,
            at: Instant::now(),
            count,
        }));
        count
    }

    fn count(&self) -> u32 {
        self.last.get().map_or(1, |last| last.count)
    }
}

/// Events of the person that arrive here are over a page that is not theirs to use.
fn pass(view: &WebView, event: &gdk::Event, method: &str, what: Value) -> Propagation {
    if event.is_send_event()
        && let Some(core) = view.core()
    {
        core.protocol.input(method, &what);
    }
    Propagation::Stop
}

/// A place on the page, as the page counts at its zoom.
fn place(view: &WebView, (x, y): (f64, f64)) -> (f64, f64) {
    let pixel = view.zoom_level() * scale();
    (x / pixel, y / pixel)
}

fn mouse(view: &WebView, event: &gdk::Event, what: Value) -> Propagation {
    pass(view, event, "Input.dispatchMouseEvent", what)
}

fn modifiers(state: ModifierType) -> u32 {
    let has = |modifier, value| if state.contains(modifier) { value } else { 0 };
    has(ModifierType::MOD1_MASK, 1)
        | has(ModifierType::CONTROL_MASK, 2)
        | has(ModifierType::META_MASK, 4)
        | has(ModifierType::SHIFT_MASK, 8)
}

fn held(state: ModifierType) -> u32 {
    let has = |modifier, value| if state.contains(modifier) { value } else { 0 };
    has(ModifierType::BUTTON1_MASK, 1)
        | has(ModifierType::BUTTON3_MASK, 2)
        | has(ModifierType::BUTTON2_MASK, 4)
}

fn button_name(button: u32) -> (&'static str, u32) {
    match button {
        1 => ("left", 1),
        2 => ("middle", 4),
        _ => ("right", 2),
    }
}

pub fn motion(view: &WebView, event: &gdk::EventMotion) -> Propagation {
    let ((x, y), state) = (place(view, event.position()), event.state());
    let held = held(state);
    let button = match held {
        0 => "none",
        1 => "left",
        2 => "right",
        _ => "middle",
    };
    let what = json!({"type": "mouseMoved", "x": x, "y": y, "button": button, "buttons": held,
        "modifiers": modifiers(state)});
    mouse(view, event, what)
}

pub fn button(view: &WebView, event: &gdk::EventButton, is_down: bool) -> Propagation {
    let ((x, y), state) = (place(view, event.position()), event.state());
    let (name, bit) = button_name(event.button());
    let hand = &view.imp().hand;
    let (kind, count, held) = if is_down {
        ("mousePressed", hand.press(event.button(), (x, y)), bit)
    } else {
        ("mouseReleased", hand.count(), 0)
    };
    let what = json!({"type": kind, "x": x, "y": y, "button": name, "buttons": held,
        "clickCount": count, "modifiers": modifiers(state)});
    mouse(view, event, what)
}

/// How far one step of the wheel moves a page, whatever its height.
pub fn notch_length(_: f64) -> f64 {
    100.0
}

pub fn wheel(view: &WebView, event: &gdk::EventScroll) -> Propagation {
    let ((x, y), (dx, dy)) = (place(view, event.position()), event.delta());
    let step = notch_length(0.0) / view.zoom_level();
    let what = json!({"type": "mouseWheel", "x": x, "y": y, "deltaX": dx * step,
        "deltaY": dy * step, "modifiers": modifiers(event.state())});
    mouse(view, event, what)
}

pub fn touch(view: &WebView, event: &gdk::EventTouch) -> Propagation {
    let (x, y) = place(view, event.position());
    let point = json!([{"x": x, "y": y, "id": 1}]);
    let what = match event.event_type() {
        gdk::EventType::TouchBegin => json!({"type": "touchStart", "touchPoints": point}),
        gdk::EventType::TouchUpdate => json!({"type": "touchMove", "touchPoints": point}),
        _ => json!({"type": "touchEnd", "touchPoints": []}),
    };
    pass(view, event, "Input.dispatchTouchEvent", what)
}

/// Keys that write nothing by themselves: how GTK calls them, how pages do, and their number.
const NAMED: [(&str, &str, u32); 18] = [
    ("Return", "Enter", 13),
    ("Escape", "Escape", 27),
    ("BackSpace", "Backspace", 8),
    ("Delete", "Delete", 46),
    ("Tab", "Tab", 9),
    ("Up", "ArrowUp", 38),
    ("Down", "ArrowDown", 40),
    ("Left", "ArrowLeft", 37),
    ("Right", "ArrowRight", 39),
    ("Home", "Home", 36),
    ("End", "End", 35),
    ("Page_Up", "PageUp", 33),
    ("Page_Down", "PageDown", 34),
    ("Insert", "Insert", 45),
    ("Control_L", "Control", 17),
    ("Shift_L", "Shift", 16),
    ("Alt_L", "Alt", 18),
    ("Super_L", "Meta", 91),
];

/// Signs and the keys they are on, on the keyboard pages count from.
const SIGNS: [(&str, &str, u32); 11] = [
    (";:", "Semicolon", 186),
    ("=+", "Equal", 187),
    (",<", "Comma", 188),
    ("-_", "Minus", 189),
    (".>", "Period", 190),
    ("/?", "Slash", 191),
    ("`~", "Backquote", 192),
    ("[{", "BracketLeft", 219),
    ("\\|", "Backslash", 220),
    ("]}", "BracketRight", 221),
    ("'\"", "Quote", 222),
];
const OVER_DIGITS: &str = ")!@#$%^&*(";

/// What pages call a key: its value, its place, its number and what it writes.
fn describe(symbol: gdk::keys::Key) -> (String, String, u32, String) {
    let name = symbol.name().unwrap_or_default();
    if let Some((_, key, code)) = NAMED.iter().find(|(known, ..)| *known == name) {
        let place = match *key {
            "Control" | "Shift" | "Alt" | "Meta" => format!("{key}Left"),
            _ => (*key).to_owned(),
        };
        let text = if *key == "Enter" { "\r" } else { "" };
        return ((*key).to_owned(), place, *code, text.to_owned());
    }
    if let Some(number) = name.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
        return (
            name.to_string(),
            name.to_string(),
            111 + number,
            String::new(),
        );
    }
    let Some(character) = symbol.to_unicode() else {
        return (name.into(), String::new(), 0, String::new());
    };
    let (place, code) = place_of(character);
    let text = character.to_string();
    (text.clone(), place, code, text)
}

fn place_of(character: char) -> (String, u32) {
    if character == ' ' {
        return ("Space".into(), 32);
    }
    if character.is_ascii_alphabetic() {
        let letter = character.to_ascii_uppercase();
        return (format!("Key{letter}"), u32::from(letter));
    }
    let digit = character
        .to_digit(10)
        .or_else(|| OVER_DIGITS.find(character).map(|place| place as u32));
    if let Some(digit) = digit {
        return (format!("Digit{digit}"), 48 + digit);
    }
    let sign = SIGNS.iter().find(|(signs, ..)| signs.contains(character));
    // Letters of other alphabets are written without a key that pages know.
    sign.map_or_else(Default::default, |(_, place, code)| {
        ((*place).into(), *code)
    })
}

pub fn key(view: &WebView, event: &gdk::EventKey, is_down: bool) -> Propagation {
    let state = event.state();
    let (key, place, code, text) = describe(event.keyval());
    let mut what = json!({"key": key, "code": place, "windowsVirtualKeyCode": code,
        "modifiers": modifiers(state)});
    // With one of these a key is a command and writes nothing.
    let is_command = state.intersects(ModifierType::CONTROL_MASK | ModifierType::META_MASK);
    let writes = is_down && !text.is_empty() && !is_command;
    what["type"] = match (is_down, writes) {
        (true, true) => json!("keyDown"),
        (true, false) => json!("rawKeyDown"),
        _ => json!("keyUp"),
    };
    if writes {
        what["text"] = json!(text);
    }
    pass(view, event, "Input.dispatchKeyEvent", what)
}

#[cfg(test)]
mod tests {
    use super::place_of;

    #[test]
    fn signs_are_found_on_their_keys() {
        assert_eq!(place_of('a'), ("KeyA".into(), 65));
        assert_eq!(place_of('!'), ("Digit1".into(), 49));
        assert_eq!(place_of('?'), ("Slash".into(), 191));
        assert_eq!(place_of('é'), (String::new(), 0));
    }
}
