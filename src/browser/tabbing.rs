//! Opening, showing, closing, grouping and resting tabs.

use super::{Browser, FIRST_SPACE, no_tab};
use crate::browser::library::{SavedTab, SavedTabs};
use crate::browser::tabs::{Body, Closed, Sleeper, Space, Tab, TabInfo};
use crate::engine::web::{self, BackForwardListExt, MediaCaptureState, WebView, WebViewExt};
use crate::page::{Origin, Page};
use anyhow::{Result, anyhow, bail};
use gtk::glib;
use gtk::prelude::*;
use std::rc::Rc;
use std::time::Instant;

const REOPENABLE: usize = 20;
const MAX_NAME: usize = 40;

impl Browser {
    /// Creates a tab and brings it to the front.
    pub fn open_tab(&self, origin: &Origin<'_>) -> Rc<Page> {
        let page = self.build_page(origin);
        let id = self.add_tab(Body::Awake(page.clone()), self.space.get(), false);
        self.show(id, &page);
        self.rest_idle_tabs();
        page
    }

    pub fn new_tab(&self) -> Rc<Page> {
        self.open_tab(&Origin::Context(&self.context))
    }

    /// Loads an address in a new tab without leaving the current one.
    pub fn open_behind(&self, address: &str) -> u32 {
        let page = self.build_page(&Origin::Context(&self.context));
        page.visit(address);
        let id = self.add_tab(Body::Awake(page), self.space.get(), false);
        self.rest_idle_tabs();
        self.refresh();
        id
    }

    fn add_tab(&self, body: Body, space: u32, pinned: bool) -> u32 {
        let id = self.next_id.replace(self.next_id.get() + 1);
        self.tabs.borrow_mut().push(Tab {
            id,
            used: Instant::now(),
            space,
            pinned,
            body,
        });
        id
    }

    fn build_page(&self, origin: &Origin<'_>) -> Rc<Page> {
        let page = Page::new(origin, self.shell.cursor.clone(), &self.this, &self.config);
        self.dress(&page, "");
        web::let_person_in(&page.view, self.person_in_control());
        page.view.show();
        self.shell.add(&page.view);
        page
    }

    fn show(&self, id: u32, page: &Page) {
        let before = self.active.replace(id);
        self.split
            .set(self.split.get().and_then(|(left, right)| match before {
                _ if id == left || id == right => Some((left, right)),
                shown if shown == right => Some((left, id)),
                shown if shown == left => Some((id, right)),
                _ => None,
            }));
        self.arrange();
        page.view.grab_focus();
        self.refresh();
    }

    /// Puts the active tab, or both tabs of a split view, on screen.
    fn arrange(&self) {
        let pair = self
            .split
            .get()
            .and_then(|(left, right)| Some((self.awake_page(left)?, self.awake_page(right)?)));
        if let Some((left, right)) = pair {
            self.shell.arrange(&left, Some(&right));
            return;
        }
        self.split.set(None);
        if let Some(page) = self.current() {
            self.shell.arrange(&page, None);
        }
    }

    fn awake_page(&self, id: u32) -> Option<Rc<Page>> {
        let tabs = self.tabs.borrow();
        tabs.iter().find(|tab| tab.id == id).and_then(Tab::page)
    }

    /// The active page if there is one, without creating it.
    pub fn current(&self) -> Option<Rc<Page>> {
        self.awake_page(self.active.get())
    }

    /// The page in front; opens an empty one when there is none.
    pub fn page(&self) -> Rc<Page> {
        self.current().unwrap_or_else(|| self.new_tab())
    }

    pub fn active_tab(&self) -> u32 {
        self.active.get()
    }

    /// The page wakes up if it was asleep, and its space comes to the front.
    pub fn select_tab(&self, id: u32) -> Result<Rc<Page>> {
        let awake = self.with_tab(id, |tab| {
            tab.used = Instant::now();
            if !tab.pinned {
                self.space.set(tab.space);
            }
            tab.page()
        })?;
        let page = awake.map_or_else(|| self.wake(id), Ok)?;
        self.show(id, &page);
        self.rest_idle_tabs();
        Ok(page)
    }

    fn with_tab<T>(&self, id: u32, change: impl FnOnce(&mut Tab) -> T) -> Result<T> {
        let mut tabs = self.tabs.borrow_mut();
        let tab = tabs
            .iter_mut()
            .find(|tab| tab.id == id)
            .ok_or_else(|| no_tab(id))?;
        Ok(change(tab))
    }

    pub fn close_tab(&self, id: u32) -> Result<()> {
        let removed = {
            let mut tabs = self.tabs.borrow_mut();
            let index = tabs
                .iter()
                .position(|tab| tab.id == id)
                .ok_or_else(|| no_tab(id))?;
            tabs.remove(index)
        };
        self.remember_closed(&removed);
        if let Some(page) = removed.page() {
            self.discard(&page);
        }
        if self.active.get() == id {
            self.show_newest()?;
        } else {
            self.arrange();
        }
        self.refresh();
        Ok(())
    }

    fn remember_closed(&self, tab: &Tab) {
        let page = tab.sleeper();
        if page.address.is_empty() || page.address == "about:blank" {
            return;
        }
        let mut closed = self.closed_tabs.borrow_mut();
        if closed.len() == REOPENABLE {
            closed.remove(0);
        }
        closed.push(Closed {
            space: tab.space,
            pinned: tab.pinned,
            page,
        });
    }

    /// Opens the tab that was closed last.
    pub fn reopen_tab(&self) -> Result<Rc<Page>> {
        let closed = self.closed_tabs.borrow_mut().pop();
        let closed = closed.ok_or_else(|| anyhow!("no tab was closed since the start"))?;
        let known = self.spaces().iter().any(|space| space.id == closed.space);
        let space = if known {
            closed.space
        } else {
            self.space.get()
        };
        let id = self.add_tab(Body::Asleep(closed.page), space, closed.pinned);
        self.select_tab(id)
    }

    /// Shows the tab of the current space that was used last.
    fn show_newest(&self) -> Result<()> {
        let newest = {
            let tabs = self.tabs.borrow();
            let here = tabs.iter().filter(|tab| tab.space == self.space.get());
            let own = here.filter(|tab| !tab.pinned).max_by_key(|tab| tab.used);
            own.or_else(|| tabs.iter().filter(|tab| tab.pinned).max_by_key(|t| t.used))
                .map(|tab| tab.id)
        };
        match newest {
            Some(id) => self.select_tab(id).map(drop),
            // The person needs something to look at; an AI opens a tab when it acts.
            None if self.person.get() => {
                self.new_tab();
                Ok(())
            }
            None => {
                self.active.set(0);
                Ok(())
            }
        }
    }

    pub(crate) fn close_view(&self, view: &WebView) {
        if let Some(id) = self.tab_of(view)
            && !self.agrees(id)
        {
            self.tell(self.close_tab(id));
        }
    }

    /// Brings a page to the front that the person has to answer.
    pub(crate) fn show_page(&self, page: &Page) {
        let id = self.tab_of(&page.view);
        if let Some(id) = id.filter(|id| *id != self.active.get()) {
            self.show_tab(id);
        }
    }

    /// The page a view belongs to.
    pub(crate) fn page_in(&self, view: &gtk::Widget) -> Option<Rc<Page>> {
        let tabs = self.tabs.borrow();
        let mut pages = tabs.iter().filter_map(Tab::page);
        pages.find(|page| page.view.upcast_ref::<gtk::Widget>() == view)
    }

    /// The page that a view shows, as long as its tab is open.
    pub(super) fn page_of(&self, view: &WebView) -> Option<Rc<Page>> {
        let tabs = self.tabs.borrow();
        tabs.iter()
            .filter_map(Tab::page)
            .find(|page| page.view == *view)
    }

    pub(super) fn tab_of(&self, view: &WebView) -> Option<u32> {
        let tabs = self.tabs.borrow();
        tabs.iter()
            .find_map(|tab| tab.page().filter(|page| page.view == *view).map(|_| tab.id))
    }

    /// The person clicked into one side of a split view.
    pub(crate) fn view_focused(&self, view: &WebView) {
        let Some(id) = self.tab_of(view).filter(|id| *id != self.active.get()) else {
            return;
        };
        if self.split.get().is_some_and(|(l, r)| id == l || id == r) {
            self.active.set(id);
            self.refresh();
        }
    }

    pub fn pin_tab(&self, id: u32, pinned: bool) -> Result<()> {
        let space = self.space.get();
        self.with_tab(id, |tab| {
            tab.pinned = pinned;
            tab.space = space;
        })?;
        self.refresh();
        Ok(())
    }

    pub(crate) fn move_tab(&self, id: u32, space: u32) -> Result<()> {
        self.with_tab(id, |tab| tab.space = space)?;
        if self.active.get() == id {
            self.show_newest()?;
        }
        self.refresh();
        Ok(())
    }

    /// Shows a tab next to the active one.
    pub fn split_with(&self, id: u32) -> Result<()> {
        let active = self.active.get();
        self.page();
        if id == active {
            bail!("tab {id} is already in front; name another tab to put next to it");
        }
        if self.with_tab(id, |tab| tab.page())?.is_none() {
            self.wake(id)?;
        }
        self.split.set(Some((active, id)));
        self.arrange();
        self.refresh();
        Ok(())
    }

    pub fn end_split(&self) {
        self.split.set(None);
        self.arrange();
        self.refresh();
    }

    pub fn is_split(&self) -> bool {
        self.split.get().is_some()
    }

    pub fn spaces(&self) -> Vec<Space> {
        self.spaces.borrow().clone()
    }

    pub fn current_space(&self) -> u32 {
        self.space.get()
    }

    /// Goes to the space with this name and creates it when there is none.
    pub fn open_space(&self, name: &str) -> Result<()> {
        let name = space_name(name)?;
        let found = self.spaces.borrow().iter().find_map(|space| {
            (space.name.to_lowercase() == name.to_lowercase()).then_some(space.id)
        });
        let id = found.unwrap_or_else(|| {
            let id = self.next_id.replace(self.next_id.get() + 1);
            self.spaces.borrow_mut().push(Space { id, name });
            id
        });
        self.enter_space(id)
    }

    pub fn enter_space(&self, id: u32) -> Result<()> {
        if self.space.replace(id) == id {
            return Ok(());
        }
        let has_tabs = self
            .tabs
            .borrow()
            .iter()
            .any(|t| t.space == id && !t.pinned);
        if has_tabs {
            return self.show_newest();
        }
        self.new_tab();
        Ok(())
    }

    pub fn rename_space(&self, id: u32, name: &str) -> Result<()> {
        let name = space_name(name)?;
        for space in self.spaces.borrow_mut().iter_mut() {
            if space.id == id {
                space.name.clone_from(&name);
            }
        }
        self.refresh();
        Ok(())
    }

    /// Removes a space. Its tabs move to the first one that is left.
    pub fn remove_space(&self, id: u32) -> Result<()> {
        let next = {
            let mut spaces = self.spaces.borrow_mut();
            if spaces.len() == 1 {
                bail!("the last space cannot be removed");
            }
            spaces.retain(|space| space.id != id);
            spaces[0].id
        };
        for tab in self.tabs.borrow_mut().iter_mut() {
            if tab.space == id {
                tab.space = next;
            }
        }
        if self.space.get() == id {
            self.space.set(next);
        }
        self.refresh();
        Ok(())
    }

    pub(crate) fn show_tab(&self, id: u32) {
        self.tell(self.select_tab(id));
    }

    /// Closes a tab for the person. A page can ask first whether to leave it.
    pub(crate) fn remove_tab(&self, id: u32) {
        self.answered(id);
        match self.awake_page(id) {
            // `close_view` follows.
            Some(page) => page.close(),
            None => self.tell(self.close_tab(id)),
        }
    }

    /// Shows the person why something they asked for did not work.
    pub(crate) fn tell<T>(&self, result: Result<T>) {
        if let Err(error) = result {
            self.set_status(&error.to_string());
        }
    }

    /// Ends the use of camera, microphone and screen, which the page then has to ask for again.
    pub(crate) fn stop_recording(&self, id: u32) {
        if let Some(page) = self.awake_page(id) {
            let off = MediaCaptureState::None;
            page.view.set_camera_capture_state(off);
            page.view.set_microphone_capture_state(off);
            page.view.set_display_capture_state(off);
            self.refresh();
        }
    }

    pub(crate) fn toggle_mute(&self, id: u32) {
        if let Some(page) = self.awake_page(id) {
            page.view.set_is_muted(!page.view.is_muted());
            self.refresh();
        }
    }

    /// Goes to the next or previous tab in the order of the tab list.
    pub(crate) fn step_tab(&self, forward: bool) {
        let listed: Vec<u32> = self.listed().iter().map(|tab| tab.id).collect();
        let Some(here) = listed.iter().position(|id| *id == self.active.get()) else {
            return;
        };
        let step = if forward { 1 } else { listed.len() - 1 };
        self.show_tab(listed[(here + step) % listed.len()]);
    }

    pub fn tabs(&self) -> Vec<TabInfo> {
        let active = self.active.get();
        let beside = self
            .split
            .get()
            .map(|(left, right)| if active == left { right } else { left });
        let tabs = self.tabs.borrow();
        tabs.iter().map(|tab| tab.info(active, beside)).collect()
    }

    /// What the window lists: pinned tabs, then the tabs of the current space.
    pub fn listed(&self) -> Vec<TabInfo> {
        let mut tabs = self.tabs();
        tabs.retain(|tab| tab.pinned || tab.space == self.space.get());
        tabs.sort_by_key(|tab| !tab.pinned);
        tabs
    }

    /// Closes the tabs. Pinned ones stay in the list, asleep.
    pub fn close_all(&self) {
        self.notice.withdraw();
        self.save_tabs();
        let mut tabs = self.tabs.take();
        for tab in &mut tabs {
            if let Some(page) = tab.rest() {
                self.discard(&page);
            }
        }
        tabs.retain(|tab| tab.pinned);
        self.tabs.replace(tabs);
        self.split.set(None);
        self.active.set(0);
    }

    fn discard(&self, page: &Page) {
        self.shell.remove(&page.view);
        page.view.try_close();
    }

    /// Frees the memory of the least recently used tabs beyond the limit.
    fn rest_idle_tabs(&self) {
        if self.awake().len() <= self.awake_tabs.get() || self.resting.replace(true) {
            return;
        }
        let browser = self.weak();
        glib::spawn_future_local(async move {
            if let Some(browser) = browser.upgrade() {
                browser.rest_unused().await;
                browser.resting.set(false);
            }
        });
    }

    async fn rest_unused(&self) {
        let mut idle = self.awake();
        idle.sort_unstable_by_key(|(used, ..)| *used);
        for (_, id, page) in idle {
            if self.awake().len() <= self.awake_tabs.get() {
                return;
            }
            if self.is_needed(id, &page) || page.holds_input().await || self.is_needed(id, &page) {
                continue;
            }
            if let Ok(Some(page)) = self.with_tab(id, Tab::rest) {
                self.discard(&page);
                self.refresh();
            }
        }
    }

    fn awake(&self) -> Vec<(Instant, u32, Rc<Page>)> {
        let tabs = self.tabs.borrow();
        tabs.iter()
            .filter_map(|tab| Some((tab.used, tab.id, tab.page()?)))
            .collect()
    }

    /// Whether a tab is on screen, busy, or still connected to a tab it opened.
    fn is_needed(&self, id: u32, page: &Page) -> bool {
        let linked = |(_, other, open): &(Instant, u32, Rc<Page>)| {
            *other != id && Rc::ptr_eq(&open.frames, &page.frames)
        };
        id == self.active.get()
            || self.split.get().is_some_and(|(l, r)| id == l || id == r)
            || page.is_busy()
            || self.awake().iter().any(linked)
    }

    fn wake(&self, id: u32) -> Result<Rc<Page>> {
        let page = self.build_page(&Origin::Context(&self.context));
        self.with_tab(id, |tab| {
            if let Body::Asleep(sleeper) = &tab.body {
                bring_back(&page, sleeper);
            }
            tab.body = Body::Awake(page.clone());
        })?;
        Ok(page)
    }

    /// Brings back the tabs of the last run, asleep. An AI gets the pinned ones only, and
    /// the others stay saved for the person.
    pub fn restore_tabs(&self) {
        let saved = self.library.saved_tabs();
        if !saved.spaces.is_empty() {
            let spaces = saved.spaces.into_iter().map(|name| Space {
                id: self.next_id.replace(self.next_id.get() + 1),
                name,
            });
            self.spaces.replace(spaces.collect());
            self.space.set(self.spaces.borrow()[0].id);
        }
        for tab in saved.tabs {
            if self.has_ai() && !tab.pinned {
                self.kept.borrow_mut().push(tab);
                continue;
            }
            let space = self.spaces.borrow().get(tab.space).map(|space| space.id);
            self.add_tab(
                Body::Asleep(Sleeper::from(&tab)),
                space.unwrap_or(self.space.get()),
                tab.pinned,
            );
        }
        self.refresh();
    }

    pub(super) fn save_tabs(&self) {
        let spaces = self.spaces();
        let mut tabs = if self.has_ai() {
            self.kept.borrow().clone()
        } else {
            Vec::new()
        };
        for tab in self.tabs() {
            let is_page = tab.address.starts_with("http");
            if is_page && (tab.pinned || !self.has_ai()) {
                tabs.push(SavedTab {
                    space: spaces.iter().position(|s| s.id == tab.space).unwrap_or(0),
                    address: tab.address,
                    title: tab.title,
                    pinned: tab.pinned,
                });
            }
        }
        let names = spaces.into_iter().map(|space| space.name).collect();
        self.library.save_tabs(SavedTabs {
            spaces: names,
            tabs,
        });
    }
}

fn bring_back(page: &Page, sleeper: &Sleeper) {
    let view = &page.view;
    let item = sleeper.state.as_ref().and_then(|state| {
        view.restore_session_state(state);
        view.back_forward_list()?.current_item()
    });
    match item {
        Some(item) => view.go_to_back_forward_list_item(&item),
        None => page.visit(&sleeper.address),
    }
}

fn space_name(name: &str) -> Result<String> {
    let name: String = name.trim().chars().take(MAX_NAME).collect();
    if name.is_empty() {
        bail!("a space needs a name, such as {FIRST_SPACE}");
    }
    Ok(name)
}
