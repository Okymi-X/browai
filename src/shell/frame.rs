//! The frame of the window: round corners, edges to resize it, places to move it, and the
//! three controls at the top of the sidebar.

use super::widgets::{call, icon_button, row, set_class};
use super::{desktop, widgets};
use gtk::glib;
use gtk::prelude::*;

/// Moving starts after this many pixels, so that a click stays a click.
const SLACK: f64 = 6.0;
const LEFT_BUTTON: u32 = 1;
const SIGN: i32 = 10;

/// Close, hide and enlarge: quiet dots that show their sign when they are pointed at.
pub struct Controls {
    pub widget: gtk::Box,
    close: gtk::Button,
    hide: gtk::Button,
    enlarge: gtk::Button,
}

impl Controls {
    pub fn new() -> Self {
        let controls = Self {
            widget: row(0, "controls"),
            close: icon_button("window-close-symbolic", "Close"),
            hide: icon_button("window-minimize-symbolic", desktop::hiding()),
            enlarge: icon_button("window-maximize-symbolic", "Enlarge"),
        };
        controls.widget.set_valign(gtk::Align::Center);
        for button in [&controls.close, &controls.hide, &controls.enlarge] {
            shrink_sign(button);
            controls.widget.add(button);
            // All three show their signs together, because they are read as one group.
            for (event, is_pointed) in [("enter-notify-event", true), ("leave-notify-event", false)]
            {
                let group = controls.widget.downgrade();
                button.connect_local(event, false, move |_| {
                    if let Some(group) = group.upgrade() {
                        set_class(&group, "pointed", is_pointed);
                    }
                    Some(false.to_value())
                });
            }
        }
        controls
    }

    pub fn connect(&self, window: &gtk::Window, say: impl Fn(&str) + 'static) {
        let target = window.downgrade();
        self.close.connect_clicked(move |_| {
            if let Some(window) = target.upgrade() {
                window.close();
            }
        });
        let target = window.downgrade();
        self.hide.connect_clicked(move |_| {
            if let Some(window) = target.upgrade()
                && let Err(error) = desktop::hide(&window)
            {
                say(&error.to_string());
            }
        });
        let target = window.downgrade();
        self.enlarge.connect_clicked(move |_| {
            if let Some(window) = target.upgrade() {
                enlarge_or_restore(&window);
            }
        });
        let button = self.enlarge.clone();
        window.connect_is_maximized_notify(move |window| {
            let (icon, name) = if window.is_maximized() {
                ("window-restore-symbolic", "Back to its size")
            } else {
                ("window-maximize-symbolic", "Enlarge")
            };
            button.set_image(Some(&widgets::icon(icon)));
            shrink_sign(&button);
            call(&button, name);
        });
    }
}

fn shrink_sign(button: &gtk::Button) {
    if let Some(sign) = button
        .image()
        .and_then(|sign| sign.downcast::<gtk::Image>().ok())
    {
        sign.set_pixel_size(SIGN);
        sign.set_halign(gtk::Align::Center);
        sign.set_valign(gtk::Align::Center);
    }
}

fn enlarge_or_restore(window: &gtk::Window) {
    if window.is_maximized() {
        window.unmaximize();
    } else {
        window.maximize();
    }
}

/// Lets GTK draw the frame, with nothing but the frame: the title is in the sidebar.
pub fn dress(window: &gtk::Window) {
    let nothing = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    nothing.show();
    window.set_titlebar(Some(&nothing));
}

/// Moves the window by every part of it that has no use for the mouse. The gestures live as
/// long as they are kept.
pub fn move_by_empty_parts(window: &gtk::Window) -> [gtk::Gesture; 2] {
    let drag = gtk::GestureDrag::new(window);
    drag.set_button(LEFT_BUTTON);
    let target = window.downgrade();
    drag.connect_drag_update(move |drag, across, down| {
        let (Some(window), Some((x, y))) = (target.upgrade(), drag.start_point()) else {
            return;
        };
        if across.hypot(down) < SLACK {
            return;
        }
        let (left, top) = window.window().map_or((0, 0), |surface| {
            let (_, left, top) = surface.origin();
            (left, top)
        });
        drag.reset();
        let (x, y) = (left + x as i32, top + y as i32);
        window.begin_move_drag(LEFT_BUTTON as i32, x, y, gtk::current_event_time());
    });
    let twice = gtk::GestureMultiPress::new(window);
    twice.set_button(LEFT_BUTTON);
    let target = window.downgrade();
    twice.connect_pressed(move |_, presses, _, _| {
        if let Some(window) = target.upgrade().filter(|_| presses == 2) {
            // After the press is over, or the desktop would take it for a move.
            glib::idle_add_local_once(move || enlarge_or_restore(&window));
        }
    });
    [drag.upcast(), twice.upcast()]
}
