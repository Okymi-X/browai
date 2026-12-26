//! Pages find a finger instead of a mouse while they are shown as on a phone.
//!
//! The engine asks the seat of the desktop what there is to point with, and tells its pages:
//! scripts and style sheets go by that. So this program answers in the place of the seat.

use gtk::gdk::{self, ffi, prelude::*};
use std::ffi::{c_char, c_void};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use webkit2gtk::{
    UserContentInjectedFrames, UserContentManagerExt, UserScript, UserScriptInjectionTime, WebView,
    WebViewExt,
};

/// The one thing the engine never says, as it knows the finger only of other systems.
const FINGERS: &str = "Object.defineProperty(Navigator.prototype, 'maxTouchPoints',
    { get: function maxTouchPoints() { return 5; }, configurable: true, enumerable: true });";

const POINTING: ffi::GdkSeatCapabilities = ffi::GDK_SEAT_CAPABILITY_ALL_POINTING;
/// Look in what was loaded after this program.
const NEXT: isize = -1;

static BY_FINGER: AtomicBool = AtomicBool::new(false);

type Capabilities = unsafe extern "C" fn(*mut ffi::GdkSeat) -> ffi::GdkSeatCapabilities;

unsafe extern "C" {
    fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
}

thread_local! {
    static SCRIPT: UserScript = UserScript::new(
        FINGERS,
        UserContentInjectedFrames::AllFrames,
        UserScriptInjectionTime::Start,
        &[],
        &[],
    );
}

/// Gives a page the number of fingers it can count on.
pub fn be_touched(view: &WebView, by_finger: bool) {
    if let Some(manager) = view.user_content_manager() {
        SCRIPT.with(|script| {
            manager.remove_script(script);
            if by_finger {
                manager.add_script(script);
            }
        });
    }
}

/// Says to the engine what there is to point with. Returns whether pages need a new process to
/// find it: some of it the engine looks at only once, when a process starts.
pub fn point_by_finger(by_finger: bool) -> bool {
    if BY_FINGER.swap(by_finger, Ordering::Relaxed) == by_finger {
        return false;
    }
    // The engine asks the seat again when something is plugged in.
    let seat = gdk::Display::default().and_then(|display| display.default_seat());
    if let Some((seat, pointer)) = seat.and_then(|seat| seat.pointer().map(|it| (seat, it))) {
        seat.emit_by_name::<()>("device-added", &[&pointer]);
    }
    true
}

/// Takes the place of the function of this name in GDK, for all of this program.
///
/// # Safety
/// As for the one of GDK: `seat` is a seat.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gdk_seat_get_capabilities(
    seat: *mut ffi::GdkSeat,
) -> ffi::GdkSeatCapabilities {
    static REAL: OnceLock<Option<Capabilities>> = OnceLock::new();
    let real = REAL.get_or_init(|| {
        // SAFETY: the name ends with a zero, and the function found has this signature: it
        // is the one of GDK, which this program is linked with.
        unsafe {
            let found = dlsym(
                std::ptr::without_provenance_mut(NEXT.cast_unsigned()),
                c"gdk_seat_get_capabilities".as_ptr(),
            );
            (!found.is_null()).then(|| std::mem::transmute::<*mut c_void, Capabilities>(found))
        }
    });
    // SAFETY: the seat is handed on as it came.
    let all = real.map_or(0, |real| unsafe { real(seat) });
    if BY_FINGER.load(Ordering::Relaxed) {
        (all & !POINTING) | ffi::GDK_SEAT_CAPABILITY_TOUCH
    } else {
        all
    }
}
