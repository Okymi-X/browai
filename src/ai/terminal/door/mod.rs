//! Where a window listens to the terminal. Never a port: other computers and other people
//! on this one cannot reach it.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{Door, call, make_private, set_free};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{Door, call, make_private, set_free};
