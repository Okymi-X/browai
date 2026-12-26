//! Hiding the window and covering the screen with it, as the desktop does it.

#[cfg(target_os = "linux")]
use super::hyprland;
#[cfg(windows)]
use super::taskbar;
use anyhow::Result;
use gtk::prelude::*;

/// What the control that hides the window says.
pub fn hiding() -> &'static str {
    #[cfg(target_os = "linux")]
    if hyprland::socket().is_some() {
        return "Hide in the scratchpad";
    }
    "Hide"
}

pub fn hide(window: &gtk::Window) -> Result<()> {
    #[cfg(target_os = "linux")]
    if let Some(socket) = hyprland::socket() {
        return hyprland::to_scratchpad(&socket);
    }
    window.iconify();
    Ok(())
}

/// The window over the whole screen, or back in its place.
pub fn cover_screen(window: &gtk::Window, covers: bool) {
    #[cfg(windows)]
    taskbar::stay_in_front(window, !covers);
    if covers {
        window.fullscreen();
    } else {
        window.unfullscreen();
    }
}

/// Tells the desktop, once the window exists, that it only covers the screen when asked to.
pub fn leave_room(window: &gtk::Window) {
    #[cfg(windows)]
    window.connect_realize(|window| taskbar::stay_in_front(window, true));
    #[cfg(not(windows))]
    let _ = window;
}
