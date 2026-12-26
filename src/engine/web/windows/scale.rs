//! How large the desktop wants everything. GTK only enlarges by whole numbers, and Windows by
//! quarters.

use super::view::WebView;
use gtk::gdk::prelude::*;
use gtk::prelude::*;
use std::sync::OnceLock;
use windows::Win32::UI::HiDpi::GetDpiForSystem;

/// The dots of an inch on a screen that enlarges nothing.
const PLAIN: f64 = 96.0;

/// How much larger than written the desktop wants the window, beyond what GTK does itself.
/// It stays the same while the program runs, as GTK takes it from the main screen once.
pub fn scale() -> f64 {
    static SCALE: OnceLock<f64> = OnceLock::new();
    *SCALE.get_or_init(|| {
        // SAFETY: only asks for a number.
        let wanted = f64::from(unsafe { GetDpiForSystem() }) / PLAIN;
        let screen = gtk::gdk::Display::default().and_then(|display| display.monitor(0));
        let by_gtk = screen.map_or(1, |screen| screen.scale_factor().max(1));
        (wanted / f64::from(by_gtk)).max(1.0)
    })
}

/// The pixels of a picture of a page for each point of the page.
pub fn density(view: &WebView) -> f64 {
    f64::from(view.scale_factor()) * scale()
}
