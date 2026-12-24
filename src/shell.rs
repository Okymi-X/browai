//! The browser window for the person. A hidden browser keeps its pages offscreen and
//! borrows this window only while the person has to do something.

mod brand;
pub mod cursor;
mod findbar;
mod offstage;
mod palette;
mod shortcuts;
mod sidebar;
mod widgets;

use crate::browser::Browser;
use brand::Welcome;
use cursor::Cursor;
use findbar::FindBar;
use gtk::cairo;
use gtk::gdk::{self, RGBA};
use gtk::glib::{self, Propagation};
use gtk::prelude::*;
use offstage::Offstage;
use palette::Palette;
use sidebar::Sidebar;
use std::cell::Cell;
use std::rc::{Rc, Weak};
use webkit2gtk::{PrintOperation, PrintOperationExt, WebView, WebViewExt};
use widgets::{color, row, set_class, short_label};

const STYLE: &str = include_str!("shell.css");
/// The colours of the logo and what follows from them; docs/DESIGN.md has the rules.
const LIGHT: &str = "@define-color surface #e9eaf0; @define-color raised #ffffff; @define-color ink #191a23;
  @define-color quiet #535a66; @define-color line #c5c8d4; @define-color ai #5b2df5; @define-color on_ai #ffffff;";
/// The violet is a little lighter here, to stand out from the ink around it.
const DARK: &str = "@define-color surface #191a23; @define-color raised #2f313d; @define-color ink #f1f1f6;
  @define-color quiet #a9aebb; @define-color line #434655; @define-color ai #6c45ff; @define-color on_ai #ffffff;";
/// Space around the pages, and between the two pages of a split view.
const GAP: i32 = 8;
const CORNER: i32 = 9;
/// How far from the edge the pointer brings the hidden sidebar back.
const EDGE: i32 = 6;
const SLIDE_MS: u32 = 150;

pub struct Shell {
    /// Holds the pages of all awake tabs; only the active one is visible and kept busy.
    pages: gtk::Stack,
    /// Holds the second page of a split view.
    aside: gtk::Box,
    /// The frames around those two, and the row they stand in.
    frames: [gtk::Overlay; 2],
    area: gtk::Box,
    pub hidden: bool,
    /// Where a hidden browser draws its pages.
    offscreen: Option<Offstage>,
    window: gtk::Window,
    /// Where the pages are inside the window.
    card: gtk::Overlay,
    surface: gtk::Box,
    content: gtk::Box,
    dock: gtk::Box,
    drawer: gtk::Revealer,
    edge: gtk::EventBox,
    sidebar: Sidebar,
    rail: Rail,
    palette: Rc<Palette>,
    findbar: Rc<FindBar>,
    pub(crate) cursor: Rc<Cursor>,
    /// The logo over a page that shows nothing yet.
    welcome: Welcome,
    compact: Cell<bool>,
    initial: (i32, i32),
    /// The page size, when it does not follow the window.
    fixed: Cell<Option<(i32, i32)>>,
}

/// Says who is driving and lets the person change it.
struct Rail {
    row: gtk::Box,
    who: gtk::Label,
    status: gtk::Label,
    switch: gtk::Button,
    /// Answer a question the AI left open when the person took over.
    yes: gtk::Button,
    no: gtk::Button,
}

impl Shell {
    /// Renders without appearing on the desktop.
    pub fn hidden(size: (i32, i32)) -> Self {
        let shell = Self::build(size, true);
        if let Some(offscreen) = &shell.offscreen {
            offscreen.add(&shell.area);
            offscreen.show_all();
        }
        shell.fit();
        shell
    }

    pub fn window(size: (i32, i32)) -> Self {
        let shell = Self::build(size, false);
        shell.card.add(&shell.area);
        shell
    }

    fn build((width, height): (i32, i32), hidden: bool) -> Self {
        use_page_pixels();
        load_style();
        let window = gtk::Window::new(gtk::WindowType::Toplevel);
        window.set_title("Browai");
        window.set_icon_name(Some("browai"));
        window.set_default_size(width, height);
        window.style_context().add_class("browai");
        let (pages, aside) = (
            gtk::Stack::new(),
            gtk::Box::new(gtk::Orientation::Horizontal, 0),
        );
        let frames = [framed(&pages), framed(&aside)];
        let area = gtk::Box::new(gtk::Orientation::Horizontal, GAP);
        area.set_homogeneous(true);
        for frame in &frames {
            area.pack_start(frame, true, true, 0);
        }
        area.show_all();
        frames[1].hide();
        frames[1].set_no_show_all(true);
        let shell = Self {
            pages,
            aside,
            frames,
            area,
            hidden,
            offscreen: hidden.then(Offstage::new),
            window,
            card: gtk::Overlay::new(),
            surface: row(0, "frame"),
            content: gtk::Box::new(gtk::Orientation::Vertical, 0),
            dock: gtk::Box::new(gtk::Orientation::Horizontal, 0),
            drawer: gtk::Revealer::new(),
            edge: gtk::EventBox::new(),
            sidebar: Sidebar::new(),
            rail: Rail::new(),
            palette: Palette::new(),
            findbar: FindBar::new(),
            cursor: Cursor::new(),
            welcome: Welcome::new(),
            compact: Cell::default(),
            initial: (width, height),
            fixed: Cell::default(),
        };
        shell.lay_out();
        shell
    }

    fn lay_out(&self) {
        self.dock.add(&self.sidebar.widget);
        self.content.set_border_width(GAP as u32);
        self.content.pack_start(&self.rail.row, false, false, 0);
        self.content.pack_start(&self.card, true, true, 0);
        self.card.add_overlay(&self.welcome.widget);
        self.card
            .set_overlay_pass_through(&self.welcome.widget, true);
        self.card.add_overlay(&self.cursor.widget);
        self.card
            .set_overlay_pass_through(&self.cursor.widget, true);
        self.card.add_overlay(&self.findbar.widget);
        self.surface.pack_start(&self.dock, false, false, 0);
        self.surface.pack_start(&self.content, true, true, 0);

        self.drawer
            .set_transition_type(gtk::RevealerTransitionType::SlideRight);
        self.drawer.set_transition_duration(SLIDE_MS);
        self.drawer.set_halign(gtk::Align::Start);
        self.drawer.set_border_width(GAP as u32 / 2);
        self.edge.set_halign(gtk::Align::Start);
        self.edge.set_size_request(EDGE, -1);
        self.edge.set_visible_window(false);

        let layers = gtk::Overlay::new();
        layers.add(&self.surface);
        for layer in [
            self.edge.upcast_ref::<gtk::Widget>(),
            self.drawer.upcast_ref(),
        ] {
            layers.add_overlay(layer);
        }
        layers.add_overlay(&self.palette.widget);
        self.window.add(&layers);
        layers.show_all();
        self.edge.hide();
        self.drawer.hide();
    }

    /// Whether the pages are in the window and not offscreen.
    fn is_shown(&self) -> bool {
        self.area.parent().as_ref() == Some(self.card.upcast_ref())
    }

    pub(crate) fn add(&self, view: &WebView) {
        self.pages.add(view);
    }

    pub(crate) fn remove(&self, view: &WebView) {
        if let Some(holder) = holder(view) {
            holder.remove(view);
        }
    }

    /// Shows one page, or two next to each other. Pages move without reloading.
    pub(crate) fn arrange(&self, left: &WebView, right: Option<&WebView>) {
        for old in self.aside.children() {
            if right.is_none_or(|view| *view.upcast_ref::<gtk::Widget>() != old) {
                move_to(&old, self.pages.upcast_ref());
            }
        }
        move_to(left.upcast_ref(), self.pages.upcast_ref());
        self.pages.set_visible_child(left);
        if let Some(right) = right {
            move_to(right.upcast_ref(), self.aside.upcast_ref());
            self.aside
                .set_child_packing(right, true, true, 0, gtk::PackType::Start);
        }
        self.frames[1].set_visible(right.is_some());
        self.fit();
    }

    /// Fixes the page size, for example to a phone's, or lets it follow the window.
    pub fn set_page_size(&self, size: Option<(i32, i32)>) {
        self.fixed.set(size);
        self.fit();
    }

    /// Applies the page size to the page or pages on screen.
    fn fit(&self) {
        let (align, width, below) = if self.is_shown() {
            self.area.set_size_request(-1, -1);
            let room = self.area.allocated_height();
            match self.fixed.get() {
                // The window may be lower than the device; then the page is as well.
                Some((width, height)) => (gtk::Align::Center, width, (room - height).max(0)),
                None => (gtk::Align::Fill, -1, 0),
            }
        } else {
            self.fit_offscreen();
            (gtk::Align::Fill, -1, 0)
        };
        for frame in &self.frames {
            frame.set_halign(align);
            frame.set_size_request(width, -1);
            frame.set_margin_bottom(below);
        }
    }

    fn fit_offscreen(&self) {
        let pages = if self.frames[1].is_visible() { 2 } else { 1 };
        let (width, height) = self.fixed.get().map_or(self.initial, |(width, height)| {
            (width * pages + GAP * (pages - 1), height)
        });
        self.area.set_size_request(width, height);
    }

    /// Fits the pages again when the window changes its height.
    fn follow_window(&self, browser: &Weak<Browser>) {
        let (known, owner) = (Cell::new(0), browser.clone());
        self.area.connect_size_allocate(move |_, area| {
            if known.replace(area.height()) == area.height() {
                return;
            }
            let owner = owner.clone();
            // Sizes must not change while they are being handed out.
            glib::idle_add_local_once(move || {
                if let Some(browser) = owner.upgrade() {
                    browser.shell.fit();
                }
            });
        });
    }

    /// Brings the window up if the person closed it.
    pub fn show(&self) {
        if !self.hidden && !self.window.is_visible() {
            self.window.show();
        }
    }

    /// Moves the pages of a hidden browser into the window while the person drives.
    pub(crate) fn lend(&self, to_person: bool) {
        let Some(offscreen) = &self.offscreen else {
            return;
        };
        if to_person == self.is_shown() {
            return;
        }
        if to_person {
            move_to(self.area.upcast_ref(), self.card.upcast_ref());
            // The size the pages had offscreen would make the window too large.
            self.fit();
            self.window.show();
        } else {
            move_to(self.area.upcast_ref(), offscreen.upcast_ref());
            self.fit();
            self.window.hide();
        }
    }

    /// Asks for the person's attention, also when the desktop keeps other windows in front.
    pub fn raise(&self) {
        self.window.set_urgency_hint(true);
        self.window.present();
    }

    pub fn is_active(&self) -> bool {
        self.window.is_active()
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
        let owner = Rc::downgrade(browser);
        self.follow_window(&owner);
        self.sidebar.connect(&owner);
        self.rail.connect(&owner);
        self.palette.connect(&owner);
        self.findbar.connect(&owner);
        self.connect_drawer();
        shortcuts::connect(&self.window, &owner);
    }

    /// In compact mode the sidebar comes back while the pointer is at the edge or on it.
    fn connect_drawer(&self) {
        let drawer = self.drawer.clone();
        self.edge.connect_enter_notify_event(move |_, _| {
            drawer.show();
            drawer.set_reveal_child(true);
            Propagation::Proceed
        });
        let drawer = self.drawer.clone();
        self.sidebar
            .widget
            .connect_leave_notify_event(move |_, event| {
                let left = event.detail() != gdk::NotifyType::Inferior
                    && event.mode() == gdk::CrossingMode::Normal;
                if left {
                    drawer.set_reveal_child(false);
                }
                Propagation::Proceed
            });
    }

    pub(crate) fn update(&self, browser: &Browser) {
        let person = browser.person_in_control();
        let is_driven = browser.has_ai() && !person;
        set_class(&self.surface, "ai", is_driven);
        self.cursor.widget.set_visible(is_driven);
        let is_empty = browser
            .current()
            .is_some_and(|page| page.address().is_empty() && !page.view.is_loading());
        self.welcome.update(is_empty, is_driven);
        self.rail.update(browser);
        self.sidebar.update(browser);
        if !person {
            self.palette.close();
        }
    }

    pub(crate) fn toggle_compact(&self) {
        let compact = !self.compact.replace(!self.compact.get());
        let goal: &gtk::Container = if compact {
            self.drawer.upcast_ref()
        } else {
            self.dock.upcast_ref()
        };
        self.drawer.set_reveal_child(false);
        move_to(self.sidebar.widget.upcast_ref(), goal);
        set_class(&self.drawer, "drawer", compact);
        self.drawer.set_visible(compact);
        self.edge.set_visible(compact);
    }

    /// A page in full screen gets the whole window; the rail stays while an AI is there.
    pub(crate) fn fill_screen(&self, full: bool) {
        self.dock.set_visible(!full && !self.compact.get());
        self.content
            .set_border_width(if full { 0 } else { GAP as u32 });
    }

    pub(crate) fn ask_address(&self, browser: &Browser, in_new_tab: bool) {
        self.palette.open(browser, in_new_tab);
    }

    pub(crate) fn find(&self) {
        self.findbar.open();
    }

    pub(crate) fn print(&self, browser: &Browser) {
        if let Some(page) = browser.current() {
            PrintOperation::new(&page.view).run_dialog(Some(&self.window));
        }
    }

    /// Asks the person for a line of text.
    pub(crate) fn ask_text(&self, question: &str, value: &str) -> Option<String> {
        let dialog = gtk::Dialog::with_buttons(
            Some("Browai"),
            Some(&self.window),
            gtk::DialogFlags::MODAL,
            &[
                ("Cancel", gtk::ResponseType::Cancel),
                ("OK", gtk::ResponseType::Ok),
            ],
        );
        dialog.set_default_response(gtk::ResponseType::Ok);
        let entry = gtk::Entry::new();
        entry.set_text(value);
        entry.set_activates_default(true);
        let content = dialog.content_area();
        content.set_border_width(12);
        content.set_spacing(8);
        content.add(&short_label(question));
        content.add(&entry);
        content.show_all();
        let accepted = dialog.run() == gtk::ResponseType::Ok;
        let text = entry.text().to_string();
        dialog.close();
        accepted.then_some(text)
    }
}

impl Rail {
    fn new() -> Self {
        let rail = Self {
            row: row(10, "rail"),
            who: gtk::Label::new(None),
            status: short_label(""),
            switch: gtk::Button::with_label(""),
            yes: gtk::Button::with_label("OK"),
            no: gtk::Button::with_label("Cancel"),
        };
        rail.who.style_context().add_class("who");
        rail.row.pack_start(&rail.who, false, false, 0);
        rail.row.pack_start(&rail.status, true, true, 0);
        rail.row.pack_end(&rail.switch, false, false, 0);
        for answer in [&rail.no, &rail.yes] {
            answer.set_no_show_all(true);
            rail.row.pack_end(answer, false, false, 0);
        }
        rail
    }

    fn connect(&self, browser: &Weak<Browser>) {
        for (button, accept) in [(&self.yes, true), (&self.no, false)] {
            let owner = browser.clone();
            button.connect_clicked(move |_| {
                if let Some(browser) = owner.upgrade() {
                    browser.answer_for_person(accept);
                }
            });
        }
        let owner = browser.clone();
        self.switch.connect_clicked(move |_| {
            if let Some(browser) = owner.upgrade() {
                let person = !browser.person_in_control();
                browser.hand_over(person, if person { "You took over." } else { "" });
            }
        });
    }

    fn update(&self, browser: &Browser) {
        let person = browser.person_in_control();
        let has_status = !browser.status().is_empty();
        self.row.set_visible(browser.has_ai() || has_status);
        self.who.set_visible(browser.has_ai());
        self.switch.set_visible(browser.has_ai());
        let (who, action) = if person {
            ("You are driving", "Give back to AI")
        } else {
            ("AI is driving", "Take over")
        };
        self.who.set_text(who);
        self.switch.set_label(action);
        let question = browser
            .current()
            .and_then(|page| page.prompt())
            .filter(|_| person);
        let plain = question.as_ref().is_some_and(|q| q.takes_plain_yes());
        self.yes.set_visible(plain);
        self.no.set_visible(question.is_some());
        self.status.set_text(&match question {
            Some(prompt) => format!("Still open: {}", prompt.question()),
            None => browser.status(),
        });
    }
}

/// Puts a page into a frame with round corners. The engine always draws rectangles, so
/// the corners are painted over with the colour of the surface.
fn framed(page: &impl IsA<gtk::Widget>) -> gtk::Overlay {
    let frame = gtk::Overlay::new();
    page.style_context().add_class("page");
    frame.add(page);
    for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
        let corner = gtk::DrawingArea::new();
        let align = |end| {
            if end == 1 {
                gtk::Align::End
            } else {
                gtk::Align::Start
            }
        };
        corner.set_halign(align(x));
        corner.set_valign(align(y));
        corner.set_size_request(CORNER, CORNER);
        corner.connect_draw(move |corner, context| {
            // Nothing to be done about a failed drawing but to leave the corner square.
            let _ = paint_corner(corner, context, (f64::from(x), f64::from(y)));
            Propagation::Proceed
        });
        frame.add_overlay(&corner);
        frame.set_overlay_pass_through(&corner, true);
    }
    frame
}

fn paint_corner(
    corner: &gtk::DrawingArea,
    context: &cairo::Context,
    (x, y): (f64, f64),
) -> Result<(), cairo::Error> {
    let size = f64::from(CORNER);
    let color = surface_color(corner);
    context.set_source_rgba(color.red(), color.green(), color.blue(), color.alpha());
    context.set_fill_rule(cairo::FillRule::EvenOdd);
    context.rectangle(0.0, 0.0, size, size);
    let center = (size * (1.0 - x), size * (1.0 - y));
    context.new_sub_path();
    context.arc(center.0, center.1, size, 0.0, std::f64::consts::TAU);
    context.clip();
    context.paint()
}

/// The colour of the surface the page lies on right now.
fn surface_color(widget: &impl IsA<gtk::Widget>) -> RGBA {
    let mut around = widget.parent();
    while let Some(parent) = around {
        if parent.style_context().has_class("frame") {
            let driven = parent.style_context().has_class("ai");
            let name = if driven { "ai" } else { "surface" };
            return color(&parent, name);
        }
        around = parent.parent();
    }
    RGBA::WHITE
}

fn holder(widget: &impl IsA<gtk::Widget>) -> Option<gtk::Container> {
    widget.parent()?.downcast().ok()
}

fn move_to(widget: &gtk::Widget, goal: &gtk::Container) {
    let from = holder(widget);
    if from.as_ref() == Some(goal) {
        return;
    }
    if let Some(from) = from {
        from.remove(widget);
    }
    goal.add(widget);
}

/// WebKitGTK enlarges pages by the desktop font resolution. Without this, positions on
/// the page and in the window differ and clicks miss.
fn use_page_pixels() {
    const DPI: i32 = 96 * 1024;
    if let Some(settings) = gtk::Settings::default() {
        settings.set_gtk_xft_dpi(DPI);
    }
}

/// Follows the desktop's light or dark appearance, also when it changes.
fn load_style() {
    let (Some(screen), Some(settings)) = (gdk::Screen::default(), gtk::Settings::default()) else {
        return;
    };
    let provider = gtk::CssProvider::new();
    gtk::StyleContext::add_provider_for_screen(
        &screen,
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    let load = move |settings: &gtk::Settings| {
        let theme = settings.gtk_theme_name().unwrap_or_default().to_lowercase();
        let dark = settings.is_gtk_application_prefer_dark_theme() || theme.contains("dark");
        let colors = if dark { DARK } else { LIGHT };
        if let Err(error) = provider.load_from_data(format!("{colors}\n{STYLE}").as_bytes()) {
            eprintln!("browai: the window style is broken: {error}");
        }
    };
    load(&settings);
    settings.connect_gtk_application_prefer_dark_theme_notify(load);
}
