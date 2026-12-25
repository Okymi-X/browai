//! The AI's own cursor, drawn over the page for the person watching: where it points,
//! what it is about to use, when it presses and what it is doing. It is part of the
//! window, not of the page, so neither the page nor the AI's captures contain it.

use crate::engine::web::{self, WebView};
use crate::shell::widgets::brand::Pointer;
use crate::shell::widgets::color;
use crate::sight::vision::Rect;
use gtk::cairo::{Context, Error, LineJoin};
use gtk::gdk::Rectangle;
use gtk::glib::{self, ControlFlow, Propagation};
use gtk::pango::EllipsizeMode;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Height of the pointer from the logo, with its white edge.
const POINTER: f64 = 46.0;
const RING: f64 = 10.0;
/// How far and how long the ring of a press spreads.
const SPREAD: f64 = 14.0;
const SPREADING: Duration = Duration::from_millis(280);
/// How long the text stays after the action, so it can be read.
const LINGER: Duration = Duration::from_millis(1600);
const TAG_WIDTH: i32 = 240;
/// Where the tag hangs from the tip.
const TAG: (f64, f64) = (33.0, 19.0);

type Listener = Box<dyn Fn(&str)>;

#[derive(Default)]
struct State {
    tip: Option<(f64, f64)>,
    doing: String,
    target: Option<Rect>,
    is_pressed: bool,
    released: Option<Instant>,
    /// Counts the texts, so that the timer of an old one leaves a new one alone.
    turn: u64,
}

pub struct Cursor {
    pub widget: gtk::DrawingArea,
    pointer: Pointer,
    state: RefCell<State>,
    is_fast: Cell<bool>,
    /// Hears everything the cursor says.
    listener: RefCell<Option<Listener>>,
}

impl Cursor {
    pub fn new() -> Rc<Self> {
        let cursor = Rc::new(Self {
            widget: gtk::DrawingArea::new(),
            pointer: Pointer::new(),
            state: RefCell::default(),
            is_fast: Cell::default(),
            listener: RefCell::default(),
        });
        cursor.widget.style_context().add_class("hand");
        cursor.widget.set_no_show_all(true);
        web::float_over_pages(&cursor.widget);
        let owner = Rc::downgrade(&cursor);
        cursor.widget.connect_draw(move |_, context| {
            if let Some(cursor) = owner.upgrade() {
                // Nothing to be done about a failed drawing but to draw again next time.
                let _ = cursor.draw(context);
            }
            Propagation::Proceed
        });
        cursor
    }

    /// Whether movements should take the time a person needs to follow them.
    pub fn is_followed(&self) -> bool {
        let has_motion = gtk::Settings::default().is_none_or(|s| s.is_gtk_enable_animations());
        self.widget.is_mapped() && has_motion && !self.is_fast.get()
    }

    pub fn is_fast(&self) -> bool {
        self.is_fast.get()
    }

    pub fn set_fast(&self, is_fast: bool) {
        self.is_fast.set(is_fast);
    }

    /// Puts the tip on a point of a page.
    pub fn point(&self, view: &WebView, point: (f64, f64)) {
        let tip = self.over(view, point);
        self.change(|state| state.tip = tip);
    }

    /// Frames what is about to be used; nothing takes the frame away.
    pub fn aim(&self, view: &WebView, area: Option<Rect>) {
        let area = area.and_then(|area| {
            let (x, y) = self.over(view, (area.x, area.y))?;
            Some(Rect { x, y, ..area })
        });
        self.change(|state| state.target = area);
    }

    pub fn on_words(&self, listener: impl Fn(&str) + 'static) {
        self.listener.replace(Some(Box::new(listener)));
    }

    /// Says what is being done, until something else is said or `rest`.
    pub fn does(&self, what: &str) {
        if let Some(listener) = self.listener.borrow().as_ref() {
            listener(what);
        }
        self.change(|state| {
            state.doing = what.to_owned();
            state.turn += 1;
        });
    }

    pub fn press(&self, is_pressed: bool) {
        self.change(|state| {
            state.is_pressed = is_pressed;
            state.released = (!is_pressed).then(Instant::now);
        });
        if is_pressed || !self.is_followed() {
            return;
        }
        let started = Instant::now();
        self.widget.add_tick_callback(move |widget, _| {
            web::redraw(widget, None);
            if started.elapsed() < SPREADING {
                ControlFlow::Continue
            } else {
                ControlFlow::Break
            }
        });
    }

    /// The action is over. The frame goes, because the page may be another one now; the
    /// text goes after a moment, and the tip stays.
    pub fn rest(self: &Rc<Self>) {
        self.change(|state| state.target = None);
        let (cursor, turn) = (Rc::downgrade(self), self.state.borrow().turn);
        glib::timeout_add_local_once(LINGER, move || {
            if let Some(cursor) = cursor.upgrade()
                && cursor.state.borrow().turn == turn
            {
                cursor.change(|state| state.doing.clear());
            }
        });
    }

    fn over(&self, view: &WebView, (x, y): (f64, f64)) -> Option<(f64, f64)> {
        let (left, top) = view.translate_coordinates(&self.widget, 0, 0)?;
        Some((f64::from(left) + x, f64::from(top) + y))
    }

    fn change(&self, change: impl FnOnce(&mut State)) {
        self.redraw();
        change(&mut self.state.borrow_mut());
        self.redraw();
    }

    /// Only what the cursor covers, because the page below is drawn again as well.
    fn redraw(&self) {
        if !self.widget.is_mapped() {
            return;
        }
        let state = self.state.borrow();
        let around = |x: f64, y: f64, width: f64, height: f64| {
            let (left, top) = (x.floor() as i32, y.floor() as i32);
            let (width, height) = (width.ceil() as i32 + 1, height.ceil() as i32 + 1);
            let area = Rectangle::new(left, top, width, height);
            web::redraw(&self.widget, Some(&area));
        };
        if let Some((x, y)) = state.tip {
            let reach = f64::from(TAG_WIDTH) + 60.0;
            around(x - reach, y - 70.0, reach * 2.0, 140.0);
        }
        if let Some(area) = state.target {
            let edge = 8.0;
            around(
                area.x - edge,
                area.y - edge,
                area.width + edge * 2.0,
                area.height + edge * 2.0,
            );
        }
    }

    fn draw(&self, cr: &Context) -> Result<(), Error> {
        let state = self.state.borrow();
        cr.set_line_join(LineJoin::Round);
        if let Some(area) = state.target {
            round_rectangle(
                cr,
                area.x - 3.0,
                area.y - 3.0,
                (area.width + 6.0, area.height + 6.0),
                6.0,
            );
            self.outline(cr, 5.0, 2.0)?;
        }
        let Some((x, y)) = state.tip else {
            return Ok(());
        };
        self.draw_press(cr, &state, (x, y))?;
        let scale = if state.is_pressed { 0.88 } else { 1.0 };
        self.pointer.draw(cr, (x, y), POINTER * scale)?;
        self.draw_tag(cr, &state.doing, (x, y))
    }

    fn draw_press(&self, cr: &Context, state: &State, (x, y): (f64, f64)) -> Result<(), Error> {
        if state.is_pressed {
            cr.arc(x, y, RING, 0.0, TAU);
            return self.outline(cr, 5.0, 2.5);
        }
        let Some(gone) = state.released.map(|released| released.elapsed()) else {
            return Ok(());
        };
        let progress = gone.as_secs_f64() / SPREADING.as_secs_f64();
        if progress >= 1.0 || !self.is_followed() {
            return Ok(());
        }
        cr.arc(x, y, RING + SPREAD * progress, 0.0, TAU);
        self.use_color(cr, "on_ai", 1.0 - progress);
        cr.set_line_width(4.0);
        cr.stroke_preserve()?;
        self.use_color(cr, "ai", 1.0 - progress);
        cr.set_line_width(2.0);
        cr.stroke()
    }

    fn draw_tag(&self, cr: &Context, text: &str, (x, y): (f64, f64)) -> Result<(), Error> {
        if text.is_empty() {
            return Ok(());
        }
        let layout = self.widget.create_pango_layout(Some(text));
        layout.set_ellipsize(EllipsizeMode::End);
        layout.set_single_paragraph_mode(true);
        if layout.pixel_size().0 > TAG_WIDTH {
            layout.set_width(TAG_WIDTH * gtk::pango::SCALE);
        }
        let (width, height) = layout.pixel_size();
        let size = (f64::from(width) + 16.0, f64::from(height) + 8.0);
        let room = (
            f64::from(self.widget.allocated_width()),
            f64::from(self.widget.allocated_height()),
        );
        // At the right and lower edge the tag hangs on the other side.
        let beside = |tip: f64, gap: f64, size: f64, room: f64| {
            if tip + gap + size + 4.0 > room {
                tip - gap / 2.0 - size
            } else {
                tip + gap
            }
        };
        let left = beside(x, TAG.0, size.0, room.0);
        let top = beside(y, TAG.1, size.1, room.1);
        round_rectangle(cr, left, top, size, 7.0);
        self.use_color(cr, "on_ai", 1.0);
        cr.set_line_width(4.0);
        cr.stroke_preserve()?;
        self.use_color(cr, "ai", 1.0);
        cr.fill()?;
        gtk::render_layout(
            &self.widget.style_context(),
            cr,
            left + 8.0,
            top + 4.0,
            &layout,
        );
        Ok(())
    }

    /// Violet between two white lines can be seen on every page.
    fn outline(&self, cr: &Context, outer: f64, inner: f64) -> Result<(), Error> {
        self.use_color(cr, "on_ai", 1.0);
        cr.set_line_width(outer);
        cr.stroke_preserve()?;
        self.use_color(cr, "ai", 1.0);
        cr.set_line_width(inner);
        cr.stroke()
    }

    fn use_color(&self, cr: &Context, name: &str, strength: f64) {
        let color = color(&self.widget, name);
        cr.set_source_rgba(color.red(), color.green(), color.blue(), strength);
    }
}

fn round_rectangle(cr: &Context, x: f64, y: f64, (width, height): (f64, f64), radius: f64) {
    let radius = radius.min(width / 2.0).min(height / 2.0);
    let (right, bottom) = (x + width - radius, y + height - radius);
    cr.new_sub_path();
    cr.arc(right, y + radius, radius, -FRAC_PI_2, 0.0);
    cr.arc(right, bottom, radius, 0.0, FRAC_PI_2);
    cr.arc(x + radius, bottom, radius, FRAC_PI_2, PI);
    cr.arc(x + radius, y + radius, radius, PI, PI + FRAC_PI_2);
    cr.close_path();
}
