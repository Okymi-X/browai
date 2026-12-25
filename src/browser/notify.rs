//! Desktop notifications for when the person is needed.

use gtk::gio::{self, prelude::*};
use gtk::glib::Variant;
use std::collections::HashMap;

const SHOWN_MS: i32 = 15_000;
const ANSWER_MS: i32 = 3_000;

/// Shows a message on the desktop. Without a notification service nothing happens; the
/// window asks for attention as well.
pub fn show(title: &str, text: &str) {
    if cfg!(windows) {
        // Asking for the bus there would start a program for it that nobody listens to.
        return;
    }
    let hints = HashMap::from([("desktop-entry", "browai".to_variant())]);
    let message: Variant = (
        "Browai",
        0_u32,
        "browai",
        title,
        text,
        Vec::<String>::new(),
        hints,
        SHOWN_MS,
    )
        .to_variant();
    gio::bus_get(gio::BusType::Session, gio::Cancellable::NONE, move |bus| {
        let Ok(bus) = bus else { return };
        bus.call(
            Some("org.freedesktop.Notifications"),
            "/org/freedesktop/Notifications",
            "org.freedesktop.Notifications",
            "Notify",
            Some(&message),
            None,
            gio::DBusCallFlags::NONE,
            ANSWER_MS,
            gio::Cancellable::NONE,
            |_| {},
        );
    });
}
