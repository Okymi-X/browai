//! Starting the engine: site data, memory limits, sandbox and graphics.

use crate::engine::raw;
use crate::settings::config::Config;
use anyhow::{Context as _, Result};
use gtk::glib::translate::{IntoGlib, ToGlibPtr};
use std::ffi::CStr;
use std::path::Path;
use webkit2gtk::{
    CacheModel, CookieManagerExt, CookiePersistentStorage, MemoryPressureSettings,
    NetworkProxyMode, NetworkProxySettings, Settings, SettingsExt, WebContext, WebContextExt,
    WebsiteDataManager, WebsiteDataManagerExt,
};
use webkit2gtk_sys as ffi;

/// Chooses which graphics drivers the libraries load.
const DRIVERS: &str = "__EGL_VENDOR_LIBRARY_FILENAMES";
const MESA: &str = "/usr/share/glvnd/egl_vendor.d/50_mesa.json";
const NVIDIA: &str = "0x10de";

/// The system waits 5 seconds before it asks for the address of a site again. On a network
/// that loses packets, that made pages stand still and fail.
const NAME_LOOKUPS: &str = "RES_OPTIONS";
const ASK_AGAIN_SOON: &str = "timeout:1 attempts:4";

/// The engine's shortest way for video pictures leaves H.264, the most common format, without
/// a picture on Mesa drivers (WebKitGTK 2.54): it plays, and the page stays empty there.
const SHORT_VIDEO_WAY_OFF: &str = "WEBKIT_GST_DMABUF_SINK_DISABLED";

/// Whether the engine was built with voice and video calls. Older packages are not.
pub fn can_call() -> bool {
    is_built_with("PeerConnection")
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

/// How pages are to behave, before anything is set for their site.
pub fn new_settings() -> Settings {
    let settings = Settings::new();
    settings.set_enable_webrtc(false);
    // Pages kept for the back button cost memory and would answer with stale content.
    settings.set_enable_page_cache(false);
    settings.set_enable_write_console_messages_to_stdout(true);
    settings.set_enable_developer_extras(true);
    settings.set_enable_smooth_scrolling(false);
    settings.set_enable_media_stream(true);
    settings.set_javascript_can_access_clipboard(true);
    // Sites use `navigator.storage` without asking first, as every other browser has it.
    switch_on(
        &settings,
        &["StorageAPI", "StorageAPIEstimate", "RequestIdleCallback"],
    );
    settings
}
/// Switches on parts of the engine that it has but leaves off. Unknown names do nothing, as
/// the list differs between its versions. The bindings do not wrap these types.
fn switch_on(settings: &Settings, names: &[&str]) {
    each_feature(|feature, name| {
        if names.contains(&name) {
            let settings = settings.to_glib_none().0;
            // SAFETY: the settings are alive, and the feature is while this runs.
            unsafe {
                ffi::webkit_settings_set_feature_enabled(settings, feature, true.into_glib());
            }
        }
    });
}

/// Whether the engine was built with this. Distributions leave parts out.
fn is_built_with(name: &str) -> bool {
    let mut is_there = false;
    each_feature(|_, known| is_there |= known == name);
    is_there
}

fn each_feature(mut run: impl FnMut(*mut ffi::WebKitFeature, &str)) {
    // SAFETY: the list and its features are valid until the reference received here is
    // released at the end; identifiers are strings of the features, read before that.
    unsafe {
        let list = ffi::webkit_settings_get_all_features();
        for index in 0..ffi::webkit_feature_list_get_length(list) {
            let feature = ffi::webkit_feature_list_get(list, index);
            let name = CStr::from_ptr(ffi::webkit_feature_get_identifier(feature));
            run(feature, name.to_str().unwrap_or_default());
        }
        ffi::webkit_feature_list_unref(list);
    }
}
