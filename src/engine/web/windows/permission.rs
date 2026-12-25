//! What sites ask to be allowed.

use super::calls::{text, tried, value};
use super::context::WebContext;
use super::policy::origin;
use super::view::{Core, WebView};
use crate::engine::web::Wish;
use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use std::cell::Cell;
use std::rc::Rc;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{PermissionRequestedEventHandler, ScreenCaptureStartingEventHandler};
use windows::core::{HSTRING, Interface, Result};

/// A question that waits for its answer. When nobody gives one, that is a no.
#[derive(Clone)]
pub struct PermissionRequest(Rc<Asked>);

struct Asked {
    wish: Wish,
    question: Question,
    waits: ICoreWebView2Deferral,
    is_answered: Cell<bool>,
    view: glib::WeakRef<WebView>,
}

enum Question {
    Use(ICoreWebView2PermissionRequestedEventArgs),
    Screen(ICoreWebView2ScreenCaptureStartingEventArgs),
}

pub fn wish(request: &PermissionRequest) -> Wish {
    request.0.wish.clone()
}

impl PermissionRequest {
    pub fn allow(&self) {
        self.0.answer(true);
    }

    pub fn deny(&self) {
        self.0.answer(false);
    }
}

impl Asked {
    fn answer(&self, is_yes: bool) {
        if self.is_answered.replace(true) {
            return;
        }
        let said = match &self.question {
            Question::Use(question) => com!(question.SetState(if is_yes {
                COREWEBVIEW2_PERMISSION_STATE_ALLOW
            } else {
                COREWEBVIEW2_PERMISSION_STATE_DENY
            })),
            Question::Screen(question) => com!(question.SetCancel(!is_yes)),
        };
        tried(
            said.and_then(|()| com!(self.waits.Complete())),
            "take an answer",
        );
        if let Some(view) = self.view.upgrade().filter(|_| is_yes) {
            view.note_capture(
                self.wish == Wish::Camera,
                self.wish == Wish::Microphone,
                self.wish == Wish::Screen,
            );
        }
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        self.answer(false);
    }
}

pub fn connect(view: &WebView, core: &Core) -> Result<()> {
    let mut token = 0;
    let page = view.downgrade();
    let asked = PermissionRequestedEventHandler::create(Box::new(move |_, question| {
        if let (Some(view), Some(question)) = (page.upgrade(), question) {
            ask(&view, question)?;
        }
        Ok(())
    }));
    com!(core.view.add_PermissionRequested(&asked, &mut token))?;
    let page = view.downgrade();
    let asked = ScreenCaptureStartingEventHandler::create(Box::new(move |_, question| {
        if let (Some(view), Some(question)) = (page.upgrade(), question) {
            let waits = com!(question.GetDeferral())?;
            put(&view, Wish::Screen, Question::Screen(question), waits);
        }
        Ok(())
    }));
    // Older engines show their own question, which the person can answer as well.
    if let Ok(engine) = core.view.cast::<ICoreWebView2_27>() {
        com!(engine.add_ScreenCaptureStarting(&asked, &mut token))?;
    }
    Ok(())
}

fn ask(view: &WebView, question: ICoreWebView2PermissionRequestedEventArgs) -> Result<()> {
    let kind = value(|kind| com!(question.PermissionKind(kind)));
    // What was said counts for this once. The settings of Browai remember the rest.
    if let Ok(question) = question.cast::<ICoreWebView2PermissionRequestedEventArgs3>() {
        com!(question.SetSavesInProfile(false))?;
    }
    let wish = match kind {
        COREWEBVIEW2_PERMISSION_KIND_CAMERA => Wish::Camera,
        COREWEBVIEW2_PERMISSION_KIND_MICROPHONE => Wish::Microphone,
        COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION => Wish::Location,
        COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS => Wish::Notifications,
        COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ => Wish::Clipboard,
        COREWEBVIEW2_PERMISSION_KIND_MULTIPLE_AUTOMATIC_DOWNLOADS => {
            Wish::Other("to save several files".into())
        }
        COREWEBVIEW2_PERMISSION_KIND_FILE_READ_WRITE => {
            Wish::Other("to change a file on this computer".into())
        }
        COREWEBVIEW2_PERMISSION_KIND_LOCAL_FONTS => Wish::Other("to see your fonts".into()),
        COREWEBVIEW2_PERMISSION_KIND_MIDI_SYSTEM_EXCLUSIVE_MESSAGES => {
            Wish::Other("to control your music devices".into())
        }
        COREWEBVIEW2_PERMISSION_KIND_WINDOW_MANAGEMENT => {
            Wish::Other("to place windows on your screens".into())
        }
        // Whether videos start by themselves was decided when the page was opened.
        // Said for the site before its page is opened; see `let_play`.
        COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY => return Ok(()),
        _ => Wish::Other("of a kind that is not known".into()),
    };
    let waits = com!(question.GetDeferral())?;
    put(view, wish, Question::Use(question), waits);
    Ok(())
}

fn put(view: &WebView, wish: Wish, question: Question, waits: ICoreWebView2Deferral) {
    let request = PermissionRequest(Rc::new(Asked {
        wish,
        question,
        waits,
        is_answered: Cell::default(),
        view: view.downgrade(),
    }));
    let all = view.told().permission.all();
    let _ = all.iter().any(|told| told(view, &request));
}

/// Ends what a page was allowed to use. The engine stops a camera or microphone when it is
/// no longer allowed.
pub fn take_back(view: &WebView) {
    let origin = HSTRING::from(origin(&view.uri().unwrap_or_default()));
    if let Some(context) = view.imp().context.get() {
        context.with_profile(move |profile| {
            let Ok(profile) = profile.cast::<ICoreWebView2Profile4>() else {
                return;
            };
            for kind in [
                COREWEBVIEW2_PERMISSION_KIND_CAMERA,
                COREWEBVIEW2_PERMISSION_KIND_MICROPHONE,
            ] {
                for state in [
                    COREWEBVIEW2_PERMISSION_STATE_DENY,
                    COREWEBVIEW2_PERMISSION_STATE_DEFAULT,
                ] {
                    let set = com!(profile.SetPermissionState(kind, &origin, state, None));
                    tried(set, "take a permission back");
                }
            }
        });
    }
    view.forget_capture();
}

/// Says whether media on this site may start by itself with sound. The engine asks nobody.
pub fn let_play(context: &WebContext, address: &str, may: bool) {
    let origin = origin(address);
    if !address.starts_with("http") || !context.changes_playing(&origin, may) {
        return;
    }
    let state = if may {
        COREWEBVIEW2_PERMISSION_STATE_ALLOW
    } else {
        COREWEBVIEW2_PERMISSION_STATE_DEFAULT
    };
    context.with_profile(move |profile| {
        let kind = COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY;
        let origin = HSTRING::from(origin);
        let set = profile
            .cast::<ICoreWebView2Profile4>()
            .and_then(|profile| com!(profile.SetPermissionState(kind, &origin, state, None)));
        tried(set, "say what may play");
    });
}
