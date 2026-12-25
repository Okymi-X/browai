//! The small picture of a site.

use super::picture;
use super::view::WebView;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use webview2_com::GetFaviconCompletedHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, ICoreWebView2, ICoreWebView2_15,
};
use windows::core::{Interface, Result};

/// More than any icon needs.
const MOST: usize = 1 << 20;

pub fn fetch(view: &WebView, engine: &ICoreWebView2) -> Result<()> {
    let page = view.downgrade();
    let comes = GetFaviconCompletedHandler::create(Box::new(move |code, picture| {
        if let Some(view) = page.upgrade() {
            let picture = code.ok().and(picture);
            view.imp()
                .icon
                .replace(picture.and_then(|picture| picture::read(&picture, MOST)));
            view.notify("favicon");
        }
        Ok(())
    }));
    let engine = engine.cast::<ICoreWebView2_15>()?;
    com!(engine.GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &comes))
}
