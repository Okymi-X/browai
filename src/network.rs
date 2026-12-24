//! What a tab has requested, for debugging and for knowing when a page has settled.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, Instant};
use webkit2gtk::{URIRequestExt, URIResponseExt, WebResource, WebResourceExt};

const KEPT: usize = 150;

pub struct Network {
    entries: RefCell<VecDeque<Rc<Request>>>,
    next_id: Cell<u32>,
    open: Cell<usize>,
    last_change: Cell<Instant>,
}

pub struct Request {
    pub id: u32,
    pub method: String,
    pub resource: WebResource,
    pub address: String,
    pub failure: RefCell<Option<String>>,
    /// When it was sent, on the clock of the timeline.
    pub started: u64,
    pub took: Cell<Option<Duration>>,
}

impl Request {
    pub fn status(&self) -> String {
        if let Some(failure) = &*self.failure.borrow() {
            return format!("failed: {failure}");
        }
        match (self.took.get(), self.resource.response()) {
            (Some(took), Some(response)) => format!(
                "{} {} {}ms",
                response.status_code(),
                response.mime_type().unwrap_or_default(),
                took.as_millis()
            ),
            (Some(took), None) => format!("done {}ms", took.as_millis()),
            (None, _) => "pending".into(),
        }
    }
}

impl Default for Network {
    fn default() -> Self {
        Self {
            entries: RefCell::default(),
            next_id: Cell::new(0),
            open: Cell::new(0),
            last_change: Cell::new(Instant::now()),
        }
    }
}

impl Network {
    pub fn track(
        self: &Rc<Self>,
        resource: &WebResource,
        request: &webkit2gtk::URIRequest,
        record: bool,
    ) {
        let started = Instant::now();
        self.open.set(self.open.get() + 1);
        self.last_change.set(started);
        self.next_id.set(self.next_id.get() + 1);
        let entry = Rc::new(Request {
            id: self.next_id.get(),
            method: request.http_method().unwrap_or_else(|| "GET".into()).into(),
            resource: resource.clone(),
            address: request.uri().unwrap_or_default().into(),
            failure: RefCell::default(),
            started: crate::timeline::now(),
            took: Cell::default(),
        });
        let failed = Rc::downgrade(&entry);
        resource.connect_failed(move |_, error| {
            if let Some(entry) = failed.upgrade() {
                entry.failure.replace(Some(error.message().to_owned()));
            }
        });
        let (network, finished) = (Rc::downgrade(self), Rc::downgrade(&entry));
        resource.connect_finished(move |_| {
            if let Some(entry) = finished.upgrade() {
                entry.took.set(Some(started.elapsed()));
            }
            if let Some(network) = network.upgrade() {
                network.open.set(network.open.get().saturating_sub(1));
                network.last_change.set(Instant::now());
            }
        });
        if record {
            let mut entries = self.entries.borrow_mut();
            if entries.len() == KEPT {
                entries.pop_front();
            }
            entries.push_back(entry);
        }
    }

    /// Requests of the previous page no longer matter for settling.
    pub fn page_started(&self) {
        self.open.set(0);
        self.last_change.set(Instant::now());
    }

    pub fn is_quiet(&self, pause: Duration) -> bool {
        self.open.get() == 0 && self.last_change.get().elapsed() >= pause
    }

    pub fn entries(&self) -> Vec<Rc<Request>> {
        self.entries.borrow().iter().cloned().collect()
    }
}
