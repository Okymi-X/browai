//! A browser for an AI and the person beside it. docs/ARCHITECTURE.md is the map.

// The engine of Windows has the names of the one of Linux, but fewer traits and cases.
#![cfg_attr(windows, allow(unused_imports, unreachable_patterns))]

pub mod ai;
pub mod browser;
pub mod control;
pub mod devtools;
pub mod engine;
pub mod format;
pub mod keys;
pub mod page;
pub mod settings;
pub mod shell;
pub mod sight;
