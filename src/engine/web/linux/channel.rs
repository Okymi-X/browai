//! The private channel to the scripts of the browser, in every frame of a page.

use gtk::glib::{self, prelude::*, translate::ToGlibPtr};
use javascriptcore::{Context, Value as JsValue, ValueExt};
use webkit2gtk::{
    UserContentInjectedFrames, UserContentManager, UserContentManagerExt, UserScript,
    UserScriptInjectionTime,
};
use webkit2gtk_sys as ffi;

const CHANNEL: &str = "browai";
const WORLD: &str = "browai";
const SIGNAL: &str = "script-message-with-reply-received::browai";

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

    /// Whether the page it leads to is still open. Here every page tells when it goes.
    pub fn is_open(&self) -> bool {
        true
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

/// Runs `script` in every frame, where the page cannot see it, and hands each message it
/// sends to `receive`. `for_page` runs in the page itself.
pub fn open_channel(
    script: &str,
    for_page: Option<&str>,
    receive: impl Fn(&str, Reply) + 'static,
) -> UserContentManager {
    let manager = UserContentManager::new();
    manager.register_script_message_handler_with_reply(CHANNEL, Some(WORLD));
    manager.connect_local(SIGNAL, false, move |values| {
        if let (Some(text), Some(reply)) = (message_text(&values[1]), Reply::take(&values[2])) {
            receive(&text, reply);
        }
        Some(true.to_value())
    });
    manager.add_script(&UserScript::for_world(
        script,
        UserContentInjectedFrames::AllFrames,
        UserScriptInjectionTime::Start,
        WORLD,
        &[],
        &[],
    ));
    if let Some(script) = for_page {
        manager.add_script(&UserScript::new(
            script,
            UserContentInjectedFrames::TopFrame,
            UserScriptInjectionTime::Start,
            &[],
            &[],
        ));
    }
    manager
}

fn message_text(value: &glib::Value) -> Option<String> {
    let message = value.get::<JsValue>().ok()?;
    message.is_string().then(|| message.to_str().to_string())
}
