//! The window itself: its frame, where it stands, and the keyboard's way through it.

pub mod desktop;
pub mod focus;
pub mod frame;
pub mod grip;
#[cfg(target_os = "linux")]
mod hyprland;
pub mod offstage;
pub mod shortcuts;
#[cfg(windows)]
mod taskbar;
