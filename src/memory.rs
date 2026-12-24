//! Memory used by this process and the engine processes it started.

use std::collections::HashMap;
use std::fs;

pub struct Process {
    pub name: String,
    pub id: u32,
    /// Proportional set size: shared memory is divided among the processes using it.
    pub kilobytes: u64,
}

/// This process and everything below it, largest first. Empty when /proc is not there.
pub fn processes() -> Vec<Process> {
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    let all = fs::read_dir("/proc").into_iter().flatten().flatten();
    for id in all.filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok()) {
        if let Some(parent) = parent_of(id) {
            children.entry(parent).or_default().push(id);
        }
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

fn parent_of(id: u32) -> Option<u32> {
    let stat = fs::read_to_string(format!("/proc/{id}/stat")).ok()?;
    // The name may contain spaces; the fields after the last parenthesis do not.
    stat.rsplit_once(')')?
        .1
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()
}

fn measure(id: u32) -> Option<Process> {
    let usage = fs::read_to_string(format!("/proc/{id}/smaps_rollup")).ok()?;
    let line = usage.lines().find_map(|line| line.strip_prefix("Pss:"))?;
    Some(Process {
        name: fs::read_to_string(format!("/proc/{id}/comm"))
            .ok()?
            .trim()
            .to_owned(),
        id,
        kilobytes: line.split_whitespace().next()?.parse().ok()?,
    })
}
