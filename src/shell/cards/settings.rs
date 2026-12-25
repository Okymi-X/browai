//! The settings of the person: a sheet over the window with one section at a time. The AI
//! has its own tool for what it may set and cannot open this.

use super::kept;
use crate::browser::{Browser, links};
use crate::engine;
use crate::settings::options::{ADS, Autoplay, DeveloperBar, PageOptions, Permission, Scope};
use crate::settings::policy;
use crate::shell::size::px;
use crate::shell::widgets::fields::{
    below, careful, chips, choice, close_button, done_once, explanation, field, fill, fit, fold,
    group, in_order, stepper, switch,
};
use crate::shell::widgets::{host, keep_keyboard, row};
use gtk::gdk::EventMask;
use gtk::glib::Propagation;
use gtk::prelude::*;
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::{Rc, Weak};

/// As large as this, unless the window is smaller.
const SIZE: (i32, i32) = (640, 560);
const MARGIN: i32 = 32;
/// The same in a window that has no room to give away.
const LEAST_MARGIN: i32 = 8;
/// Border and padding of the sheet at both sides, as in shell.css.
const SHEET_EDGES: i32 = 36;
const ZOOMS: [f64; 13] = [
    0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0,
];
/// The smallest text sizes on offer; the first means the size the page wants.
const FONTS: [u32; 8] = [0, 10, 12, 14, 16, 18, 20, 24];
const PLAYS: [Autoplay; 3] = [Autoplay::Muted, Autoplay::Allow, Autoplay::Never];
const BARS: [DeveloperBar; 3] = [
    DeveloperBar::Local,
    DeveloperBar::Always,
    DeveloperBar::Never,
];
const PERMISSIONS: [(Permission, &str); 4] = [
    (Permission::Location, "Location"),
    (Permission::Notifications, "Notifications"),
    (Permission::Camera, "Camera"),
    (Permission::Microphone, "Microphone"),
];
const SECTIONS: [(&str, Section); 6] = [
    ("This site", |panel, browser| {
        panel.pages(browser, Scope::Site)
    }),
    ("All sites", |panel, browser| {
        panel.pages(browser, Scope::Always)
    }),
    ("Browser", |_, browser| program(browser)),
    ("Privacy", |_, browser| privacy(browser)),
    ("AI", |_, browser| ai(browser)),
    ("Developer", |panel, browser| panel.developer(browser)),
];

/// How many of the first sections are about websites.
const SITE_SECTIONS: usize = 2;

/// Name, explanation, words on the button and what it does.
type Tool = (&'static str, &'static str, &'static str, fn(&Browser));
type Section = fn(&Rc<Settings>, &Browser) -> Vec<gtk::Widget>;

pub struct Settings {
    /// Covers the window; a click beside the sheet closes it.
    pub widget: gtk::EventBox,
    sheet: gtk::EventBox,
    sections: OnceCell<gtk::Grid>,
    content: gtk::Box,
    /// Says that a change shows after the page is loaded again.
    reload: gtk::Box,
    waits_for_reload: Cell<bool>,
    browser: RefCell<Weak<Browser>>,
}

impl Settings {
    pub fn new() -> Rc<Self> {
        let settings = Rc::new(Self {
            widget: gtk::EventBox::new(),
            sheet: gtk::EventBox::new(),
            sections: OnceCell::new(),
            content: gtk::Box::new(gtk::Orientation::Vertical, px(12)),
            reload: row(12, "reload"),
            waits_for_reload: Cell::default(),
            browser: RefCell::default(),
        });
        settings.lay_out();
        settings
    }

    fn lay_out(self: &Rc<Self>) {
        let title = gtk::Label::new(Some("Settings"));
        title.style_context().add_class("title");
        let close = close_button("Close settings");
        let owner = Rc::downgrade(self);
        close.connect_clicked(move |_| {
            if let Some(settings) = owner.upgrade() {
                settings.close();
            }
        });
        let head = row(0, "head");
        head.pack_start(&title, false, false, 0);
        head.pack_end(&close, false, false, 0);

        let names: Vec<_> = SECTIONS.iter().map(|(name, _)| *name).collect();
        let owner = Rc::downgrade(self);
        let sections = choice(&names, 0, move |_| {
            if let Some(settings) = owner.upgrade() {
                settings.show_section();
            }
        });
        sections.set_column_homogeneous(true);

        let scroller = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scroller.add(&self.content);

        let again = gtk::Button::with_label("Reload page");
        again.style_context().add_class("plain");
        let owner = Rc::downgrade(self);
        again.connect_clicked(move |_| {
            if let Some(settings) = owner.upgrade()
                && let Some(browser) = settings.browser.borrow().upgrade()
            {
                settings.close();
                browser.go("reload");
            }
        });
        let note = explanation("This shows after the page is loaded again.");
        self.reload.pack_start(&note, true, true, 0);
        self.reload.pack_end(&again, false, false, 0);

        let column = gtk::Box::new(gtk::Orientation::Vertical, px(12));
        column.style_context().add_class("sheet");

        column.pack_start(&head, false, false, 0);
        column.pack_start(self.sections.get_or_init(|| sections), false, false, 0);
        column.pack_start(&scroller, true, true, 0);
        column.pack_start(&self.reload, false, false, 0);
        self.sheet.add(&column);

        self.sheet.set_halign(gtk::Align::Center);
        self.sheet.set_valign(gtk::Align::Center);
        self.widget.style_context().add_class("behind");
        self.widget.add(&self.sheet);
        self.widget.show_all();
        self.widget.hide();
        self.widget.set_no_show_all(true);
        self.connect_leaving();
    }

    /// A click beside the sheet closes it; Tab stays inside.
    fn connect_leaving(self: &Rc<Self>) {
        self.sheet.add_events(EventMask::BUTTON_PRESS_MASK);
        self.sheet
            .connect_button_press_event(|_, _| Propagation::Stop);
        let owner = Rc::downgrade(self);
        self.widget.connect_button_press_event(move |_, _| {
            if let Some(settings) = owner.upgrade() {
                settings.close();
            }
            Propagation::Stop
        });
        keep_keyboard(&self.widget, &self.sheet);
    }

    pub fn connect(&self, browser: &Weak<Browser>) {
        self.browser.replace(browser.clone());
    }

    /// Starts with the site when there is one, because that is why people come here.
    pub fn open(self: &Rc<Self>, browser: &Browser) {
        let first = usize::from(browser.site().is_none());
        self.waits_for_reload.set(false);
        self.widget.show();
        if let Some(button) = self.buttons().get(first) {
            button.set_active(true);
            button.grab_focus();
        }
        self.show_section();
    }

    fn buttons(&self) -> Vec<gtk::RadioButton> {
        let buttons = self.sections.get().map(in_order).unwrap_or_default();
        let buttons = buttons.into_iter();
        buttons
            .filter_map(|button| button.downcast().ok())
            .collect()
    }

    /// Follows the size of the window, down to the smallest one.
    pub fn fit(&self, (width, height): (i32, i32)) {
        let is_small = width < px(SIZE.0 + 2 * MARGIN);
        let margin = px(if is_small { LEAST_MARGIN } else { MARGIN });
        let width = px(SIZE.0).min(width - 2 * margin);
        self.sheet
            .set_size_request(width, px(SIZE.1).min(height - 2 * margin));
        let room = width - px(SHEET_EDGES);
        if let Some(sections) = self.sections.get() {
            fold(sections, || sections.preferred_width().0 <= room);
        }
        fit(&self.content, room);
    }

    pub fn is_open(&self) -> bool {
        self.widget.is_visible()
    }

    pub fn close(&self) {
        if self.is_open() {
            self.widget.hide();
            if let Some(browser) = self.browser.borrow().upgrade() {
                browser.shell.focus_page(&browser);
            }
        }
    }

    fn show_section(self: &Rc<Self>) {
        let chosen = self.buttons().iter().position(|b| b.is_active());
        let Some(browser) = self.browser.borrow().upgrade() else {
            return;
        };
        let chosen = chosen.unwrap_or_default();
        let (_, section) = SECTIONS[chosen];
        let parts = section(self, &browser);
        fill(&self.content, &parts.iter().collect::<Vec<_>>());
        self.fit(browser.shell.window_size());
        self.show_reload(chosen);
    }

    /// The note belongs to the sections about websites.
    fn show_reload(&self, section: usize) {
        let is_about_sites = section < SITE_SECTIONS;
        self.reload
            .set_visible(is_about_sites && self.waits_for_reload.get());
    }

    /// Hands a change on. What decides how a page loads shows after the next load.
    fn chooser(self: &Rc<Self>, scope: Scope) -> impl Fn(PageOptions) + Clone + 'static {
        let owner = Rc::downgrade(self);
        move |change: PageOptions| {
            let Some(settings) = owner.upgrade() else {
                return;
            };
            let Some(browser) = settings.browser.borrow().upgrade() else {
                return;
            };
            let shows_later = change.zoom.is_none() && change.refuse.is_none();
            browser.choose(scope, change);
            if shows_later && browser.site().is_some() {
                settings.waits_for_reload.set(true);
                settings.reload.show();
            }
        }
    }

    /// The options of the site in front, or of every site.
    fn pages(self: &Rc<Self>, browser: &Browser, scope: Scope) -> Vec<gtk::Widget> {
        let is_site = scope == Scope::Site;
        let address = browser.site();
        if is_site && address.is_none() {
            let note =
                explanation("Open a website first. What you set here is only for that site.");
            return vec![note.upcast()];
        }
        let shown = address.as_deref().map_or("", host);
        let intro = if is_site {
            format!("Only for {shown}. Everything else follows \"All sites\".")
        } else {
            "For every site that has no settings of its own.".into()
        };
        let options = browser.chosen(scope);
        let showing = self.showing(scope, &options);
        let loading = self.loading(scope, &options);
        let mut parts: Vec<gtk::Widget> = vec![
            explanation(&intro).upcast(),
            showing.upcast(),
            loading.upcast(),
            self.refusing(scope, &options).upcast(),
        ];
        if is_site {
            parts.push(self.signing_in(browser, &options).upcast());
            parts.push(kept::list(browser, true).upcast());
        }
        if is_site && can_call(browser) {
            parts.push(self.calling(&options).upcast());
        }
        // Pages of this computer are given one without asking, and others need encryption.
        let site = browser
            .site()
            .filter(|site| !policy::is_this_computer(site));
        if is_site && site.is_some_and(|site| policy::safe_origin(&site).is_some()) {
            parts.push(self.simulating(&options).upcast());
        }
        if is_site {
            let owner = Rc::downgrade(self);
            let back = careful(
                "Forget settings",
                "Really forget?",
                "Forgotten",
                move || {
                    if let Some(settings) = owner.upgrade()
                        && let Some(browser) = settings.browser.borrow().upgrade()
                    {
                        browser.forget_site();
                    }
                },
            );
            let forget = group();
            forget.add(&field(
                "Back to normal",
                "This site follows \"All sites\" again.",
                &back,
            ));
            parts.push(forget.upcast());
        }
        parts
    }

    /// What is kept for the site, and whether the AI may use it.
    fn signing_in(self: &Rc<Self>, browser: &Browser, options: &PageOptions) -> gtk::Box {
        let (group, names) = (group(), browser.kept_names());
        let owner = Rc::downgrade(self);
        let choose = move |change: PageOptions| {
            if let Some(settings) = owner.upgrade()
                && let Some(browser) = settings.browser.borrow().upgrade()
            {
                browser.choose(Scope::Site, change);
            }
        };
        let change = choose.clone();
        let offer = switch(options.keep_sign_ins.unwrap_or(true), move |is_on| {
            change(PageOptions {
                keep_sign_ins: Some(is_on),
                ..PageOptions::default()
            });
        });
        group.add(&field("Offer to save sign-ins", "", &offer));
        if !names.is_empty() {
            let may = switch(options.ai_signs_in.unwrap_or_default(), move |is_on| {
                choose(PageOptions {
                    ai_signs_in: Some(is_on),
                    ..PageOptions::default()
                });
            });
            group.add(&field(
                "The AI may sign in here",
                "With what is saved below, without seeing the password.",
                &may,
            ));
        }
        group
    }

    fn calling(self: &Rc<Self>, options: &PageOptions) -> gtk::Box {
        let change = self.chooser(Scope::Site);
        let calls = switch(options.calls.unwrap_or_default(), move |is_on| {
            change(PageOptions {
                calls: Some(is_on),
                ..PageOptions::default()
            });
        });
        let group = group();
        group.add(&field(
            "Voice and video calls",
            "The site then sees the network addresses of this computer.",
            &calls,
        ));
        group
    }

    fn simulating(self: &Rc<Self>, options: &PageOptions) -> gtk::Box {
        let change = self.chooser(Scope::Site);
        let simulated = switch(options.simulated_camera.unwrap_or_default(), move |is_on| {
            change(PageOptions {
                simulated_camera: Some(is_on),
                ..PageOptions::default()
            });
        });
        let group = group();
        group.add(&field(
            "Simulated camera",
            "The AI may show this site a picture or a film as the camera.",
            &simulated,
        ));
        group
    }

    fn showing(self: &Rc<Self>, scope: Scope, options: &PageOptions) -> gtk::Box {
        let group = group();
        let now = options.zoom.unwrap_or(1.0);
        let nearest = |a: &usize, b: &usize| {
            let away = |step: &usize| (ZOOMS[*step] - now).abs();
            away(a).total_cmp(&away(b))
        };
        let start = (0..ZOOMS.len()).min_by(nearest).unwrap_or_default();
        let change = self.chooser(scope);
        let zoom = stepper(
            start,
            |step| ZOOMS.get(step).map(|zoom| format!("{:.0} %", zoom * 100.0)),
            move |step| {
                change(PageOptions {
                    zoom: ZOOMS.get(step).copied(),
                    ..PageOptions::default()
                });
            },
        );
        group.add(&field("Zoom", "", &zoom));
        let size = options.minimum_font.unwrap_or_default();
        let start = FONTS.iter().rposition(|font| *font <= size);
        let change = self.chooser(scope);
        let font = stepper(
            start.unwrap_or_default(),
            |step| match FONTS.get(step)? {
                0 => Some("Normal".into()),
                size => Some(format!("{size} px")),
            },
            move |step| {
                change(PageOptions {
                    minimum_font: FONTS.get(step).copied(),
                    ..PageOptions::default()
                });
            },
        );
        group.add(&field(
            "Smallest text",
            "Smaller text is made this large.",
            &font,
        ));
        group
    }

    fn loading(self: &Rc<Self>, scope: Scope, options: &PageOptions) -> gtk::Box {
        let group = group();
        let change = self.chooser(scope);
        let images = switch(options.images.unwrap_or(true), move |is_on| {
            change(PageOptions {
                images: Some(is_on),
                ..PageOptions::default()
            });
        });
        group.add(&field("Images", "", &images));
        let change = self.chooser(scope);
        let scripts = switch(options.javascript.unwrap_or(true), move |is_on| {
            change(PageOptions {
                javascript: Some(is_on),
                ..PageOptions::default()
            });
        });
        group.add(&field(
            "JavaScript",
            "Many sites do not work without it.",
            &scripts,
        ));
        let change = self.chooser(scope);
        let known = options.block.clone().unwrap_or_default();
        let ads = switch(known.iter().any(|name| name == ADS), move |is_on| {
            let mut hosts = known.clone();
            hosts.retain(|name| name != ADS);
            if is_on {
                hosts.push(ADS.into());
            }
            change(PageOptions {
                block: Some(hosts),
                ..PageOptions::default()
            });
        });
        group.add(&field(
            "Block ads and trackers",
            "The best known ones, from a short list.",
            &ads,
        ));
        let change = self.chooser(scope);
        let start = PLAYS
            .iter()
            .position(|play| Some(*play) == options.autoplay)
            .unwrap_or_default();
        let play = choice(&["Muted", "With sound", "Never"], start, move |chosen| {
            change(PageOptions {
                autoplay: Some(PLAYS[chosen]),
                ..PageOptions::default()
            });
        });
        group.add(&field("Videos start by themselves", "", &play));
        group
    }

    fn refusing(self: &Rc<Self>, scope: Scope, options: &PageOptions) -> gtk::Box {
        let refused = Rc::new(RefCell::new(options.refuse.clone().unwrap_or_default()));
        let names = PERMISSIONS.map(|(what, name)| (name, refused.borrow().contains(&what)));
        let change = self.chooser(scope);
        let chips = chips(&names, move |index, is_refused| {
            let (what, _) = PERMISSIONS[index];
            let mut refused = refused.borrow_mut();
            refused.retain(|known| *known != what);
            if is_refused {
                refused.push(what);
            }
            change(PageOptions {
                refuse: Some(refused.clone()),
                ..PageOptions::default()
            });
        });
        let group = group();
        group.add(&below("Refuse without asking", &chips));
        group
    }
}

/// Not every engine is built with calls, and they would go around a proxy.
fn can_call(browser: &Browser) -> bool {
    browser.config.proxy.is_none() && engine::can_call()
}

impl Settings {
    /// For people who build websites. The tools work on the page, so the sheet makes room.
    fn developer(self: &Rc<Self>, browser: &Browser) -> Vec<gtk::Widget> {
        let bar = group();
        let start = BARS
            .iter()
            .position(|when| *when == browser.options.developer_bar());
        let change = on(browser, Browser::prefer_developer_bar);
        let when = choice(
            &["On my pages", "Always", "Never"],
            start.unwrap_or_default(),
            move |chosen| change(BARS[chosen]),
        );
        bar.add(&field(
            "Developer bar",
            "Size, loading, problems and a check, below the page. My pages are those of this computer, such as localhost.",
            &when,
        ));
        let own_window = switch(
            browser.options.inspector_apart(),
            on(browser, |browser, is_on| {
                browser
                    .options
                    .prefer(|chosen| chosen.inspector_apart = is_on);
            }),
        );
        let tools = group();
        let actions: [Tool; 2] = [
            (
                "Web inspector",
                "Elements, console, network and storage of the page.",
                "Open  F12",
                Browser::inspect,
            ),
            (
                "Reload everything",
                "Without the files that were stored before.",
                "Reload  Ctrl+Shift+R",
                Browser::reload_fresh,
            ),
        ];
        for (name, hint, words, act) in actions {
            let button = gtk::Button::with_label(words);
            button.style_context().add_class("plain");
            let owner = Rc::downgrade(self);
            button.connect_clicked(move |_| {
                if let Some(settings) = owner.upgrade()
                    && let Some(browser) = settings.browser.borrow().upgrade()
                {
                    settings.close();
                    act(&browser);
                }
            });
            tools.add(&field(name, hint, &button));
        }
        tools.add(&field(
            "Inspector in a window of its own",
            "Otherwise it opens below the page.",
            &own_window,
        ));
        vec![bar.upcast(), tools.upcast()]
    }
}

/// Runs something on the browser when a control changes.
fn on<T: 'static>(browser: &Browser, act: fn(&Browser, T)) -> impl Fn(T) + 'static {
    let owner = browser.weak();
    move |value| {
        if let Some(browser) = owner.upgrade() {
            act(&browser, value);
        }
    }
}

/// The window itself and its place on the desktop.
fn program(browser: &Browser) -> Vec<gtk::Widget> {
    let group = group();
    let looks = [None, Some(false), Some(true)];
    let start = looks
        .iter()
        .position(|look| *look == browser.options.dark())
        .unwrap_or_default();
    let change = on(browser, Browser::prefer_dark);
    let dark = choice(&["As the desktop", "Light", "Dark"], start, move |chosen| {
        change(looks[chosen]);
    });
    group.add(&field("Appearance", "", &dark));
    let compact = switch(
        browser.shell.drawer.is_compact(),
        on(browser, Browser::prefer_compact),
    );
    group.add(&field(
        "Hide the sidebar",
        "It comes back while the pointer is at the left edge. Narrow windows always hide it.",
        &compact,
    ));
    vec![group.upcast(), at_home(browser).upcast()]
}

fn at_home(browser: &Browser) -> gtk::Box {
    let group = group();
    if let Some(is_default) = links::is_default() {
        let opens = on(browser, |browser, _: bool| {
            if let Err(error) = links::become_default() {
                browser.set_status(&format!("the desktop refused: {error}"));
            }
        });
        let links = done_once("Use Browai", "In use", is_default, move || opens(true));
        group.add(&field(
            "Default browser",
            "Links in other programs open here.",
            &links,
        ));
    }
    let known = browser.spelling();
    let spelling = switch(
        known.unwrap_or_default(),
        on(browser, Browser::prefer_spelling),
    );
    spelling.set_sensitive(known.is_some());
    let hint = match known {
        Some(_) => "Marks mistakes while you write. The AI's pictures stay without the marks.",
        None => "No dictionary for your languages is installed, such as hunspell-en_us.",
    };
    group.add(&field("Check spelling", hint, &spelling));
    group
}

fn privacy(browser: &Browser) -> Vec<gtk::Widget> {
    let browsing = group();
    let protection = switch(
        browser.is_protected(),
        on(browser, Browser::prefer_protection),
    );
    browsing.add(&field(
        "Tracking protection",
        "Keeps sites from following you to other sites.",
        &protection,
    ));
    let entry = gtk::Entry::new();
    entry.set_text(&browser.options.languages().join(", "));
    entry.set_placeholder_text(Some("As the desktop"));
    entry.set_width_chars(16);
    let change = on(browser, |browser, typed: String| {
        browser.prefer_languages(&typed)
    });
    let change = Rc::new(change);
    let done = change.clone();
    entry.connect_activate(move |entry| done(entry.text().to_string()));
    entry.connect_focus_out_event(move |entry, _| {
        change(entry.text().to_string());
        Propagation::Proceed
    });
    browsing.add(&field(
        "Languages for sites",
        "The first is asked for first, for example fr, en.",
        &entry,
    ));

    let traces = group();
    let act = on(browser, |browser, ()| browser.library.forget_history());
    let history = careful("Forget history", "Really forget?", "Forgotten", move || {
        act(());
    });
    traces.add(&field("Visited pages", "Bookmarks stay.", &history));
    let act = on(browser, |browser, ()| browser.forget_site_data());
    let data = careful("Delete", "Sign out everywhere?", "Deleted", move || act(()));
    traces.add(&field(
        "Cookies and site data",
        "You will have to sign in again on every site.",
        &data,
    ));
    let kept = explanation("Saved sign-ins and passkeys");
    let list = kept::list(browser, false);
    vec![
        browsing.upcast(),
        traces.upcast(),
        kept.upcast(),
        list.upcast(),
    ]
}

fn ai(browser: &Browser) -> Vec<gtk::Widget> {
    let group = group();
    let checks = switch(
        browser.brings_checks(),
        on(browser, |browser, is_on| {
            browser.options.set_brings_checks(is_on);
        }),
    );
    let is_fixed = browser.config.bring_checks;
    checks.set_sensitive(!is_fixed);
    let hint = if is_fixed {
        "Switched on where Browai was started, with --checks auto."
    } else {
        "When a site checks for robots, it comes to you right away. The AI never passes such a check itself."
    };
    group.add(&field("Bring me human checks at once", hint, &checks));
    let cursor = switch(
        !browser.shell.cursor.is_fast(),
        on(browser, |browser, is_on: bool| browser.prefer_pace(!is_on)),
    );
    group.add(&field(
        "Slow enough to follow",
        "The AI's cursor glides from place to place. Without it, the AI is quicker.",
        &cursor,
    ));
    let change = on(browser, Browser::prefer_awake);
    let awake = stepper(
        browser.awake_tabs() - 1,
        |step| (step < Browser::MOST_AWAKE).then(|| (step + 1).to_string()),
        move |step| change(step + 1),
    );
    group.add(&field(
        "Tabs kept awake",
        "Others sleep to save memory and load again when they are opened.",
        &awake,
    ));
    vec![group.upcast()]
}
