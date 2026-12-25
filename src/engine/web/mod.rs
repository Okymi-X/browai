//! The engine that draws pages, under one set of names: WebKitGTK on Linux, and WebView2,
//! which is part of the system, on Windows. Nothing else in the browser names either.

#[cfg(target_os = "linux")]
pub use webkit2gtk::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;
