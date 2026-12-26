//! What the person uses while building a website: page widths, the inspector, the check.

use super::Browser;
use crate::devtools::audit::{self, Audit, Fault};
use crate::engine::web::{WebInspectorExt, WebViewExt};
use crate::format::PageSize;
use crate::page::Page;
use crate::settings::options::DeveloperBar;
use crate::settings::policy;
use crate::shell::size;
use crate::sight::perceive;
use anyhow::{Context as _, Result};
use gtk::glib;
use std::rc::Rc;

impl Browser {
    /// Whether the developer bar belongs below the page in front.
    pub(crate) fn shows_developer_bar(&self) -> bool {
        match self.options.developer_bar() {
            DeveloperBar::Local => self.is_at_home(),
            DeveloperBar::Always => true,
            DeveloperBar::Never => false,
        }
    }

    /// Whether the page in front comes from this computer.
    fn is_at_home(&self) -> bool {
        self.current()
            .is_some_and(|page| policy::is_this_computer(&page.address()))
    }

    pub(crate) fn prefer_developer_bar(&self, when: DeveloperBar) {
        self.options.prefer(|chosen| chosen.developer_bar = when);
        self.refresh();
    }

    /// Shows or hides the bar here and changes as little as possible elsewhere.
    pub(crate) fn toggle_developer_bar(&self) {
        self.prefer_developer_bar(match (self.shows_developer_bar(), self.is_at_home()) {
            (true, true) => DeveloperBar::Never,
            (true, false) | (false, true) => DeveloperBar::Local,
            (false, false) => DeveloperBar::Always,
        });
    }

    /// Shows pages at a width of the person's choice; `None` is that of the format.
    pub(crate) fn set_width(&self, width: Option<i32>) {
        self.width.set(width);
        self.shell.spot.hide();
        let format = self.format.get().size();
        let own = width.map(|width| PageSize {
            width,
            height: format.and_then(|size| size.height),
        });
        self.shell.set_page_size(own.or(format));
        if let Some(page) = self.current() {
            // Positions in the last image no longer fit the page.
            page.seen.set(None);
        }
        self.refresh();
    }

    pub(crate) fn chosen_width(&self) -> Option<i32> {
        self.width.get()
    }

    /// Ends the person's choice, if there is one.
    pub(crate) fn forget_width(&self) {
        if self.width.get().is_some() {
            self.set_width(None);
        }
    }

    /// The width a page has without the person's choice.
    pub(crate) fn natural_width(&self) -> i32 {
        let size = self.format.get().size();
        size.map_or_else(|| self.widest(), |size| size.width)
    }

    /// The widest a page can be in this window without being shown smaller than it is set.
    pub(crate) fn widest(&self) -> i32 {
        let zoom = self.current().map_or(1.0, |page| page.zoom());
        (size::points(self.shell.room().0) / zoom) as i32
    }

    /// How much of its size a page has in percent, if the window has no room for all of it.
    pub(crate) fn shrunk(&self, page: &Page) -> Option<i32> {
        let part = page.view.zoom_level() / page.zoom();
        (part < 0.995).then(|| (part * 100.0).round() as i32)
    }

    pub(crate) fn inspect(&self) {
        if let Some(page) = self.current() {
            self.shell.inspectors.toggle(&page.view);
        }
    }

    pub(crate) fn show_inspector(&self) {
        if let Some(inspector) = self.current().and_then(|page| page.view.inspector()) {
            inspector.show();
        }
        self.refresh();
    }

    pub(crate) fn reload_fresh(&self) {
        if let Some(page) = self.current() {
            page.view.reload_bypass_cache();
        }
    }

    /// Checks the page in front for the person. `done` hears when that is over.
    pub(crate) fn audit(&self, done: impl FnOnce(&Self, Result<Audit>) + 'static) {
        let (owner, page) = (self.weak(), self.page());
        glib::spawn_future_local(async move {
            if let Some(browser) = owner.upgrade() {
                let audit = audit::check(&browser, &page, 0).await;
                done(&browser, audit);
            }
        });
    }

    /// Scrolls to the element of a fault and frames it for a moment.
    pub(crate) fn show_fault(&self, fault: &Rc<Fault>) {
        let (owner, fault) = (self.weak(), fault.clone());
        glib::spawn_future_local(async move {
            if let Some(browser) = owner.upgrade() {
                browser.tell(browser.point_out(&fault).await);
            }
        });
    }

    async fn point_out(&self, fault: &Fault) -> Result<()> {
        let page = self.current().context("the page is gone")?;
        let id = fault.finding.id.context("this is not at one place")?;
        let number = self.refs.number(&fault.frame, id);
        let target = perceive::locate(&page, &self.refs, number).await;
        let target = target.map_err(|_| anyhow::anyhow!("that part of the page is gone"))?;
        self.shell.spot.show(&page.view, target.area);
        Ok(())
    }
}
