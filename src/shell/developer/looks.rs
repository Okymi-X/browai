//! The look of the engine's web inspector on Linux, where it reads a style sheet that can be
//! replaced.

use crate::engine::raw;
use crate::shell::{DARK, LIGHT};
use anyhow::{Context as _, Result, anyhow};
use gtk::{gio, glib};

/// The style sheet inside the engine, which its inspector reads.
const ENGINE_STYLE: &str = "/org/webkit/inspector/UserInterface/Main.css";
/// Makes GLib read a file in place of something built into a library.
const REPLACEMENTS: &str = "G_RESOURCE_OVERLAYS";
/// What GLib prints in every process that follows the variable.
pub const NOTICE: &str = "Adding GResources overlay";
const STYLE: &str = include_str!("inspector.css");

/// Gives the engine's processes a style sheet for the inspector. Has to run before GTK
/// starts. Without it the inspector works and looks as the engine made it.
pub fn dress() {
    // Someone who is working on the engine or on this style sheet has their own.
    if std::env::var_os(REPLACEMENTS).is_some() {
        return;
    }
    match write_style() {
        Ok(file) => raw::tell_engine(REPLACEMENTS, &format!("{ENGINE_STYLE}={file}")),
        Err(error) => eprintln!("browai: the inspector keeps the look of the engine: {error:#}"),
    }
}

/// What the engine brings along, which `inspector.css` is written for.
pub fn original_style() -> Result<glib::Bytes> {
    gio::resources_lookup_data(ENGINE_STYLE, gio::ResourceLookupFlags::NONE)
        .context("the engine has no style sheet for its inspector")
}

/// Writes it to the folder of the session, which only the person can enter and which is
/// empty again after signing out.
fn write_style() -> Result<String> {
    let file = glib::user_runtime_dir().join("browai-inspector.css");
    let original = original_style()?;
    let sheet = format!(
        "{}\n:root {{ {} }}\n@media (prefers-color-scheme: dark) {{ :root {{ {} }} }}\n{STYLE}",
        String::from_utf8_lossy(&original),
        variables(LIGHT),
        variables(DARK),
    );
    // Whole or not at all: another browser may be reading it.
    glib::file_set_contents(&file, sheet.as_bytes())?;
    let name = file.into_os_string().into_string();
    name.map_err(|_| anyhow!("the folder of the session has an unreadable name"))
}

/// The colours of the window in the words of a web page.
fn variables(colors: &str) -> String {
    colors
        .split("@define-color")
        .filter_map(|color| color.trim().trim_end_matches(';').split_once(' '))
        .map(|(name, value)| format!("--browai-{name}: {value};"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_of_the_window_become_variables() {
        let made = variables("@define-color surface #e9eaf0;\n  @define-color on_ai #ffffff;");
        assert_eq!(made, "--browai-surface: #e9eaf0;--browai-on_ai: #ffffff;");
    }
}
