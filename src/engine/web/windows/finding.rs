//! Finding text on a page.

use super::calls::tried;
use super::view::WebView;
use gtk::glib;
use gtk::subclass::prelude::*;
use webview2_com::FindStartCompletedHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2_28, ICoreWebView2Environment15, ICoreWebView2Find,
};
use windows::core::{HSTRING, Interface, Result};

glib::bitflags::bitflags! {
    #[derive(Debug, Clone, Copy)]
    pub struct FindOptions: u32 {
        const CASE_INSENSITIVE = 1;
        /// The engine always goes on at the other end.
        const WRAP_AROUND = 1 << 4;
    }
}

pub struct FindController(pub(super) WebView);

impl FindController {
    /// Marks every match and goes to the first. The bar for it is the browser's.
    pub fn search(&self, text: &str, options: u32, _: u32) {
        if text.is_empty() {
            self.search_finish();
            return;
        }
        self.0.imp().is_searched.set(true);
        let minds_case = options & FindOptions::CASE_INSENSITIVE.bits() == 0;
        let term = HSTRING::from(text);
        self.0.with_core(move |view, core| {
            let maker = view.engine_context().and_then(|context| context.engine());
            let Some(maker) = maker else { return };
            let started = core.view.cast::<ICoreWebView2_28>().and_then(|engine| {
                let maker = maker.cast::<ICoreWebView2Environment15>()?;
                let options = com!(maker.CreateFindOptions())?;
                com!(options.SetFindTerm(&term))?;
                com!(options.SetIsCaseSensitive(minds_case))?;
                com!(options.SetShouldHighlightAllMatches(true))?;
                com!(options.SetSuppressDefaultFindDialog(true))?;
                let done = FindStartCompletedHandler::create(Box::new(|_| Ok(())));
                let find = com!(engine.Find())?;
                com!(find.Start(&options, &done))
            });
            tried(started, "look for text");
        });
    }

    pub fn search_next(&self) {
        self.go(|find| com!(find.FindNext()));
    }

    pub fn search_previous(&self) {
        self.go(|find| com!(find.FindPrevious()));
    }

    pub fn search_finish(&self) {
        self.0.imp().is_searched.set(false);
        self.go(|find| com!(find.Stop()));
    }

    fn go(&self, go: impl FnOnce(&ICoreWebView2Find) -> Result<()> + 'static) {
        self.0.with_core(move |_, core| {
            let engine = core.view.cast::<ICoreWebView2_28>();
            let done = engine.and_then(|engine| go(&com!(engine.Find())?));
            tried(done, "go to a match");
        });
    }
}
