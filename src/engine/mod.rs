//! Sets up the page engine: profile folder and lock, site data, memory limits, sandbox.

pub mod blocking;
pub mod memory;
pub(crate) mod raw;
pub mod web;

use crate::settings::config::Config;
use anyhow::{Context as _, Result};
use gtk::glib;
use gtk::prelude::*;
use std::fs::{File, TryLockError};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use crate::engine::web::{
    CacheModel, CookieManagerExt, CookiePersistentStorage, MemoryPressureSettings,
    NetworkProxyMode, NetworkProxySettings, WebContext, WebContextExt, WebsiteDataManager,
    WebsiteDataManagerExt,
};

/// Chooses which graphics drivers the libraries load.
const DRIVERS: &str = "__EGL_VENDOR_LIBRARY_FILENAMES";
const MESA: &str = "/usr/share/glvnd/egl_vendor.d/50_mesa.json";
const NVIDIA: &str = "0x10de";

const PRIVATE_NAME: &str = "Browai, private";

/// The system waits 5 seconds before it asks for the address of a site again. On a network
/// that loses packets, that made pages stand still and fail.
const NAME_LOOKUPS: &str = "RES_OPTIONS";
const ASK_AGAIN_SOON: &str = "timeout:1 attempts:4";

/// The engine's shortest way for video pictures leaves H.264, the most common format, without
/// a picture on Mesa drivers (WebKitGTK 2.54): it plays, and the page stays empty there.
const SHORT_VIDEO_WAY_OFF: &str = "WEBKIT_GST_DMABUF_SINK_DISABLED";

/// Whether the engine was built with voice and video calls. Older packages are not.
pub fn can_call() -> bool {
    raw::is_built_with("PeerConnection")
}

/// Has to run first, before GTK starts.
pub fn prepare(hidden: bool) {
    for (name, value) in [(NAME_LOOKUPS, ASK_AGAIN_SOON), (SHORT_VIDEO_WAY_OFF, "1")] {
        if std::env::var_os(name).is_none() {
            raw::tell_engine(name, value);
        }
    }
    if !hidden {
        return;
    }
    // A hidden window has no OpenGL to receive pictures otherwise.
    raw::tell_engine("WEBKIT_DMABUF_RENDERER_FORCE_SHM", "1");
    // The NVIDIA driver takes about 70 MB in every page process, for pictures that go
    // through ordinary memory anyway.
    if std::env::var_os(DRIVERS).is_none() && Path::new(MESA).is_file() && has_other_graphics() {
        raw::tell_engine(DRIVERS, MESA);
    }
}

/// Whether the computer has a graphics unit that Mesa can use. Without one Mesa would
/// draw with the processor, which takes more memory than it saves.
fn has_other_graphics() -> bool {
    let Ok(units) = std::fs::read_dir("/sys/class/drm") else {
        return false;
    };
    let mut vendors = units
        .flatten()
        .filter_map(|unit| std::fs::read_to_string(unit.path().join("device/vendor")).ok());
    vendors.any(|vendor| vendor.trim() != NVIDIA)
}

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

/// The engine drops caches and collects garbage when one of its processes passes 150 MB,
/// and does so thoroughly from 250 MB. Nothing is ever killed for its size.
fn memory_limits() -> MemoryPressureSettings {
    const LIMIT_MB: u32 = 500;
    let mut limits = MemoryPressureSettings::new();
    limits.set_memory_limit(LIMIT_MB);
    limits.set_conservative_threshold(0.3);
    limits.set_strict_threshold(0.5);
    limits
}

pub fn web_context(config: &Config) -> Result<WebContext> {
    let data = match &config.profile_dir {
        Some(folder) => {
            let folder = folder
                .to_str()
                .context("the profile path is not valid UTF-8")?;
            WebsiteDataManager::builder()
                .base_data_directory(folder)
                .base_cache_directory(format!("{folder}/cache"))
                .build()
        }
        None => WebsiteDataManager::new_ephemeral(),
    };
    let mut pressure = memory_limits();
    WebsiteDataManager::set_memory_pressure_settings(&mut pressure);
    let context = WebContext::builder()
        .website_data_manager(&data)
        .memory_pressure_settings(&pressure)
        .build();
    if let (Some(folder), Some(cookies)) = (&config.profile_dir, context.cookie_manager()) {
        let file = folder.join("cookies.sqlite");
        cookies.set_persistent_storage(&file.to_string_lossy(), CookiePersistentStorage::Sqlite);
    }
    if let Some(folder) = &config.profile_dir {
        context.set_favicon_database_directory(folder.join("icons").to_str());
    }
    if let Some(proxy) = &config.proxy {
        let mut settings = NetworkProxySettings::new(Some(proxy), &[]);
        data.set_network_proxy_settings(NetworkProxyMode::Custom, Some(&mut settings));
    }
    context.set_cache_model(CacheModel::DocumentViewer);
    let home = std::env::home_dir().unwrap_or_default();
    // The engine refuses to open the whole home folder to pages.
    for root in config.upload_roots.iter().filter(|r| !home.starts_with(r)) {
        context.add_path_to_sandbox(root, true);
    }
    context.set_sandbox_enabled(sandbox_tools_exist());
    Ok(context)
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

fn private_folder(folder: &Path) -> Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)
        .with_context(|| format!("cannot create the profile folder {}", folder.display()))
}

fn sandbox_tools_exist() -> bool {
    let exists = |tool: &str| {
        std::env::var_os("PATH")
            .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(tool).is_file()))
    };
    let available = exists("bwrap") && exists("xdg-dbus-proxy");
    if !available {
        eprintln!("browai: bwrap or xdg-dbus-proxy is missing, so pages run without a sandbox");
    }
    available
}
