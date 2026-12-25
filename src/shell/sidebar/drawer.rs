//! Where the sidebar is: beside the page, or behind the left edge of the window, from where
//! it slides over the page.

use crate::shell::GAP;
use crate::shell::move_to;
use crate::shell::size::px;
use crate::shell::widgets::{call, mark_pointed};
use gtk::gdk;
use gtk::glib::Propagation;
use gtk::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

/// How far from the edge the pointer brings the sidebar back.
const EDGE: i32 = 6;
/// The handle there says that something is behind the edge.
const LINE: (i32, i32) = (3, 44);
const SLIDE_MS: u32 = 150;
/// Below this width of the window there is no room for the sidebar next to a page.
const NARROW: i32 = 680;

pub struct Drawer {
    /// Beside the page.
    pub dock: gtk::Box,
    /// Over the page.
    pub slide: gtk::Revealer,
    pub edge: gtk::EventBox,
    sidebar: gtk::Widget,
    /// Gets the keyboard first. In front of it are the controls of the window, and nobody
    /// should close that by accident.
    address: gtk::Button,
    /// The person's choice.
    compact: Cell<bool>,
    narrow: Cell<bool>,
    /// A page fills the screen.
    full: Cell<bool>,
    /// The window fills it.
    whole: Cell<bool>,
    /// The keyboard goes to the sidebar once it is out.
    wants_keys: Rc<Cell<bool>>,
    /// A menu or a field of the sidebar is open, which would go away with it.
    is_held: Rc<Cell<bool>>,
}

impl Drawer {
    pub fn new(sidebar: &impl IsA<gtk::Widget>, address: &gtk::Button) -> Self {
        let line = gtk::Box::new(gtk::Orientation::Vertical, 0);
        line.style_context().add_class("line");
        line.set_size_request(px(LINE.0), px(LINE.1));
        line.set_halign(gtk::Align::Center);
        line.set_valign(gtk::Align::Center);
        let edge = gtk::EventBox::new();
        edge.style_context().add_class("grip");
        edge.set_halign(gtk::Align::Start);
        edge.set_size_request(px(EDGE), -1);
        edge.add(&line);
        call(&edge, "Show the sidebar (Ctrl+Alt+C)");
        mark_pointed(&edge, &edge);

        let slide = gtk::Revealer::new();
        slide.set_transition_type(gtk::RevealerTransitionType::SlideRight);
        slide.set_transition_duration(SLIDE_MS);
        slide.set_halign(gtk::Align::Start);
        slide.set_border_width(px(GAP) as u32 / 2);
        slide.style_context().add_class("drawer");
        let drawer = Self {
            dock: gtk::Box::new(gtk::Orientation::Horizontal, 0),
            slide,
            edge,
            sidebar: sidebar.clone().upcast(),
            address: address.clone(),
            compact: Cell::default(),
            narrow: Cell::default(),
            full: Cell::default(),
            whole: Cell::default(),
            wants_keys: Rc::default(),
            is_held: Rc::default(),
        };
        drawer.dock.add(sidebar);
        drawer.edge.show_all();
        for hidden in [
            drawer.edge.upcast_ref(),
            drawer.slide.upcast_ref::<gtk::Widget>(),
        ] {
            hidden.hide();
            hidden.set_no_show_all(true);
        }
        drawer
    }

    /// The sidebar comes out while the pointer is at the edge or on it.
    pub fn connect(&self) {
        let slide = self.slide.clone();
        self.edge.connect_enter_notify_event(move |_, _| {
            slide.set_reveal_child(true);
            Propagation::Proceed
        });
        let (address, wants_keys) = (self.address.clone(), self.wants_keys.clone());
        self.slide.connect_child_revealed_notify(move |slide| {
            if slide.is_child_revealed() && wants_keys.take() {
                address.grab_focus();
            }
        });
        let (slide, is_held) = (self.slide.clone(), self.is_held.clone());
        self.sidebar.connect_leave_notify_event(move |_, event| {
            let left = event.detail() != gdk::NotifyType::Inferior
                && event.mode() == gdk::CrossingMode::Normal;
            if left && !is_held.get() {
                slide.set_reveal_child(false);
            }
            Propagation::Proceed
        });
    }

    pub fn is_compact(&self) -> bool {
        self.compact.get()
    }

    pub fn set_compact(&self, compact: bool) {
        self.compact.set(compact);
        self.arrange();
    }

    /// Whether the sidebar has no place beside the page now, whatever the person has chosen.
    pub fn only_slides(&self) -> bool {
        self.narrow.get() || self.whole.get()
    }

    pub fn follow(&self, width_of_window: i32) {
        self.narrow.set(width_of_window < px(NARROW));
        self.arrange();
    }

    pub fn set_full(&self, full: bool) {
        self.full.set(full);
        self.arrange();
    }

    /// Nothing is beside the page while the window has the whole screen.
    pub fn set_whole(&self, whole: bool) {
        self.whole.set(whole);
        self.arrange();
    }

    /// Takes the keyboard to the sidebar, which comes out for it.
    pub fn focus(&self) {
        if self.dock.is_visible() || self.slide.is_child_revealed() {
            self.address.grab_focus();
        } else {
            self.wants_keys.set(true);
            self.slide.set_reveal_child(true);
        }
    }

    /// Keeps the sidebar out, wherever the pointer goes.
    pub fn hold(&self) {
        self.is_held.set(true);
        self.slide.set_reveal_child(true);
    }

    /// Ends that. Without pointer and keyboard on it the sidebar slides back.
    pub fn release(&self) {
        self.is_held.set(false);
        if !self.has_pointer() && !self.has_keyboard() {
            self.slide_back();
        }
    }

    fn has_pointer(&self) -> bool {
        let seat = self.sidebar.display().default_seat();
        let pointer = seat.and_then(|seat| seat.pointer());
        let Some((window, pointer)) = self.sidebar.window().zip(pointer) else {
            return false;
        };
        let (_, x, y, _) = window.device_position(&pointer);
        (0..window.width()).contains(&x) && (0..window.height()).contains(&y)
    }

    /// Whether someone goes through the sidebar with the keyboard.
    fn has_keyboard(&self) -> bool {
        let window = self.sidebar.toplevel().and_downcast::<gtk::Window>();
        window.is_some_and(|window| {
            let focused = window.focused_widget();
            window.gets_focus_visible()
                && focused.is_some_and(|widget| widget.is_ancestor(&self.sidebar))
        })
    }

    /// Slides the sidebar back if it is out.
    pub fn slide_back(&self) -> bool {
        let was_out = self.slide.is_visible() && self.slide.reveals_child();
        if was_out {
            self.slide.set_reveal_child(false);
        }
        was_out
    }

    fn arrange(&self) {
        let is_behind = self.compact.get() || self.only_slides();
        self.dock.set_visible(!is_behind && !self.full.get());
        if self.slide.is_visible() == is_behind {
            return;
        }
        self.slide.set_reveal_child(false);
        let goal: &gtk::Container = if is_behind {
            self.slide.upcast_ref()
        } else {
            self.dock.upcast_ref()
        };
        move_to(&self.sidebar, goal);

        self.slide.set_visible(is_behind);
        self.edge.set_visible(is_behind);
    }
}
