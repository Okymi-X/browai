//! Sets up the page engine: profile folder and lock, site data, memory limits, sandbox.

pub mod blocking;
pub mod memory;
pub(crate) mod raw;
pub mod web;

pub use web::{can_call, prepare, web_context};

use anyhow::{Context as _, Result};
use gtk::glib;
use gtk::prelude::*;
use std::fs::{File, TryLockError};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const PRIVATE_NAME: &str = "Browai, private";

/// Two browsers writing one profile would damage it. `None` means it is in use.
pub fn claim_profile(folder: &Path) -> Result<Option<File>> {
    private_folder(folder)?;
    let path = folder.join("lock");
    let lock = File::create(&path).with_context(|| format!("cannot write {}", path.display()))?;
    match lock.try_lock() {
        Ok(()) => Ok(Some(lock)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error).context("cannot lock the profile"),
    }
}

/// GTK puts every page that is printed to a file on the desktop's list of recent files. What
/// a private window has done does not belong there. Its own name tells its entries from those
/// of other windows.
pub fn forget_recent_files() {
    if glib::application_name().as_deref() == Some(PRIVATE_NAME) {
        return;
    }
    glib::set_application_name(PRIVATE_NAME);
    let start = SystemTime::now().duration_since(UNIX_EPOCH);
    let start = start.map_or(0, |time| time.as_secs() as i64);
    let Some(files) = gtk::RecentManager::default() else {
        return;
    };
    files.connect_changed(move |files| {
        // Asked about an entry of another program, GTK would complain and name the file.
        let items = files.items().into_iter();
        for file in items.filter(|file| file.has_application(PRIVATE_NAME)) {
            let entry = file.application_info(PRIVATE_NAME);
            let is_ours = entry.is_some_and(|(_, _, time)| time >= start);
            if let Some(address) = file.uri().filter(|_| is_ours) {
                // The only possible failure is that it is gone already.
                let _ = files.remove_item(&address);
            }
        }
    });
}

/// Only the person can read it. On Windows it lies in their own folder, which says so.
fn private_folder(folder: &Path) -> Result<()> {
    let mut maker = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut maker, 0o700);
    maker
        .recursive(true)
        .create(folder)
        .with_context(|| format!("cannot create the profile folder {}", folder.display()))
}
