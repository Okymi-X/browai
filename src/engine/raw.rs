//! The few calls to the engine and GTK that the bindings do not make safe.

use futures_channel::oneshot;
use gtk::glib::{
    self,
    translate::{IntoGlib, ToGlibPtr, from_glib_full},
};
use gtk::prelude::WidgetExtManual;
use javascriptcore::{Context, Value as JsValue};
use std::ffi::CStr;
use std::path::Path;
use webkit2gtk::{AuthenticationRequest, Credential, Settings, UserContentManager};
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

/// Sets a variable that the engine and its page processes read when they start.
pub fn tell_engine(name: &str, value: &str) {
    // SAFETY: only `engine::prepare` and `inspector::dress` call this, at the start of the
    // program, before GTK, the engine or any thread of ours could read the environment at
    // the same time.
    unsafe { std::env::set_var(name, value) }
}

/// Switches on parts of the engine that it has but leaves off. Unknown names do nothing, as
/// the list differs between its versions. The bindings do not wrap these types.
pub fn switch_on(settings: &Settings, names: &[&str]) {
    each_feature(|feature, name| {
        if names.contains(&name) {
            let settings = settings.to_glib_none().0;
            // SAFETY: the settings are alive, and the feature is while this runs.
            unsafe {
                ffi::webkit_settings_set_feature_enabled(settings, feature, true.into_glib());
            }
        }
    });
}

/// Whether the engine was built with this. Distributions leave parts out.
pub fn is_built_with(name: &str) -> bool {
    let mut is_there = false;
    each_feature(|_, known| is_there |= known == name);
    is_there
}

fn each_feature(mut run: impl FnMut(*mut ffi::WebKitFeature, &str)) {
    // SAFETY: the list and its features are valid until the reference received here is
    // released at the end; identifiers are strings of the features, read before that.
    unsafe {
        let list = ffi::webkit_settings_get_all_features();
        for index in 0..ffi::webkit_feature_list_get_length(list) {
            let feature = ffi::webkit_feature_list_get(list, index);
            let name = CStr::from_ptr(ffi::webkit_feature_get_identifier(feature));
            run(feature, name.to_str().unwrap_or_default());
        }
        ffi::webkit_feature_list_unref(list);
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

/// Compiled rules about what pages may load. The bindings do not wrap this type.
pub struct Filter(*mut ffi::WebKitUserContentFilter);

impl Filter {
    /// Compiles rules in the engine's JSON form and keeps the result in `folder`.
    pub async fn compile(folder: &Path, name: &str, rules: &str) -> Result<Self, glib::Error> {
        let (sender, receiver) = oneshot::channel::<Result<Self, glib::Error>>();
        let folder = folder.to_string_lossy();
        let rules = glib::Bytes::from(rules.as_bytes());
        // SAFETY: the engine copies the strings and holds its own references to the
        // store and the rules until it calls `compiled`, which it does exactly once and
        // which takes the sender back. The store made here is released after the call.
        unsafe {
            let store = ffi::webkit_user_content_filter_store_new(folder.to_glib_none().0);
            ffi::webkit_user_content_filter_store_save(
                store,
                name.to_glib_none().0,
                rules.to_glib_none().0,
                std::ptr::null_mut(),
                Some(compiled),
                Box::into_raw(Box::new(sender)).cast(),
            );
            glib::gobject_ffi::g_object_unref(store.cast());
        }
        receiver.await.unwrap_or_else(|_| {
            Err(glib::Error::new(
                gtk::gio::IOErrorEnum::Cancelled,
                "the engine gave no answer",
            ))
        })
    }
}

/// Receives what `Filter::compile` asked for.
unsafe extern "C" fn compiled(
    store: *mut glib::gobject_ffi::GObject,
    result: *mut gtk::gio::ffi::GAsyncResult,
    sender: glib::ffi::gpointer,
) {
    // SAFETY: `sender` is the box given to the engine for this one call; `finish` returns
    // a reference of our own, or null and an error that is ours to free.
    let (sender, outcome) = unsafe {
        let sender: Box<oneshot::Sender<Result<Filter, glib::Error>>> =
            Box::from_raw(sender.cast());
        let mut error = std::ptr::null_mut();
        let filter =
            ffi::webkit_user_content_filter_store_save_finish(store.cast(), result, &mut error);
        let outcome = if error.is_null() {
            Ok(Filter(filter))
        } else {
            Err(from_glib_full(error))
        };
        (sender, outcome)
    };
    // Whoever asked may have stopped waiting; then the result is dropped.
    let _ = sender.send(outcome);
}

impl Drop for Filter {
    fn drop(&mut self) {
        // SAFETY: releases the one reference `compiled` received.
        unsafe { ffi::webkit_user_content_filter_unref(self.0) }
    }
}

/// Applies these rules to the pages of `manager` instead of any earlier ones.
pub fn set_filter(manager: &UserContentManager, filter: Option<&Filter>) {
    // SAFETY: both pointers are valid for the calls, and the manager takes its own
    // reference to the filter.
    unsafe {
        ffi::webkit_user_content_manager_remove_all_filters(manager.to_glib_none().0);
        if let Some(filter) = filter {
            ffi::webkit_user_content_manager_add_filter(manager.to_glib_none().0, filter.0);
        }
    }
}

/// Takes a window away for good. GTK keeps every window until it is told this.
pub fn destroy(window: gtk::Window) {
    // SAFETY: the caller gives the window away, and what held on to it only finds it closed.
    unsafe { window.destroy() }
}
