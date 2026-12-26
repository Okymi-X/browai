//! The place where the system keeps the secrets of a person. An entry is found by what is
//! known about it.

use std::collections::HashMap;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{clear, lookup, search, store};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{clear, lookup, search, store};

pub type About<'a> = HashMap<&'a str, &'a str>;
