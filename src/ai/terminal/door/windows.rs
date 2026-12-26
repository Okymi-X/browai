//! A named pipe. Its name cannot be guessed; it is written into the person's own folder,
//! which others cannot read, and the pipe refuses other computers.

use crate::ai::pipes;
use anyhow::{Context as _, Result};
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use windows::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, DETACHED_PROCESS};

fn note(folder: &Path) -> PathBuf {
    folder.join("door")
}

/// The folder is one of the person's own, where Windows lets nobody else in.
pub fn make_private(folder: &Path) -> Result<()> {
    Ok(std::fs::create_dir_all(folder)?)
}

/// Leaves the program running when the terminal it was started from is closed.
pub fn set_free(command: &mut Command) {
    pipes::keep();
    command.creation_flags(DETACHED_PROCESS.0 | CREATE_NEW_PROCESS_GROUP.0);
}

/// Connects to the window that listens there.
pub fn call(_: &str, folder: &Path) -> io::Result<File> {
    let name = std::fs::read_to_string(note(folder))?;
    OpenOptions::new().read(true).write(true).open(name)
}

pub struct Door {
    name: String,
    waiting: NamedPipeServer,
}

impl Door {
    pub fn open(name: &str, folder: &Path) -> Result<Self> {
        let mut secret = [0; 16];
        getrandom::fill(&mut secret).context("no random numbers")?;
        let secret: String = secret.iter().map(|byte| format!("{byte:02x}")).collect();
        let name = format!(r"\\.\pipe\browai-{name}-{secret}");
        let waiting = ServerOptions::new()
            .first_pipe_instance(true)
            .reject_remote_clients(true)
            .create(&name)
            .context("cannot listen to the terminal")?;
        std::fs::write(note(folder), &name)?;
        Ok(Self { name, waiting })
    }

    pub async fn next(&mut self) -> Result<NamedPipeServer> {
        self.waiting.connect().await?;
        // The next one has to be there before this one is served, or a caller finds nobody.
        let next = ServerOptions::new()
            .reject_remote_clients(true)
            .create(&self.name)?;
        Ok(std::mem::replace(&mut self.waiting, next))
    }
}
