//! WebKitGTK, and what the browser needs of it beyond its own calls.

mod asking;
mod channel;
mod doing;
mod filter;
mod first;
mod start;
mod touch;

pub use asking::{sign_in, wish};
pub use channel::{Reply, open_channel};
pub use doing::{
    float_over_pages, is_public_suffix, lag, let_person_in, lie_over_pages, notch_length, on_focus,
    on_shortcut, on_silence, print_to, redraw, run_script, save_page,
};
pub use filter::{Filter, set_filter};
pub use first::FirstScript;
pub use gtk::gio::TlsCertificate;
pub use start::{can_call, new_settings, prepare, web_context};
pub use touch::{be_touched, point_by_finger};
pub use webkit2gtk::*;

/// Whether the tools for developers leave room for buttons in their upper right corner. Our
/// style sheet for them does.
pub const TOOLS_LEAVE_CORNER: bool = true;

/// Whether the engine lets pages use the passkeys of the system.
pub const HAS_PASSKEYS: bool = false;

/// How much larger than written the desktop wants the window, beyond what GTK does itself.
/// Here GTK does all of it.
pub fn scale() -> f64 {
    1.0
}

/// The pixels of a picture of a page for each point of the page.
pub fn density(view: &WebView) -> f64 {
    f64::from(gtk::prelude::WidgetExt::scale_factor(view))
}

/// Pages follow the theme of GTK here without being told.
pub fn show_dark(_: &WebContext, _: bool) {}
