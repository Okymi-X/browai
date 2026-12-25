//! The small picture of a site.

use super::view::WebView;
use gtk::cairo::ImageSurface;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use webview2_com::GetFaviconCompletedHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, ICoreWebView2, ICoreWebView2_15,
};
use windows::Win32::System::Com::IStream;
use windows::core::{Interface, Result};

/// More than any icon needs.
const MOST: usize = 1 << 20;

pub fn fetch(view: &WebView, engine: &ICoreWebView2) -> Result<()> {
    let page = view.downgrade();
    let comes = GetFaviconCompletedHandler::create(Box::new(move |code, picture| {
        if let Some(view) = page.upgrade() {
            let picture = code.ok().and(picture).and_then(|picture| read(&picture));
            let picture =
                picture.and_then(|bytes| ImageSurface::create_from_png(&mut bytes.as_slice()).ok());
            let picture = picture.map(|picture| (*picture).clone());
            view.imp().icon.replace(picture);
            view.notify("favicon");
        }
        Ok(())
    }));
    let engine = engine.cast::<ICoreWebView2_15>()?;
    com!(engine.GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &comes))
}

fn read(stream: &IStream) -> Option<Vec<u8>> {
    let (mut bytes, mut part) = (Vec::new(), [0_u8; 4096]);
    while bytes.len() < MOST {
        let mut count = 0;
        let room = part.len() as u32;
        // SAFETY: the engine writes at most `room` bytes into `part`, and says how many.
        let code = unsafe { stream.Read(part.as_mut_ptr().cast(), room, Some(&mut count)) };
        if code.is_err() || count == 0 {
            break;
        }
        bytes.extend_from_slice(part.get(..count as usize)?);
    }
    (!bytes.is_empty()).then_some(bytes)
}
