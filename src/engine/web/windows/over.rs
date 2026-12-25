//! Parts of the browser over pages. A page has a window of its own that lies over everything
//! else in the browser. So it gets holes in the shape of the cards that belong above it, and
//! what is only drawn, like the cursor of the AI, is on a pane of glass over the page.

use super::calls::tried;
use super::view::WebView;
use gtk::cairo::{self, ImageSurface, RectangleInt, Region};
use gtk::gdk;
use gtk::glib::{self, Propagation};
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use std::cell::{Cell, RefCell};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GW_HWNDPREV, GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowLongPtrW, HWND_NOTOPMOST, HWND_TOP,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SetWindowLongPtrW, SetWindowPos,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
};

const AFTER_DRAWING: glib::Priority = glib::Priority::DEFAULT_IDLE;

#[derive(Default)]
struct Layers {
    cards: RefCell<Vec<Card>>,
    pages: RefCell<Vec<glib::WeakRef<WebView>>>,
    panes: RefCell<Vec<Pane>>,
    is_due: Cell<bool>,
}

struct Card {
    widget: glib::WeakRef<gtk::Widget>,
    /// Its shape at this size.
    shape: RefCell<Option<((i32, i32), Region)>>,
}

struct Pane {
    shows: glib::WeakRef<gtk::Widget>,
    glass: gtk::Window,
}

thread_local! {
    static LAYERS: Layers = Layers::default();
}

/// Says that a part of the window can lie over pages, which leave it free.
pub fn lie_over_pages(widget: &impl IsA<gtk::Widget>) {
    let card = Card {
        widget: widget.upcast_ref().downgrade(),
        shape: RefCell::default(),
    };
    LAYERS.with(|layers| layers.cards.borrow_mut().push(card));
    widget.connect_size_allocate(|_, _| changed());
    widget.connect_map(|_| changed());
    widget.connect_unmap(|_| changed());
}

/// A page that is in a window from now on.
pub fn watch(view: &WebView) {
    LAYERS.with(|layers| {
        let mut pages = layers.pages.borrow_mut();
        pages.retain(|page| page.upgrade().is_some_and(|page| page != *view));
        pages.push(view.downgrade());
    });
    changed();
}

/// Fits the pages to what lies over them, once everything has its place.
pub fn changed() {
    if LAYERS.with(|layers| layers.is_due.replace(true)) {
        return;
    }
    // After GTK has handed out the sizes and drawn the window, which come before this.
    glib::idle_add_local_full(AFTER_DRAWING, || {
        LAYERS.with(|layers| {
            layers.is_due.set(false);
            layers.cut();
            layers.panes.borrow().iter().for_each(Pane::place);
        });
        glib::ControlFlow::Break
    });
}

impl Layers {
    fn cut(&self) {
        self.cards
            .borrow_mut()
            .retain(|card| card.widget.upgrade().is_some());
        for page in self.pages.borrow().iter().filter_map(|page| page.upgrade()) {
            let Some(window) = page.window().filter(|_| page.is_mapped()) else {
                continue;
            };
            let room = page.allocation();
            let whole = RectangleInt::new(0, 0, room.width(), room.height());
            let region = Region::create_rectangle(&whole);
            for card in self.cards.borrow().iter() {
                if let Some((left, top, shape)) = card.over(&page) {
                    shape.translate(left, top);
                    // Fails only when there is no memory left.
                    let _ = region.subtract(&shape);
                }
            }
            page.step_back(
                left_of(&region) < STEPS_BACK * left_of(&Region::create_rectangle(&whole)),
            );
            window.shape_combine_region(Some(&region), 0, 0);
        }
    }
}

/// A page of which less than this is left has something over all of it.
const STEPS_BACK: f64 = 0.3;

/// How much of a page can still be seen, in points.
fn left_of(region: &Region) -> f64 {
    let pieces = (0..region.num_rectangles()).map(|piece| region.rectangle(piece));
    pieces
        .map(|piece| f64::from(piece.width()) * f64::from(piece.height()))
        .sum()
}

impl Card {
    /// The shape of this card and where it is on a page.
    fn over(&self, page: &WebView) -> Option<(i32, i32, Region)> {
        let widget = self.widget.upgrade().filter(WidgetExt::is_mapped)?;
        if widget.toplevel() != page.toplevel() {
            return None;
        }
        let (left, top) = widget.translate_coordinates(page, 0, 0)?;
        let size = (widget.allocated_width(), widget.allocated_height());
        let known = self.shape.borrow().clone();
        let shape = match known.filter(|(known, _)| *known == size) {
            Some((_, shape)) => shape,
            None => {
                // One without a place of its own yet draws nothing.
                let shape = shape_of(&widget, size).filter(|shape| !shape.is_empty())?;
                self.shape.replace(Some((size, shape.clone())));
                shape
            }
        };
        shape_windows(&widget, size, &shape);
        Some((left, top, shape.copy()))
    }
}

/// GTK leaves free what lies over a page as well, but as a box, unless it has a shape. A part
/// has a window of its own, and one more from what holds it, both as large as the part.
fn shape_windows(widget: &gtk::Widget, size: (i32, i32), shape: &Region) {
    let mut own = widget.window();
    for _ in 0..2 {
        let Some(window) = own.filter(|own| (own.width(), own.height()) == size) else {
            return;
        };
        window.shape_combine_region(Some(shape), 0, 0);
        own = window.parent();
    }
}

/// What is drawn on the glass takes nothing from the pages below its place.
fn take_nothing(widget: &gtk::Widget) {
    let size = (widget.allocated_width(), widget.allocated_height());
    shape_windows(widget, size, &Region::create());
}

/// Everything of a widget that is more there than not.
fn shape_of(widget: &gtk::Widget, (width, height): (i32, i32)) -> Option<Region> {
    let picture = ImageSurface::create(cairo::Format::ARgb32, width, height).ok()?;
    draw(widget, &cairo::Context::new(&picture).ok()?);
    picture.create_region()
}

/// GTK draws nothing of a widget whose place is only about to be given.
fn draw(widget: &gtk::Widget, context: &cairo::Context) {
    if !widget.is_mapped() {
        return;
    }
    if let Some(top) = widget.toplevel().and_downcast::<gtk::Container>() {
        top.check_resize();
    }
    // The glass can be drawn before the window has got to it, and GTK draws nothing that
    // waits for its place. For one that does not wait this changes nothing.
    widget.preferred_size();
    widget.size_allocate(&widget.allocation());
    widget.draw(context);
}

/// The ground under a page, seen where the page leaves something free.
pub fn draw_ground(view: &WebView, context: &cairo::Context) {
    let (width, height) = (view.allocated_width(), view.allocated_height());
    let style = view.style_context();
    gtk::render_background(&style, context, 0.0, 0.0, width.into(), height.into());
    if let Some(still) = &*view.imp().still.borrow() {
        // Without it there is the plain ground, as there is where a page has nothing.
        let _ = context.set_source_surface(still, 0.0, 0.0);
        let _ = context.paint();
    }
}

/// Says that a part of the window is only drawn over pages, and nobody uses it with the mouse.
pub fn float_over_pages(widget: &impl IsA<gtk::Widget>) {
    let widget = widget.upcast_ref::<gtk::Widget>();
    let glass = gtk::Window::new(gtk::WindowType::Popup);
    glass.set_app_paintable(true);
    glass.set_accept_focus(false);
    glass.set_type_hint(gdk::WindowTypeHint::Notification);
    let visual = WidgetExt::screen(&glass).and_then(|screen| screen.rgba_visual());
    glass.set_visual(visual.as_ref());
    let shown = widget.downgrade();
    glass.connect_draw(move |_, context| {
        context.set_operator(cairo::Operator::Clear);
        // Nothing to be done about a failed drawing but to draw again next time.
        let _ = context.paint();
        context.set_operator(cairo::Operator::Over);
        if let Some(widget) = shown.upgrade() {
            draw(&widget, context);
        }
        Propagation::Stop
    });
    glass.connect_realize(|glass| {
        if let Some(window) = glass.window() {
            let window = super::view::handle(&window);
            // The mouse goes through it. SAFETY: a window of this thread that is there now.
            unsafe {
                let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
                let through = (WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE).0 as isize;
                SetWindowLongPtrW(window, GWL_EXSTYLE, style | through);
            }
        }
    });
    let pane = Pane {
        shows: widget.downgrade(),
        glass,
    };
    LAYERS.with(|layers| layers.panes.borrow_mut().push(pane));
    widget.connect_size_allocate(|widget, _| {
        take_nothing(widget);
        changed();
    });
    widget.connect_map(|widget| {
        take_nothing(widget);
        follow(widget);
        changed();
    });
    widget.connect_unmap(|_| changed());
}

/// Moves with the window the widget is in. GTK tells its widgets nothing about that.
fn follow(widget: &gtk::Widget) {
    const FOLLOWED: &str = "browai-followed";
    let Some(window) = widget.toplevel().and_downcast::<gtk::Window>() else {
        return;
    };
    if window.widget_name() == FOLLOWED {
        return;
    }
    window.set_widget_name(FOLLOWED);
    window.connect_configure_event(|_, _| {
        changed();
        false
    });
}

/// Draws such a part again. The window itself draws nothing where a page is.
pub fn redraw(widget: &impl IsA<gtk::Widget>, area: Option<&gdk::Rectangle>) {
    let widget = widget.upcast_ref::<gtk::Widget>();
    LAYERS.with(|layers| {
        let panes = layers.panes.borrow();
        let pane = panes
            .iter()
            .find(|pane| pane.shows.upgrade().as_ref() == Some(widget));
        if let Some(pane) = pane {
            match area {
                Some(area) => {
                    let (x, y) = (area.x(), area.y());
                    pane.glass
                        .queue_draw_area(x, y, area.width(), area.height());
                }
                None => pane.glass.queue_draw(),
            }
        }
    });
}

impl Pane {
    /// Puts the glass exactly over what it shows.
    fn place(&self) {
        let widget = self.shows.upgrade().filter(WidgetExt::is_mapped);
        let top = widget.as_ref().and_then(WidgetExt::toplevel);
        let top = top.and_downcast::<gtk::Window>();
        let (Some(widget), Some(top)) = (widget, top) else {
            self.glass.hide();
            return;
        };
        let place = widget.translate_coordinates(&top, 0, 0);
        let (Some((left, up)), Some(window)) = (place, top.window()) else {
            return;
        };
        let (_, x, y) = window.origin();
        self.glass.set_transient_for(Some(&top));
        self.glass.move_(x + left, y + up);
        self.glass.resize(
            widget.allocated_width().max(1),
            widget.allocated_height().max(1),
        );
        self.glass.show();
        if let Some(glass) = self.glass.window() {
            use super::view::handle;
            tried(stand_on(handle(&glass), handle(&window)), "order its parts");
        }
        self.glass.queue_draw();
    }
}

/// Puts the glass right above the window it belongs to, below everything that is above that.
/// GTK takes it for a menu, which lies over the windows of all programs.
fn stand_on(glass: HWND, window: HWND) -> windows::core::Result<()> {
    let only_order = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    // SAFETY: both are windows of this thread that are there now. Of those next to them only
    // the order and the style are asked, for which one that is gone is an error.
    unsafe {
        let is_topmost =
            |window| GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
        if is_topmost(glass) {
            SetWindowPos(glass, Some(HWND_NOTOPMOST), 0, 0, 0, 0, only_order)?;
        }
        let mut above = GetWindow(window, GW_HWNDPREV).ok();
        while let Some(next) = above.filter(|next| GetWindow(*next, GW_OWNER) == Ok(window)) {
            if next == glass {
                return Ok(());
            }
            above = GetWindow(next, GW_HWNDPREV).ok();
        }
        // Behind one that is always in front, it would become one itself.
        let below = above
            .filter(|above| !is_topmost(*above))
            .unwrap_or(HWND_TOP);
        SetWindowPos(glass, Some(below), 0, 0, 0, 0, only_order)
    }
}
