//! The AI's own cursor, drawn over the page for the person watching: where it points,
//! what it is about to use, when it presses and what it is doing. It is part of the
//! window, not of the page, so neither the page nor the AI's captures contain it.
//! `life` says how it moves, and `figure` draws it.

use super::figure::{Figure, Pose};
use super::life::Life;
use crate::engine::web::scale;
use crate::engine::web::{self, WebView};
use crate::shell::size::{corner_on, points, px};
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

/// The figure stays within this distance of its tip, whatever it does.
const REACH: f64 = 64.0;
const PRESSED: f64 = 0.88;
const RING: f64 = 10.0;
/// How far and how long the ring of a press spreads.
const SPREAD: f64 = 14.0;
const SPREADING: Duration = Duration::from_millis(280);
/// The frame around a target comes from this far and takes this long.
const CLOSING: (f64, Duration) = (12.0, Duration::from_millis(200));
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
    aimed: Option<Instant>,
    is_pressed: bool,
    released: Option<Instant>,
    /// Counts the texts, so that the timer of an old one leaves a new one alone.
    turn: u64,
}

pub struct Cursor {
    pub widget: gtk::DrawingArea,
    figure: Figure,
    life: RefCell<Life>,
    /// When it was drawn last, while it moves.
    lives: Cell<Option<Instant>>,
    /// Counts how often it came to rest, so that only the last pause ends in a movement.
    pauses: Cell<u64>,
    state: RefCell<State>,
    is_fast: Cell<bool>,
    /// Hears everything the cursor says.
    listener: RefCell<Option<Listener>>,
}

impl Cursor {
    pub fn new() -> Rc<Self> {
        let cursor = Rc::new(Self {
            widget: gtk::DrawingArea::new(),
            figure: Figure::new(),
            life: RefCell::default(),
            lives: Cell::default(),
            pauses: Cell::default(),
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
    pub fn point(self: &Rc<Self>, view: &WebView, point: (f64, f64)) {
        let tip = self.over(view, point);
        self.change(|state| state.tip = tip);
        self.wake();
    }

    /// Frames what is about to be used; nothing takes the frame away.
    pub fn aim(self: &Rc<Self>, view: &WebView, area: Option<Rect>) {
        let area = area.and_then(|area| {
            let (x, y) = self.over(view, (area.x, area.y))?;
            Some(Rect { x, y, ..area })
        });
        self.change(|state| {
            state.target = area;
            state.aimed = Some(Instant::now());
        });
        self.wake();
    }

    /// A small piece of work is done, such as a letter or a notch of the wheel.
    pub fn work(self: &Rc<Self>, toward: (f64, f64)) {
        self.life.borrow_mut().work(toward);
        self.wake();
    }

    /// It looks at the page, until `rest`.
    pub fn read(self: &Rc<Self>) {
        self.life.borrow_mut().read();
        self.wake();
    }

    /// What it did has failed.
    pub fn fail(self: &Rc<Self>) {
        self.life.borrow_mut().fail();
        self.wake();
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

    pub fn press(self: &Rc<Self>, is_pressed: bool) {
        self.change(|state| {
            state.is_pressed = is_pressed;
            state.released = (!is_pressed).then(Instant::now);
        });
        self.life.borrow_mut().press(is_pressed);
        self.wake();
    }

    /// Something happens: it moves until everything is still again.
    fn wake(self: &Rc<Self>) {
        self.life.borrow_mut().stir();
        self.live();
    }

    fn live(self: &Rc<Self>) {
        if !self.is_followed() || self.lives.replace(Some(Instant::now())).is_some() {
            return;
        }
        self.pauses.set(self.pauses.get() + 1);
        let owner = Rc::downgrade(self);
        self.widget.add_tick_callback(move |_, _| {
            let is_moving = owner.upgrade().is_some_and(|cursor| cursor.step());
            if is_moving {
                ControlFlow::Continue
            } else {
                ControlFlow::Break
            }
        });
    }

    /// Lives until the next picture. Returns false when there is nothing more to move.
    fn step(self: &Rc<Self>) -> bool {
        let last = self.lives.replace(Some(Instant::now()));
        let (tip, is_drawn) = {
            let state = self.state.borrow();
            let ring = state.released.is_some_and(|at| at.elapsed() < SPREADING);
            let frame = state.aimed.is_some_and(|at| at.elapsed() < CLOSING.1);
            (state.tip, ring || (frame && state.target.is_some()))
        };
        let passed = last.map_or(Duration::ZERO, |last| last.elapsed());
        let is_alive = tip.is_some_and(|tip| self.life.borrow_mut().live(passed, tip));
        self.redraw_figure();
        if is_drawn {
            self.redraw_target();
        }
        if self.is_followed() && (is_alive || is_drawn) {
            return true;
        }
        self.lives.set(None);
        self.pause();
        false
    }

    /// Between two actions it only moves a little, now and then.
    fn pause(self: &Rc<Self>) {
        let Some(pause) = self.life.borrow().pause() else {
            return;
        };
        let (owner, count) = (Rc::downgrade(self), self.pauses.get());
        glib::timeout_add_local_once(pause, move || {
            let cursor = owner.upgrade();
            let cursor = cursor.filter(|cursor| cursor.pauses.get() == count);
            if let Some(cursor) = cursor.filter(|cursor| cursor.is_followed()) {
                cursor.life.borrow_mut().idle();
                cursor.live();
            }
        });
    }

    /// The action is over. The frame goes, because the page may be another one now; the
    /// text goes after a moment, and the tip stays.
    pub fn rest(self: &Rc<Self>) {
        self.change(|state| state.target = None);
        self.life.borrow_mut().rest();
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
        let (left, top) = corner_on(&self.widget, view)?;
        Some((left + x, top + y))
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
        self.redraw_figure();
        self.redraw_target();
        let state = self.state.borrow();
        if let Some((x, y)) = state.tip.filter(|_| !state.doing.is_empty()) {
            let reach = f64::from(TAG_WIDTH) + 60.0;
            self.redraw_around((x - reach, y - REACH), (reach * 2.0, REACH * 2.0));
        }
    }

    fn redraw_figure(&self) {
        if let Some((x, y)) = self.state.borrow().tip {
            self.redraw_around((x - REACH, y - REACH), (REACH * 2.0, REACH * 2.0));
        }
    }

    fn redraw_target(&self) {
        if let Some(area) = self.state.borrow().target {
            let edge = 8.0 + CLOSING.0;
            let size = (area.width + edge * 2.0, area.height + edge * 2.0);
            self.redraw_around((area.x - edge, area.y - edge), size);
        }
    }

    fn redraw_around(&self, (x, y): (f64, f64), (width, height): (f64, f64)) {
        let [x, y, width, height] = [x, y, width, height].map(|points| points * scale());
        let (left, top) = (x.floor() as i32, y.floor() as i32);
        let (width, height) = (width.ceil() as i32 + 1, height.ceil() as i32 + 1);
        let area = Rectangle::new(left, top, width, height);
        web::redraw(&self.widget, Some(&area));
    }

    fn draw(&self, cr: &Context) -> Result<(), Error> {
        let state = self.state.borrow();
        cr.scale(scale(), scale());
        cr.set_line_join(LineJoin::Round);
        if let Some(area) = state.target {
            let edge = 3.0 + self.distance_to_target(&state);
            let size = (area.width + edge * 2.0, area.height + edge * 2.0);
            round_rectangle(cr, area.x - edge, area.y - edge, size, 3.0 + edge);
            self.outline(cr, 5.0, 2.0)?;
        }
        let Some((x, y)) = state.tip else {
            return Ok(());
        };
        self.draw_press(cr, &state, (x, y))?;
        self.figure.draw(cr, (x, y), &self.pose(&state))?;
        self.draw_tag(cr, &state.doing, (x, y))
    }

    /// Without movements it still shows that it presses.
    fn pose(&self, state: &State) -> Pose {
        if self.is_followed() {
            return self.life.borrow().pose();
        }
        let size = if state.is_pressed { PRESSED } else { 1.0 };
        Pose {
            size,
            ..Pose::default()
        }
    }

    /// The frame closes around its target, which leads the eye there.
    fn distance_to_target(&self, state: &State) -> f64 {
        let gone = state.aimed.map_or(CLOSING.1, |aimed| aimed.elapsed());
        let left = 1.0 - (gone.as_secs_f64() / CLOSING.1.as_secs_f64()).min(1.0);
        if self.is_followed() {
            CLOSING.0 * left.powi(3)
        } else {
            0.0
        }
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
        // The letters have the size that the style gives them, which is larger already.
        if layout.pixel_size().0 > px(TAG_WIDTH) {
            layout.set_width(px(TAG_WIDTH) * gtk::pango::SCALE);
        }
        let (width, height) = layout.pixel_size();
        let size = (points(width) + 16.0, points(height) + 8.0);
        let room = (
            points(self.widget.allocated_width()),
            points(self.widget.allocated_height()),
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
        cr.save()?;
        cr.translate(left + 8.0, top + 4.0);
        cr.scale(1.0 / scale(), 1.0 / scale());
        gtk::render_layout(&self.widget.style_context(), cr, 0.0, 0.0, &layout);
        cr.restore()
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
