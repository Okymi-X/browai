//! Hiding the window. Hyprland has no minimized windows; there it goes to the scratchpad,
//! the workspace that desktop keeps for windows out of sight.

use anyhow::{Context, Result, bail};
use gtk::prelude::*;
use std::env;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The desktop answers at once or not at all.
const ANSWER: Duration = Duration::from_millis(500);

/// What the control that hides the window says.
pub fn hiding() -> &'static str {
    if hyprland().is_some() {
        "Hide in the scratchpad"
    } else {
        "Hide"
    }
}

pub fn hide(window: &gtk::Window) -> Result<()> {
    match hyprland() {
        Some(socket) => to_scratchpad(&socket),
        None => {
            window.iconify();
            Ok(())
        }
    }
}

/// Where Hyprland takes commands, if this is Hyprland.
fn hyprland() -> Option<PathBuf> {
    let session = env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
    let run = env::var_os("XDG_RUNTIME_DIR")?;
    // The session may have been started from Hyprland and show its windows elsewhere.
    env::var_os("WAYLAND_DISPLAY")?;
    let socket = Path::new(&run)
        .join("hypr")
        .join(session)
        .join(".socket.sock");
    socket.exists().then_some(socket)
}

fn to_scratchpad(socket: &Path) -> Result<()> {
    let window = std::process::id();
    let commands = [
        format!(
            "dispatch hl.dsp.window.move({{ workspace = \"special:scratchpad\", follow = false, window = \"pid:{window}\" }})"
        ),
        // Before its configuration was written in Lua.
        format!("dispatch movetoworkspacesilent special:scratchpad,pid:{window}"),
    ];
    for command in &commands {
        if ask(socket, command).context("Hyprland does not answer")? == "ok" {
            return Ok(());
        }
    }
    bail!("Hyprland did not hide the window");
}

fn ask(socket: &Path, command: &str) -> std::io::Result<String> {
    let mut stream = UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(ANSWER))?;
    stream.set_write_timeout(Some(ANSWER))?;
    stream.write_all(command.as_bytes())?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer)?;
    Ok(answer.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    /// A desktop that answers each command with the next of `answers`.
    fn hide_with(name: &str, answers: &'static [&str]) -> (Result<()>, usize) {
        let socket = env::temp_dir().join(format!("browai-{name}-{}", std::process::id()));
        let desktop = UnixListener::bind(&socket).unwrap();
        let answering = std::thread::spawn(move || {
            for answer in answers {
                let (mut stream, _) = desktop.accept().unwrap();
                let mut command = [0; 256];
                let length = stream.read(&mut command).unwrap();
                assert!(command[..length].starts_with(b"dispatch "));
                stream.write_all(answer.as_bytes()).unwrap();
            }
            answers.len()
        });
        let hidden = to_scratchpad(&socket);
        let asked = answering.join().unwrap();
        std::fs::remove_file(&socket).unwrap();
        (hidden, asked)
    }

    #[test]
    fn both_kinds_of_hyprland_hide_the_window() {
        assert!(hide_with("new", &["ok"]).0.is_ok());
        assert!(hide_with("old", &["error: unknown", "ok\n"]).0.is_ok());
        assert!(hide_with("none", &["error", "error"]).0.is_err());
    }
}
