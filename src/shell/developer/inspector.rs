//! The engine's web inspector in the look of the browser: below the page, or in a window of
//! its own.

use crate::browser::Browser;
use crate::engine::raw;
use crate::engine::web::{WebInspector, WebInspectorExt, WebView, WebViewBase, WebViewExt};
use crate::page::shown_address;
use crate::shell::DARK;
use crate::shell::LIGHT;
use crate::shell::widgets::{self, call, floating, icon_button, row, short_label};
use crate::shell::window::frame::{self, Controls};
use crate::shell::window::grip::{Grip, Pull};
use anyhow::{Context as _, Result, anyhow};
use gtk::gio;
use gtk::glib::{self, Propagation};
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

const SIZE: (i32, i32) = (1080, 680);
const EDGE: u32 = 8;
/// Lower than this, an inspector shows nothing useful.
const LOWEST: i32 = 200;
/// What stays for the page and the bars around it.
const PAGE_LEFT: i32 = 240;
/// The style sheet inside the engine, which its inspector reads.
const ENGINE_STYLE: &str = "/org/webkit/inspector/UserInterface/Main.css";
/// Makes GLib read a file in place of something built into a library.
const REPLACEMENTS: &str = "G_RESOURCE_OVERLAYS";
/// What GLib prints in every process that follows the variable.
pub const NOTICE: &str = "Adding GResources overlay";
const STYLE: &str = include_str!("inspector.css");

/// Gives the engine's processes a style sheet for the inspector. Has to run before GTK
/// starts. Without it the inspector works and looks as the engine made it.
pub fn dress() {
    // Someone who is working on the engine or on this style sheet has their own.
    if std::env::var_os(REPLACEMENTS).is_some() {
        return;
    }
    match write_style() {
        Ok(file) => raw::tell_engine(REPLACEMENTS, &format!("{ENGINE_STYLE}={file}")),
        Err(error) => eprintln!("browai: the inspector keeps the look of the engine: {error:#}"),
    }
}

/// What the engine brings along, which `inspector.css` is written for.
pub fn original_style() -> Result<glib::Bytes> {
    gio::resources_lookup_data(ENGINE_STYLE, gio::ResourceLookupFlags::NONE)
        .context("the engine has no style sheet for its inspector")
}

/// Writes it to the folder of the session, which only the person can enter and which is
/// empty again after signing out.
fn write_style() -> Result<String> {
    let file = glib::user_runtime_dir().join("browai-inspector.css");
    let original = original_style()?;
    let sheet = format!(
        "{}\n:root {{ {} }}\n@media (prefers-color-scheme: dark) {{ :root {{ {} }} }}\n{STYLE}",
        String::from_utf8_lossy(&original),
        variables(LIGHT),
        variables(DARK),
    );
    // Whole or not at all: another browser may be reading it.
    glib::file_set_contents(&file, sheet.as_bytes())?;
    let name = file.into_os_string().into_string();
    name.map_err(|_| anyhow!("the folder of the session has an unreadable name"))
}

/// The colours of the window in the words of a web page.
fn variables(colors: &str) -> String {
    colors
        .split("@define-color")
        .filter_map(|color| color.trim().trim_end_matches(';').split_once(' '))
        .map(|(name, value)| format!("--browai-{name}: {value};"))
        .collect()
}

/// The inspectors that are open. One belongs to one page and is seen while that page is in
/// front: below it, or in a window of its own if the person wants that.
pub struct Inspectors {
    pub widget: gtk::Box,
    grip: Rc<Grip>,
    /// Has the height. The inspectors lie over it, because they ask for that of their content.
    room: gtk::Overlay,
    stack: gtk::Stack,
    open: RefCell<Vec<Rc<Open>>>,
    /// The height the person gave it.
    height: Cell<Option<i32>>,
    browser: RefCell<Weak<Browser>>,
}

struct Open {
    page: glib::WeakRef<WebView>,
    inspector: glib::WeakRef<WebInspector>,
    tools: WebViewBase,
    /// The tools and, over their upper right corner, the buttons for them.
    body: gtk::Overlay,
    /// Moves it out of the window and back.
    place: gtk::Button,
    close: gtk::Button,
    window: RefCell<Option<gtk::Window>>,
}

impl Inspectors {
    pub fn new() -> Rc<Self> {
        let hint = "Pull to change the height of the inspector";
        let inspectors = Self {
            widget: gtk::Box::new(gtk::Orientation::Vertical, 0),
            grip: Grip::new(Pull::UpAndDown, hint),
            room: gtk::Overlay::new(),
            stack: gtk::Stack::new(),
            open: RefCell::default(),
            height: Cell::default(),
            browser: RefCell::default(),
        };
        let widget = &inspectors.widget;
        widget.pack_start(&inspectors.grip.widget, false, false, 0);
        inspectors.room.add(&row(0, "room"));
        inspectors.room.add_overlay(&inspectors.stack);
        widget.pack_start(&inspectors.room, true, true, 0);
        widget.show_all();
        widget.hide();
        widget.set_no_show_all(true);
        Rc::new(inspectors)
    }

    pub fn connect(self: &Rc<Self>, browser: &Weak<Browser>) {
        self.browser.replace(browser.clone());
        let (owner, changed) = (Rc::downgrade(self), Rc::downgrade(self));
        self.grip.connect(
            move || Some(owner.upgrade()?.room.allocated_height()),
            move |height, pulled| {
                if let Some(inspectors) = changed.upgrade() {
                    inspectors.height.set(Some(height - pulled));
                    inspectors.fit();
                }
            },
        );
    }

    /// Answers the engine when it asks where the inspector of this page belongs.
    pub fn serve(self: &Rc<Self>, page: &WebView) {
        let Some(inspector) = page.inspector() else {
            return;
        };
        let (owner, view) = (Rc::downgrade(self), page.downgrade());
        let show = Rc::new(move |inspector: &WebInspector| {
            let found = owner.upgrade().zip(view.upgrade());
            // `true` means that the application has taken care of it.
            found.is_some_and(|(inspectors, page)| inspectors.show(&page, inspector))
        });
        let shows = show.clone();
        inspector.connect_attach(move |inspector| shows(inspector));
        inspector.connect_open_window(move |inspector| show(inspector));
        inspector.connect_detach(|_| true);
        let (owner, view) = (Rc::downgrade(self), page.downgrade());
        inspector.connect_bring_to_front(move |_| {
            let found = owner.upgrade().zip(view.upgrade());
            if let Some((inspectors, page)) = found
                && let Some(open) = inspectors.of(&page)
                && let Some(window) = &*open.window.borrow()
            {
                window.present();
            }
            true
        });
        let (owner, view) = (Rc::downgrade(self), page.downgrade());
        inspector.connect_closed(move |_| {
            if let Some(inspectors) = owner.upgrade() {
                inspectors.forget(|open| open.page.upgrade() == view.upgrade());
                inspectors.changed();
            }
        });
    }

    /// Opens the inspector of a page, or closes it if it is open below the page.
    pub fn toggle(&self, page: &WebView) {
        let Some(inspector) = page.inspector() else {
            return;
        };
        match self.of(page) {
            Some(open) if open.window.borrow().is_none() => inspector.close(),
            _ => inspector.show(),
        }
    }

    pub fn is_open(&self, page: &WebView) -> bool {
        self.of(page).is_some()
    }

    fn of(&self, page: &WebView) -> Option<Rc<Open>> {
        let open = self.open.borrow();
        open.iter()
            .find(|open| open.page.upgrade().as_ref() == Some(page))
            .cloned()
    }

    fn show(self: &Rc<Self>, page: &WebView, inspector: &WebInspector) -> bool {
        if self.of(page).is_some() {
            return true;
        }
        let Some(tools) = inspector.web_view() else {
            return false;
        };
        let open = Rc::new(Open {
            page: page.downgrade(),
            inspector: inspector.downgrade(),
            tools,
            body: gtk::Overlay::new(),
            place: icon_button("view-restore-symbolic", ""),
            close: icon_button("window-close-symbolic", "Close the inspector (F12)"),
            window: RefCell::default(),
        });
        open.lay_out();
        let (owner, moved) = (Rc::downgrade(self), Rc::downgrade(&open));
        open.place.connect_clicked(move |_| {
            if let (Some(inspectors), Some(open)) = (owner.upgrade(), moved.upgrade()) {
                let is_apart = open.window.borrow().is_none();
                if let Some(browser) = inspectors.browser.borrow().upgrade() {
                    browser
                        .options
                        .prefer(|chosen| chosen.inspector_apart = is_apart);
                }
                inspectors.put(&open, is_apart);
            }
        });
        self.open.borrow_mut().push(open.clone());
        let browser = self.browser.borrow().upgrade();
        self.put(&open, browser.is_some_and(|b| b.options.inspector_apart()));
        true
    }

    /// Puts an inspector below its page or into a window.
    fn put(&self, open: &Open, is_apart: bool) {
        open.leave();
        if is_apart {
            open.enter_window();
        } else {
            self.stack.add(&open.body);
        }
        open.name(is_apart);
        self.changed();
    }

    fn forget(&self, is_gone: impl Fn(&Open) -> bool) {
        let mut open = self.open.borrow_mut();
        let gone: Vec<_> = open.extract_if(.., |open| is_gone(open)).collect();
        drop(open);
        for open in gone {
            open.leave();
            // The engine may not be done with the tools when what is around them goes.
            open.body.remove(&open.tools);
        }
    }

    fn changed(&self) {
        if let Some(browser) = self.browser.borrow().upgrade() {
            browser.refresh();
        }
    }

    /// Shows the inspector of the page in front, if there is room for one.
    pub fn update(&self, browser: &Browser, has_room: bool) {
        self.forget(|open| open.page.upgrade().is_none());
        let front = browser.current().and_then(|page| self.of(&page.view));
        let below = front.filter(|open| has_room && open.window.borrow().is_none());
        self.widget.set_visible(below.is_some());
        if let Some(open) = below {
            self.stack.set_visible_child(&open.body);
            self.fit();
        }
        // While the AI drives, nobody else changes the page.
        for open in self.open.borrow().iter() {
            open.body.set_sensitive(browser.person_in_control());
        }
    }

    /// Leaves room for the page, also when the window becomes lower.
    pub fn fit(&self) {
        let Some(browser) = self.browser.borrow().upgrade() else {
            return;
        };
        let window = browser.shell.window_size().1;
        let wanted = self.height.get().unwrap_or(window * 9 / 20);
        let height = wanted.min(window - PAGE_LEFT).max(LOWEST);
        self.room.set_size_request(-1, height);
    }
}

impl Open {
    fn lay_out(&self) {
        let buttons = row(2, "corner");
        buttons.add(&self.place);
        buttons.add(&self.close);
        let buttons = floating(&buttons);
        buttons.set_halign(gtk::Align::End);
        buttons.set_valign(gtk::Align::Start);
        // In the middle of the row of sections, which leaves this corner free.
        buttons.set_margin_top(4);
        buttons.set_margin_end(4);
        self.body.add(&self.tools);
        self.body.add_overlay(&buttons);
        let owner = self.inspector.clone();
        self.close.connect_clicked(move |_| {
            if let Some(inspector) = owner.upgrade() {
                inspector.close();
            }
        });
        self.body.show_all();
    }

    fn name(&self, is_apart: bool) {
        let (icon, name) = if is_apart {
            ("go-bottom-symbolic", "Back below the page")
        } else {
            ("view-restore-symbolic", "In a window of its own")
        };
        self.place.set_image(Some(&widgets::icon(icon)));
        call(&self.place, name);
        // A window has its own way to be closed.
        self.close.set_visible(!is_apart);
    }

    /// Takes it out of where it is.
    fn leave(&self) {
        if let Some(parent) = self.body.parent().and_downcast::<gtk::Container>() {
            parent.remove(&self.body);
        }
        if let Some(window) = self.window.take() {
            raw::destroy(window);
        }
    }

    fn enter_window(&self) {
        let window = gtk::Window::new(gtk::WindowType::Toplevel);
        let address = self.page.upgrade().map(|page| shown_address(&page));
        let address = address.unwrap_or_default();
        window.set_title(&format!("Inspector - {address}"));
        window.set_icon_name(Some("browai"));
        window.set_default_size(SIZE.0, SIZE.1);
        window.style_context().add_class("browai");
        frame::dress(&window);
        let moving = frame::move_by_empty_parts(&window);

        let (top, controls) = (row(8, "inspector"), Controls::new());
        controls.connect(&window, |problem| eprintln!("browai: {problem}"));
        let (name, page) = (short_label("Inspector"), short_label(&address));
        name.style_context().add_class("space");
        page.style_context().add_class("quiet");
        top.pack_start(&controls.widget, false, false, 0);
        top.pack_start(&name, false, false, 0);
        top.pack_start(&page, false, true, 0);
        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.set_border_width(EDGE);
        content.pack_start(&top, false, false, 0);
        content.pack_start(&self.body, true, true, 0);
        window.add(&content);

        let owner = self.inspector.clone();
        window.connect_delete_event(move |_, _| {
            // The gestures live as long as the window does.
            let _ = &moving;
            // What follows from this also takes the window away.
            if let Some(inspector) = owner.upgrade() {
                inspector.close();
            }
            Propagation::Stop
        });
        window.show_all();
        window.present();
        self.window.replace(Some(window));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_of_the_window_become_variables() {
        let made = variables("@define-color surface #e9eaf0;\n  @define-color on_ai #ffffff;");
        assert_eq!(made, "--browai-surface: #e9eaf0;--browai-on_ai: #ffffff;");
    }
}
