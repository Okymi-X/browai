//! Links through the folder of the profile, which only the person can write to. A window that
//! takes links has a folder for them there and looks when something is put into it.

use super::SCHEMES;
use crate::browser::Browser;
use anyhow::{Context as _, Result};
use gtk::gio::{self, prelude::*};
use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
use windows_registry::CURRENT_USER;

const FOLDER: &str = "links";
const KIND: &str = "link";
const PATIENCE: Duration = Duration::from_secs(3);
const POLL: Duration = Duration::from_millis(40);

/// How Windows knows Browai as a browser.
const NAME: &str = "Browai";
const OPENS: &str = "BrowaiLink";
const CLASSES: &str = r"Software\Classes";
const CLIENT: &str = r"Software\Clients\StartMenuInternet\Browai";
const REGISTERED: &str = r"Software\RegisteredApplications";
const CHOICES: &str = r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations";

/// Gives an address to the window that has this profile, or only brings that to the front.
/// Returns false when there is none, or when it is the AI's.
pub fn pass_on(profile: &Path, address: Option<&str>) -> bool {
    let folder = profile.join(FOLDER);
    if !folder.is_dir() || !is_in_use(profile) {
        return false;
    }
    // SAFETY: takes a number and nothing else. This program was just started by the person,
    // and may let the window that is open come to the front in its place.
    if let Err(error) = unsafe { AllowSetForegroundWindow(ASFW_ANY) } {
        eprintln!("browai: the window may stay in the background: {error}");
    }
    let Ok(link) = write(&folder, address.unwrap_or_default()) else {
        return false;
    };
    let started = Instant::now();
    while started.elapsed() < PATIENCE {
        if !link.exists() {
            return true;
        }
        thread::sleep(POLL);
    }
    // Nobody took it, so it is not to be taken later either.
    fs::remove_file(&link).is_err()
}

fn is_in_use(profile: &Path) -> bool {
    let lock = File::options().write(true).open(profile.join("lock"));
    lock.is_ok_and(|lock| matches!(lock.try_lock(), Err(TryLockError::WouldBlock)))
}

/// Whole or not at all: the window looks as soon as there is a file of this kind.
fn write(folder: &Path, address: &str) -> std::io::Result<PathBuf> {
    let time = SystemTime::now().duration_since(UNIX_EPOCH);
    let time = time.map_or(0, |time| time.as_nanos());
    let file = folder.join(format!("{time}-{}", std::process::id()));
    fs::write(&file, address)?;
    let link = file.with_extension(KIND);
    fs::rename(file, &link)?;
    Ok(link)
}

fn watch(folder: &Path) -> Result<gio::FileMonitor> {
    fs::create_dir(folder)?;
    let (how, nothing) = (gio::FileMonitorFlags::NONE, gio::Cancellable::NONE);
    Ok(gio::File::for_path(folder).monitor_directory(how, nothing)?)
}

/// Takes links from now on. Not being able to is no reason not to start.
pub fn receive(browser: &Rc<Browser>) {
    let Some(profile) = &browser.config.profile_dir else {
        return;
    };
    let folder = profile.join(FOLDER);
    // Left over from a window that did not end well.
    let _ = fs::remove_dir_all(&folder);
    let monitor = match watch(&folder) {
        Ok(monitor) => monitor,
        Err(error) => {
            eprintln!("browai: links of other programs open in a new window: {error:#}");
            return;
        }
    };
    let owner = Rc::downgrade(browser);
    let watching = monitor.clone();
    monitor.connect_changed(move |_, _, _, _| {
        // Watches as long as this holds it.
        let _ = &watching;
        if let Some(browser) = owner.upgrade() {
            for address in waiting(&folder) {
                let typed: Vec<String> = Some(address)
                    .filter(|a| !a.is_empty())
                    .into_iter()
                    .collect();
                browser.tell(browser.take_links(&typed, None));
            }
        }
    });
}

/// What was put there. It is gone afterwards, which is the answer.
fn waiting(folder: &Path) -> Vec<String> {
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    let links = files
        .map(|file| file.path())
        .filter(|path| path.extension().is_some_and(|kind| kind == KIND));
    links
        .filter_map(|link| {
            let address = fs::read_to_string(&link).ok()?;
            fs::remove_file(&link).ok()?;
            Some(address)
        })
        .collect()
}

/// Whether Windows opens links here.
pub fn is_default() -> Option<bool> {
    let opens = |scheme: &&str| {
        let choice = CURRENT_USER.open(format!(r"{CHOICES}\{scheme}\UserChoice"));
        choice
            .and_then(|choice| choice.get_string("ProgId"))
            .ok()
            .as_deref()
            == Some(OPENS)
    };
    Some(SCHEMES.iter().all(opens))
}

/// Tells Windows what Browai can open, and shows the page of its settings where only the
/// person can choose it.
pub fn become_default() -> Result<()> {
    let program = std::env::current_exe().context("cannot find where Browai is")?;
    let program = program.to_string_lossy();
    let command = format!("\"{program}\" \"%1\"");
    let icon = format!("{program},0");
    let texts = [
        (format!(r"{CLASSES}\{OPENS}"), "", "Web page"),
        (format!(r"{CLASSES}\{OPENS}\DefaultIcon"), "", &icon),
        (
            format!(r"{CLASSES}\{OPENS}\shell\open\command"),
            "",
            &command,
        ),
        (CLIENT.to_owned(), "", NAME),
        (format!(r"{CLIENT}\DefaultIcon"), "", &icon),
        (
            format!(r"{CLIENT}\shell\open\command"),
            "",
            &format!("\"{program}\""),
        ),
        (format!(r"{CLIENT}\Capabilities"), "ApplicationName", NAME),
        (format!(r"{CLIENT}\Capabilities"), "ApplicationIcon", &icon),
        (
            format!(r"{CLIENT}\Capabilities"),
            "ApplicationDescription",
            "A browser for you and your AI",
        ),
        (
            format!(r"{CLIENT}\Capabilities\URLAssociations"),
            SCHEMES[0],
            OPENS,
        ),
        (
            format!(r"{CLIENT}\Capabilities\URLAssociations"),
            SCHEMES[1],
            OPENS,
        ),
        (
            REGISTERED.to_owned(),
            NAME,
            &format!(r"{CLIENT}\Capabilities"),
        ),
    ];
    for (place, name, text) in texts {
        let place = CURRENT_USER.create(place);
        place
            .and_then(|place| place.set_string(name, text))
            .context("Windows did not take the registration")?;
    }
    Command::new("explorer.exe")
        .arg("ms-settings:defaultapps?registeredAppUser=Browai")
        .spawn()
        .context("the settings of Windows did not open")?;
    Ok(())
}
