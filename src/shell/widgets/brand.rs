//! The logo in the window. The files come from `brand/build.py`.

use crate::shell::size::px;
use crate::shell::theme::is_dark;
use gtk::cairo::Surface;
use gtk::gdk::prelude::*;
use gtk::gdk_pixbuf::{InterpType, Pixbuf};
use gtk::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

const CURSOR: &[u8] = include_bytes!("../../../brand/cursor.png");
const FAVICON: &[u8] = include_bytes!("../../../brand/favicon.png");
const LOGO: &[u8] = include_bytes!("../../../brand/logo.png");
const LOGO_ON_DARK: &[u8] = include_bytes!("../../../brand/logo-dark.png");
/// Pictures have twice the pixels they are shown with, to be sharp on every screen.
const DENSITY: i32 = 2;

fn picture(file: &'static [u8]) -> Pixbuf {
    Pixbuf::from_read(file).expect("the pictures in the program are valid")
}

/// The parts of the cursor, side by side.
pub fn cursor() -> Option<Surface> {
    picture(CURSOR).create_surface(1, None::<&gtk::gdk::Window>)
}

/// The picture, that many points wide. Its height follows.
fn wide(picture: Pixbuf, points: i32) -> Option<Surface> {
    let width = px(points) * DENSITY;
    let height = width * picture.height() / picture.width();
    // Without memory for a copy of this size the picture is shown as it is.
    let sized = (width != picture.width())
        .then(|| picture.scale_simple(width, height, InterpType::Bilinear));
    let shown = sized.flatten().unwrap_or(picture);
    shown.create_surface(DENSITY, None::<&gtk::gdk::Window>)
}

/// Stands for a tab that shows nothing yet.
pub fn icon(size: i32) -> gtk::Image {
    gtk::Image::from_surface(wide(picture(FAVICON), size).as_ref())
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
        let middle = gtk::Box::new(gtk::Orientation::Vertical, px(28));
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
        let surface = file.map(picture).and_then(|logo| {
            let points = logo.width() / DENSITY;
            wide(logo, points)
        });
        logo.set_from_surface(surface.as_ref());
    }
}
