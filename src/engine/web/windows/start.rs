//! Starting the engine: where it keeps things and what it leaves out.

use super::context::WebContext;
use crate::settings::config::Config;
use anyhow::{Context as _, Result};
use std::cell::Cell;
use std::path::PathBuf;

/// Parts of Edge that would show beside or over a page. The last one lets pages stop drawing
/// when their window is covered, as that of a hidden browser always is.
const LEFT_OUT: &str = "msWebOOUI,msPdfOOUI,msEdgeSidebarV2,CalculateNativeWinOcclusion";
const PRIVATE: &str = "browai-private-";

thread_local! {
    static HIDDEN: Cell<bool> = const { Cell::new(false) };
}

/// Whether nobody sees the pages, so that they have to be drawn out of sight.
pub fn is_hidden() -> bool {
    HIDDEN.get()
}

/// Whether the engine can do voice and video calls.
pub fn can_call() -> bool {
    true
}

/// Has to run first, before GTK starts.
pub fn prepare(hidden: bool) {
    HIDDEN.set(hidden);
}

pub fn web_context(config: &Config) -> Result<WebContext> {
    let folder = match &config.profile_dir {
        Some(folder) => folder.join("engine"),
        None => private_folder()?,
    };
    // As on Linux: whoever scrolls sees at once where that led, and a page that did not open
    // is not asked for again behind the back of whoever goes on.
    let mut arguments = format!(
        "--disable-features={LEFT_OUT} --disable-smooth-scrolling --disable-auto-reload"
    );
    if let Some(proxy) = &config.proxy {
        // Calls would go around it and show the address it hides.
        arguments.push_str(&format!(
            " --proxy-server={proxy} --force-webrtc-ip-handling-policy=disable_non_proxied_udp"
        ));
    }
    WebContext::new(&folder, arguments, config.profile_dir.is_none())
}

/// A folder for a private window. Those that others left behind when they were ended go now,
/// as Windows does not let go of a folder that is in use.
fn private_folder() -> Result<PathBuf> {
    let place = std::env::temp_dir();
    let old = std::fs::read_dir(&place).into_iter().flatten().flatten();
    for old in old.filter(|old| old.file_name().to_string_lossy().starts_with(PRIVATE)) {
        // Another private window may be open. Its lock keeps everything where it is.
        if std::fs::remove_file(old.path().join("lock")).is_ok() {
            let _ = std::fs::remove_dir_all(old.path());
        }
    }
    let folder = place.join(format!("{PRIVATE}{}", std::process::id()));
    std::fs::create_dir_all(&folder).context("a private window has no folder to work in")?;
    Ok(folder)
}
