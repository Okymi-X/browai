//! The logo in the window. The files come from `brand/build.py`.

use gtk::cairo::Context;
use gtk::gdk::prelude::*;
use gtk::gdk_pixbuf::{InterpType, Pixbuf};
use gtk::prelude::*;

const CURSOR: &[u8] = include_bytes!("../../brand/cursor.png");
const FAVICON: &[u8] = include_bytes!("../../brand/favicon.png");
const LOGO: &[u8] = include_bytes!("../../brand/logo.png");
/// Where the tip is in the picture of the cursor, as parts of its height.
const TIP: (f64, f64) = (0.065, 0.203);
/// Pictures have twice the pixels they are shown with, to be sharp on every screen.
const DENSITY: i32 = 2;

fn picture(file: &'static [u8]) -> Pixbuf {
    Pixbuf::from_read(file).expect("the pictures in the program are valid")
}

/// The mark of the logo, which is a pointer, with its tip at one point.
pub struct Pointer(Pixbuf);

impl Pointer {
    pub fn new() -> Self {
        Self(picture(CURSOR))
    }

    pub fn draw(
        &self,
        cr: &Context,
        (x, y): (f64, f64),
        height: f64,
    ) -> Result<(), gtk::cairo::Error> {
        let scale = height / f64::from(self.0.height());
        cr.save()?;
        cr.translate(x - TIP.0 * height, y - TIP.1 * height);
        cr.scale(scale, scale);
        cr.set_source_pixbuf(&self.0, 0.0, 0.0);
        cr.paint()?;
        cr.restore()
    }
}

fn dense(picture: &Pixbuf) -> gtk::Image {
    let surface = picture.create_surface(DENSITY, None::<&gtk::gdk::Window>);
    gtk::Image::from_surface(surface.as_ref())
}

/// Stands for a tab that shows nothing yet.
pub fn icon(size: i32) -> gtk::Image {
    let icon = picture(FAVICON);
    let size = size * DENSITY;
    // Without memory for a small copy the picture is shown as it is.
    dense(
        &icon
            .scale_simple(size, size, InterpType::Bilinear)
            .unwrap_or(icon),
    )
}

/// What an empty page shows.
pub struct Welcome {
    pub widget: gtk::Box,
    hint: gtk::Label,
}

impl Welcome {
    pub fn new() -> Self {
        let welcome = Self {
            widget: gtk::Box::new(gtk::Orientation::Vertical, 28),
            hint: gtk::Label::new(Some("Press Ctrl+L to search or enter an address")),
        };
        welcome.widget.style_context().add_class("welcome");
        welcome.widget.add(&dense(&picture(LOGO)));
        welcome.widget.add(&welcome.hint);
        welcome.widget.set_halign(gtk::Align::Center);
        welcome.widget.set_valign(gtk::Align::Center);
        welcome.widget.show_all();
        welcome.widget.set_no_show_all(true);
        welcome
    }

    /// The hint is for the person, who cannot follow it while the AI drives.
    pub fn update(&self, is_empty: bool, is_driven: bool) {
        self.widget.set_visible(is_empty);
        self.hint.set_opacity(if is_driven { 0.0 } else { 1.0 });
    }
}
