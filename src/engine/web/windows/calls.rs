//! Calling the engine, and being called by it.

use std::cell::RefCell;
use std::rc::Rc;
use webview2_com::CoTaskMemPWSTR;
use windows::core::{PWSTR, Result};

/// Calls the engine. The bindings mark every one of its calls as unsafe, since they cannot
/// know what is done with pointers.
///
/// SAFETY: the engine is only used on the thread of GTK, where its objects are made; an
/// object is alive as long as it is held, by reference counting; what a pointer leads to
/// outlives the call it is given to; and the engine copies what it keeps.
macro_rules! com {
    ($call:expr) => {
        unsafe { $call }
    };
}

/// A text the engine hands over; empty when it does not.
pub fn text(read: impl FnOnce(*mut PWSTR) -> Result<()>) -> String {
    let mut raw = PWSTR::null();
    match read(&mut raw) {
        // Taking it over also frees it.
        Ok(()) if !raw.is_null() => CoTaskMemPWSTR::from(raw).to_string(),
        _ => String::new(),
    }
}

/// A number or a yes or no the engine hands over.
pub fn value<T: Default>(read: impl FnOnce(*mut T) -> Result<()>) -> T {
    let mut value = T::default();
    match read(&mut value) {
        Ok(()) => value,
        Err(_) => T::default(),
    }
}

/// Says when the engine did not do something that nothing depends on.
pub fn tried(result: Result<()>, what: &str) {
    if let Err(error) = result {
        eprintln!("browai: the engine did not {what}: {error}");
    }
}

/// Those who want to be told of one thing, in the order they came.
pub struct Hooks<F: ?Sized>(RefCell<Vec<Rc<F>>>);

impl<F: ?Sized> Default for Hooks<F> {
    fn default() -> Self {
        Self(RefCell::default())
    }
}

impl<F: ?Sized> Hooks<F> {
    pub fn add(&self, hook: Rc<F>) {
        self.0.borrow_mut().push(hook);
    }

    /// A copy, because whoever is told may add others.
    pub fn all(&self) -> Vec<Rc<F>> {
        self.0.borrow().clone()
    }
}
