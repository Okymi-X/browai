//! One tab, awake or asleep, and the spaces tabs are grouped in.

use crate::library::SavedTab;
use crate::page::Page;
use gtk::cairo::Surface;
use std::rc::Rc;
use std::time::Instant;
use webkit2gtk::{WebViewExt, WebViewSessionState};

pub struct Tab {
    pub id: u32,
    pub used: Instant,
    pub space: u32,
    /// Shown in every space and kept when the browser closes.
    pub pinned: bool,
    pub body: Body,
}

pub enum Body {
    Awake(Rc<Page>),
    Asleep(Sleeper),
}

/// What is left of a page that was put to sleep, closed, or saved by an earlier run.
#[derive(Clone)]
pub struct Sleeper {
    pub title: String,
    pub address: String,
    pub icon: Option<Surface>,
    /// History and scroll position; missing for tabs of an earlier run.
    pub state: Option<WebViewSessionState>,
}

/// A closed tab that can be opened again.
pub struct Closed {
    pub space: u32,
    pub pinned: bool,
    pub page: Sleeper,
}

/// A named group of tabs. Only the tabs of one space are listed at a time.
#[derive(Debug, Clone, PartialEq)]
pub struct Space {
    pub id: u32,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct TabInfo {
    pub id: u32,
    pub title: String,
    pub address: String,
    pub active: bool,
    /// Next to the active tab in a split view.
    pub beside: bool,
    pub asleep: bool,
    pub pinned: bool,
    pub playing: bool,
    pub muted: bool,
    pub space: u32,
    pub icon: Option<Surface>,
}

impl From<&Page> for Sleeper {
    fn from(page: &Page) -> Self {
        Self {
            title: page.title(),
            address: page.address(),
            icon: page.view.favicon(),
            state: page.view.session_state(),
        }
    }
}

impl From<&SavedTab> for Sleeper {
    fn from(saved: &SavedTab) -> Self {
        Self {
            title: saved.title.clone(),
            address: saved.address.clone(),
            icon: None,
            state: None,
        }
    }
}

impl Tab {
    pub fn page(&self) -> Option<Rc<Page>> {
        match &self.body {
            Body::Awake(page) => Some(page.clone()),
            Body::Asleep(_) => None,
        }
    }

    pub fn sleeper(&self) -> Sleeper {
        match &self.body {
            Body::Awake(page) => Sleeper::from(&**page),
            Body::Asleep(sleeper) => sleeper.clone(),
        }
    }

    /// Lets go of the page and keeps what is needed to bring it back.
    pub fn rest(&mut self) -> Option<Rc<Page>> {
        let page = self.page()?;
        self.body = Body::Asleep(self.sleeper());
        Some(page)
    }

    pub fn info(&self, active: u32, beside: Option<u32>) -> TabInfo {
        let page = self.page();
        let view = page.as_ref().map(|page| &page.view);
        let (title, address, icon) = match &self.body {
            Body::Awake(page) => (page.title(), page.address(), page.view.favicon()),
            Body::Asleep(rest) => (rest.title.clone(), rest.address.clone(), rest.icon.clone()),
        };
        TabInfo {
            id: self.id,
            title,
            address,
            icon,
            active: self.id == active,
            beside: Some(self.id) == beside,
            asleep: page.is_none(),
            pinned: self.pinned,
            playing: view.is_some_and(|view| view.is_playing_audio()),
            muted: view.is_some_and(|view| view.is_muted()),
            space: self.space,
        }
    }
}
