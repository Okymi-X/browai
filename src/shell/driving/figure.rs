//! The figure of the logo as a cursor. Its parts move against each other.

use crate::shell::widgets::brand;
use gtk::cairo::{Context, Error, Surface};
use std::f64::consts::PI;

/// Height of the whole figure, with its white edge.
const HEIGHT: f64 = 46.0;
/// The parts lie side by side in places of this size, in the units of the logo.
const PLACE: (f64, f64) = (472.5, 567.0);
/// Height of the picture in its own pixels.
const PIXELS: f64 = 144.0;
/// Points of the figure within its place.
const TIP: (f64, f64) = (37.0, 115.0);
const NECK: (f64, f64) = (199.0, 160.0);
const EYES: f64 = 283.5;
const MOUTH: f64 = 333.0;
/// How far the eyes go in the face.
const GAZE: (f64, f64) = (33.0, 25.0);

/// The parts in the picture, from left to right.
#[derive(Clone, Copy)]
enum Part {
    AntennaEdge,
    BodyEdge,
    Antenna,
    Body,
    Eyes,
    Mouth,
}

/// How the figure holds itself. Angles are clockwise.
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    /// Of the whole body, around the tip.
    pub lean: f64,
    pub antenna: f64,
    pub size: f64,
    /// Where it looks, from -1 to 1 to the right and down.
    pub gaze: (f64, f64),
    /// How far the eyes are open.
    pub lids: f64,
    /// 1 smiles, -1 is the opposite.
    pub mouth: f64,
}

impl Default for Pose {
    fn default() -> Self {
        Self {
            lean: 0.0,
            antenna: 0.0,
            size: 1.0,
            gaze: (0.0, 0.0),
            lids: 1.0,
            mouth: 1.0,
        }
    }
}

pub struct Figure(Option<Surface>);

impl Figure {
    pub fn new() -> Self {
        Self(brand::cursor())
    }

    /// Draws it with its tip at one point.
    pub fn draw(&self, cr: &Context, (x, y): (f64, f64), pose: &Pose) -> Result<(), Error> {
        let scale = HEIGHT / PLACE.1 * pose.size;
        if scale <= 0.0 {
            return Ok(());
        }
        cr.save()?;
        cr.translate(x, y);
        cr.rotate(pose.lean);
        cr.scale(scale, scale);
        cr.translate(-TIP.0, -TIP.1);
        let swing = |cr: &Context| {
            cr.translate(NECK.0, NECK.1);
            cr.rotate(pose.antenna.clamp(-PI / 3.0, PI / 3.0));
            cr.translate(-NECK.0, -NECK.1);
        };
        let look = |cr: &Context| cr.translate(pose.gaze.0 * GAZE.0, pose.gaze.1 * GAZE.1);
        self.part(cr, Part::AntennaEdge, swing)?;
        self.part(cr, Part::BodyEdge, |_| {})?;
        self.part(cr, Part::Antenna, swing)?;
        self.part(cr, Part::Body, |_| {})?;
        self.part(cr, Part::Eyes, |cr| {
            look(cr);
            flatten(cr, EYES, pose.lids.clamp(0.1, 1.2));
        })?;
        self.part(cr, Part::Mouth, |cr| {
            look(cr);
            flatten(cr, MOUTH, pose.mouth);
        })?;
        cr.restore()
    }

    fn part(&self, cr: &Context, part: Part, place: impl Fn(&Context)) -> Result<(), Error> {
        let Some(parts) = &self.0 else {
            return Ok(());
        };
        cr.save()?;
        place(cr);
        let unit = PLACE.1 / PIXELS;
        cr.scale(unit, unit);
        let (width, height) = (PLACE.0 / unit, PIXELS);
        cr.set_source_surface(parts, -width * f64::from(part as u8), 0.0)?;
        cr.rectangle(0.0, 0.0, width, height);
        cr.fill()?;
        cr.restore()
    }
}

/// Makes a part less high, around a line. Nothing can be drawn without any height.
fn flatten(cr: &Context, line: f64, height: f64) {
    let least = 0.05;
    let height = if height.abs() < least { least } else { height };
    cr.translate(0.0, line);
    cr.scale(1.0, height);
    cr.translate(0.0, -line);
}
