//! The signs on the buttons: Browai's own, drawn as lines, so that they look the same on every
//! system and are sharp on every screen.

use crate::shell::size::px;
use gtk::cairo::{Context, Error, LineCap, LineJoin};
use gtk::prelude::*;
use std::f64::consts::PI;

/// Every sign is drawn on a square of this size, in the units of its lines.
const GRID: f64 = 16.0;
const WEIGHT: f64 = 1.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    /// A window of its own.
    Apart,
    Back,
    /// The lower part of the window.
    Below,
    Clock,
    Close,
    Copy,
    Desktop,
    Down,
    Enlarge,
    Forward,
    Key,
    Less,
    Muted,
    Person,
    Phone,
    Plus,
    Record,
    Reload,
    Restore,
    Settings,
    Sidebar,
    Sound,
    Star,
    StarFilled,
    Tablet,
    Turn,
    Unfold,
    Up,
}

/// One line of a sign. Angles are in degrees, clockwise from the right.
enum Line {
    /// Straight from point to point.
    Path(&'static [(f64, f64)]),
    /// The same, closed.
    Shape(&'static [(f64, f64)]),
    /// Middle, radius, and from which angle to which.
    Arc(f64, f64, f64, f64, f64),
    /// A rectangle with round corners: its place, its size and their radius.
    Card(f64, f64, f64, f64, f64),
}

use Line::{Arc, Card, Path, Shape};

const STAR: Line = Shape(&[
    (8.0, 2.2),
    (9.79, 5.84),
    (13.8, 6.42),
    (10.9, 9.24),
    (11.58, 13.23),
    (8.0, 11.35),
    (4.42, 13.23),
    (5.1, 9.24),
    (2.2, 6.42),
    (6.21, 5.84),
]);
const SPEAKER: Line = Shape(&[
    (2.25, 6.25),
    (4.75, 6.25),
    (8.0, 3.5),
    (8.0, 12.5),
    (4.75, 9.75),
    (2.25, 9.75),
]);

/// The lines of every icon, in the order of `Icon`.
const SIGNS: &[(Icon, &[Line])] = &[
    (
        Icon::Apart,
        &[
            Path(&[
                (6.25, 3.25),
                (3.25, 3.25),
                (3.25, 12.75),
                (12.75, 12.75),
                (12.75, 9.75),
            ]),
            Path(&[(9.25, 2.75), (13.25, 2.75), (13.25, 6.75)]),
            Path(&[(13.0, 3.0), (7.75, 8.25)]),
        ],
    ),
    (
        Icon::Back,
        &[
            Path(&[(12.75, 8.0), (3.5, 8.0)]),
            Path(&[(7.5, 4.0), (3.5, 8.0), (7.5, 12.0)]),
        ],
    ),
    (
        Icon::Below,
        &[
            Card(2.0, 3.0, 12.0, 10.0, 2.0),
            Path(&[(2.0, 9.0), (14.0, 9.0)]),
        ],
    ),
    (
        Icon::Clock,
        &[
            Arc(8.0, 8.0, 5.75, 0.0, 360.0),
            Path(&[(8.0, 5.0), (8.0, 8.0), (10.25, 9.25)]),
        ],
    ),
    (
        Icon::Close,
        &[
            Path(&[(4.25, 4.25), (11.75, 11.75)]),
            Path(&[(11.75, 4.25), (4.25, 11.75)]),
        ],
    ),
    (
        Icon::Copy,
        &[
            Card(5.75, 5.75, 7.75, 7.75, 1.75),
            Path(&[
                (3.25, 10.25),
                (2.5, 9.5),
                (2.5, 3.25),
                (3.25, 2.5),
                (9.5, 2.5),
                (10.25, 3.25),
            ]),
        ],
    ),
    (
        Icon::Desktop,
        &[
            Card(1.75, 2.75, 12.5, 8.25, 1.75),
            Path(&[(5.5, 13.5), (10.5, 13.5)]),
        ],
    ),
    (Icon::Down, &[Path(&[(4.0, 6.0), (8.0, 10.0), (12.0, 6.0)])]),
    (
        Icon::Enlarge,
        &[
            Path(&[(8.75, 3.5), (12.5, 3.5), (12.5, 7.25)]),
            Path(&[(7.25, 12.5), (3.5, 12.5), (3.5, 8.75)]),
        ],
    ),
    (
        Icon::Forward,
        &[
            Path(&[(3.25, 8.0), (12.5, 8.0)]),
            Path(&[(8.5, 4.0), (12.5, 8.0), (8.5, 12.0)]),
        ],
    ),
    (
        Icon::Key,
        &[
            Arc(5.25, 10.75, 2.75, 0.0, 360.0),
            Path(&[(7.25, 8.75), (13.25, 2.75)]),
            Path(&[(10.75, 5.25), (12.75, 7.25)]),
        ],
    ),
    (Icon::Less, &[Path(&[(3.5, 8.0), (12.5, 8.0)])]),
    (
        Icon::Muted,
        &[
            SPEAKER,
            Path(&[(10.75, 6.25), (14.25, 9.75)]),
            Path(&[(14.25, 6.25), (10.75, 9.75)]),
        ],
    ),
    (
        Icon::Person,
        &[
            Arc(8.0, 5.25, 2.75, 0.0, 360.0),
            Arc(8.0, 15.0, 5.25, 198.0, 342.0),
        ],
    ),
    (
        Icon::Phone,
        &[
            Card(4.5, 1.75, 7.0, 12.5, 1.75),
            Path(&[(7.4, 11.75), (8.6, 11.75)]),
        ],
    ),
    (
        Icon::Plus,
        &[
            Path(&[(8.0, 3.5), (8.0, 12.5)]),
            Path(&[(3.5, 8.0), (12.5, 8.0)]),
        ],
    ),
    (
        Icon::Record,
        &[
            Arc(8.0, 8.0, 5.75, 0.0, 360.0),
            Arc(8.0, 8.0, 1.75, 0.0, 360.0),
        ],
    ),
    (
        Icon::Reload,
        &[
            Arc(8.0, 8.0, 5.25, 20.0, 322.0),
            Path(&[(12.75, 2.25), (12.75, 5.5), (9.5, 5.5)]),
        ],
    ),
    (
        Icon::Restore,
        &[
            Path(&[(9.0, 3.25), (9.0, 7.0), (12.75, 7.0)]),
            Path(&[(3.25, 9.0), (7.0, 9.0), (7.0, 12.75)]),
        ],
    ),
    (
        Icon::Settings,
        &[
            Path(&[(2.25, 5.0), (8.25, 5.0)]),
            Arc(10.25, 5.0, 2.0, 0.0, 360.0),
            Path(&[(12.25, 5.0), (13.75, 5.0)]),
            Path(&[(2.25, 11.0), (3.75, 11.0)]),
            Arc(5.75, 11.0, 2.0, 0.0, 360.0),
            Path(&[(7.75, 11.0), (13.75, 11.0)]),
        ],
    ),
    (
        Icon::Sidebar,
        &[
            Card(2.0, 3.0, 12.0, 10.0, 2.0),
            Path(&[(6.5, 3.0), (6.5, 13.0)]),
        ],
    ),
    (
        Icon::Sound,
        &[
            SPEAKER,
            Arc(8.0, 8.0, 2.75, -40.0, 40.0),
            Arc(8.0, 8.0, 5.5, -42.0, 42.0),
        ],
    ),
    (Icon::Star, &[STAR]),
    (Icon::StarFilled, &[STAR]),
    (
        Icon::Tablet,
        &[
            Card(3.0, 1.75, 10.0, 12.5, 1.75),
            Path(&[(7.0, 11.75), (9.0, 11.75)]),
        ],
    ),
    (
        Icon::Turn,
        &[
            Card(2.0, 8.0, 9.25, 5.75, 1.5),
            Arc(8.0, 7.75, 5.25, 270.0, 352.0),
            Path(&[(11.0, 5.75), (13.2, 7.75), (15.0, 5.5)]),
        ],
    ),
    (
        Icon::Unfold,
        &[
            Card(1.75, 3.0, 12.5, 10.0, 2.0),
            Path(&[(8.0, 5.0), (8.0, 6.25)]),
            Path(&[(8.0, 9.75), (8.0, 11.0)]),
        ],
    ),
    (Icon::Up, &[Path(&[(4.0, 10.0), (8.0, 6.0), (12.0, 10.0)])]),
];

/// None is left out and none is at the place of another.
const _: () = {
    assert!(SIGNS.len() == Icon::Up as usize + 1);
    let mut place = 0;
    while place < SIGNS.len() {
        assert!(SIGNS[place].0 as usize == place);
        place += 1;
    }
};

impl Icon {
    fn lines(self) -> &'static [Line] {
        SIGNS[self as usize].1
    }

    /// Draws it into a square of `size` with the colour that is set.
    fn draw(self, cr: &Context, size: f64) -> Result<(), Error> {
        cr.scale(size / GRID, size / GRID);
        cr.set_line_width(WEIGHT);
        cr.set_line_cap(LineCap::Round);
        cr.set_line_join(LineJoin::Round);
        for line in self.lines() {
            line.trace(cr);
            if self == Self::StarFilled {
                cr.fill_preserve()?;
            }
            cr.stroke()?;
        }
        Ok(())
    }
}

impl Line {
    fn trace(&self, cr: &Context) {
        cr.new_path();
        match *self {
            Path(points) | Shape(points) => {
                for (x, y) in points {
                    cr.line_to(*x, *y);
                }
                if matches!(self, Shape(_)) {
                    cr.close_path();
                }
            }
            Arc(x, y, radius, from, to) => {
                cr.arc(x, y, radius, from.to_radians(), to.to_radians());
            }
            Card(x, y, width, height, radius) => {
                let (right, below) = (x + width - radius, y + height - radius);
                let corners = [
                    (right, y + radius),
                    (right, below),
                    (x + radius, below),
                    (x + radius, y + radius),
                ];
                for (turn, (x, y)) in (-1..).zip(corners) {
                    let from = f64::from(turn) * PI / 2.0;
                    cr.arc(x, y, radius, from, from + PI / 2.0);
                }
                cr.close_path();
            }
        }
    }
}

/// The sign as a part of the window. It has the colour of the text around it.
pub fn image(icon: Icon, size: i32) -> gtk::Image {
    let size = px(size);
    let image = gtk::Image::new();
    image.set_size_request(size, size);
    // After the ground that a style may give it.
    image.connect_local("draw", true, move |values| {
        let sign = values[0].get::<gtk::Image>().ok()?;
        let cr = values[1].get::<Context>().ok()?;
        let color = sign.style_context().color(sign.state_flags());
        cr.set_source_rgba(color.red(), color.green(), color.blue(), color.alpha());
        let room = |all: i32| f64::from(all - size) / 2.0;
        cr.translate(room(sign.allocated_width()), room(sign.allocated_height()));
        // What cannot be drawn is missing; there is nobody to tell.
        let _ = icon.draw(&cr, f64::from(size));
        Some(false.to_value())
    });
    image
}
