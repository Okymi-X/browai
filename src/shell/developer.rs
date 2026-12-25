//! The bar below the page for people who build it: size, loading, problems and a check.

use super::grip::NARROWEST;
use super::widgets::{
    call, clear, filling_label, icon_button, no_help_after_click, row, set_class, short_label,
};
use crate::audit::{self, Audit, Fault, Kind, ScriptError};
use crate::browser::Browser;
use crate::page::Page;
use gtk::glib::{self, ControlFlow, Propagation};
use gtk::pango::{EllipsizeMode, WrapMode};
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::fmt::Write as _;
use std::rc::{Rc, Weak};
use std::time::Duration;
use webkit2gtk::WebViewExt;

/// How often the numbers follow while the bar can be seen.
const TICK: Duration = Duration::from_millis(400);
/// The most the list takes, as a part of the window.
const LIST_PART: f64 = 0.3;
const LISTED: usize = 60;
/// In a window narrower than this the bar leaves out the height of the page.
const NARROW: i32 = 480;
/// Widths worth looking at, and what they stand for.
const WIDTHS: [(i32, &str); 7] = [
    (360, "small phone"),
    (390, "phone"),
    (768, "small tablet"),
    (820, "tablet"),
    (1024, "tablet on its side"),
    (1280, "laptop"),
    (1440, "desktop"),
];

/// What the list above the bar shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum List {
    Problems,
    Audit,
}

pub struct Developer {
    pub widget: gtk::Box,
    list: gtk::Box,
    about: gtk::Label,
    scroller: gtk::ScrolledWindow,
    rows: gtk::Box,
    size: gtk::Button,
    loading: gtk::Label,
    problems: gtk::Button,
    check: gtk::Button,
    inspect: gtk::Button,
    fresh: gtk::Button,
    open: Cell<Option<List>>,
    browser: RefCell<Weak<Browser>>,
    /// The list as text, for the clipboard.
    text: RefCell<String>,
    /// The page the list is about.
    about_page: RefCell<Weak<Page>>,
    is_checking: Cell<bool>,
    is_ticking: Cell<bool>,
}

impl Developer {
    pub fn new() -> Rc<Self> {
        let developer = Rc::new(Self {
            widget: gtk::Box::new(gtk::Orientation::Vertical, 0),
            list: gtk::Box::new(gtk::Orientation::Vertical, 0),
            about: filling_label(""),
            scroller: gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE),
            rows: gtk::Box::new(gtk::Orientation::Vertical, 0),
            size: gtk::Button::with_label(""),
            loading: filling_label(""),
            problems: gtk::Button::with_label(""),
            check: gtk::Button::with_label("Check page"),
            inspect: gtk::Button::with_label("Inspect"),
            fresh: icon_button(
                "view-refresh-symbolic",
                "Reload without what was stored (Ctrl+Shift+R)",
            ),
            open: Cell::default(),
            browser: RefCell::default(),
            text: RefCell::default(),
            about_page: RefCell::default(),
            is_checking: Cell::default(),
            is_ticking: Cell::default(),
        });
        developer.lay_out();
        developer
    }

    fn lay_out(self: &Rc<Self>) {
        self.widget.style_context().add_class("developer");
        self.size.set_tooltip_text(Some("Width of the page"));
        self.check.set_tooltip_text(Some(
            "Look for faults at the width of a phone, a tablet and this window",
        ));
        self.inspect.set_tooltip_text(Some(
            "Elements, console, network and storage of the page (F12)",
        ));
        for button in [&self.size, &self.problems, &self.check, &self.inspect] {
            no_help_after_click(button);
        }
        self.loading.style_context().add_class("quiet");

        let copy = icon_button("edit-copy-symbolic", "Copy this list");
        let owner = Rc::downgrade(self);
        copy.connect_clicked(move |button| {
            if let Some(developer) = owner.upgrade() {
                gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD)
                    .set_text(&developer.text.borrow());
                call(button, "Copied");
            }
        });
        copy.connect_leave_notify_event(|button, _| {
            call(button, "Copy this list");
            Propagation::Proceed
        });
        let close = icon_button("window-close-symbolic", "Close this list");
        let owner = Rc::downgrade(self);
        close.connect_clicked(move |_| {
            if let Some(developer) = owner.upgrade() {
                developer.close();
            }
        });
        let head = row(4, "head");
        head.pack_start(&self.about, true, true, 0);
        head.pack_end(&close, false, false, 0);
        head.pack_end(&copy, false, false, 0);

        self.scroller
            .set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        self.scroller.set_propagate_natural_height(true);
        self.scroller.add(&self.rows);
        self.list.style_context().add_class("list");
        self.list.pack_start(&head, false, false, 0);
        self.list.pack_start(&self.scroller, true, true, 0);

        let line = row(4, "line");
        line.pack_start(&self.size, false, false, 0);
        line.pack_start(&self.loading, true, true, 6);
        for button in [&self.problems, &self.check, &self.inspect, &self.fresh] {
            line.pack_start(button, false, false, 0);
        }
        self.widget.pack_start(&self.list, false, false, 0);
        self.widget.pack_start(&line, false, false, 0);
        self.widget.show_all();
        self.list.hide();
        self.list.set_no_show_all(true);
        self.widget.hide();
        self.widget.set_no_show_all(true);
    }

    pub fn connect(self: &Rc<Self>, browser: &Weak<Browser>) {
        self.browser.replace(browser.clone());
        self.on(&self.size, browser, |_, browser, button| {
            offer_widths(browser, button);
        });
        self.on(&self.problems, browser, |developer, browser, _| {
            developer.toggle_problems(browser);
        });
        self.on(&self.check, browser, |developer, browser, _| {
            developer.run_check(browser);
        });
        self.on(&self.inspect, browser, |developer, browser, _| {
            if developer.has_list() {
                // It is where the inspector goes, or already hides one.
                developer.close();
                browser.show_inspector();
            } else {
                browser.inspect();
            }
        });
        self.on(&self.fresh, browser, |_, browser, _| browser.reload_fresh());
    }

    fn on(
        self: &Rc<Self>,
        button: &gtk::Button,
        browser: &Weak<Browser>,
        act: fn(&Rc<Self>, &Browser, &gtk::Button),
    ) {
        let (developer, owner) = (Rc::downgrade(self), browser.clone());
        button.connect_clicked(move |button| {
            if let (Some(developer), Some(browser)) = (developer.upgrade(), owner.upgrade()) {
                act(&developer, &browser, button);
            }
        });
    }

    /// Whether the list above the bar is open, which takes the place of the inspector.
    pub fn has_list(&self) -> bool {
        self.open.get().is_some()
    }

    /// Returns whether the bar can be seen now.
    pub fn update(self: &Rc<Self>, browser: &Browser, has_room: bool) -> bool {
        let is_shown = has_room && browser.shows_developer_bar();
        self.widget.set_visible(is_shown);
        if !is_shown {
            self.close();
            return false;
        }
        let person = browser.person_in_control();
        for button in [&self.size, &self.check, &self.inspect, &self.fresh] {
            button.set_sensitive(person);
        }
        self.check.set_sensitive(person && !self.is_checking.get());
        let page = browser.current();
        let is_inspected = page.is_some_and(|page| browser.shell.inspectors.is_open(&page.view));
        set_class(&self.inspect, "chosen", is_inspected);
        self.count(browser);
        self.keep_counting(browser);
        true
    }

    /// Loading goes on without telling, so the numbers are read again and again.
    fn keep_counting(self: &Rc<Self>, browser: &Browser) {
        if self.is_ticking.replace(true) {
            return;
        }
        let (developer, owner) = (Rc::downgrade(self), browser.weak());
        glib::timeout_add_local(TICK, move || {
            let (Some(developer), Some(browser)) = (developer.upgrade(), owner.upgrade()) else {
                return ControlFlow::Break;
            };
            if !developer.widget.is_visible() {
                developer.is_ticking.set(false);
                return ControlFlow::Break;
            }
            developer.count(&browser);
            ControlFlow::Continue
        });
    }

    fn count(&self, browser: &Browser) {
        let Some(page) = browser.current() else {
            return;
        };
        let is_other = self
            .about_page
            .borrow()
            .upgrade()
            .is_none_or(|p| !Rc::ptr_eq(&p, &page));
        if self.open.get().is_some()
            && (is_other || page.view.is_loading())
            && !self.is_checking.get()
        {
            self.close();
        }
        let (width, height) = page.size();
        let window = self.widget.toplevel().and_downcast::<gtk::Window>();
        let is_narrow = window.is_some_and(|window| window.size().0 < NARROW);
        let size = if is_narrow {
            format!("{width:.0} px")
        } else {
            format!("{width:.0} x {height:.0}")
        };
        write(&self.size, &size);
        let tally = page.network.tally();
        let requests = tally.requests.get();
        let state = match tally.loaded_in.get() {
            _ if requests == 0 => String::new(),
            Some(took) => format!("{:.2} s", took.as_secs_f64()),
            None => "Loading".to_owned(),
        };
        let unit = if requests == 1 { "request" } else { "requests" };
        let loading = self.what_fits([format!("{state}, {requests} {unit}"), state]);
        if self.loading.text() != loading {
            self.loading.set_text(&loading);
        }
        let problems = tally.failed() + page.frames.errors();
        let words = match problems {
            0 => "No problems".to_owned(),
            1 => "1 problem".to_owned(),
            count => format!("{count} problems"),
        };
        write(&self.problems, &words);
        self.problems.set_sensitive(problems > 0);
        set_class(&self.problems, "has", problems > 0);
    }

    /// The first of these words that has room in a narrow window, or none.
    fn what_fits(&self, words: [String; 2]) -> String {
        let room = self.loading.allocated_width();
        let fits = |words: &String| {
            let layout = self.loading.create_pango_layout(Some(words));
            !words.starts_with(',') && layout.pixel_size().0 <= room
        };
        words.into_iter().find(fits).unwrap_or_default()
    }

    fn toggle_problems(self: &Rc<Self>, browser: &Browser) {
        if self.open.get() == Some(List::Problems) {
            self.close();
            return;
        }
        let (developer, owner, page) = (Rc::downgrade(self), browser.weak(), browser.page());
        glib::spawn_future_local(async move {
            let errors = audit::errors(&page, 0).await;
            if let (Some(developer), Some(browser)) = (developer.upgrade(), owner.upgrade()) {
                let failures = page.network.failures(0);
                developer.show(List::Problems, &browser, &page, &problems(errors, failures));
            }
        });
    }

    fn run_check(self: &Rc<Self>, browser: &Browser) {
        if self.is_checking.replace(true) {
            return;
        }
        write(&self.check, "Checking...");
        self.check.set_sensitive(false);
        let (developer, page) = (Rc::downgrade(self), browser.page());
        browser.audit(move |browser, audit| {
            let Some(developer) = developer.upgrade() else {
                return;
            };
            developer.is_checking.set(false);
            write(&developer.check, "Check page");
            match audit {
                Ok(audit) => developer.show(List::Audit, browser, &page, &audit),
                Err(error) => browser.set_status(&error.to_string()),
            }
            browser.refresh();
        });
    }

    fn show(self: &Rc<Self>, list: List, browser: &Browser, page: &Rc<Page>, audit: &Audit) {
        self.open.set(Some(list));
        self.about_page.replace(Rc::downgrade(page));
        self.about.set_text(&summary(list, audit));
        clear(&self.rows);
        let mut text = format!("{}\n{}\n", page.address(), self.about.text());
        for kind in Kind::ALL {
            let faults: Vec<_> = audit.of(kind).collect();
            if faults.is_empty() {
                continue;
            }
            let title = format!("{}  {}", kind.title(), faults.len());
            let label = short_label(&title);
            label.style_context().add_class("kind");
            self.rows.add(&label);
            let _ = writeln!(text, "\n{}", kind.title());
            for (index, fault) in faults.iter().enumerate() {
                let words = Words::of(audit, fault);
                let _ = writeln!(text, "- {}", words.in_one_line());
                if index < LISTED {
                    self.rows.add(&line_of(browser, fault, &words));
                }
            }
            if faults.len() > LISTED {
                let more = short_label(&format!("and {} more", faults.len() - LISTED));
                more.style_context().add_class("more");
                self.rows.add(&more);
            }
        }
        if let Some(limits) = audit.limits() {
            let label = wrapped(&limits);
            label.style_context().add_class("more");
            self.rows.add(&label);
        }
        self.text.replace(text);
        self.rows.show_all();
        let most = f64::from(browser.shell.window_size().1) * LIST_PART;
        self.scroller.set_max_content_height(most as i32);
        self.scroller.vadjustment().set_value(0.0);
        self.list.set_no_show_all(false);
        self.list.show_all();
        self.list.set_no_show_all(true);
        browser.refresh();
    }

    fn close(&self) {
        if self.open.take().is_none() {
            return;
        }
        self.list.hide();
        clear(&self.rows);
        // An inspector may have waited behind it.
        if let Some(browser) = self.browser.borrow().upgrade() {
            browser.refresh();
        }
    }
}

/// A fault in words.
struct Words {
    /// The element, if the fault is about one.
    what: String,
    detail: String,
    /// How often, at which widths and where.
    about: String,
}

impl Words {
    fn of(audit: &Audit, fault: &Fault) -> Self {
        let finding = &fault.finding;
        let times = (finding.count > 1).then(|| format!("{} times", finding.count));
        let place = Some(finding.place.clone()).filter(|place| !place.is_empty());
        let about: Vec<_> = [times, audit.only_at(fault), place]
            .into_iter()
            .flatten()
            .collect();
        Self {
            what: finding.what.clone(),
            detail: finding.detail.clone(),
            about: about.join(", "),
        }
    }

    fn in_one_line(&self) -> String {
        let parts = [&self.what, &self.detail, &self.about];
        let parts: Vec<_> = parts.into_iter().filter(|part| !part.is_empty()).collect();
        parts
            .iter()
            .map(|part| part.as_str())
            .collect::<Vec<_>>()
            .join(" | ")
    }
}

fn summary(list: List, audit: &Audit) -> String {
    if list == List::Problems {
        return "Since the page was opened".into();
    }
    let widths: Vec<_> = audit.widths.iter().map(i32::to_string).collect();
    let found = match audit.faults.len() {
        0 => "Nothing found".to_owned(),
        1 => "1 fault".to_owned(),
        count => format!("{count} faults"),
    };
    format!("{found} at {} px", widths.join(", "))
}

/// Script errors and failed requests as faults, so that one list can show both.
fn problems(errors: Vec<ScriptError>, failures: Vec<(String, String)>) -> Audit {
    let mut audit = Audit::default();
    for error in errors {
        let place = audit::place(&error.source, error.line);
        audit.add_event(Kind::Script, error.text, place);
    }
    for (address, problem) in failures {
        audit.add_event(Kind::Request, problem, address);
    }
    audit
}

/// What is about an element leads there; everything else can be selected and copied.
fn line_of(browser: &Browser, fault: &Rc<Fault>, words: &Words) -> gtk::Widget {
    let holder = gtk::Box::new(gtk::Orientation::Vertical, 1);
    let is_place = fault.finding.id.is_some();
    let title = if words.what.is_empty() {
        words.detail.clone()
    } else {
        format!("{}: {}", words.what, words.detail)
    };
    let title = wrapped(&title);
    let about = wrapped(&words.about);
    about.style_context().add_class("hint");
    holder.add(&title);
    if !words.about.is_empty() {
        holder.add(&about);
    }
    if !is_place {
        title.set_selectable(true);
        about.set_selectable(true);
        holder.style_context().add_class("entry");
        return holder.upcast();
    }
    let button = gtk::Button::new();
    button.style_context().add_class("entry");
    button.set_tooltip_text(Some("Show it on the page"));
    button.add(&holder);
    let (owner, fault) = (browser.weak(), fault.clone());
    button.connect_clicked(move |_| {
        if let Some(browser) = owner.upgrade() {
            browser.show_fault(&fault);
        }
    });
    button.upcast()
}

fn wrapped(text: &str) -> gtk::Label {
    let label = filling_label(text);
    label.set_ellipsize(EllipsizeMode::None);
    label.set_line_wrap(true);
    label.set_line_wrap_mode(WrapMode::WordChar);
    label
}

/// Changes a button only when needed, because each change is drawn.
fn write(button: &gtk::Button, words: &str) {
    if button.label().is_none_or(|label| label != words) {
        button.set_label(words);
    }
}

fn offer_widths(browser: &Browser, at: &gtk::Button) {
    let menu = gtk::Menu::new();
    let room = browser.shell.room().0;
    let natural = browser.natural_width();
    let chosen = browser.chosen_width();
    let add = |name: &str, width: Option<i32>, fits: bool| {
        let item = gtk::CheckMenuItem::with_label(name);
        item.set_draw_as_radio(true);
        item.set_active(chosen == width);
        item.set_sensitive(fits);
        let owner = browser.weak();
        item.connect_activate(move |_| {
            if let Some(browser) = owner.upgrade() {
                browser.set_width(width);
            }
        });
        menu.append(&item);
    };
    add(&format!("{natural}  as usual"), None, true);
    menu.append(&gtk::SeparatorMenuItem::new());
    for (width, name) in WIDTHS {
        add(
            &format!("{width}  {name}"),
            Some(width),
            (NARROWEST..=room).contains(&width),
        );
    }
    menu.set_attach_widget(Some(at));
    menu.show_all();
    menu.popup_at_widget(
        at,
        gtk::gdk::Gravity::NorthWest,
        gtk::gdk::Gravity::SouthWest,
        None,
    );
}
