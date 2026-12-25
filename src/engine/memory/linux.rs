//! What /proc says about processes.

use super::Process;
use std::fs;

/// Every process and what started it.
pub fn parents() -> Vec<(u32, u32)> {
    let all = fs::read_dir("/proc").into_iter().flatten().flatten();
    all.filter_map(|entry| {
        let id = entry.file_name().to_str()?.parse().ok()?;
        Some((id, parent_of(id)?))
    })
    .collect()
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

/// Shared memory is divided among the processes using it.
pub fn measure(id: u32) -> Option<Process> {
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
