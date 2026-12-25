//! Pictures the engine hands over as a stream of bytes.

use super::calls::tried;
use super::view::WebView;
use gtk::cairo::{self, Format, ImageSurface, Surface, Win32Surface};
use gtk::prelude::*;
use webview2_com::CapturePreviewCompletedHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::HDC;
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PW_CLIENTONLY, PrintWindow};
use windows::Win32::System::Com::{IStream, STREAM_SEEK_SET};
use windows::Win32::UI::Shell::SHCreateMemStream;

/// The picture in a stream, unless it takes more bytes than that.
pub fn read(stream: &IStream, most: usize) -> Option<Surface> {
    let (mut bytes, mut part) = (Vec::new(), vec![0_u8; 1 << 16]);
    while bytes.len() < most {
        let mut count = 0;
        let room = part.len() as u32;
        // SAFETY: the engine writes at most `room` bytes into `part`, and says how many.
        let code = unsafe { stream.Read(part.as_mut_ptr().cast(), room, Some(&mut count)) };
        if code.is_err() || count == 0 {
            break;
        }
        bytes.extend_from_slice(part.get(..count as usize)?);
    }
    let picture = ImageSurface::create_from_png(&mut bytes.as_slice()).ok()?;
    Some((*picture).clone())
}

/// More than a page as large as any screen needs.
const MOST: usize = 1 << 27;

/// What a window shows now, also where windows of others lie over it.
pub fn print(window: HWND, (width, height): (i32, i32)) -> Option<Surface> {
    /// Also what the graphics card draws, as it does pages.
    const EVERYTHING: u32 = 2;
    let paper = Win32Surface::create_with_dib(Format::Rgb24, width, height).ok()?;
    // SAFETY: the paper is alive until the end, and so is the window, which is one of ours.
    let is_drawn = unsafe {
        let pen = cairo::ffi::cairo_win32_surface_get_dc(paper.to_raw_none());
        let how = PRINT_WINDOW_FLAGS(PW_CLIENTONLY.0 | EVERYTHING);
        PrintWindow(window, HDC(pen), how)
    };
    paper.mark_dirty();
    is_drawn.as_bool().then(|| (*paper).clone())
}

/// What a page looks like now. The engine does not say while a question stops the page.
pub fn take(view: &WebView, then: impl FnOnce(&WebView, Surface) + 'static) {
    let page = view.downgrade();
    view.with_core(move |_, core| {
        // SAFETY: a new and empty stream, which goes when nobody has it any more.
        let Some(stream) = (unsafe { SHCreateMemStream(None) }) else {
            return;
        };
        let (written, mut then) = (stream.clone(), Some(then));
        let done = CapturePreviewCompletedHandler::create(Box::new(move |code| {
            code?;
            // SAFETY: goes back to the start of what the engine has just written.
            unsafe { written.Seek(0, STREAM_SEEK_SET, None) }?;
            let picture = read(&written, MOST);
            if let (Some(view), Some(picture), Some(then)) = (page.upgrade(), picture, then.take())
            {
                then(&view, picture);
            }
            Ok(())
        }));
        let format = COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG;
        tried(
            com!(core.view.CapturePreview(format, &stream, &done)),
            "take a picture of a page",
        );
    });
}
