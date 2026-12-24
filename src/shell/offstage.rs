//! The place of a hidden browser's pages. GTK has an offscreen window of its own, but
//! the engine takes pages in it for not being in a window at all and never starts their
//! video and sound. This is an ordinary window to the engine that no desktop shows.

use gtk::gdk;
use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

#[derive(Default)]
pub struct Hidden;

#[glib::object_subclass]
impl ObjectSubclass for Hidden {
    const NAME: &'static str = "BrowaiOffstage";
    type Type = Offstage;
    type ParentType = gtk::Window;
}

impl ObjectImpl for Hidden {}
impl BinImpl for Hidden {}
impl WindowImpl for Hidden {}

impl ContainerImpl for Hidden {
    /// The pages decide the size; there is no desktop to ask.
    fn check_resize(&self) {
        let window = self.obj();
        if let Some(child) = window.child().filter(|_| window.is_visible()) {
            let (size, _) = child.preferred_size();
            let area = gtk::Allocation::new(0, 0, size.width.max(1), size.height.max(1));
            window.size_allocate(&area);
        }
    }
}

impl WidgetImpl for Hidden {
    fn realize(&self) {
        let window = self.obj();
        let area = window.allocation();
        let surface = gdk::Window::new(
            None,
            &gdk::WindowAttr {
                event_mask: window.events() | gdk::EventMask::EXPOSURE_MASK,
                width: area.width(),
                height: area.height(),
                visual: window.visual(),
                window_type: gdk::WindowType::Offscreen,
                ..Default::default()
            },
        );
        window.set_realized(true);
        window.register_window(&surface);
        if let Some(child) = window.child() {
            child.set_parent_window(&surface);
        }
        window.set_window(surface);
    }

    fn map(&self) {
        let window = self.obj();
        window.set_mapped(true);
        if let Some(child) = window.child().filter(|child| child.is_visible()) {
            child.map();
        }
        if let Some(surface) = window.window() {
            surface.show();
        }
    }

    fn unmap(&self) {
        let window = self.obj();
        window.set_mapped(false);
        if let Some(surface) = window.window() {
            surface.hide();
        }
        if let Some(child) = window.child() {
            child.unmap();
        }
    }

    fn size_allocate(&self, area: &gtk::Allocation) {
        let window = self.obj();
        window.set_allocation(area);
        if let Some(surface) = window.window() {
            surface.move_resize(0, 0, area.width(), area.height());
        }
        if let Some(child) = window.child().filter(|child| child.is_visible()) {
            child.size_allocate(area);
        }
    }
}

glib::wrapper! {
    pub struct Offstage(ObjectSubclass<Hidden>)
        @extends gtk::Window, gtk::Bin, gtk::Container, gtk::Widget,
        @implements gtk::Buildable;
}

impl Offstage {
    pub fn new() -> Self {
        glib::Object::new()
    }
}
