//! What the browser remembers between runs: visited pages, bookmarks and open tabs.
//! Without a profile it remembers them only until it closes.

use anyhow::{Context, Result};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const KEPT_VISITS: usize = 5000;
const VISITS: &str = "history.jsonl";
const BOOKMARKS: &str = "bookmarks.json";
const TABS: &str = "tabs.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Visit {
    pub address: String,
    pub title: String,
    /// Seconds since 1970.
    pub at: u64,
    /// Visited while the person was driving, which the AI must not see.
    pub person: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bookmark {
    pub address: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedTab {
    pub address: String,
    pub title: String,
    /// Position in the list of spaces.
    pub space: usize,
    pub pinned: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedTabs {
    pub spaces: Vec<String>,
    pub tabs: Vec<SavedTab>,
}

#[derive(Default)]
pub struct Library {
    folder: Option<PathBuf>,
    visits: RefCell<Vec<Visit>>,
    bookmarks: RefCell<Vec<Bookmark>>,
    tabs: RefCell<SavedTabs>,
}

impl Library {
    /// Reads what an earlier run left. A damaged file is reported and starts empty.
    pub fn open(folder: Option<&Path>) -> Self {
        let Some(folder) = folder else {
            return Self::default();
        };
        let library = Self {
            folder: Some(folder.to_owned()),
            visits: RefCell::new(read_visits(&folder.join(VISITS))),
            bookmarks: RefCell::new(read(&folder.join(BOOKMARKS))),
            tabs: RefCell::new(read(&folder.join(TABS))),
        };
        library.shorten_visits();
        library
    }

    pub fn visited(&self, address: &str, title: &str, person: bool) {
        let at = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |time| time.as_secs());
        let visit = Visit {
            address: address.to_owned(),
            title: title.to_owned(),
            at,
            person,
        };
        let mut visits = self.visits.borrow_mut();
        let same = |last: &Visit| last.address == visit.address && last.person == person;
        if visits.last().is_some_and(same) {
            return;
        }
        if let Some(folder) = &self.folder {
            report(append(&folder.join(VISITS), &visit));
        }
        visits.push(visit);
    }

    /// The newest visits whose title or address contains `text`, each address once.
    pub fn history(&self, text: &str, with_person: bool, limit: usize) -> Vec<Visit> {
        let wanted = text.to_lowercase();
        let mut seen = std::collections::HashSet::new();
        self.visits
            .borrow()
            .iter()
            .rev()
            .filter(|visit| with_person || !visit.person)
            .filter(|visit| matches(&visit.title, &visit.address, &wanted))
            .filter(|visit| seen.insert(visit.address.clone()))
            .take(limit)
            .cloned()
            .collect()
    }

    pub fn forget_history(&self) {
        self.visits.borrow_mut().clear();
        self.write_visits();
    }

    pub fn bookmarks(&self, text: &str) -> Vec<Bookmark> {
        let wanted = text.to_lowercase();
        let bookmarks = self.bookmarks.borrow();
        let found = bookmarks
            .iter()
            .filter(|mark| matches(&mark.title, &mark.address, &wanted));
        found.cloned().collect()
    }

    pub fn is_bookmarked(&self, address: &str) -> bool {
        let bookmarks = self.bookmarks.borrow();
        bookmarks.iter().any(|mark| mark.address == address)
    }

    /// Adds or removes a bookmark. Returns whether anything changed.
    pub fn bookmark(&self, address: &str, title: &str, keep: bool) -> bool {
        if self.is_bookmarked(address) == keep {
            return false;
        }
        let mut bookmarks = self.bookmarks.borrow_mut();
        if keep {
            bookmarks.push(Bookmark {
                address: address.to_owned(),
                title: title.to_owned(),
            });
        } else {
            bookmarks.retain(|mark| mark.address != address);
        }
        if let Some(folder) = &self.folder {
            report(write(&folder.join(BOOKMARKS), &*bookmarks));
        }
        true
    }

    pub fn saved_tabs(&self) -> SavedTabs {
        self.tabs.borrow().clone()
    }

    pub fn save_tabs(&self, tabs: SavedTabs) {
        if *self.tabs.borrow() == tabs {
            return;
        }
        if let Some(folder) = &self.folder {
            report(write(&folder.join(TABS), &tabs));
        }
        self.tabs.replace(tabs);
    }

    fn shorten_visits(&self) {
        let mut visits = self.visits.borrow_mut();
        if visits.len() <= KEPT_VISITS {
            return;
        }
        let extra = visits.len() - KEPT_VISITS;
        visits.drain(..extra);
        drop(visits);
        self.write_visits();
    }

    fn write_visits(&self) {
        let Some(folder) = &self.folder else { return };
        let visits = self.visits.borrow();
        let lines: Result<String, _> = visits
            .iter()
            .map(|visit| serde_json::to_string(visit).map(|line| line + "\n"))
            .collect();
        report(
            lines
                .map_err(Into::into)
                .and_then(|text| replace(&folder.join(VISITS), &text)),
        );
    }
}

fn matches(title: &str, address: &str, wanted: &str) -> bool {
    title.to_lowercase().contains(wanted) || address.to_lowercase().contains(wanted)
}

/// Losing a record is no reason to stop browsing, but it must not happen silently.
pub fn report(result: Result<()>) {
    if let Err(error) = result {
        eprintln!("browai: {error:#}");
    }
}

pub fn read<T: DeserializeOwned + Default>(path: &Path) -> T {
    let Ok(text) = std::fs::read_to_string(path) else {
        return T::default();
    };
    serde_json::from_str(&text).unwrap_or_else(|error| {
        eprintln!("browai: ignored a damaged {}: {error}", path.display());
        T::default()
    })
}

fn read_visits(path: &Path) -> Vec<Visit> {
    // A line cut off by a crash only loses that visit.
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

fn append(path: &Path, visit: &Visit) -> Result<()> {
    let line = serde_json::to_string(visit)? + "\n";
    let mut file = OpenOptions::new()
        .append(true)
        .create(true)
        .open(path)
        .with_context(|| format!("cannot write {}", path.display()))?;
    Ok(file.write_all(line.as_bytes())?)
}

pub fn write(path: &Path, value: &impl Serialize) -> Result<()> {
    replace(path, &serde_json::to_string_pretty(value)?)
}

/// Writes a whole file so that a crash leaves either the old or the new one.
fn replace(path: &Path, text: &str) -> Result<()> {
    let draft = path.with_extension("new");
    std::fs::write(&draft, text)
        .and_then(|()| std::fs::rename(&draft, path))
        .with_context(|| format!("cannot write {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_across_runs() {
        let folder = std::env::temp_dir().join(format!("browai-library-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let library = Library::open(Some(&folder));
        library.visited("https://a.test/", "First", false);
        library.visited("https://a.test/", "First", false);
        library.visited("https://b.test/", "Bank", true);
        assert!(library.bookmark("https://a.test/", "First", true));
        assert!(!library.bookmark("https://a.test/", "First", true));
        let tabs = SavedTabs {
            spaces: vec!["Work".into()],
            tabs: Vec::new(),
        };
        library.save_tabs(tabs.clone());

        let again = Library::open(Some(&folder));
        assert_eq!(again.history("", true, 9).len(), 2);
        assert_eq!(again.history("FIRST", false, 9).len(), 1);
        assert!(again.is_bookmarked("https://a.test/"));
        assert_eq!(again.saved_tabs(), tabs);
        again.forget_history();
        let empty = Library::open(Some(&folder));
        assert!(empty.history("", true, 9).is_empty());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn what_the_person_visited_is_not_for_the_ai() {
        let library = Library::default();
        library.visited("https://bank.test/", "Bank", true);
        assert!(library.history("", false, 9).is_empty());
        assert_eq!(library.history("bank", true, 9).len(), 1);
    }
}
