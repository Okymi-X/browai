//! Rules about what pages may load, in the form the engine compiles.

use crate::engine::blocking::Rule;
use futures_channel::oneshot;
use gtk::glib::{
    self,
    translate::{ToGlibPtr, from_glib_full},
};
use serde_json::{Value, json};
use std::path::Path;
use webkit2gtk::UserContentManager;
use webkit2gtk_sys as ffi;

/// Compiled rules about what pages may load. The bindings do not wrap this type.
pub struct Filter(*mut ffi::WebKitUserContentFilter);

impl Filter {
    /// Compiles rules and keeps the result in `folder`.
    pub async fn compile(folder: &Path, name: &str, rules: &[Rule]) -> Result<Self, glib::Error> {
        let (sender, receiver) = oneshot::channel::<Result<Self, glib::Error>>();
        let folder = folder.to_string_lossy();
        let rules = glib::Bytes::from_owned(in_json(rules).to_string());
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

fn in_json(rules: &[Rule]) -> Value {
    let rule = |rule: &Rule| {
        let address = format!("^https?://([^/]*\\.)?{}[/:]", rule.host.replace('.', "\\."));
        let mut trigger = json!({ "url-filter": address });
        if rule.only_for_others {
            trigger["load-type"] = json!(["third-party"]);
        }
        json!({ "trigger": trigger, "action": { "type": "block" } })
    };
    let mut all: Vec<Value> = rules.iter().map(rule).collect();
    // Going to such a host oneself always works.
    all.push(json!({
        "trigger": { "url-filter": ".*", "resource-type": ["document"], "load-context": ["top-frame"] },
        "action": { "type": "ignore-previous-rules" },
    }));
    Value::Array(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_become_rules_of_the_engine() {
        let rule = |host: &str, only_for_others| Rule {
            host: host.into(),
            only_for_others,
        };
        let rules = in_json(&[rule("cdn.a.test", false), rule("ads.test", true)]);
        assert_eq!(
            rules[0]["trigger"],
            json!({ "url-filter": r"^https?://([^/]*\.)?cdn\.a\.test[/:]" })
        );
        assert_eq!(rules[1]["trigger"]["load-type"][0], "third-party");
        assert_eq!(rules[2]["action"]["type"], "ignore-previous-rules");
    }
}
