//! The address palette: one field over the page that opens addresses, searches the web
//! and finds open tabs, bookmarks and visited pages.

use crate::browser::Browser;
use crate::shell::size::px;
use crate::shell::widgets::{hinted, host, short_label};
use gtk::glib::{self, Propagation};
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

const WIDTH: i32 = 620;
const TOP: i32 = 110;
/// The least that stays free beside it.
const MARGIN: i32 = 8;
const LISTED: usize = 7;

pub struct Palette {
    pub widget: gtk::Box,
    entry: gtk::Entry,
    list: gtk::ListBox,
    goals: RefCell<Vec<Goal>>,
    in_new_tab: Cell<bool>,
}

#[derive(Clone)]
enum Goal {
    Tab(u32),
    Address(String),
}

struct Offer {
    goal: Goal,
    title: String,
    about: String,
}

impl Palette {
    pub fn new() -> Rc<Self> {
        let widget = gtk::Box::new(gtk::Orientation::Vertical, 0);
        widget.style_context().add_class("palette");
        widget.set_halign(gtk::Align::Center);
        widget.set_valign(gtk::Align::Start);

        let entry = gtk::Entry::new();
        let field = hinted(&entry, "Search the web or type an address");
        let list = gtk::ListBox::new();
        list.set_selection_mode(gtk::SelectionMode::Single);
        widget.pack_start(&field, false, false, 0);
        widget.pack_start(&list, false, false, 0);
        widget.show_all();
        widget.hide();
        widget.set_no_show_all(true);
        Rc::new(Self {
            widget,
            entry,
            list,
            goals: RefCell::default(),
            in_new_tab: Cell::default(),
        })
    }

    pub fn connect(self: &Rc<Self>, browser: &Weak<Browser>) {
        let (palette, owner) = (Rc::downgrade(self), browser.clone());
        self.entry.connect_changed(move |_| {
            if let (Some(palette), Some(browser)) = (palette.upgrade(), owner.upgrade()) {
                palette.offer(&browser);
            }
        });
        let (palette, owner) = (Rc::downgrade(self), browser.clone());
        self.entry.connect_activate(move |_| {
            if let (Some(palette), Some(browser)) = (palette.upgrade(), owner.upgrade()) {
                let chosen = palette.list.selected_row().map(|row| row.index());
                palette.go(&browser, chosen);
            }
        });
        let (palette, owner) = (Rc::downgrade(self), browser.clone());
        self.list.connect_row_activated(move |_, row| {
            if let (Some(palette), Some(browser)) = (palette.upgrade(), owner.upgrade()) {
                palette.go(&browser, Some(row.index()));
            }
        });
        let (palette, owner) = (Rc::downgrade(self), browser.clone());
        self.entry.connect_key_press_event(move |_, event| {
            let Some((palette, browser)) = palette.upgrade().zip(owner.upgrade()) else {
                return Propagation::Proceed;
            };
            match event.keyval().name().as_deref() {
                Some("Escape") => {
                    palette.close();
                    browser.shell.focus_page(&browser);
                }
                Some("Down") => palette.step(1),
                Some("Up") => palette.step(-1),
                _ => return Propagation::Proceed,
            }
            Propagation::Stop
        });
        let palette = Rc::downgrade(self);
        self.entry.connect_focus_out_event(move |_, _| {
            let palette = palette.clone();
            // A click on an offer also takes the focus, and it has to arrive first.
            glib::idle_add_local_once(move || {
                if let Some(palette) = palette.upgrade().filter(|p| !p.entry.has_focus()) {
                    palette.close();
                }
            });
            Propagation::Proceed
        });
    }

    pub fn open(&self, browser: &Browser, in_new_tab: bool) {
        self.in_new_tab.set(in_new_tab);
        let address = browser.current().map(|page| page.place());
        let text = address.filter(|_| !in_new_tab).unwrap_or_default();
        self.entry.set_text(&text);
        self.offer(browser);
        self.fit(browser.shell.window_size());
        self.widget.show();
        self.entry.grab_focus();
        self.entry.select_region(0, -1);
    }

    /// Follows the size of the window.
    pub fn fit(&self, (width, height): (i32, i32)) {
        self.widget
            .set_size_request(px(WIDTH).min(width - 2 * px(MARGIN)), -1);
        self.widget.set_margin_top(px(TOP).min(height / 6));
    }

    pub fn close(&self) {
        self.widget.hide();
    }

    fn step(&self, by: i32) {
        let last = self.goals.borrow().len() as i32 - 1;
        let here = self.list.selected_row().map_or(-1, |row| row.index());
        let next = here + by;
        if (0..=last).contains(&next) {
            self.list.select_row(self.list.row_at_index(next).as_ref());
        } else if next < 0 {
            self.list.unselect_all();
        }
    }

    /// Lists what fits the typed text. An untouched address offers nothing.
    fn offer(&self, browser: &Browser) {
        crate::shell::widgets::clear(&self.list);
        let text = self.entry.text();
        let is_current = browser
            .current()
            .is_some_and(|page| page.place() == text.as_str());
        let offers = if is_current && !text.is_empty() {
            Vec::new()
        } else {
            offers(browser, text.trim())
        };
        for offer in &offers {
            let line = gtk::Box::new(gtk::Orientation::Horizontal, px(12));
            line.pack_start(&short_label(&offer.title), true, true, 0);
            let about = short_label(&offer.about);
            about.style_context().add_class("quiet");
            line.pack_end(&about, false, false, 0);
            self.list.add(&line);
        }
        self.list.show_all();
        self.list.set_visible(!offers.is_empty());
        let goals = offers.into_iter().map(|offer| offer.goal).collect();
        self.goals.replace(goals);
    }

    fn go(&self, browser: &Browser, chosen: Option<i32>) {
        let goal = chosen
            .and_then(|index| usize::try_from(index).ok())
            .and_then(|index| self.goals.borrow().get(index).cloned());
        let typed = self.entry.text();
        self.close();
        match goal {
            Some(Goal::Tab(id)) => browser.show_tab(id),
            Some(Goal::Address(address)) => self.visit(browser, &address),
            None => self.visit(browser, &typed),
        }
    }

    fn visit(&self, browser: &Browser, to: &str) {
        if to.trim().is_empty() {
            return;
        }
        let page = if self.in_new_tab.get() {
            browser.new_tab()
        } else {
            browser.page()
        };
        browser.tell(browser.navigate(&page, to));
        page.view.grab_focus();
    }
}

fn offers(browser: &Browser, text: &str) -> Vec<Offer> {
    let wanted = text.to_lowercase();
    let tabs = browser.tabs().into_iter().filter(|tab| {
        !tab.active
            && !tab.address.is_empty()
            && (tab.title.to_lowercase().contains(&wanted) || tab.address.contains(&wanted))
    });
    let open = tabs.map(|tab| Offer {
        goal: Goal::Tab(tab.id),
        title: tab.title,
        about: "Open tab".into(),
    });
    let marks = browser
        .library
        .bookmarks(text)
        .into_iter()
        .map(|mark| Offer {
            goal: Goal::Address(mark.address),
            title: mark.title,
            about: "Bookmark".into(),
        });
    let visits = browser.library.history(text, true, LISTED);
    let visits = visits.into_iter().map(|visit| Offer {
        about: host(&visit.address).to_owned(),
        goal: Goal::Address(visit.address),
        title: visit.title,
    });
    let mut seen = std::collections::HashSet::new();
    open.chain(marks)
        .chain(visits)
        .filter(|offer| !offer.title.is_empty() && seen.insert(offer.title.clone()))
        .take(LISTED)
        .collect()
}
