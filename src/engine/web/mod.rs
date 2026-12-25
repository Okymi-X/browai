//! The engine that draws pages, under one set of names: WebKitGTK on Linux, and WebView2,
//! which is part of the system, on Windows. Nothing else in the browser names either.

mod wish;
pub use wish::Wish;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;
