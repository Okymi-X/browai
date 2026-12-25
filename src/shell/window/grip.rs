//! Handles that are pulled to change the size of what stands beside them.

use crate::browser::Browser;
use crate::engine::web::{self, WebViewExt};
use crate::shell::size::px;
use crate::shell::widgets::mark_pointed;
use gtk::gdk::{self, EventMask};
use gtk::glib::Propagation;
use gtk::prelude::*;
use std::cell::Cell;
use std::rc::{Rc, Weak};

pub const THICKNESS: i32 = 14;
const LINE: (i32, i32) = (4, 44);
/// Narrower than any phone in use.
pub const NARROWEST: i32 = 280;
/// So close to the full width, the page follows the window again.
const SNAP: i32 = 12;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pull {
    Sideways,
    UpAndDown,
}

pub struct Grip {
    pub widget: gtk::EventBox,
    pull: Pull,
    /// Where the pointer was when the handle was taken, and the size then.
    held: Cell<Option<(f64, i32)>>,
}

impl Grip {
    pub fn new(pull: Pull, hint: &str) -> Rc<Self> {
        let widget = gtk::EventBox::new();
        widget.style_context().add_class("grip");
        // Only for those who hear the window: shown, it would cover what is beside it.
        if let Some(described) = widget.accessible() {
            described.set_name(hint);
        }
        let line = gtk::Box::new(gtk::Orientation::Vertical, 0);
        line.style_context().add_class("line");
        let pointer = if pull == Pull::Sideways {
            widget.set_size_request(px(THICKNESS), -1);
            line.set_size_request(px(LINE.0), px(LINE.1));
            "ew-resize"
        } else {
            widget.set_size_request(-1, px(THICKNESS));
            line.set_size_request(px(LINE.1), px(LINE.0));
            "ns-resize"
        };
        line.set_halign(gtk::Align::Center);
        line.set_valign(gtk::Align::Center);
        widget.add(&line);
        mark_pointed(&widget, &widget);
        widget.add_events(
            EventMask::ENTER_NOTIFY_MASK
                | EventMask::LEAVE_NOTIFY_MASK
                | EventMask::BUTTON_PRESS_MASK
                | EventMask::BUTTON_RELEASE_MASK
                | EventMask::BUTTON1_MOTION_MASK,
        );
        widget.connect_realize(move |widget| {
            let pointer = gdk::Cursor::from_name(&widget.display(), pointer);
            if let Some(window) = widget.window() {
                window.set_cursor(pointer.as_ref());
            }
        });
        Rc::new(Self {
            widget,
            pull,
            held: Cell::default(),
        })
    }

    /// `size` tells the size when the handle is taken, or nothing if it must not be.
    /// `change` gets that size and how far the pointer has gone from there.
    pub fn connect(
        self: &Rc<Self>,
        size: impl Fn() -> Option<i32> + 'static,
        change: impl Fn(i32, i32) + 'static,
    ) {
        let grip = Rc::downgrade(self);
        self.widget.connect_button_press_event(move |_, event| {
            if let Some(grip) = grip.upgrade().filter(|_| event.button() == 1) {
                let at = grip.along(event.root());
                grip.held.set(size().map(|size| (at, size)));
            }
            Propagation::Stop
        });
        let grip = Rc::downgrade(self);
        self.widget.connect_motion_notify_event(move |_, event| {
            if let Some(grip) = grip.upgrade()
                && let Some((from, size)) = grip.held.get()
            {
                change(size, (grip.along(event.root()) - from) as i32);
            }
            Propagation::Stop
        });
        let grip = Rc::downgrade(self);
        self.widget.connect_button_release_event(move |_, _| {
            if let Some(grip) = grip.upgrade() {
                grip.held.set(None);
            }
            Propagation::Stop
        });
    }

    fn along(&self, (x, y): (f64, f64)) -> f64 {
        if self.pull == Pull::Sideways { x } else { y }
    }

    /// Makes this the handle for the width of the page.
    pub fn change_width_of_page(self: &Rc<Self>, browser: &Weak<Browser>) {
        let (owner, changed) = (browser.clone(), browser.clone());
        // How large a pixel of the page is shown, when the handle is taken.
        let scale = Rc::new(Cell::new(1.0));
        let taken = scale.clone();
        self.connect(
            move || {
                let browser = owner.upgrade().filter(|b| b.person_in_control())?;
                let page = browser.page();
                taken.set(page.view.zoom_level() * web::scale());
                Some(page.own_size().0)
            },
            move |width, pulled| {
                let Some(browser) = changed.upgrade() else {
                    return;
                };
                // The page is in the middle, so it grows to both sides.
                let window = browser.widest();
                let most = window.max(width).max(NARROWEST);
                let width = width + (f64::from(2 * pulled) / scale.get()) as i32;
                let width = width.clamp(NARROWEST, most);
                let is_full = (width - window).abs() <= SNAP && !browser.format().is_touch();
                browser.set_width((!is_full).then_some(width));
            },
        );
    }
}
