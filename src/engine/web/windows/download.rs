//! Files a page gives away. Where they go, and what is shown of it, is for the browser.

use super::calls::{Hooks, text, tried, value};
use super::view::{Core, WebView};
use gtk::gio::IOErrorEnum;
use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{DownloadStartingEventHandler, StateChangedEventHandler};
use windows::core::{HSTRING, Interface, Result};

#[derive(Clone)]
pub struct Download(Rc<Inside>);

struct Inside {
    work: ICoreWebView2DownloadOperation,
    /// Where it goes. Nothing when it was called off.
    goal: RefCell<Option<String>>,
    decide: Hooks<dyn Fn(&Download, &str) -> bool>,
    failed: Hooks<dyn Fn(&Download, &glib::Error)>,
    finished: Hooks<dyn Fn(&Download)>,
}

impl Download {
    pub fn connect_decide_destination(&self, hook: impl Fn(&Self, &str) -> bool + 'static) {
        self.0.decide.add(Rc::new(hook));
    }

    pub fn connect_failed(&self, hook: impl Fn(&Self, &glib::Error) + 'static) {
        self.0.failed.add(Rc::new(hook));
    }

    pub fn connect_finished(&self, hook: impl Fn(&Self) + 'static) {
        self.0.finished.add(Rc::new(hook));
    }

    pub fn set_destination(&self, path: &str) {
        self.0.goal.replace(Some(path.to_owned()));
    }

    pub fn cancel(&self) {
        self.0.goal.take();
        tried(com!(self.0.work.Cancel()), "stop a download");
    }

    pub fn estimated_progress(&self) -> f64 {
        let work = &self.0.work;
        let whole = value(|size| com!(work.TotalBytesToReceive(size)));
        let here = value(|size| com!(work.BytesReceived(size)));
        if whole > 0 {
            here as f64 / whole as f64
        } else {
            0.0
        }
    }

    fn changed(&self) {
        let work = &self.0.work;
        let state = value(|state| com!(work.State(state)));
        if state == COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS {
            return;
        }
        if state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED {
            let why = value(|why| com!(work.InterruptReason(why)));
            let error = glib::Error::new(IOErrorEnum::Failed, reason(why));
            self.0
                .failed
                .all()
                .iter()
                .for_each(|told| told(self, &error));
        }
        self.0.finished.all().iter().for_each(|told| told(self));
    }
}

fn reason(why: COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON) -> &'static str {
    match why {
        COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_FILE_NO_SPACE => "there is no room for it",
        COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_FILE_ACCESS_DENIED => "it cannot be written there",
        COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_FILE_MALICIOUS
        | COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_FILE_BLOCKED_BY_POLICY
        | COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_FILE_SECURITY_CHECK_FAILED => {
            "Windows takes it for dangerous"
        }
        COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED => "it was stopped",
        COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_SERVER_NO_RANGE
        | COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_SERVER_BAD_CONTENT
        | COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_SERVER_FORBIDDEN
        | COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_SERVER_UNAUTHORIZED => "the site refused",
        _ => "the connection was cut",
    }
}

pub fn connect(view: &WebView, core: &Core) -> Result<()> {
    let page = view.downgrade();
    let starts = DownloadStartingEventHandler::create(Box::new(move |_, asked| {
        match page.upgrade().zip(asked) {
            Some((view, asked)) => start(&view, &asked),
            None => Ok(()),
        }
    }));
    let mut token = 0;
    let engine = core.view.cast::<ICoreWebView2_4>()?;
    com!(engine.add_DownloadStarting(&starts, &mut token))
}

fn start(view: &WebView, asked: &ICoreWebView2DownloadStartingEventArgs) -> Result<()> {
    // Leaves out what the engine would show of it.
    com!(asked.SetHandled(true))?;
    let suggested = text(|path| com!(asked.ResultFilePath(path)));
    let name = Path::new(&suggested).file_name().unwrap_or_default();
    let work = com!(asked.DownloadOperation())?;
    let address = text(|address| com!(work.Uri(address)));
    if view.uri().is_some_and(|uri| uri == address) {
        view.imp().loading.became_file();
    }
    let download = Download(Rc::new(Inside {
        work: work.clone(),
        goal: RefCell::default(),
        decide: Hooks::default(),
        failed: Hooks::default(),
        finished: Hooks::default(),
    }));
    if let Some(context) = view.engine_context() {
        context.announce(&download);
    }
    let all = download.0.decide.all();
    let name = name.to_string_lossy();
    let _ = all.iter().any(|decide| decide(&download, &name));
    let goal = download.0.goal.borrow().clone();
    let Some(goal) = goal else {
        return com!(asked.SetCancel(true));
    };
    com!(asked.SetResultFilePath(&HSTRING::from(goal)))?;
    // Holds the download for as long as the engine works on it.
    let changes = StateChangedEventHandler::create(Box::new(move |_, _| {
        download.changed();
        Ok(())
    }));
    let mut token = 0;
    com!(work.add_StateChanged(&changes, &mut token))
}
