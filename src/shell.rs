//! Where pages are shown.

use gtk::prelude::*;

/// Holds the pages of all awake tabs; only the active one is visible and kept busy.
pub struct Shell {
    pub pages: gtk::Stack,
    pub hidden: bool,
    window: gtk::Window,
}

impl Shell {
    /// Renders without appearing on the desktop.
    pub fn hidden((width, height): (i32, i32)) -> Self {
        let window = gtk::OffscreenWindow::new();
        window.set_default_size(width, height);
        let pages = gtk::Stack::new();
        pages.set_size_request(width, height);
        window.add(&pages);
        window.show_all();
        Self {
            pages,
            hidden: true,
            window: window.upcast(),
        }
    }

    pub fn close(&self) {
        self.window.hide();
    }
}
