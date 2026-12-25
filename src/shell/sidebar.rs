//! The sidebar: navigation, address, pinned tabs, the tabs of one space, and formats.

use super::brand;
use super::frame::Controls;
use super::widgets::{
    call, clear, filling_label, host, icon_button, point_together, row, set_class, site_icon,
};
use crate::browser::Browser;
use crate::format::{Device, Format};
use crate::policy::is_this_computer;
use crate::tabs::{Space, TabInfo};
use gtk::glib::Propagation;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Weak;
use webkit2gtk::{WebView, WebViewExt};

pub const WIDTH: i32 = 244;
const PINS_PER_ROW: usize = 4;
const RIGHT_BUTTON: u32 = 3;
const MIDDLE_BUTTON: u32 = 2;

pub struct Sidebar {
    pub widget: gtk::EventBox,
    pub controls: Controls,
    pub compact: gtk::Button,
    back: gtk::Button,
    forward: gtk::Button,
    reload: gtk::Button,
    pub address: gtk::Button,
    place: gtk::Label,
    star: gtk::Button,
    pins: gtk::Box,
    space: gtk::Button,
    space_name: gtk::Label,
    tabs: gtk::Box,
    new_tab: gtk::Button,
    devices: Vec<(Device, gtk::Button)>,
    turn: gtk::Button,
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
        let space_name = filling_label("");
        let space = gtk::Button::new();
        space.add(&space_name);
        let new_tab = gtk::Button::new();
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let plus = gtk::Image::from_icon_name(Some("list-add-symbolic"), gtk::IconSize::Button);
        line.pack_start(&plus, false, false, 0);
        line.pack_start(&filling_label("New tab"), true, true, 0);
        new_tab.add(&line);
        let device = |(device, icon, name)| (device, icon_button(icon, name));
        let devices = [
            (Device::Desktop, "computer-symbolic", "Desktop format"),
            (Device::Tablet, "tablet-symbolic", "Tablet format"),
            (Device::Phone, "phone-symbolic", "Phone format"),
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
            star: icon_button("non-starred-symbolic", "Bookmark this page"),
            pins: gtk::Box::new(gtk::Orientation::Vertical, 6),
            space,
            space_name,
            tabs: gtk::Box::new(gtk::Orientation::Vertical, 2),
            new_tab,
            devices: devices.into_iter().map(device).collect(),
            turn: icon_button("object-rotate-right-symbolic", "Turn on its side"),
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

        let list = gtk::Box::new(gtk::Orientation::Vertical, 2);
        list.pack_start(&self.tabs, false, false, 0);
        self.new_tab.style_context().add_class("new-tab");
        list.pack_start(&self.new_tab, false, false, 0);
        let scroller = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scroller.add(&list);
        self.space.style_context().add_class("space");

        let bottom = row(2, "tools");
        for (_, button) in &self.devices {
            bottom.pack_start(button, false, false, 0);
        }
        bottom.pack_start(&self.turn, false, false, 0);
        bottom.pack_end(&self.settings, false, false, 0);
        self.turn.set_no_show_all(true);
        self.spaces.style_context().add_class("spaces");

        for part in [
            top.upcast_ref::<gtk::Widget>(),
            address.upcast_ref(),
            self.pins.upcast_ref(),
        ] {
            column.pack_start(part, false, false, 0);
        }
        column.pack_start(&self.space, false, false, 0);
        column.pack_start(&scroller, true, true, 0);
        column.pack_start(&self.spaces, false, false, 0);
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
            let loading = browser.current().is_some_and(|page| page.view.is_loading());
            browser.go(if loading { "stop" } else { "reload" });
        });
        on(&self.address, |browser| {
            browser.shell.ask_address(browser, false)
        });
        on(&self.star, Browser::toggle_bookmark);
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
        for (device, button) in &self.devices {
            let (device, owner) = (*device, browser.clone());
            button.connect_clicked(move |_| {
                if let Some(browser) = owner.upgrade() {
                    browser.show_as(Format {
                        device,
                        ..browser.format()
                    });
                }
            });
        }
        let owner = browser.clone();
        self.space.connect_clicked(move |button| {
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
        self.show_loading(page.as_ref().is_some_and(|page| page.view.is_loading()));
        self.show_address(browser, person);
        self.show_format(browser.format(), person);
        self.space.set_sensitive(person);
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
        let address = browser
            .current()
            .map(|page| page.address())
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

    fn show_format(&self, format: Format, person: bool) {
        for (device, button) in &self.devices {
            set_class(button, "chosen", *device == format.device);
            button.set_sensitive(person);
        }
        self.turn.set_visible(format.device.is_touch());
        self.turn.set_sensitive(person);
    }

    fn show_pins(&self, browser: &Browser, pinned: &[TabInfo], person: bool) {
        clear(&self.pins);
        for some in pinned.chunks(PINS_PER_ROW) {
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            line.set_homogeneous(true);
            for tab in some {
                let button = gtk::Button::new();
                button.add(&tab_icon(tab, 18));
                button.style_context().add_class("pin");
                mark_state(&button, tab);
                call(&button, title(tab));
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
        self.space_name
            .set_text(name.map_or("", |space| &space.name));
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
    let state = if tab.asleep { " (asleep)" } else { "" };
    select.set_tooltip_text(Some(&format!("{title}{state}")));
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

/// Click shows the tab, middle click closes it, right click opens its menu.
fn connect_tab(button: &gtk::Button, browser: &Browser, tab: &TabInfo) {
    let (owner, id) = (browser.weak(), tab.id);
    button.connect_clicked(move |_| {
        if let Some(browser) = owner.upgrade() {
            browser.show_tab(id);
        }
    });
    let (owner, tab) = (browser.weak(), tab.clone());
    button.connect_button_press_event(move |button, event| {
        match (owner.upgrade(), event.button()) {
            (Some(browser), MIDDLE_BUTTON) => browser.remove_tab(tab.id),
            (Some(browser), RIGHT_BUTTON) => tab_menu(&browser, &tab, button),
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

fn show_menu(menu: &gtk::Menu, at: &impl IsA<gtk::Widget>) {
    menu.set_attach_widget(Some(at));
    // Nothing in these menus can be checked.
    menu.set_reserve_toggle_size(false);
    menu.show_all();
    menu.popup_at_pointer(gtk::current_event().as_ref());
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
    add_item(&menu, browser, "Close", move |b| b.remove_tab(id));
    show_menu(&menu, at);
}

fn space_menu(browser: &Browser, at: &gtk::Button) {
    let (menu, current) = (gtk::Menu::new(), browser.current_space());
    add_item(&menu, browser, "New space...", |browser| {
        if let Some(name) = browser.shell.ask_text("Name of the new space", "") {
            browser.tell(browser.open_space(&name));
        }
    });
    add_item(&menu, browser, "Rename...", move |browser| {
        let spaces = browser.spaces();
        let name = spaces.iter().find(|space| space.id == current);
        let old = name.map_or("", |space| &space.name);
        if let Some(name) = browser.shell.ask_text("Name of this space", old) {
            browser.tell(browser.rename_space(current, &name));
        }
    });
    if browser.spaces().len() > 1 {
        add_item(&menu, browser, "Remove, and keep its tabs", move |b| {
            b.tell(b.remove_space(current));
        });
    }
    show_menu(&menu, at);
}
