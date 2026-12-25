//! The browser window for the person. A hidden browser keeps its pages offscreen and
//! borrows this window only while the person has to do something.

mod cards;
pub mod developer;
pub mod driving;
mod sidebar;
pub mod size;
mod widgets;
mod window;

use crate::browser::Browser;
use crate::engine::web::scale;
use crate::engine::web::{self, PrintOperation, PrintOperationExt, WebView, WebViewExt};
use crate::format::PageSize;
use crate::page::Page;
use crate::shell::size::px;
use cards::chooser::Chooser;
use cards::findbar::FindBar;
use cards::palette::Palette;
use cards::question::Question;
use cards::settings::Settings;
use developer::Developer;
use developer::inspector::Inspectors;
use developer::spot::Spot;
use driving::cursor::Cursor;
use driving::rail::Rail;
use gtk::cairo;
use gtk::gdk::{self, ModifierType, RGBA};
use gtk::glib::{self, Propagation};
use gtk::prelude::*;
use sidebar::Sidebar;
use sidebar::drawer::Drawer;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use widgets::brand::{self, Welcome};
use widgets::{color, row, set_class};
use window::grip::{self, Grip, Pull};
use window::offstage::Offstage;
use window::{desktop, focus, frame, shortcuts};

const NAME: &str = "Browai";

const STYLE: &str = include_str!("shell.css");
/// The colours of the logo and what follows from them; docs/DESIGN.md has the rules.
const LIGHT: &str = "@define-color surface #e9eaf0; @define-color raised #ffffff; @define-color ink #191a23;
  @define-color quiet #535a66; @define-color line #c5c8d4; @define-color ai #5b2df5; @define-color on_ai #ffffff;";
/// The violet is a little lighter here, to stand out from the ink around it.
const DARK: &str = "@define-color surface #191a23; @define-color raised #2f313d; @define-color ink #f1f1f6;
  @define-color quiet #a9aebb; @define-color line #434655; @define-color ai #6c45ff; @define-color on_ai #ffffff;";
/// Space around the pages.
const GAP: i32 = 5;
/// The ring around a page, violet while the AI drives it and invisible otherwise, so that
/// the page keeps its size when control changes.
const RING: i32 = 3;
const CORNER: i32 = 9;
/// The least that everything in the window fits into.
const LEAST: (i32, i32) = (420, 360);

pub struct Shell {
    /// Holds the pages of all awake tabs; only the active one is visible and kept busy.
    pages: gtk::Stack,
    /// Holds the second page of a split view.
    aside: gtk::Box,
    /// What is around those two, and the row they stand in.
    frames: [Frame; 2],
    area: gtk::Box,
    pub hidden: bool,
    /// Where a hidden browser draws its pages.
    offscreen: Option<Offstage>,
    window: gtk::Window,
    /// Where the pages are inside the window.
    card: gtk::Overlay,
    surface: gtk::Box,
    content: gtk::Box,
    sidebar: Sidebar,
    pub(crate) drawer: Drawer,
    pub(crate) rail: Rc<Rail>,
    palette: Rc<Palette>,
    settings: Rc<Settings>,
    findbar: Rc<FindBar>,
    developer: Rc<Developer>,
    chooser: Rc<Chooser>,
    pub(crate) inspectors: Rc<Inspectors>,
    grip: Rc<Grip>,
    pub(crate) spot: Rc<Spot>,
    pub(crate) cursor: Rc<Cursor>,

    /// A page fills the screen.
    is_full: Cell<bool>,
    /// The person wants the window to do that.
    is_whole: Cell<bool>,
    initial: (i32, i32),
    /// The page size, when it does not follow the window.
    fixed: Cell<Option<PageSize>>,
    /// Pages higher than the window are cut off instead of shown smaller.
    cuts: Cell<bool>,
    _moving: [gtk::Gesture; 2],
    _outlining: gtk::Gesture,
}

/// A page with its round corners and the ring that says who drives it.
struct Frame {
    /// Holds the ring and what stands beside it.
    cell: gtk::Box,
    ring: gtk::Box,
    page: gtk::Overlay,
    /// The page that is in it.
    shows: RefCell<Weak<Page>>,
    welcome: Welcome,
    question: Rc<Question>,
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

    fn build(size: (i32, i32), hidden: bool) -> Self {
        use_page_pixels();
        let wanted = size::room_for(size);
        let (width, height) = if hidden { wanted } else { on_screen(wanted) };
        load_style();
        let window = gtk::Window::new(gtk::WindowType::Toplevel);
        brand::name_window(&window, NAME);
        window.set_default_size(width, height);
        window.set_position(gtk::WindowPosition::Center);
        desktop::leave_room(&window);
        window.style_context().add_class("browai");
        frame::dress(&window);
        let moving = frame::move_by_empty_parts(&window);
        let outlining = focus::outline_for_keys(&window);
        let (pages, aside) = (
            gtk::Stack::new(),
            gtk::Box::new(gtk::Orientation::Horizontal, 0),
        );
        let frames = [framed(&pages), framed(&aside)];
        let area = gtk::Box::new(gtk::Orientation::Horizontal, px(GAP));
        area.set_homogeneous(true);
        for frame in &frames {
            area.pack_start(&frame.cell, true, true, 0);
        }
        let grip = Grip::new(Pull::Sideways, "Pull to change the width of the page");
        frames[0].cell.pack_start(&grip.widget, false, false, 0);
        area.show_all();
        for beside in [
            grip.widget.upcast_ref::<gtk::Widget>(),
            frames[1].cell.upcast_ref(),
        ] {
            beside.hide();
            beside.set_no_show_all(true);
        }
        let sidebar = Sidebar::new();
        let shell = Self {
            pages,
            aside,
            frames,
            area,
            hidden,
            offscreen: hidden.then(Offstage::new),
            window,
            card: gtk::Overlay::new(),
            surface: row(0, "surface"),
            content: gtk::Box::new(gtk::Orientation::Vertical, px(GAP)),
            drawer: Drawer::new(&sidebar.widget, &sidebar.address),
            sidebar,
            rail: Rail::new(),
            palette: Palette::new(),
            settings: Settings::new(),
            findbar: FindBar::new(),
            developer: Developer::new(),
            chooser: Chooser::new(),
            inspectors: Inspectors::new(),
            grip,
            spot: Spot::new(),
            cursor: Cursor::new(),

            is_full: Cell::default(),
            is_whole: Cell::default(),
            initial: (width, height),
            fixed: Cell::default(),
            cuts: Cell::default(),
            _moving: moving,
            _outlining: outlining,
        };
        shell.lay_out();
        shell.drawer.follow(width);
        shell
    }

    fn lay_out(&self) {
        self.content.set_border_width(px(GAP) as u32);
        self.content.pack_start(&self.rail.widget, false, false, 0);
        self.content.pack_start(&self.card, true, true, 0);
        for below in [&self.inspectors.widget, &self.developer.widget] {
            self.content.pack_start(below, false, false, 0);
        }

        self.card.add_overlay(&self.spot.widget);
        self.card.set_overlay_pass_through(&self.spot.widget, true);
        self.card.add_overlay(&self.cursor.widget);
        self.card
            .set_overlay_pass_through(&self.cursor.widget, true);
        self.card.add_overlay(&self.findbar.widget);
        self.surface.pack_start(&self.drawer.dock, false, false, 0);
        self.surface.pack_start(&self.content, true, true, 0);

        // The window has the size, not what is in it: a desktop that arranges windows itself
        // would cut off what asks for more.
        let layers = gtk::Overlay::new();
        layers.set_size_request(px(LEAST.0), px(LEAST.1));
        let layered: [&gtk::Widget; 5] = [
            self.surface.upcast_ref(),
            self.drawer.edge.upcast_ref(),
            self.drawer.slide.upcast_ref(),
            self.palette.widget.upcast_ref(),
            self.settings.widget.upcast_ref(),
        ];
        for layer in layered {
            layers.add_overlay(layer);
        }
        self.window.add(&layers);
        for card in [
            self.findbar.widget.upcast_ref::<gtk::Widget>(),
            self.drawer.slide.upcast_ref(),
            self.palette.widget.upcast_ref(),
            self.settings.widget.upcast_ref(),
        ] {
            web::lie_over_pages(card);
        }
        layers.show_all();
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
    pub(crate) fn arrange(&self, left: &Rc<Page>, right: Option<&Rc<Page>>) {
        for (frame, page) in self.frames.iter().zip([Some(left), right]) {
            let page = page.map(Rc::downgrade).unwrap_or_default();
            frame.shows.replace(page);
        }
        let (left, right) = (&left.view, right.map(|page| &page.view));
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
        self.frames[1].cell.set_visible(right.is_some());
        self.fit();
    }

    /// Fixes the page size, for example to a phone's, or lets it follow the window.
    pub(crate) fn set_page_size(&self, size: Option<PageSize>) {
        self.fixed.set(size);
        if let Some(size) = size.filter(|_| self.is_shown()) {
            self.widen_for(size.width);
        }
        self.fit();
    }

    /// Whether pages higher than the window are cut off instead of shown smaller.
    pub(crate) fn cut_pages(&self, cuts: bool) {
        self.cuts.set(cuts);
        self.fit();
    }

    /// Asks the desktop for a window that a page of this width fits into, as far as the
    /// screen goes. It may refuse; then the page is shown smaller.
    fn widen_for(&self, page: i32) {
        let pages = if self.is_split() { 2 } else { 1 };
        let missing = (size::room_for((page, 0)).0 - self.room().0) * pages;
        let Some(place) = self.window.window().filter(|_| missing > 0) else {
            return;
        };
        let monitor = self.window.display().monitor_at_window(&place);
        let screen = monitor.map_or(i32::MAX, |monitor| monitor.workarea().width());
        let (width, height) = self.window.size();
        if width < screen {
            self.window.resize((width + missing).min(screen), height);
        }
    }

    /// The size pages are fixed to, if they do not follow the window.
    pub(crate) fn page_size(&self) -> Option<PageSize> {
        self.fixed.get()
    }

    /// The largest size a page can have without changing the window.
    pub(crate) fn room(&self) -> (i32, i32) {
        if !self.is_shown() {
            return self.initial;
        }
        let edges = if self.fills_screen() { 0 } else { 2 * px(RING) };
        let (mut width, height) = (self.area.allocated_width(), self.area.allocated_height());
        if self.grip.widget.is_visible() {
            width -= px(grip::THICKNESS);
        }
        let width = if self.is_split() {
            (width - px(GAP)) / 2
        } else {
            width
        };
        (width - edges, height - edges)
    }

    fn is_split(&self) -> bool {
        self.frames[1].cell.is_visible()
    }

    /// Applies the page size and the zoom to the page or pages on screen.
    pub(crate) fn fit(&self) {
        let (is_shown, fixed) = (self.is_shown(), self.fixed.get());
        let edge = if is_shown && !self.fills_screen() {
            px(RING)
        } else {
            0
        };
        let room = match self.room() {
            // Before the window has a size.
            (width, _) if width <= 0 => self.initial,
            room if is_shown => room,
            // Nothing limits a page that is not in the window.
            _ => match fixed.and_then(|size| size.height) {
                Some(_) => (i32::MAX, i32::MAX),
                None => (i32::MAX, self.initial.1),
            },
        };
        let mut largest = (0, 0);
        for frame in &self.frames {
            let page = frame.shows.borrow().upgrade();
            let zoom = page.as_ref().map_or(1.0, |page| page.zoom());
            // Placed on the pixels of the window, of which one point may take more.
            let placed = fixed.map(|size| size.placed(zoom * scale(), room, !self.cuts.get()));
            let (align, width, below) = match placed {
                Some(placed) => {
                    let (width, height) = placed.size;
                    largest = (largest.0.max(width), largest.1.max(height));
                    let below = if is_shown { room.1 - height } else { 0 };
                    (gtk::Align::Center, width, below)
                }
                None => (gtk::Align::Fill, -1, 0),
            };
            if let Some(page) = page {
                enlarge(
                    &page.view,
                    placed.map_or(zoom, |placed| placed.scale / scale()),
                );
            }
            frame.cell.set_halign(align);
            frame.cell.set_margin_bottom(below);
            frame.page.set_size_request(width, -1);
            frame.page.set_margin_top(edge);
            frame.page.set_margin_bottom(edge);
            frame.page.set_margin_start(edge);
            frame.page.set_margin_end(edge);
        }
        if is_shown {
            self.area.set_size_request(-1, -1);
        } else {
            self.fit_offscreen(fixed.map(|_| largest));
        }
    }

    fn fit_offscreen(&self, page: Option<(i32, i32)>) {
        let pages = if self.is_split() { 2 } else { 1 };
        let (width, height) = page.map_or(self.initial, |(width, height)| {
            (width * pages + px(GAP) * (pages - 1), height)
        });
        self.area.set_size_request(width, height);
    }

    /// Fits everything again when the window changes its size.
    fn follow_window(&self, browser: &Weak<Browser>) {
        let (known, owner) = (Cell::default(), browser.clone());
        self.area.connect_size_allocate(move |_, area| {
            let size = (area.width(), area.height());
            if known.replace(size) == size {
                return;
            }
            let owner = owner.clone();
            // Sizes must not change while they are being handed out.
            glib::idle_add_local_once(move || {
                if let Some(browser) = owner.upgrade() {
                    let shell = &browser.shell;
                    let window = shell.window_size();
                    shell.drawer.follow(window.0);
                    shell.palette.fit(window);
                    if shell.has_settings_open() {
                        shell.settings.fit(window);
                    }
                    shell.inspectors.fit();
                    shell.fit();
                    for frame in &shell.frames {
                        frame.question.fit();
                    }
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

    /// Runs when the person wants to close the window. It stays until `close`.
    pub fn on_close(&self, run: impl Fn() + 'static) {
        self.window.connect_delete_event(move |_, _| {
            run();
            Propagation::Stop
        });
    }

    /// Another program sent the person here. Its token is the desktop's leave to come forward.
    pub(crate) fn come_forward(&self, token: Option<&str>) {
        if let Some(token) = token {
            self.window.set_startup_id(token);
        }
        self.window.present();
    }

    pub(crate) fn connect(&self, browser: &Rc<Browser>) {
        let owner = Rc::downgrade(browser);
        self.follow_window(&owner);
        self.sidebar.connect(&owner);
        let hears = owner.clone();
        self.sidebar.controls.connect(&self.window, move |problem| {
            if let Some(browser) = hears.upgrade() {
                browser.set_status(problem);
            }
        });
        self.rail.connect(&owner);
        // The layer of the cursor covers the page, so clicks of the person end there.
        let refuses = owner.clone();
        self.cursor
            .widget
            .add_events(gdk::EventMask::BUTTON_PRESS_MASK);
        self.cursor.widget.connect_button_press_event(move |_, _| {
            if let Some(browser) = refuses.upgrade() {
                browser.shell.rail.remind(&browser);
            }
            Propagation::Stop
        });
        let hears = owner.clone();
        self.cursor.on_words(move |words| {
            if let Some(browser) = hears.upgrade() {
                browser.activity.does(words);
                browser.refresh();
            }
        });
        for frame in &self.frames {
            frame.question.connect(&owner);
        }
        self.palette.connect(&owner);
        self.settings.connect(&owner);
        self.developer.connect(&owner);
        self.chooser.connect(&owner);
        self.cut_pages(browser.cuts_devices());
        self.inspectors.connect(&owner);
        self.grip.change_width_of_page(&owner);
        self.findbar.connect(&owner);
        self.drawer.connect();
        shortcuts::connect(&self.window, &owner);
    }

    /// Redraws everything that shows the state of the browser.
    pub(crate) fn update(&self, browser: &Browser) {
        let person = browser.person_in_control();
        let is_driven = browser.has_ai() && !person;
        let active = browser.current().and_then(|page| holder(&page.view));
        let is_aside = active.as_ref() == Some(self.aside.upcast_ref());
        let shown = [
            self.pages.visible_child(),
            self.aside.children().into_iter().next(),
        ];
        for ((frame, is_active), view) in self.frames.iter().zip([!is_aside, is_aside]).zip(shown) {
            set_class(&frame.ring, "driven", is_driven && is_active);
            let page = view.as_ref().and_then(|view| browser.page_in(view));
            let takes_keyboard = is_active && self.has_keyboard(frame);
            frame
                .question
                .update(browser, page.as_ref(), takes_keyboard);
            frame.welcome.update(view.is_some_and(is_empty), is_driven);
        }
        self.cursor.widget.set_visible(is_driven);
        let title = title(browser);
        if self.window.title().as_deref() != Some(&title[..]) {
            self.window.set_title(&title);
        }

        self.rail.update(browser);
        self.sidebar.update(browser);
        self.update_tools(browser);
        if !person {
            self.spot.hide();
            self.chooser.close();
            self.palette.close();
            self.settings.close();
        }
    }

    /// Whether the keyboard is on this page, or nowhere.
    fn has_keyboard(&self, frame: &Frame) -> bool {
        let focused = self.window.focused_widget();
        focused.is_none_or(|widget| widget.is_ancestor(&frame.page))
    }

    fn update_tools(&self, browser: &Browser) {
        let had_grip = self.grip.widget.is_visible();
        let is_open = self
            .developer
            .update(browser, self.is_shown() && !self.is_full.get());
        let has_room = self.is_shown() && !self.is_full.get() && !self.developer.has_list();
        self.inspectors.update(browser, has_room);
        let has_grip = is_open && !self.is_split();
        self.grip.widget.set_sensitive(browser.person_in_control());
        if had_grip == has_grip {
            return;
        }
        self.grip.widget.set_visible(has_grip);
        if !is_open {
            // Nothing in the window would say why the page is narrow.
            browser.forget_width();
        }
        self.fit();
    }

    /// A page in full screen gets the whole window; the rail stays while an AI is there.
    pub(crate) fn fill_screen(&self, full: bool) {
        self.is_full.set(full);
        self.drawer.set_full(full);
        self.fill();
    }

    /// The window over the whole screen or back, with the sidebar behind its edge.
    pub(crate) fn toggle_whole_screen(&self) {
        let is_whole = !self.is_whole.get();
        self.is_whole.set(is_whole);
        self.drawer.set_whole(is_whole);
        self.fill();
    }

    fn fills_screen(&self) -> bool {
        self.is_full.get() || self.is_whole.get()
    }

    fn fill(&self) {
        let fills = self.fills_screen();
        self.content
            .set_border_width(if fills { 0 } else { px(GAP) as u32 });
        self.fit();
        if !self.is_shown() {
            return;
        }
        // Not every engine does this for its pages, and one that does would also end what the
        // person wants. It does so after it told us.
        let window = self.window.clone();
        glib::idle_add_local_once(move || desktop::cover_screen(&window, fills));
    }

    pub(crate) fn ask_address(&self, browser: &Browser, in_new_tab: bool) {
        self.palette.open(browser, in_new_tab);
    }

    pub(crate) fn window_size(&self) -> (i32, i32) {
        self.window.size()
    }

    /// The person pressed a key in a page. True when it was a shortcut.
    pub(crate) fn key_in_page(&self, browser: &Browser, state: ModifierType, key: &str) -> bool {
        shortcuts::in_page(browser, state, key)
    }

    pub(crate) fn has_settings_open(&self) -> bool {
        self.settings.is_open()
    }

    pub(crate) fn close_settings(&self) {
        self.settings.close();
    }

    pub(crate) fn open_settings(&self, browser: &Browser) {
        self.settings.open(browser);
    }

    /// Opens the card to choose a width or a device.
    pub(crate) fn choose_format(&self, browser: &Browser, at: &gtk::Button, in_sidebar: bool) {
        self.chooser.open(browser, at, in_sidebar);
    }

    pub(crate) fn find(&self) {
        self.findbar.open();
    }

    pub(crate) fn print(&self, browser: &Browser) {
        if let Some(page) = browser.current() {
            PrintOperation::new(&page.view).run_dialog(Some(&self.window));
        }
    }
}

/// Each change of the zoom lays the page out again, so only a real one is made.
/// What the desktop calls the window in its lists: first of all that somebody waits there.
fn title(browser: &Browser) -> String {
    let what = if browser.request().is_empty() {
        browser.current().map(|page| page.title())
    } else {
        Some("The AI needs you".into())
    };
    match what.filter(|title| !title.is_empty()) {
        Some(title) => format!("{title} - {NAME}"),
        None => NAME.to_owned(),
    }
}

fn enlarge(view: &WebView, scale: f64) {
    if (view.zoom_level() - scale).abs() > 1e-6 {
        view.set_zoom_level(scale);
    }
}

/// Puts a page into a frame with round corners. The engine always draws rectangles, so
/// the corners are painted over with the colour of the surface.
fn framed(page: &impl IsA<gtk::Widget>) -> Frame {
    let frame = gtk::Overlay::new();
    page.style_context().add_class("page");
    // A page wants to be as wide as its content. Only the frame decides its size, so the
    // frame gets the size and the page lies over it, where wishes do not count.
    frame.add(&row(0, "room"));
    frame.add_overlay(page);
    let welcome = Welcome::new();
    frame.add_overlay(&welcome.widget);
    frame.set_overlay_pass_through(&welcome.widget, true);
    let question = Question::new();
    frame.add_overlay(&question.widget);
    web::lie_over_pages(&welcome.widget);
    web::lie_over_pages(&question.widget);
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
        corner.set_size_request(px(CORNER), px(CORNER));
        corner.connect_draw(move |corner, context| {
            // Nothing to be done about a failed drawing but to leave the corner square.
            let _ = paint_corner(corner, context, (f64::from(x), f64::from(y)));
            Propagation::Proceed
        });
        frame.add_overlay(&corner);
        frame.set_overlay_pass_through(&corner, true);
        web::lie_over_pages(&corner);
    }
    let (cell, ring) = (row(0, "cell"), row(0, "ring"));
    ring.pack_start(&frame, true, true, 0);
    cell.pack_start(&ring, true, true, 0);
    Frame {
        cell,
        ring,
        page: frame,
        shows: RefCell::default(),
        welcome,
        question,
    }
}

fn paint_corner(
    corner: &gtk::DrawingArea,
    context: &cairo::Context,
    (x, y): (f64, f64),
) -> Result<(), cairo::Error> {
    let size = f64::from(px(CORNER));

    context.set_fill_rule(cairo::FillRule::EvenOdd);
    context.rectangle(0.0, 0.0, size, size);
    let center = (size * (1.0 - x), size * (1.0 - y));
    context.new_sub_path();
    context.arc(center.0, center.1, size, 0.0, std::f64::consts::TAU);
    context.clip();
    let surface = color(corner, "surface");
    for color in [Some(surface), ring_color(corner)].into_iter().flatten() {
        context.set_source_rgba(color.red(), color.green(), color.blue(), color.alpha());
        context.paint()?;
    }
    Ok(())
}

/// The colour the ring around a corner has right now, also while it changes.
fn ring_color(corner: &gtk::DrawingArea) -> Option<RGBA> {
    let ring = corner.parent()?.parent()?;
    let style = ring.style_context();
    let color = style.style_property_for_state("background-color", ring.state_flags());
    color.get().ok()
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

/// A window that is larger than the screen begins a little smaller than it.
fn on_screen((width, height): (i32, i32)) -> (i32, i32) {
    let display = gdk::Display::default();
    let screen = display.and_then(|display| display.primary_monitor().or(display.monitor(0)));
    let Some(room) = screen.map(|screen| screen.workarea()) else {
        return (width, height);
    };
    let within = |wanted: i32, most: i32| if wanted < most { wanted } else { most * 9 / 10 };
    (within(width, room.width()), within(height, room.height()))
}

/// WebKitGTK enlarges pages by the desktop font resolution. Without this, positions on
/// the page and in the window differ and clicks miss.
fn use_page_pixels() {
    const DPI: i32 = 96 * 1024;
    if let Some(settings) = gtk::Settings::default() {
        settings.set_gtk_xft_dpi(px(DPI));
    }
}

/// Whether a page shows nothing, and is not about to.
fn is_empty(view: gtk::Widget) -> bool {
    view.downcast::<WebView>()
        .is_ok_and(|view| view.uri().is_none_or(|uri| uri.is_empty()) && !view.is_loading())
}

/// Whether the desktop, or the person in the settings, wants light words on dark ground.
fn is_dark() -> bool {
    gtk::Settings::default().is_some_and(|settings| {
        let theme = settings.gtk_theme_name().unwrap_or_default().to_lowercase();
        settings.is_gtk_application_prefer_dark_theme() || theme.contains("dark")
    })
}

/// The look of the window. One mistake in it and GTK leaves all of it out.
pub fn style_sheet(dark: bool) -> String {
    format!("{}\n{STYLE}", if dark { DARK } else { LIGHT })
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
    let load = move |_: &gtk::Settings| {
        if let Err(error) = provider.load_from_data(size::styled(style_sheet(is_dark())).as_bytes())
        {
            eprintln!("browai: the window style is broken: {error}");
        }
    };
    load(&settings);
    settings.connect_gtk_application_prefer_dark_theme_notify(load);
}
