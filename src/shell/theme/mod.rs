//! Light or dark, for the window and for pages: what the person or the AI chose, or else
//! what the desktop is set to, also when that changes.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as desktop;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as desktop;

use gtk::prelude::*;
use std::cell::Cell;

/// How dark themes of GTK are named.
const DARK: [&str; 3] = ["-dark", "-Dark", ":dark"];

thread_local! {
    static CHOSEN: Cell<Option<bool>> = const { Cell::new(None) };
    /// What the desktop asks of programs, if it says so.
    static WISHED: Cell<Option<bool>> = const { Cell::new(None) };
}

/// Whether light words on dark ground are wanted.
pub fn is_dark() -> bool {
    let choice = CHOSEN.get().or(WISHED.get());
    choice.unwrap_or_else(|| is_dark_name(&name_of_theme()))
}

/// `None` follows the desktop.
pub fn choose(dark: Option<bool>) {
    CHOSEN.set(dark);
    show();
}

/// Starts to follow the desktop. A window that nobody sees only looks at the theme of GTK.
pub fn follow(is_seen: bool) {
    if let Some(settings) = gtk::Settings::default() {
        settings.connect_gtk_theme_name_notify(tell);
    }
    if is_seen {
        desktop::watch();
    }
    show();
}

/// Calls this now and whenever light and dark change.
pub fn on_change(run: impl Fn(bool) + 'static) {
    run(is_dark());
    if let Some(settings) = gtk::Settings::default() {
        settings.connect_gtk_application_prefer_dark_theme_notify(move |_| run(is_dark()));
    }
}

/// The desktop says what it wants, or that it leaves it to the theme.
fn wish(dark: Option<bool>) {
    if WISHED.replace(dark) != dark {
        show();
    }
}

fn show() {
    let Some(settings) = gtk::Settings::default() else {
        return;
    };
    // WebKitGTK takes pages for dark by the name of the theme alone.
    settings.reset_property("gtk-theme-name");
    let name = name_of_theme();
    if !is_dark() && is_dark_name(&name) {
        settings.set_gtk_theme_name(Some(light_name(&name)));
    }
    tell(&settings);
}

/// Everything else in the program hears of a change through this one setting.
fn tell(settings: &gtk::Settings) {
    let dark = is_dark();
    if settings.is_gtk_application_prefer_dark_theme() != dark {
        settings.set_gtk_application_prefer_dark_theme(dark);
    }
}

fn name_of_theme() -> String {
    let settings = gtk::Settings::default();
    let name = settings.and_then(|settings| settings.gtk_theme_name());
    name.map(String::from).unwrap_or_default()
}

fn is_dark_name(name: &str) -> bool {
    light_name(name) != name
}

fn light_name(name: &str) -> &str {
    let light = DARK.iter().find_map(|dark| name.strip_suffix(dark));
    light.unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::{is_dark_name, light_name};

    #[test]
    fn a_dark_theme_is_known_by_its_name() {
        assert!(is_dark_name("Adwaita-dark") && is_dark_name("Breeze-Dark"));
        assert!(!is_dark_name("Adwaita") && !is_dark_name("Darkroom"));
        assert_eq!(light_name("Yaru-dark"), "Yaru");
        assert_eq!(light_name("Yaru"), "Yaru");
    }
}
