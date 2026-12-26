//! The way to the AI: standard input and output, as whoever started the browser set them up.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{client_is_connected, find_terminal, take};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{client_is_connected, find_terminal, keep, take};
