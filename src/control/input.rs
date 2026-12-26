//! Real mouse, wheel and keyboard events, delivered to the page the way the desktop
//! delivers them. Pages receive them as trusted user input.

use crate::engine::web::{self, WebView};
use anyhow::{Context as _, Result, bail};
use gtk::gdk::{self, EventType, ModifierType, ffi};
use gtk::glib::{self, translate::*};
use gtk::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Button {
    #[default]
    Left,
    Middle,
    Right,
}

impl Button {
    fn number(self) -> u32 {
        match self {
            Self::Left => 1,
            Self::Middle => 2,
            Self::Right => 3,
        }
    }

    pub fn mask(self) -> ModifierType {
        match self {
            Self::Left => ModifierType::BUTTON1_MASK,
            Self::Middle => ModifierType::BUTTON2_MASK,
            Self::Right => ModifierType::BUTTON3_MASK,
        }
    }
}

/// A key on the keyboard, as the desktop knows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    symbol: u32,
    code: u16,
    /// Shift is needed to reach this symbol on the current layout.
    shifted: bool,
}

/// Events sent by us carry the "sent" flag; events from the person do not.
pub fn is_ours(event: &gdk::Event) -> bool {
    event.is_send_event()
}

/// Delivers an event of `kind` after `fill` has set its specific fields.
///
/// `T` must be the GDK struct that belongs to `kind`; the callers below keep that pair
/// together, and nothing else can call this.
fn send<T>(view: &WebView, kind: EventType, fill: impl FnOnce(&mut T)) -> Result<()> {
    view.event(&event(view, kind, fill)?);
    Ok(())
}

/// Makes an event; the rules of `send` apply.
fn event<T>(view: &WebView, kind: EventType, fill: impl FnOnce(&mut T)) -> Result<gdk::Event> {
    let window = view.window().context("the page is not on screen")?;
    let seat = gdk::Display::default().and_then(|display| display.default_seat());
    let is_key = matches!(kind, EventType::KeyPress | EventType::KeyRelease);
    let device = seat.and_then(|seat| {
        if is_key {
            seat.keyboard()
        } else {
            seat.pointer()
        }
    });
    // SAFETY: `gdk_event_new` returns a zeroed event large enough for every event
    // struct. All of them start with the fields of GdkEventAny, `T` matches `kind`, and
    // the event owns the window reference given to it. `from_glib_full` frees it.
    let event: gdk::Event = unsafe {
        let raw = ffi::gdk_event_new(kind.into_glib());
        let any = raw.cast::<ffi::GdkEventAny>();
        (*any).window = window.to_glib_full();
        (*any).send_event = 1;
        fill(&mut *raw.cast::<T>());
        if let Some(device) = device {
            ffi::gdk_event_set_device(raw, device.to_glib_none().0);
        }
        from_glib_full(raw)
    };
    Ok(event)
}

/// Gives the page the keyboard, also while the person works in another window. Pages
/// ignore keys when they believe that nobody is there, so the first key has to wait until
/// the page knows. Returns whether it is news to the page.
pub fn focus(view: &WebView) -> Result<bool> {
    view.grab_focus();
    let is_new = !view.has_focus();
    if is_new {
        let enter = event(
            view,
            EventType::FocusChange,
            |event: &mut ffi::GdkEventFocus| event.in_ = 1,
        )?;
        view.send_focus_change(&enter);
    }
    Ok(is_new)
}

/// A point of the page in the pixels of the window, in which GTK tells of events.
fn in_window((x, y): (f64, f64)) -> (f64, f64) {
    (x * web::scale(), y * web::scale())
}

fn now() -> u32 {
    // GDK timestamps are milliseconds that wrap around.
    (glib::monotonic_time() / 1000) as u32
}

pub fn motion(view: &WebView, (x, y): (f64, f64), state: ModifierType) -> Result<()> {
    send(
        view,
        EventType::MotionNotify,
        |event: &mut ffi::GdkEventMotion| {
            (event.x, event.y) = in_window((x, y));
            event.time = now();
            event.state = state.bits();
        },
    )
}

pub fn button(
    view: &WebView,
    (x, y): (f64, f64),
    button: Button,
    pressed: bool,
    state: ModifierType,
) -> Result<()> {
    let kind = if pressed {
        EventType::ButtonPress
    } else {
        EventType::ButtonRelease
    };
    send(view, kind, |event: &mut ffi::GdkEventButton| {
        (event.x, event.y) = in_window((x, y));
        event.time = now();
        event.button = button.number();
        event.state = state.bits();
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finger {
    Down,
    Moves,
    Up,
}

/// One finger on the screen.
pub fn touch(view: &WebView, (x, y): (f64, f64), finger: Finger) -> Result<()> {
    let kind = match finger {
        Finger::Down => EventType::TouchBegin,
        Finger::Moves => EventType::TouchUpdate,
        Finger::Up => EventType::TouchEnd,
    };
    send(view, kind, |event: &mut ffi::GdkEventTouch| {
        (event.x, event.y) = in_window((x, y));
        event.time = now();
        // GDK only compares this pointer to tell fingers apart; there is just one here.
        // It must not say that it stands for the mouse as well: the engine then takes a
        // swipe for a drag of the mouse and does not scroll.
        event.sequence = std::ptr::dangling_mut();
    })
}

/// One wheel step of `(dx, dy)` notches; positive is right and down.
pub fn wheel(view: &WebView, (x, y): (f64, f64), (dx, dy): (f64, f64)) -> Result<()> {
    send(
        view,
        EventType::Scroll,
        |event: &mut ffi::GdkEventScroll| {
            (event.x, event.y) = in_window((x, y));
            event.time = now();
            event.direction = ffi::GDK_SCROLL_SMOOTH;
            (event.delta_x, event.delta_y) = (dx, dy);
        },
    )
}

pub fn key(view: &WebView, key: Key, pressed: bool, state: ModifierType) -> Result<()> {
    let kind = if pressed {
        EventType::KeyPress
    } else {
        EventType::KeyRelease
    };
    let state = if key.shifted {
        state | ModifierType::SHIFT_MASK
    } else {
        state
    };
    send(view, kind, |event: &mut ffi::GdkEventKey| {
        event.time = now();
        event.keyval = key.symbol;
        event.hardware_keycode = key.code;
        event.state = state.bits();
    })
}

/// Names the model may use, and what GDK calls them.
const NAMED_KEYS: [(&str, &str); 28] = [
    ("enter", "Return"),
    ("return", "Return"),
    ("esc", "Escape"),
    ("escape", "Escape"),
    ("backspace", "BackSpace"),
    ("delete", "Delete"),
    ("del", "Delete"),
    ("tab", "Tab"),
    ("space", "space"),
    ("up", "Up"),
    ("arrowup", "Up"),
    ("down", "Down"),
    ("arrowdown", "Down"),
    ("left", "Left"),
    ("arrowleft", "Left"),
    ("right", "Right"),
    ("arrowright", "Right"),
    ("home", "Home"),
    ("end", "End"),
    ("pageup", "Page_Up"),
    ("pagedown", "Page_Down"),
    ("insert", "Insert"),
    ("ctrl", "Control_L"),
    ("control", "Control_L"),
    ("shift", "Shift_L"),
    ("alt", "Alt_L"),
    ("meta", "Super_L"),
    ("super", "Super_L"),
];

impl Key {
    pub fn for_char(character: char) -> Self {
        match character {
            '\n' => Self::for_symbol(*gdk::keys::constants::Return),
            '\t' => Self::for_symbol(*gdk::keys::constants::Tab),
            _ => Self::for_symbol(*gdk::keys::Key::from_unicode(character)),
        }
    }

    fn for_symbol(symbol: u32) -> Self {
        let place = gdk::Display::default()
            .and_then(|display| gdk::Keymap::for_display(&display))
            .and_then(|keymap| {
                keymap
                    .entries_for_keyval(symbol)
                    .into_iter()
                    .min_by_key(|k| (k.group(), k.level()))
            });
        Self {
            symbol,
            code: place.as_ref().map_or(0, |key| key.keycode() as u16),
            shifted: place.is_some_and(|key| key.level() == 1),
        }
    }

    fn named(name: &str) -> Result<Self> {
        let mut characters = name.chars();
        if let (Some(only), None) = (characters.next(), characters.next()) {
            return Ok(Self::for_char(only));
        }
        let lower = name.to_ascii_lowercase();
        let symbol = match NAMED_KEYS.iter().find(|(known, _)| *known == lower) {
            Some((_, symbol)) => (*symbol).to_owned(),
            None if is_function_key(&lower) => name.to_ascii_uppercase(),
            None => bail!(
                "unknown key \"{name}\". Use names like Enter, Escape, ArrowDown, PageDown, F5 or a single character"
            ),
        };
        Ok(Self::for_symbol(*gdk::keys::Key::from_name(&symbol)))
    }
}

fn is_function_key(name: &str) -> bool {
    name.strip_prefix('f')
        .and_then(|number| number.parse::<u8>().ok())
        .is_some_and(|number| (1..=12).contains(&number))
}

pub fn modifier(name: &str) -> Option<ModifierType> {
    match name.to_ascii_lowercase().as_str() {
        "control" | "ctrl" => Some(ModifierType::CONTROL_MASK),
        "shift" => Some(ModifierType::SHIFT_MASK),
        "alt" => Some(ModifierType::MOD1_MASK),
        "meta" | "super" => Some(ModifierType::META_MASK),
        _ => None,
    }
}

/// Reads a combination such as `ctrl+shift+a` or `Enter`.
pub fn combination(text: &str) -> Result<(ModifierType, Key)> {
    let text = text.trim();
    let (modifiers, last) = match text.strip_suffix("++") {
        Some(rest) => (rest, "+"),
        None => text
            .rsplit_once('+')
            .filter(|(rest, _)| !rest.is_empty())
            .unwrap_or(("", text)),
    };
    let mut state = ModifierType::empty();
    for name in modifiers.split('+').filter(|name| !name.is_empty()) {
        state |= modifier(name).with_context(|| format!("unknown modifier \"{name}\""))?;
    }
    Ok((state, Key::named(last)?))
}
