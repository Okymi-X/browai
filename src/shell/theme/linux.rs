//! What desktops on Linux say about light and dark, through the service they share for it.

use gtk::gio::{BusType, DBusCallFlags, DBusProxy, DBusProxyFlags, prelude::*};
use gtk::glib::{self, Variant};
use std::cell::OnceCell;

const SERVICE: &str = "org.freedesktop.portal.Desktop";
const PLACE: &str = "/org/freedesktop/portal/desktop";
const SETTINGS: &str = "org.freedesktop.portal.Settings";
const GROUP: &str = "org.freedesktop.appearance";
const NAME: &str = "color-scheme";
/// How long the service may take, in milliseconds.
const PATIENCE: i32 = 2000;

thread_local! {
    /// Changes are only heard as long as it is there.
    static SERVICE_OF_DESKTOP: OnceCell<DBusProxy> = const { OnceCell::new() };
}

/// Without the service the theme of GTK decides, as it did before there was one.
pub fn watch() {
    glib::spawn_future_local(async {
        let flags = DBusProxyFlags::DO_NOT_LOAD_PROPERTIES;
        let service =
            DBusProxy::for_bus_future(BusType::Session, flags, None, SERVICE, PLACE, SETTINGS);
        let Ok(service) = service.await else { return };
        service.connect_g_signal(|_, _, _, change| {
            if let Some((group, name, value)) = change.get::<(String, String, Variant)>()
                && group == GROUP
                && name == NAME
            {
                super::wish(meaning(value));
            }
        });
        let question = (GROUP, NAME).to_variant();
        let answer = service.call_future("Read", Some(&question), DBusCallFlags::NONE, PATIENCE);
        if let Ok(answer) = answer.await {
            super::wish(meaning(answer.child_value(0)));
        }
        SERVICE_OF_DESKTOP.with(|kept| kept.set(service)).ok();
    });
}

fn meaning(mut value: Variant) -> Option<bool> {
    while value.is::<Variant>() {
        value = value.child_value(0);
    }
    match value.get::<u32>() {
        Some(1) => Some(true),
        Some(2) => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::meaning;
    use gtk::glib::prelude::*;

    #[test]
    fn the_answer_is_understood_however_deep_it_is_wrapped() {
        assert_eq!(meaning(1u32.to_variant().to_variant()), Some(true));
        assert_eq!(meaning(2u32.to_variant()), Some(false));
        assert_eq!(meaning(0u32.to_variant()), None);
        assert_eq!(meaning("dark".to_variant()), None);
    }
}
