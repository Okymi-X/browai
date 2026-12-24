//! The browser window for the person, or an offscreen one when hidden.

use crate::browser::{Browser, TabInfo};
use gtk::gdk::{self, ModifierType};
use gtk::glib::Propagation;
use gtk::prelude::*;
use std::rc::{Rc, Weak};
use webkit2gtk::WebViewExt;

const STYLE: &str = include_str!("shell.css");
const TAB_WIDTH: i32 = 22;

/// Holds the pages of all awake tabs; only the active one is visible and kept busy.
pub struct Shell {
    pub pages: gtk::Stack,
    pub hidden: bool,
    window: gtk::Window,
    controls: Option<Controls>,
    initial: (i32, i32),
}

struct Controls {
    tabs: gtk::Box,
    back: gtk::Button,
    forward: gtk::Button,
    reload: gtk::Button,
    new_tab: gtk::Button,
    address: gtk::Entry,
    rail: gtk::Box,
    who: gtk::Label,
    status: gtk::Label,
    switch: gtk::Button,
    /// Answers a question the AI left open when the person took over.
    yes: gtk::Button,
    no: gtk::Button,
}

impl Shell {
    /// Renders without appearing on the desktop.
    pub fn hidden((width, height): (i32, i32)) -> Self {
        use_page_pixels();
        let window = gtk::OffscreenWindow::new();
        window.set_default_size(width, height);
        let pages = gtk::Stack::new();
        pages.set_size_request(width, height);
        window.add(&pages);
        window.show_all();
        Self {
            pages,
            hidden: true,
            window: window.upcast(),
            controls: None,
            initial: (width, height),
        }
    }

    pub fn window((width, height): (i32, i32)) -> Self {
        use_page_pixels();
        let window = gtk::Window::new(gtk::WindowType::Toplevel);
        window.set_title("Browai");
        window.set_default_size(width, height);
        window.style_context().add_class("browai");
        load_style();
        let pages = gtk::Stack::new();
        let controls = Controls::new();
        let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
        column.pack_start(&controls.tab_row(), false, false, 0);
        column.pack_start(&controls.toolbar(), false, false, 0);
        column.pack_start(&controls.rail, false, false, 0);
        column.pack_start(&pages, true, true, 0);
        window.add(&column);
        column.show_all();
        Self {
            pages,
            hidden: false,
            window,
            controls: Some(controls),
            initial: (width, height),
        }
    }

    /// Fixes the page size, for example to a phone's, or lets it follow the window.
    pub fn set_page_size(&self, size: Option<(i32, i32)>) {
        let align = if size.is_some() {
            gtk::Align::Center
        } else {
            gtk::Align::Fill
        };
        let start = if size.is_some() {
            gtk::Align::Start
        } else {
            gtk::Align::Fill
        };
        let (width, height) = size.unwrap_or(if self.hidden { self.initial } else { (-1, -1) });
        self.pages.set_halign(align);
        self.pages.set_valign(start);
        self.pages.set_size_request(width, height);
        if self.hidden {
            // An offscreen window never gets smaller than its default size.
            self.window.set_default_size(width, height);
            self.window.resize(width, height);
        }
    }

    /// Brings the window up if the person closed it.
    pub fn show(&self) {
        if !self.window.is_visible() {
            self.window.show();
        }
    }

    pub fn raise(&self) {
        self.window.present();
    }

    pub fn close(&self) {
        self.window.hide();
    }

    /// Runs when the person closes the window.
    pub fn on_close(&self, run: impl Fn() + 'static) {
        self.window.connect_delete_event(move |window, _| {
            run();
            window.hide();
            Propagation::Stop
        });
    }

    pub(crate) fn connect(&self, browser: &Rc<Browser>) {
        if let Some(controls) = &self.controls {
            controls.connect(browser);
            connect_shortcuts(&self.window, &controls.address, &Rc::downgrade(browser));
        }
    }

    pub(crate) fn update(&self, browser: &Browser) {
        if let Some(controls) = &self.controls {
            controls.update(browser);
        }
    }
}

impl Controls {
    fn new() -> Self {
        let rail = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        rail.style_context().add_class("rail");
        let (who, status) = (gtk::Label::new(None), gtk::Label::new(None));
        who.style_context().add_class("who");
        status.set_ellipsize(gtk::pango::EllipsizeMode::End);
        status.set_xalign(0.0);
        let switch = gtk::Button::new();
        rail.pack_start(&who, false, false, 0);
        rail.pack_start(&status, true, true, 0);
        rail.pack_end(&switch, false, false, 0);
        let (yes, no) = (
            gtk::Button::with_label("OK"),
            gtk::Button::with_label("Cancel"),
        );
        for answer in [&no, &yes] {
            answer.set_no_show_all(true);
            rail.pack_end(answer, false, false, 0);
        }
        let address = gtk::Entry::new();
        address.set_placeholder_text(Some("Address or search words"));
        Self {
            tabs: gtk::Box::new(gtk::Orientation::Horizontal, 2),
            back: icon_button("go-previous-symbolic", "Back"),
            forward: icon_button("go-next-symbolic", "Forward"),
            reload: icon_button("view-refresh-symbolic", "Reload"),
            new_tab: icon_button("tab-new-symbolic", "New tab"),
            address,
            rail,
            who,
            status,
            switch,
            yes,
            no,
        }
    }

    fn tab_row(&self) -> gtk::ScrolledWindow {
        let row = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        row.set_policy(gtk::PolicyType::External, gtk::PolicyType::Never);
        row.style_context().add_class("tabs");
        row.add(&self.tabs);
        row
    }

    fn toolbar(&self) -> gtk::Box {
        let bar = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        bar.style_context().add_class("bar");
        for button in [&self.back, &self.forward, &self.reload] {
            bar.pack_start(button, false, false, 0);
        }
        bar.pack_start(&self.address, true, true, 4);
        bar.pack_end(&self.new_tab, false, false, 0);
        bar
    }

    fn connect(&self, browser: &Rc<Browser>) {
        for (button, to) in [
            (&self.back, "back"),
            (&self.forward, "forward"),
            (&self.reload, "reload"),
        ] {
            let browser = Rc::downgrade(browser);
            button.connect_clicked(move |_| go(&browser, to));
        }
        let owner = Rc::downgrade(browser);
        self.address
            .connect_activate(move |entry| go(&owner, &entry.text()));
        let owner = Rc::downgrade(browser);
        self.new_tab.connect_clicked(move |_| open_tab(&owner));
        for (button, accept) in [(&self.yes, true), (&self.no, false)] {
            let owner = Rc::downgrade(browser);
            button.connect_clicked(move |_| {
                if let Some(browser) = owner.upgrade() {
                    browser.answer_for_person(accept);
                }
            });
        }
        let owner = Rc::downgrade(browser);
        self.switch.connect_clicked(move |_| {
            if let Some(browser) = owner.upgrade() {
                let person = !browser.person_in_control();
                browser.hand_over(person, if person { "You took over." } else { "" });
            }
        });
    }

    fn update(&self, browser: &Browser) {
        self.rail.set_visible(browser.has_ai());
        let person = browser.person_in_control();
        let (who, action) = if person {
            ("You are driving", "Give back to AI")
        } else {
            ("AI is driving", "Take over")
        };
        self.who.set_text(who);

        self.switch.set_label(action);
        let rail = self.rail.style_context();
        if person {
            rail.remove_class("ai")
        } else {
            rail.add_class("ai")
        }
        self.address.set_sensitive(person);
        self.new_tab.set_sensitive(person);
        let page = browser.current();
        let question = page
            .as_ref()
            .and_then(|page| page.prompt())
            .filter(|_| person);
        self.yes.set_visible(
            question
                .as_ref()
                .is_some_and(|prompt| prompt.takes_plain_yes()),
        );
        self.no.set_visible(question.is_some());
        match question {
            Some(prompt) => self
                .status
                .set_text(&format!("Still open: {}", prompt.question())),
            None => self.status.set_text(&browser.status()),
        }
        let can = |check: fn(&webkit2gtk::WebView) -> bool| {
            person && page.as_ref().is_some_and(|page| check(&page.view))
        };
        self.back.set_sensitive(can(|view| view.can_go_back()));
        self.forward
            .set_sensitive(can(|view| view.can_go_forward()));
        self.reload.set_sensitive(can(|_| true));
        if !self.address.has_focus() {
            self.address
                .set_text(&page.map(|page| page.address()).unwrap_or_default());
        }
        self.show_tabs(browser, person);
    }

    fn show_tabs(&self, browser: &Browser, person: bool) {
        for old in self.tabs.children() {
            self.tabs.remove(&old);
        }
        for tab in browser.tabs() {
            self.tabs
                .pack_start(&tab_widget(browser, &tab, person), false, false, 0);
        }
        self.tabs.show_all();
    }
}

fn tab_widget(browser: &Browser, tab: &TabInfo, person: bool) -> gtk::Box {
    let holder = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    let style = holder.style_context();
    style.add_class("tab");
    for (class, applies) in [("active", tab.active), ("asleep", tab.asleep)] {
        if applies {
            style.add_class(class);
        }
    }
    let title = if tab.title.is_empty() {
        "New tab"
    } else {
        &tab.title
    };
    let label = gtk::Label::new(Some(title));
    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    label.set_max_width_chars(TAB_WIDTH);
    let (select, close) = (
        gtk::Button::new(),
        icon_button("window-close-symbolic", &format!("Close {title}")),
    );
    select.add(&label);
    select.set_tooltip_text(Some(&if tab.asleep {
        format!("{title} (asleep)")
    } else {
        title.to_owned()
    }));
    holder.set_sensitive(person);
    let id = tab.id;
    for (button, act) in [
        (&select, Browser::show_tab as fn(&Browser, u32)),
        (&close, Browser::remove_tab),
    ] {
        let owner = browser.weak();
        button.connect_clicked(move |_| {
            if let Some(browser) = owner.upgrade() {
                act(&browser, id);
            }
        });
        holder.pack_start(button, false, false, 0);
    }
    holder
}

fn icon_button(icon: &str, name: &str) -> gtk::Button {
    let button = gtk::Button::from_icon_name(Some(icon), gtk::IconSize::Button);
    button.set_tooltip_text(Some(name));
    if let Some(accessible) = button.accessible() {
        gtk::atk::prelude::AtkObjectExt::set_name(&accessible, name);
    }
    button
}

fn go(browser: &Weak<Browser>, to: &str) {
    let Some(browser) = browser.upgrade() else {
        return;
    };
    let page = browser.page();
    match browser.navigate(&page, to) {
        Ok(()) => page.view.grab_focus(),
        Err(error) => browser.set_status(&error.to_string()),
    }
}

fn open_tab(browser: &Weak<Browser>) {
    if let Some(browser) = browser.upgrade() {
        browser.new_tab();
        browser.shell.focus_address();
    }
}

impl Shell {
    fn focus_address(&self) {
        if let Some(controls) = &self.controls {
            controls.address.grab_focus();
        }
    }
}

/// The usual browser shortcuts, only while the person drives.
fn connect_shortcuts(window: &gtk::Window, address: &gtk::Entry, browser: &Weak<Browser>) {
    let (address, owner) = (address.clone(), browser.clone());
    window.connect_key_press_event(move |_, event| {
        let Some(browser) = owner
            .upgrade()
            .filter(|browser| browser.person_in_control())
        else {
            return Propagation::Proceed;
        };
        let state = event.state() & (ModifierType::CONTROL_MASK | ModifierType::MOD1_MASK);
        let name = event
            .keyval()
            .name()
            .unwrap_or_default()
            .to_ascii_lowercase();
        match (state, name.as_str()) {
            (ModifierType::CONTROL_MASK, "t") => open_tab(&owner),
            (ModifierType::CONTROL_MASK, "l") => address.grab_focus(),
            (ModifierType::CONTROL_MASK, "r") => go(&owner, "reload"),
            (ModifierType::CONTROL_MASK, "w") => browser.remove_active_tab(),
            (ModifierType::MOD1_MASK, "left") => go(&owner, "back"),
            (ModifierType::MOD1_MASK, "right") => go(&owner, "forward"),
            _ => return Propagation::Proceed,
        }
        Propagation::Stop
    });
}

/// WebKitGTK enlarges pages by the desktop font resolution. Without this, positions on
/// the page and in the window differ and clicks miss.
fn use_page_pixels() {
    const DPI: i32 = 96 * 1024;
    if let Some(settings) = gtk::Settings::default() {
        settings.set_gtk_xft_dpi(DPI);
    }
}

fn load_style() {
    let provider = gtk::CssProvider::new();
    if let Err(error) = provider.load_from_data(STYLE.as_bytes()) {
        eprintln!("browai: the window style is broken: {error}");
    }
    if let Some(screen) = gdk::Screen::default() {
        gtk::StyleContext::add_provider_for_screen(
            &screen,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}
