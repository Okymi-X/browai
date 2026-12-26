//! Finding text on the page, for the person.

use crate::browser::Browser;
use crate::engine::web::{FindController, FindControllerExt, FindOptions, WebViewExt};
use crate::shell::size::px;
use crate::shell::widgets::{Icon, floating, hinted, icon_button, row};
use gtk::glib::Propagation;
use gtk::prelude::*;
use std::rc::{Rc, Weak};

const MANY: u32 = 1000;

pub struct FindBar {
    pub widget: gtk::EventBox,
    entry: gtk::Entry,
    previous: gtk::Button,
    next: gtk::Button,
    close: gtk::Button,
}

impl FindBar {
    pub fn new() -> Rc<Self> {
        let line = row(4, "findbar");
        let entry = gtk::Entry::new();
        entry.set_width_chars(20);
        let field = hinted(&entry, "Find on this page");
        let previous = icon_button(Icon::Up, "Previous match");
        let next = icon_button(Icon::Down, "Next match");
        let close = icon_button(Icon::Close, "Close");
        line.pack_start(&field, true, true, 0);
        for button in [&previous, &next, &close] {
            line.pack_start(button, false, false, 0);
        }
        let widget = floating(&line);
        widget.set_halign(gtk::Align::End);
        widget.set_valign(gtk::Align::Start);
        widget.set_margin_top(px(12));
        widget.set_margin_end(px(12));
        widget.show_all();
        widget.hide();
        widget.set_no_show_all(true);
        Rc::new(Self {
            widget,
            entry,
            previous,
            next,
            close,
        })
    }

    pub fn connect(self: &Rc<Self>, browser: &Weak<Browser>) {
        let owner = browser.clone();
        self.entry.connect_changed(move |entry| {
            if let Some(finder) = finder(&owner) {
                let options = FindOptions::CASE_INSENSITIVE | FindOptions::WRAP_AROUND;
                finder.search(&entry.text(), options.bits(), MANY);
            }
        });
        for (button, forward) in [(&self.next, true), (&self.previous, false)] {
            let owner = browser.clone();
            button.connect_clicked(move |_| step(&owner, forward));
        }
        let owner = browser.clone();
        self.entry.connect_activate(move |_| step(&owner, true));
        let (bar, owner) = (Rc::downgrade(self), browser.clone());
        self.close.connect_clicked(move |_| {
            if let Some(bar) = bar.upgrade() {
                bar.end(&owner);
            }
        });
        let (bar, owner) = (Rc::downgrade(self), browser.clone());
        self.entry.connect_key_press_event(move |_, event| {
            match bar.upgrade() {
                Some(bar) if event.keyval().name().as_deref() == Some("Escape") => bar.end(&owner),
                _ => return Propagation::Proceed,
            }
            Propagation::Stop
        });
    }

    pub fn open(&self) {
        self.widget.show();
        self.entry.grab_focus();
        self.entry.select_region(0, -1);
    }

    fn end(&self, browser: &Weak<Browser>) {
        self.widget.hide();
        if let Some(finder) = finder(browser) {
            finder.search_finish();
        }
        if let Some(browser) = browser.upgrade() {
            browser.shell.focus_page(&browser);
        }
    }
}

fn finder(browser: &Weak<Browser>) -> Option<FindController> {
    browser.upgrade()?.current()?.view.find_controller()
}

fn step(browser: &Weak<Browser>, forward: bool) {
    match finder(browser) {
        Some(finder) if forward => finder.search_next(),
        Some(finder) => finder.search_previous(),
        None => {}
    }
}
