//! The few calls to GTK and the system that the bindings do not make safe. Those to the
//! engine are in `web`.

use gtk::prelude::WidgetExtManual;

/// Sets a variable that the engine and its page processes read when they start.
#[cfg(target_os = "linux")]
pub fn tell_engine(name: &str, value: &str) {
    // SAFETY: only `engine::prepare` and `looks::dress` call this, at the start of the
    // program, before GTK, the engine or any thread of ours could read the environment at
    // the same time.
    unsafe { std::env::set_var(name, value) }
}

/// Takes a window away for good. GTK keeps every window until it is told this.
pub fn destroy(window: gtk::Window) {
    // SAFETY: the caller gives the window away, and what held on to it only finds it closed.
    unsafe { window.destroy() }
}
