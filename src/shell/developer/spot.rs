//! A frame around a part of the page that a fault is about, for the eyes of the person.

use crate::engine::web::scale;
use crate::engine::web::{self, WebView};
use crate::shell::size::corner_on;
use crate::shell::widgets::color;
use crate::sight::vision::Rect;
use gtk::cairo;
use gtk::glib::{self, Propagation};
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

const SHOWN: Duration = Duration::from_millis(2500);
/// Room between the element and its frame.
const AWAY: f64 = 3.0;
const CORNER: f64 = 5.0;

pub struct Spot {
    pub widget: gtk::DrawingArea,
    /// What is framed, and the page its place is counted from.
    target: RefCell<Option<(WebView, Rect)>>,
    /// Counts the calls, so that the timer of an old one leaves a new one alone.
    turn: Cell<u64>,
}

impl Spot {
    pub fn new() -> Rc<Self> {
        let spot = Rc::new(Self {
            widget: gtk::DrawingArea::new(),
            target: RefCell::default(),
            turn: Cell::default(),
        });
        let owner = Rc::downgrade(&spot);
        spot.widget.connect_draw(move |widget, context| {
            if let Some(area) = owner.upgrade().and_then(|spot| spot.area()) {
                // Nothing to be done about a failed drawing; the page is still scrolled there.
                let _ = paint(widget, context, area);
            }
            Propagation::Proceed
        });
        spot.widget.connect_realize(|widget| {
            // The page below stays in reach.
            if let Some(window) = widget.window() {
                window.set_pass_through(true);
            }
        });
        web::float_over_pages(&spot.widget);
        spot.widget.hide();
        spot.widget.set_no_show_all(true);
        spot
    }

    pub fn show(self: &Rc<Self>, view: &WebView, area: Rect) {
        self.target.replace(Some((view.clone(), area)));
        self.widget.show();
        web::redraw(&self.widget, None);
        let turn = self.turn.get() + 1;
        self.turn.set(turn);
        let owner = Rc::downgrade(self);
        glib::timeout_add_local_once(SHOWN, move || {
            if let Some(spot) = owner.upgrade().filter(|spot| spot.turn.get() == turn) {
                spot.hide();
            }
        });
    }

    /// The frame in the places of the layer, which only has them once it is drawn.
    fn area(&self) -> Option<Rect> {
        let target = self.target.borrow();
        let (view, area) = target.as_ref()?;
        let (left, top) = corner_on(&self.widget, view)?;
        Some(Rect {
            x: area.x + left,
            y: area.y + top,
            ..*area
        })
    }

    pub fn hide(&self) {
        self.target.take();
        self.widget.hide();
    }
}

/// Dark on light, so that it can be seen on any page.
fn paint(
    widget: &gtk::DrawingArea,
    context: &cairo::Context,
    area: Rect,
) -> Result<(), cairo::Error> {
    let (x, y) = (area.x - AWAY, area.y - AWAY);
    let (width, height) = (area.width + 2.0 * AWAY, area.height + 2.0 * AWAY);
    let quarter = std::f64::consts::FRAC_PI_2;
    let turns = [
        (x + width - CORNER, y + CORNER, -quarter),
        (x + width - CORNER, y + height - CORNER, 0.0),
        (x + CORNER, y + height - CORNER, quarter),
        (x + CORNER, y + CORNER, 2.0 * quarter),
    ];
    context.scale(scale(), scale());
    context.new_path();
    for (x, y, from) in turns {
        context.arc(x, y, CORNER, from, from + quarter);
    }
    context.close_path();
    for (name, line) in [("raised", 6.0), ("ink", 2.0)] {
        let color = color(widget, name);
        context.set_source_rgba(color.red(), color.green(), color.blue(), color.alpha());
        context.set_line_width(line);
        context.stroke_preserve()?;
    }
    Ok(())
}
