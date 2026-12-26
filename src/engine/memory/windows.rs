//! What Windows says about processes.

use super::Process;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

/// Every process and what started it.
pub fn parents() -> Vec<(u32, u32)> {
    let all = entries().into_iter();
    all.map(|one| (one.th32ProcessID, one.th32ParentProcessID))
        .filter(|(id, parent)| id != parent)
        .collect()
}

pub fn measure(id: u32) -> Option<Process> {
    let entry = entries().into_iter().find(|one| one.th32ProcessID == id)?;
    let mut usage = PROCESS_MEMORY_COUNTERS_EX2::default();
    let size = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
    // SAFETY: the handle is closed here, and the call writes at most `size` bytes to a
    // struct that starts with the one it names.
    let is_known = unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
        let is_known = K32GetProcessMemoryInfo(process, (&raw mut usage).cast(), size);
        // Nothing can be done about a handle that does not close.
        let _ = CloseHandle(process);
        is_known.as_bool()
    };
    let name = entry.szExeFile;
    let end = name.iter().position(|unit| *unit == 0);
    is_known.then(|| Process {
        name: String::from_utf16_lossy(&name[..end.unwrap_or(name.len())]),
        id,
        kilobytes: usage.PrivateWorkingSetSize as u64 / 1024,
    })
}

fn entries() -> Vec<PROCESSENTRY32W> {
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut all = Vec::new();
    // SAFETY: the list is closed here, and `entry` says how large it is.
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return all;
        };
        let mut next = Process32FirstW(list, &mut entry);
        while next.is_ok() {
            all.push(entry);
            next = Process32NextW(list, &mut entry);
        }
        let _ = CloseHandle(list);
    }
    all
}
