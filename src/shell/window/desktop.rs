//! Hiding the window, as the desktop does it.

#[cfg(target_os = "linux")]
use super::hyprland;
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
