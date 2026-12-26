//! A socket in the folder of the running session, which only its person can enter.

use anyhow::{Context as _, Result, bail};
use std::fs::DirBuilder;
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::os::unix::net::UnixStream as Caller;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use tokio::net::{UnixListener, UnixStream};

const ONLY_MINE: u32 = 0o700;

fn socket(folder: &Path) -> PathBuf {
    folder.join("door")
}

/// Makes a folder that nobody else can look into, or makes sure that it is one.
pub fn make_private(folder: &Path) -> Result<()> {
    DirBuilder::new()
        .recursive(true)
        .mode(ONLY_MINE)
        .create(folder)?;
    let found = std::fs::symlink_metadata(folder)?;
    if !found.is_dir() || found.uid() != rustix::process::getuid().as_raw() {
        bail!("it belongs to somebody else");
    }
    if found.permissions().mode() & 0o077 != 0 {
        std::fs::set_permissions(folder, PermissionsExt::from_mode(ONLY_MINE))?;
    }
    Ok(())
}

/// Leaves the program running when the terminal it was started from is closed.
pub fn set_free(command: &mut Command) {
    command.process_group(0);
}

/// Connects to the window that listens there.
pub fn call(_: &str, folder: &Path) -> io::Result<Caller> {
    Caller::connect(socket(folder))
}

pub struct Door(UnixListener);

impl Door {
    pub fn open(name: &str, folder: &Path) -> Result<Self> {
        if call(name, folder).is_ok() {
            bail!("another window listens there already");
        }
        let path = socket(folder);
        // Left behind by a window that ended without being closed.
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path).context("cannot listen to the terminal")?;
        Ok(Self(listener))
    }

    /// The next caller who is the person this window belongs to.
    pub async fn next(&mut self) -> Result<UnixStream> {
        loop {
            let (caller, _) = self.0.accept().await?;
            let is_mine = caller
                .peer_cred()
                .is_ok_and(|peer| peer.uid() == rustix::process::getuid().as_raw());
            if is_mine {
                return Ok(caller);
            }
        }
    }
}
