//! Shows a page at other sizes for a moment, without loading it again.

use crate::browser::Browser;
use crate::format::PageSize;
use crate::page::Page;
use crate::page::frames::Frame;
use anyhow::{Context as _, Result, bail};
use gtk::glib;
use serde_json::json;
use std::time::Duration;

const POLL: Duration = Duration::from_millis(60);
const POLLS: usize = 20;
/// For what pages do themselves when their width changes.
const PAUSE: Duration = Duration::from_millis(250);

/// Gives the page back the size it had, also when the work is cut off.
pub struct Resized<'a> {
    browser: &'a Browser,
    pub before: Option<PageSize>,
}

impl<'a> Resized<'a> {
    pub fn new(browser: &'a Browser) -> Self {
        let before = browser.shell.page_size();
        Self { browser, before }
    }

    pub fn show(&self, size: Option<PageSize>) {
        self.browser.shell.set_page_size(size);
    }

    /// Shows all of the page, smaller if need be, even if the person prefers it cut off.
    pub fn show_whole(&self, size: PageSize) {
        self.browser.shell.cut_pages(false);
        self.show(Some(size));
    }
}

impl Drop for Resized<'_> {
    fn drop(&mut self) {
        let shell = &self.browser.shell;
        shell.cut_pages(self.browser.cuts_devices());
        shell.set_page_size(self.before);
    }
}

/// Waits until the page has taken the width and arranged itself for it.
pub async fn arrive_at(page: &Page, width: i32) -> Result<Frame> {
    let wanted = f64::from(width);
    let mut now = 0.0;
    for _ in 0..POLLS {
        glib::timeout_future(POLL).await;
        let main = page.frames.main().context("the page is gone")?;

        // A page that is busy with its new width answers the next time.
        let answer: Result<f64> = page.frames.call(&main.token, "width", json!({})).await;
        now = answer.unwrap_or(now);
        if (now - wanted).abs() < 2.0 {
            glib::timeout_future(PAUSE).await;
            return page.frames.main().context("the page is gone");
        }
    }
    bail!("the page did not take the width of {wanted:.0} px but has {now:.0}")
}
