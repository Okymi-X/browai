//! Memory used by this process and the engine processes it started.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux::{measure, parents};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::{measure, parents};

use std::collections::HashMap;

pub struct Process {
    pub name: String,
    pub id: u32,
    /// Without what it only shares with others.
    pub kilobytes: u64,
}

/// This process and everything below it, largest first. Empty when the system does not say.
pub fn processes() -> Vec<Process> {
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for (id, parent) in parents() {
        children.entry(parent).or_default().push(id);
    }
    let mut family = vec![std::process::id()];
    let mut next = 0;
    while let Some(id) = family.get(next) {
        family.extend(children.remove(id).unwrap_or_default());
        next += 1;
    }
    let mut processes: Vec<_> = family.into_iter().filter_map(measure).collect();
    processes.sort_by_key(|process| std::cmp::Reverse(process.kilobytes));
    processes
}
