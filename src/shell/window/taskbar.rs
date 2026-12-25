//! The taskbar of Windows, which goes behind a window that covers the screen.

use crate::engine::web;
use gtk::prelude::*;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::UI::WindowsAndMessaging::{RemovePropW, SetPropW};
use windows::core::{PCWSTR, w};

/// The name under which the taskbar looks whether a window leaves it in front.
const LEAVES_IT: PCWSTR = w!("NonRudeHWND");

/// Keeps the taskbar in front of the window, or lets the window cover it. Windows takes the
/// size of a window for a sign of full screen, and ours counts its shadow as part of it.
pub fn stay_in_front(window: &gtk::Window, stays: bool) {
    let Some(window) = window.window() else {
        return;
    };
    let window = web::handle(&window);
    // SAFETY: the window is alive, and the value is a mark that nothing follows as an address.
    let marked = unsafe {
        if stays {
            SetPropW(
                window,
                LEAVES_IT,
                Some(HANDLE(std::ptr::without_provenance_mut(1))),
            )
        } else {
            RemovePropW(window, LEAVES_IT).map(drop)
        }
    };
    if let Err(error) = marked {
        eprintln!("browai: the taskbar was not told about the window: {error}");
    }
}
