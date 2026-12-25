//! Scripts that run in a page itself, before any of its own.

use webkit2gtk::{
    UserContentInjectedFrames, UserContentManagerExt, UserScript, UserScriptInjectionTime, WebView,
    WebViewExt,
};

/// One that a page has until it is taken away.
pub struct FirstScript(UserScript);

impl FirstScript {
    /// Counts from the next load on, and not for the frames in the page.
    pub fn give(view: &WebView, source: &str) -> Self {
        let frames = UserContentInjectedFrames::TopFrame;
        let script = UserScript::new(source, frames, UserScriptInjectionTime::Start, &[], &[]);
        if let Some(manager) = view.user_content_manager() {
            manager.add_script(&script);
        }
        Self(script)
    }

    pub fn take(self, view: &WebView) {
        if let Some(manager) = view.user_content_manager() {
            manager.remove_script(&self.0);
        }
    }
}
