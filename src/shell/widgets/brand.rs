//! The logo in the window. The files come from `brand/build.py`.

use crate::shell::is_dark;
use gtk::cairo::{Context, Surface};
use gtk::gdk::prelude::*;
use gtk::gdk_pixbuf::{InterpType, Pixbuf};
use gtk::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

const CURSOR: &[u8] = include_bytes!("../../../brand/cursor.png");
const FAVICON: &[u8] = include_bytes!("../../../brand/favicon.png");
const LOGO: &[u8] = include_bytes!("../../../brand/logo.png");
const LOGO_ON_DARK: &[u8] = include_bytes!("../../../brand/logo-dark.png");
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

fn dense(picture: &Pixbuf) -> Option<Surface> {
    picture.create_surface(DENSITY, None::<&gtk::gdk::Window>)
}

/// Stands for a tab that shows nothing yet.
pub fn icon(size: i32) -> gtk::Image {
    let icon = picture(FAVICON);
    let size = size * DENSITY;
    // Without memory for a small copy the picture is shown as it is.
    let small = icon.scale_simple(size, size, InterpType::Bilinear);
    gtk::Image::from_surface(dense(&small.unwrap_or(icon)).as_ref())
}

/// Names a window and gives it the logo. Desktops that know the program take it from their
/// own theme, and the others get the picture.
pub fn name_window(window: &gtk::Window, title: &str) {
    window.set_title(title);
    gtk::Window::set_default_icon(&picture(FAVICON));
    window.set_icon_name(Some("browai"));
}

/// Covers a page that shows nothing yet.
pub struct Welcome {
    pub widget: gtk::Box,
    logo: gtk::Image,
    hint: gtk::Label,
    /// Whether the logo there is now is the one for dark ground.
    drawn: Rc<Cell<Option<bool>>>,
}

impl Welcome {
    pub fn new() -> Self {
        let welcome = Self {
            widget: gtk::Box::new(gtk::Orientation::Vertical, 0),
            logo: gtk::Image::new(),
            hint: gtk::Label::new(Some("Press Ctrl+L to search or enter an address")),
            drawn: Rc::default(),
        };
        welcome.hint.set_line_wrap(true);
        welcome.hint.set_justify(gtk::Justification::Center);
        let middle = gtk::Box::new(gtk::Orientation::Vertical, 28);
        middle.set_halign(gtk::Align::Center);
        middle.set_valign(gtk::Align::Center);
        middle.add(&welcome.logo);
        middle.add(&welcome.hint);
        welcome.widget.pack_start(&middle, true, true, 0);
        welcome.widget.style_context().add_class("welcome");
        welcome.widget.show_all();
        welcome.widget.hide();
        welcome.widget.set_no_show_all(true);
        // The desktop can turn dark while the page is there.
        let drawn = welcome.drawn.clone();
        welcome.logo.connect_style_updated(move |logo| {
            if drawn.get().is_some() {
                draw(logo, &drawn, true);
            }
        });
        welcome
    }

    /// The hint is for the person, who cannot follow it while the AI drives.
    pub fn update(&self, is_empty: bool, is_driven: bool) {
        self.widget.set_visible(is_empty);
        self.hint.set_opacity(if is_driven { 0.0 } else { 1.0 });
        draw(&self.logo, &self.drawn, is_empty);
    }
}

/// Puts the logo there that is seen on the ground of the window, or takes it away.
fn draw(logo: &gtk::Image, drawn: &Cell<Option<bool>>, is_wanted: bool) {
    let wanted = is_wanted.then(is_dark);
    if drawn.replace(wanted) != wanted {
        let file = wanted.map(|is_dark| if is_dark { LOGO_ON_DARK } else { LOGO });
        let surface = file.and_then(|file| dense(&picture(file)));
        logo.set_from_surface(surface.as_ref());
    }
}
