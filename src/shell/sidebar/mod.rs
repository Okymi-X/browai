//! The sidebar: navigation, address, pinned tabs, the tabs of one space, and formats.

pub mod drawer;
mod naming;

use crate::browser::Browser;
use crate::browser::tabs::{Space, TabInfo};
use crate::engine::web::{WebView, WebViewExt};
use crate::format::Format;
use crate::format::devices::Kind;
use crate::settings::policy::is_this_computer;
use crate::shell::cards::chooser;
use crate::shell::widgets::brand;
use crate::shell::widgets::{
    call, clear, filling_label, host, icon, icon_button, no_help_after_click, point_together, row,
    set_class, short_label, site_icon,
};
use crate::shell::window::frame::Controls;
use gtk::gdk;
use gtk::glib::Propagation;
use gtk::prelude::*;
use naming::{Goal, SpaceName};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

pub const WIDTH: i32 = 244;
const PINS_PER_ROW: usize = 4;
const RIGHT_BUTTON: u32 = 3;
const MIDDLE_BUTTON: u32 = 2;
/// A page uses the camera, the microphone or the screen.
const RECORDS: &str = "media-record-symbolic";
const ENTER: &str = "Enter the saved sign-in";
const STOP: &str = "Stop using the camera, the microphone and the screen";

pub struct Sidebar {
    pub widget: gtk::EventBox,
    pub controls: Controls,
    pub compact: gtk::Button,
    back: gtk::Button,
    forward: gtk::Button,
    reload: gtk::Button,
    pub address: gtk::Button,
    place: gtk::Label,
    /// Enters a sign-in that is kept for the site.
    key: gtk::Button,
    star: gtk::Button,
    pins: gtk::Box,
    pub space: Rc<SpaceName>,
    tabs: gtk::Box,
    new_tab: gtk::Button,
    /// The name and the size of the device pages are shown on.
    device: gtk::Button,
    device_name: gtk::Label,
    device_size: gtk::Label,
    /// The desktop has no kind; foldables are with the phones.
    formats: Vec<(Option<Kind>, gtk::Button)>,
    turn: gtk::Button,
    fold: gtk::Button,
    settings: gtk::Button,
    spaces: gtk::Box,
    /// What the lists were built from, so they are only rebuilt when that changes.
    drawn: RefCell<String>,
    loading: Cell<bool>,
}

impl Sidebar {
    pub fn new() -> Self {
        let place = filling_label("");
        let address = gtk::Button::new();
        address.add(&place);

        let new_tab = gtk::Button::new();
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let plus = gtk::Image::from_icon_name(Some("list-add-symbolic"), gtk::IconSize::Button);
        line.pack_start(&plus, false, false, 0);
        line.pack_start(&filling_label("New tab"), true, true, 0);
        new_tab.add(&line);
        let (device, device_line) = (gtk::Button::new(), row(8, "device"));
        let (device_name, device_size) = (filling_label(""), short_label(""));
        device_size.style_context().add_class("quiet");
        device_line.pack_start(&device_name, true, true, 0);
        device_line.pack_end(&device_size, false, false, 0);
        device.add(&device_line);
        call(&device, "Choose another device");
        no_help_after_click(&device);
        let format = |(kind, icon, name)| (kind, icon_button(icon, name));
        let formats = [
            (None, "computer-symbolic", "Desktop format"),
            (Some(Kind::Tablet), "tablet-symbolic", "Tablet format"),
            (Some(Kind::Phone), "phone-symbolic", "Phone format"),
        ];
        let sidebar = Self {
            widget: gtk::EventBox::new(),
            controls: Controls::new(),
            compact: icon_button("sidebar-show-symbolic", "Compact mode (Ctrl+Alt+C)"),
            back: icon_button("go-previous-symbolic", "Back"),
            forward: icon_button("go-next-symbolic", "Forward"),
            reload: icon_button("view-refresh-symbolic", "Reload"),
            address,
            place,
            key: icon_button("dialog-password-symbolic", ENTER),
            star: icon_button("non-starred-symbolic", "Bookmark this page"),
            pins: gtk::Box::new(gtk::Orientation::Vertical, 6),
            space: SpaceName::new(),
            tabs: gtk::Box::new(gtk::Orientation::Vertical, 2),
            new_tab,
            device,
            device_name,
            device_size,
            formats: formats.into_iter().map(format).collect(),
            turn: icon_button("object-rotate-right-symbolic", "Turn on its side"),
            fold: icon_button("view-dual-symbolic", "Unfold"),
            settings: icon_button("emblem-system-symbolic", "Settings (Ctrl+comma)"),
            spaces: gtk::Box::new(gtk::Orientation::Horizontal, 2),
            drawn: RefCell::default(),
            loading: Cell::default(),
        };
        sidebar.build();
        sidebar
    }

    fn build(&self) {
        let column = gtk::Box::new(gtk::Orientation::Vertical, 8);
        column.style_context().add_class("sidebar");
        column.set_size_request(WIDTH, -1);

        let top = row(2, "tools");
        top.pack_start(&self.controls.widget, false, false, 0);
        for button in [&self.reload, &self.forward, &self.back, &self.compact] {
            top.pack_end(button, false, false, 0);
        }
        let address = row(0, "address");
        address.pack_start(&self.address, true, true, 0);
        address.pack_end(&self.star, false, false, 0);
        address.pack_end(&self.key, false, false, 0);
        self.key.set_no_show_all(true);

        let list = gtk::Box::new(gtk::Orientation::Vertical, 2);
        list.pack_start(&self.tabs, false, false, 0);
        self.new_tab.style_context().add_class("new-tab");
        list.pack_start(&self.new_tab, false, false, 0);
        let scroller = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scroller.add(&list);

        let bottom = row(2, "tools");
        for (_, button) in &self.formats {
            bottom.pack_start(button, false, false, 0);
        }
        bottom.pack_start(&self.turn, false, false, 0);
        bottom.pack_start(&self.fold, false, false, 0);
        bottom.pack_end(&self.settings, false, false, 0);
        let format_buttons = self.formats.iter().map(|(_, button)| button);
        for button in format_buttons.chain([&self.turn, &self.fold]) {
            // It would lie over the name of the device.
            no_help_after_click(button);
        }
        self.device.style_context().add_class("shown-on");
        self.device.show_all();
        for only_of_devices in [&self.device, &self.turn, &self.fold] {
            only_of_devices.hide();
            only_of_devices.set_no_show_all(true);
        }
        self.spaces.style_context().add_class("spaces");

        for part in [
            top.upcast_ref::<gtk::Widget>(),
            address.upcast_ref(),
            self.pins.upcast_ref(),
        ] {
            column.pack_start(part, false, false, 0);
        }
        column.pack_start(&self.space.widget, false, false, 0);
        column.pack_start(&scroller, true, true, 0);
        column.pack_start(&self.spaces, false, false, 0);
        column.pack_start(&self.device, false, false, 0);
        column.pack_start(&bottom, false, false, 0);
        self.widget.add(&column);
        self.widget.show_all();
    }

    pub fn connect(&self, browser: &Weak<Browser>) {
        let on = |button: &gtk::Button, act: fn(&Browser)| {
            let owner = browser.clone();
            button.connect_clicked(move |_| {
                if let Some(browser) = owner.upgrade() {
                    act(&browser);
                }
            });
        };
        on(&self.compact, Browser::toggle_sidebar);
        on(&self.settings, |browser| {
            browser.shell.open_settings(browser)
        });
        on(&self.back, |browser| browser.go("back"));
        on(&self.forward, |browser| browser.go("forward"));
        on(&self.reload, |browser| {
            let loading = browser.current().is_some_and(|page| page.is_loading());
            browser.go(if loading { "stop" } else { "reload" });
        });
        on(&self.address, |browser| {
            browser.shell.ask_address(browser, false)
        });
        on(&self.star, Browser::toggle_bookmark);
        let owner = browser.clone();
        self.key.connect_clicked(move |key| {
            if let Some(browser) = owner.upgrade() {
                enter_sign_in(&browser, key);
            }
        });
        on(&self.new_tab, |browser| {
            browser.shell.ask_address(browser, true)
        });
        on(&self.turn, |browser| {
            let format = browser.format();
            browser.show_as(Format {
                sideways: !format.sideways,
                ..format
            });
        });
        on(&self.fold, |browser| {
            let format = browser.format();
            browser.show_as(Format {
                unfolded: !format.unfolded,
                ..format
            });
        });
        let owner = browser.clone();
        self.device.connect_clicked(move |button| {
            if let Some(browser) = owner.upgrade() {
                browser.shell.choose_format(&browser, button, true);
            }
        });
        for (kind, button) in &self.formats {
            let (kind, owner, device) = (*kind, browser.clone(), self.device.clone());
            button.connect_clicked(move |_| {
                let Some(browser) = owner.upgrade() else {
                    return;
                };
                if kind.is_some() && button_of(browser.format()) == kind {
                    // It is the format already, so another device is wanted.
                    browser.shell.choose_format(&browser, &device, true);
                    return;
                }
                let device = kind.map(|kind| browser.last_device(kind == Kind::Tablet));
                browser.show_as(browser.format().on(device));
            });
        }
        self.space.connect(browser);
        let owner = browser.clone();
        self.space.button.connect_clicked(move |button| {
            if let Some(browser) = owner.upgrade() {
                space_menu(&browser, button);
            }
        });
    }

    pub fn update(&self, browser: &Browser) {
        let person = browser.person_in_control();
        let page = browser.current();
        let can = |check: fn(&WebView) -> bool| {
            person && page.as_ref().is_some_and(|page| check(&page.view))
        };
        self.back.set_sensitive(can(|view| view.can_go_back()));
        self.forward
            .set_sensitive(can(|view| view.can_go_forward()));
        self.reload.set_sensitive(can(|_| true));
        self.show_loading(page.as_ref().is_some_and(|page| page.is_loading()));
        self.show_address(browser, person);
        self.show_format(browser, person);
        self.space.button.set_sensitive(person);
        if !person {
            self.space.end(browser, false);
        }
        self.new_tab.set_sensitive(person);
        self.settings.set_sensitive(person);

        let (tabs, spaces) = (browser.listed(), browser.spaces());
        let current = browser.current_space();
        let now = format!("{tabs:?}{spaces:?}{current}{person}");
        if *self.drawn.borrow() == now {
            return;
        }
        self.drawn.replace(now);
        let (pinned, open): (Vec<_>, Vec<_>) = tabs.into_iter().partition(|tab| tab.pinned);
        self.show_pins(browser, &pinned, person);
        clear(&self.tabs);
        for tab in &open {
            self.tabs
                .pack_start(&tab_row(browser, tab, person), false, false, 0);
        }
        self.tabs.show_all();
        self.show_spaces(browser, &spaces, current, person);
    }

    fn show_loading(&self, loading: bool) {
        if self.loading.replace(loading) == loading {
            return;
        }
        let (icon, name) = if loading {
            ("process-stop-symbolic", "Stop loading")
        } else {
            ("view-refresh-symbolic", "Reload")
        };
        let image = gtk::Image::from_icon_name(Some(icon), gtk::IconSize::Button);
        self.reload.set_image(Some(&image));
        call(&self.reload, name);
    }

    fn show_address(&self, browser: &Browser, person: bool) {
        self.key
            .set_visible(person && !browser.kept_names().is_empty());
        let address = browser
            .current()
            .map(|page| page.place())
            .unwrap_or_default();
        let is_page = address.starts_with("http");
        let shown = if is_page {
            host(&address)
        } else {
            "Search or type an address"
        };
        self.place.set_text(shown);
        call(&self.address, if is_page { &address } else { shown });
        // Unencrypted pages say so in words, not only by a missing sign.
        if address.starts_with("http://") && !is_this_computer(&address) {
            self.place.set_text(&format!("{shown} - not secure"));
        }
        self.address.set_sensitive(person);
        let kept = browser.library.is_bookmarked(&address);
        let (icon, name) = if kept {
            ("starred-symbolic", "Remove the bookmark (Ctrl+D)")
        } else {
            ("non-starred-symbolic", "Bookmark this page (Ctrl+D)")
        };
        let image = gtk::Image::from_icon_name(Some(icon), gtk::IconSize::Button);
        self.star.set_image(Some(&image));
        call(&self.star, name);
        self.star.set_sensitive(person && is_page);
    }

    fn show_format(&self, browser: &Browser, person: bool) {
        let format = browser.format();
        for (kind, button) in &self.formats {
            set_class(button, "chosen", *kind == button_of(format));
            button.set_sensitive(person);
        }
        for button in [&self.device, &self.turn, &self.fold] {
            button.set_visible(format.is_touch());
            button.set_sensitive(person);
        }
        self.fold.set_visible(format.folds());
        set_class(&self.turn, "chosen", format.sideways);
        set_class(&self.fold, "chosen", format.unfolded);
        call(&self.fold, if format.unfolded { "Fold" } else { "Unfold" });
        if let Some((device, size)) = format.device.zip(browser.shell.page_size()) {
            self.device_name.set_text(device.name);
            let size = chooser::size((size.width, size.height.unwrap_or_default()));
            self.device_size.set_text(&size);
        }
    }

    fn show_pins(&self, browser: &Browser, pinned: &[TabInfo], person: bool) {
        clear(&self.pins);
        for some in pinned.chunks(PINS_PER_ROW) {
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            line.set_homogeneous(true);
            for tab in some {
                let button = gtk::Button::new();
                let marks = gtk::Box::new(gtk::Orientation::Horizontal, 6);
                marks.set_halign(gtk::Align::Center);
                marks.add(&tab_icon(tab, 18));
                if tab.records {
                    marks.add(&icon(RECORDS));
                }
                if tab.asks_unseen() {
                    marks.add(&question_mark());
                }
                button.add(&marks);
                button.style_context().add_class("pin");
                mark_state(&button, tab);
                call(&button, &format!("{}{}", title(tab), tab.states()));
                button.set_sensitive(person);
                connect_tab(&button, browser, tab);
                line.pack_start(&button, true, true, 0);
            }
            self.pins.pack_start(&line, false, false, 0);
        }
        self.pins.show_all();
        self.pins.set_visible(!pinned.is_empty());
    }

    fn show_spaces(&self, browser: &Browser, spaces: &[Space], current: u32, person: bool) {
        let name = spaces.iter().find(|space| space.id == current);
        self.space.show(name.map_or("", |space| &space.name));
        clear(&self.spaces);
        for space in spaces {
            let letter: String = space.name.chars().take(1).collect();
            let button = gtk::Button::with_label(&letter.to_uppercase());
            call(&button, &format!("Space {}", space.name));
            set_class(&button, "chosen", space.id == current);
            button.set_sensitive(person);
            let (owner, id) = (browser.weak(), space.id);
            button.connect_clicked(move |_| {
                if let Some(browser) = owner.upgrade() {
                    browser.tell(browser.enter_space(id));
                }
            });
            self.spaces.pack_start(&button, false, false, 0);
        }
        self.spaces.show_all();
        self.spaces.set_visible(spaces.len() > 1);
    }
}

fn title(tab: &TabInfo) -> &str {
    match (tab.title.as_str(), tab.address.as_str()) {
        ("", "") => "New tab",
        ("", address) => host(address),
        (title, _) => title,
    }
}

fn mark_state(widget: &impl IsA<gtk::Widget>, tab: &TabInfo) {
    set_class(widget, "active", tab.active);
    set_class(widget, "beside", tab.beside);
    set_class(widget, "asleep", tab.asleep);
}

fn tab_row(browser: &Browser, tab: &TabInfo, person: bool) -> gtk::Box {
    let holder = row(0, "tab");
    mark_state(&holder, tab);
    holder.set_sensitive(person);
    let title = title(tab);
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    line.pack_start(&tab_icon(tab, 16), false, false, 0);
    line.pack_start(&filling_label(title), true, true, 0);
    let select = gtk::Button::new();
    select.add(&line);
    select.set_tooltip_text(Some(&format!("{title}{}", tab.states())));
    connect_tab(&select, browser, tab);
    holder.pack_start(&select, true, true, 0);
    if tab.playing || tab.muted {
        let (icon, name) = if tab.muted {
            ("audio-volume-muted-symbolic", "Turn sound on")
        } else {
            ("audio-volume-high-symbolic", "Turn sound off")
        };
        holder.pack_start(
            &act_on(browser, tab.id, icon, name, Browser::toggle_mute),
            false,
            false,
            0,
        );
    }
    if tab.records {
        let stop = act_on(browser, tab.id, RECORDS, STOP, Browser::stop_recording);
        holder.pack_start(&stop, false, false, 0);
    }
    if tab.asks_unseen() {
        holder.pack_start(&question_mark(), false, false, 6);
    }
    let close = format!("Close {title}");
    let close = act_on(
        browser,
        tab.id,
        "window-close-symbolic",
        &close,
        Browser::remove_tab,
    );
    close.style_context().add_class("close");
    holder.pack_end(&close, false, false, 0);
    point_together(&holder);
    holder
}

/// The page waits for the person, who looks at another one.
fn question_mark() -> gtk::Label {
    let mark = gtk::Label::new(Some("?"));
    mark.style_context().add_class("mark");
    mark.set_valign(gtk::Align::Center);
    mark
}

fn act_on(
    browser: &Browser,
    id: u32,
    icon: &str,
    name: &str,
    act: fn(&Browser, u32),
) -> gtk::Button {
    let (button, owner) = (icon_button(icon, name), browser.weak());
    button.connect_clicked(move |_| {
        if let Some(browser) = owner.upgrade() {
            act(&browser, id);
        }
    });
    button
}

fn tab_icon(tab: &TabInfo, size: i32) -> gtk::Widget {
    if tab.address.is_empty() {
        return brand::icon(size).upcast();
    }
    site_icon(tab.icon.as_ref(), host(&tab.address), size)
}

/// Click shows the tab, middle click closes it, right click or the menu key opens its menu.
fn connect_tab(button: &gtk::Button, browser: &Browser, tab: &TabInfo) {
    let (owner, id) = (browser.weak(), tab.id);
    button.connect_clicked(move |_| {
        if let Some(browser) = owner.upgrade() {
            browser.show_tab(id);
        }
    });
    let open_menu = {
        let (owner, tab) = (browser.weak(), tab.clone());
        move |button: &gtk::Button| {
            if let Some(browser) = owner.upgrade() {
                tab_menu(&browser, &tab, button);
            }
            true
        }
    };
    button.connect_popup_menu(open_menu.clone());
    let owner = browser.weak();
    button.connect_button_press_event(move |button, event| {
        match (owner.upgrade(), event.button()) {
            (Some(browser), MIDDLE_BUTTON) => browser.remove_tab(id),
            (Some(_), RIGHT_BUTTON) => drop(open_menu(button)),
            _ => return Propagation::Proceed,
        }
        Propagation::Stop
    });
}

fn add_item(menu: &gtk::Menu, browser: &Browser, name: &str, act: impl Fn(&Browser) + 'static) {
    let (item, owner) = (gtk::MenuItem::with_label(name), browser.weak());
    item.connect_activate(move |_| {
        if let Some(browser) = owner.upgrade() {
            act(&browser);
        }
    });
    menu.append(&item);
}

/// The button that stands for a format.
fn button_of(format: Format) -> Option<Kind> {
    let kind = format.kind()?;
    Some(if kind == Kind::Tablet {
        Kind::Tablet
    } else {
        Kind::Phone
    })
}

/// Opens the menu at the pointer after a click with the right button, otherwise under the
/// part it belongs to.
fn show_menu(menu: &gtk::Menu, browser: &Browser, at: &impl IsA<gtk::Widget>) {
    let owner = browser.weak();
    menu.connect_hide(move |_| {
        if let Some(browser) = owner.upgrade() {
            browser.shell.drawer.release();
        }
    });
    browser.shell.drawer.hold();
    menu.set_attach_widget(Some(at));
    // Nothing in these menus can be checked.
    menu.set_reserve_toggle_size(false);
    menu.show_all();
    let event = gtk::current_event();
    if event.as_ref().and_then(|event| event.button()) == Some(RIGHT_BUTTON) {
        menu.popup_at_pointer(event.as_ref());
    } else {
        let (below, above) = (gdk::Gravity::SouthWest, gdk::Gravity::NorthWest);
        menu.popup_at_widget(at, below, above, event.as_ref());
    }
}

fn tab_menu(browser: &Browser, tab: &TabInfo, at: &gtk::Button) {
    let (menu, id, pinned) = (gtk::Menu::new(), tab.id, tab.pinned);
    let pin = if pinned {
        "Unpin"
    } else {
        "Pin to every space"
    };
    add_item(&menu, browser, pin, move |b| b.tell(b.pin_tab(id, !pinned)));
    if browser.is_split() {
        add_item(&menu, browser, "End split view", Browser::end_split);
    } else if !tab.active {
        add_item(&menu, browser, "Show next to this page", move |b| {
            b.tell(b.split_with(id))
        });
    }
    for space in browser.spaces() {
        if space.id != tab.space && !pinned {
            let name = format!("Move to {}", space.name);
            add_item(&menu, browser, &name, move |b| {
                b.tell(b.move_tab(id, space.id))
            });
        }
    }
    if tab.records {
        add_item(&menu, browser, STOP, move |b| b.stop_recording(id));
    }
    add_item(&menu, browser, "Close", move |b| b.remove_tab(id));
    show_menu(&menu, browser, at);
}

fn space_menu(browser: &Browser, at: &gtk::Button) {
    let (menu, current) = (gtk::Menu::new(), browser.current_space());
    add_item(&menu, browser, "New space...", |browser| {
        browser.shell.sidebar.space.ask(browser, Goal::New);
    });
    add_item(&menu, browser, "Rename...", move |browser| {
        browser
            .shell
            .sidebar
            .space
            .ask(browser, Goal::Rename(current));
    });
    if browser.spaces().len() > 1 {
        add_item(&menu, browser, "Remove, and keep its tabs", move |b| {
            b.tell(b.remove_space(current));
        });
    }
    show_menu(&menu, browser, at);
}

/// Enters the one that is kept, or lets the person choose among several.
fn enter_sign_in(browser: &Browser, key: &gtk::Button) {
    let names = browser.kept_names();
    if let [only] = names.as_slice() {
        browser.enter_for_person(only);
        return;
    }
    let menu = gtk::Menu::new();
    for name in names {
        let shown = name.clone();
        add_item(&menu, browser, &shown, move |browser| {
            browser.enter_for_person(&name);
        });
    }
    show_menu(&menu, browser, key);
}
