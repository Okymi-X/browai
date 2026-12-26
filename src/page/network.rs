//! What a tab has requested, for debugging and for knowing when a page has settled.

use crate::engine::web::{self, URIRequestExt, URIResponseExt, WebResource, WebResourceExt};
use crate::settings::policy;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::time::{Duration, Instant};

const KEPT: usize = 150;
const KEPT_FAILURES: usize = 100;

pub struct Network {
    entries: RefCell<VecDeque<Rc<Request>>>,
    next_id: Cell<u32>,
    /// What has no answer yet, and since when.
    open: RefCell<HashMap<u32, Instant>>,
    last_change: Cell<Instant>,
    started: Cell<Instant>,
    tally: RefCell<Rc<Tally>>,
}

/// What the page in front has loaded. It counts for the person too, so it is only for the
/// window, except for failures while the AI was driving.
#[derive(Default)]
pub struct Tally {
    pub requests: Cell<usize>,

    pub loaded_in: Cell<Option<Duration>>,
    failures: RefCell<Vec<Failure>>,
}

struct Failure {
    at: u64,
    address: String,
    problem: String,
}

impl Tally {
    fn add_failure(&self, address: &str, problem: String) {
        // The engine looks for this by itself; no page misses it.
        if address.ends_with("/favicon.ico") {
            return;
        }
        let mut failures = self.failures.borrow_mut();
        if failures.len() < KEPT_FAILURES {
            failures.push(Failure {
                at: crate::sight::timeline::now(),
                address: address.to_owned(),
                problem,
            });
        }
    }

    pub fn failed(&self) -> usize {
        self.failures.borrow().len()
    }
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
            open: RefCell::default(),
            last_change: Cell::new(Instant::now()),
            started: Cell::new(Instant::now()),
            tally: RefCell::default(),
        }
    }
}

impl Network {
    pub fn track(
        self: &Rc<Self>,
        resource: &WebResource,
        request: &crate::engine::web::URIRequest,
        record: bool,
    ) {
        let (now, lag) = (Instant::now(), web::lag(resource));
        let started = now.checked_sub(lag).unwrap_or(now);
        self.last_change.set(now);
        self.next_id.set(self.next_id.get() + 1);
        let id = self.next_id.get();
        self.open.borrow_mut().insert(id, started);
        let entry = Rc::new(Request {
            id,
            method: request.http_method().unwrap_or_else(|| "GET".into()).into(),
            resource: resource.clone(),
            address: policy::without_sign_in(&request.uri().unwrap_or_default()),
            failure: RefCell::default(),
            started: crate::sight::timeline::now() - lag.as_millis() as u64,
            took: Cell::default(),
        });
        let tally = self.tally();
        tally.requests.set(tally.requests.get() + 1);

        let (failed, address) = (Rc::downgrade(&entry), entry.address.clone());
        let count = tally.clone();
        resource.connect_failed(move |_, error| {
            // The page changed its mind, for example because the person went on.
            if !error.matches(crate::engine::web::NetworkError::Cancelled) {
                count.add_failure(&address, error.message().to_owned());
            }
            if let Some(entry) = failed.upgrade() {
                entry.failure.replace(Some(error.message().to_owned()));
            }
        });
        let (network, finished) = (Rc::downgrade(self), Rc::downgrade(&entry));
        let address = entry.address.clone();
        resource.connect_finished(move |resource| {
            let status = resource.response().map(|response| response.status_code());
            if let Some(status) = status.filter(|status| *status >= 400) {
                tally.add_failure(&address, format!("answered {status}"));
            }
            if let Some(entry) = finished.upgrade() {
                let took = started.elapsed().saturating_sub(web::lag(resource));
                entry.took.set(Some(took));
            }
            if let Some(network) = network.upgrade() {
                network.open.borrow_mut().remove(&id);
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
        self.tally.take();
        self.started.set(Instant::now());
        self.open.take();
        self.last_change.set(Instant::now());
    }

    pub fn page_finished(&self) {
        self.tally()
            .loaded_in
            .set(Some(self.started.get().elapsed()));
    }

    /// How long ago the page in front was asked for.
    pub fn age(&self) -> Duration {
        self.started.get().elapsed()
    }

    pub fn tally(&self) -> Rc<Tally> {
        self.tally.borrow().clone()
    }

    /// Addresses that did not arrive since `since`, in milliseconds since 1970, and why.
    pub fn failures(&self, since: u64) -> Vec<(String, String)> {
        let tally = self.tally();
        let failures = tally.failures.borrow();
        let wanted = failures.iter().filter(|failure| failure.at >= since);
        wanted
            .map(|failure| (failure.address.clone(), failure.problem.clone()))
            .collect()
    }

    /// Whether nothing has happened for `pause`. What is open for longer than `patience` does
    /// not count: some pages keep a request open all the time.
    pub fn is_quiet(&self, pause: Duration, patience: Duration) -> bool {
        let is_new = |since: &Instant| since.elapsed() < patience;
        !self.open.borrow().values().any(is_new) && self.last_change.get().elapsed() >= pause
    }

    pub fn entries(&self) -> Vec<Rc<Request>> {
        self.entries.borrow().iter().cloned().collect()
    }
}
