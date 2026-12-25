//! Files saved by websites.

use crate::settings::policy;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use crate::engine::web::{Download, DownloadExt, WebContext, WebContextExt};

#[derive(Default)]
pub struct Downloads {
    files: RefCell<Vec<Rc<File>>>,
}

pub struct File {
    pub path: RefCell<PathBuf>,
    pub state: RefCell<State>,
    reported: Cell<bool>,
    download: Download,
}

#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Running,
    Done,
    Failed(String),
}

impl Downloads {
    /// Saves every download of `context` into `folder` under a safe, unused name.
    pub fn collect(context: &WebContext, folder: &Path) -> Rc<Self> {
        let downloads = Rc::new(Self::default());
        let (list, folder) = (downloads.clone(), folder.to_path_buf());
        context.connect_download_started(move |_, download| {
            let file = Rc::new(File {
                path: RefCell::default(),
                state: RefCell::new(State::Running),
                reported: Cell::new(false),
                download: download.clone(),
            });
            file.follow(&folder);
            list.files.borrow_mut().push(file);
        });
        downloads
    }

    pub fn files(&self) -> Vec<Rc<File>> {
        self.files.borrow().clone()
    }

    /// Running downloads, and finished ones that were not reported before.
    pub fn news(&self) -> Vec<String> {
        let mut news = Vec::new();
        self.files.borrow().iter().for_each(|file| {
            if !file.reported.get() {
                file.reported.set(*file.state.borrow() != State::Running);
                news.push(file.describe());
            }
        });
        news
    }
}

impl File {
    fn follow(self: &Rc<Self>, folder: &Path) {
        let (file, folder) = (Rc::downgrade(self), folder.to_path_buf());
        self.download
            .connect_decide_destination(move |download, suggested| {
                let Some(file) = file.upgrade() else {
                    return false;
                };
                if let Err(error) = std::fs::create_dir_all(&folder) {
                    file.fail(&format!("cannot create {}: {error}", folder.display()));
                    download.cancel();
                    return true;
                }
                let path = policy::save_path(&folder, suggested);
                download.set_destination(&path.to_string_lossy());
                file.path.replace(path);
                true
            });
        let file = Rc::downgrade(self);
        self.download.connect_failed(move |_, error| {
            if let Some(file) = file.upgrade() {
                file.fail(error.message());
            }
        });
        let file = Rc::downgrade(self);
        self.download.connect_finished(move |_| {
            if let Some(file) = file.upgrade()
                && *file.state.borrow() == State::Running
            {
                file.state.replace(State::Done);
            }
        });
    }

    /// The first failure is the cause; later ones only follow from it.
    fn fail(&self, reason: &str) {
        if !matches!(*self.state.borrow(), State::Failed(_)) {
            self.state.replace(State::Failed(reason.to_owned()));
        }
    }

    pub fn describe(&self) -> String {
        let path = self.path.borrow();
        match &*self.state.borrow() {
            State::Running => format!(
                "{} is downloading ({:.0}%)",
                path.display(),
                self.download.estimated_progress() * 100.0
            ),
            State::Done => format!("saved {}", path.display()),
            State::Failed(reason) => format!("download of {} failed: {reason}", path.display()),
        }
    }
}
