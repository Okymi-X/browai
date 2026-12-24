//! The few WebKit calls the bindings do not wrap.

use gtk::glib::{self, translate::ToGlibPtr};
use javascriptcore::{Context, Value as JsValue};
use webkit2gtk::{AuthenticationRequest, Credential};
use webkit2gtk_sys as ffi;

/// Answers a sign-in request with a user name and password.
pub fn authenticate(request: &AuthenticationRequest, credential: &Credential) {
    let credential: *const ffi::WebKitCredential = credential.to_glib_none().0;
    // SAFETY: both pointers come from live wrappers and the call copies the credential.
    unsafe {
        ffi::webkit_authentication_request_authenticate(
            request.to_glib_none().0,
            credential.cast_mut(),
        );
    }
}

/// A frame waiting for its next command. The bindings do not wrap this type.
pub struct Reply(*mut ffi::WebKitScriptMessageReply);

impl Reply {
    pub fn take(value: &glib::Value) -> Option<Self> {
        // SAFETY: the signal passes a boxed WebKitScriptMessageReply as this argument;
        // it is checked for null, and the reference taken here is released in `drop`.
        unsafe {
            let raw = glib::gobject_ffi::g_value_get_boxed(value.to_glib_none().0);
            (!raw.is_null()).then(|| Self(ffi::webkit_script_message_reply_ref(raw.cast())))
        }
    }

    pub fn send(self, text: &str) {
        let value = JsValue::new_string(&Context::new(), Some(text));
        // SAFETY: `self.0` holds a valid reference and `value` outlives the call.
        unsafe { ffi::webkit_script_message_reply_return_value(self.0, value.to_glib_none().0) }
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        // SAFETY: releases the one reference taken in `take`.
        unsafe { ffi::webkit_script_message_reply_unref(self.0) }
    }
}
