//! What a page loads, as the engine tells the tools of developers.

use super::protocol::{Protocol, Session};
use super::view::WebView;
use base64::Engine as _;
use base64::prelude::BASE64_STANDARD as BASE64;
use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::calls::Hooks;

#[derive(Debug, Clone, Copy, PartialEq, Eq, glib::ErrorDomain)]
#[error_domain(name = "browai-network")]
pub enum NetworkError {
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, glib::ErrorDomain)]
#[error_domain(name = "browai-plugin")]
pub enum PluginError {
    WillHandleLoad,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, glib::ErrorDomain)]
#[error_domain(name = "browai-policy")]
pub enum PolicyError {
    FrameLoadInterruptedByPolicyChange,
}

#[derive(Clone)]
pub struct URIRequest {
    pub(super) method: glib::GString,
    pub(super) address: glib::GString,
}

impl URIRequest {
    pub fn uri(&self) -> Option<glib::GString> {
        Some(self.address.clone())
    }

    pub fn http_method(&self) -> Option<glib::GString> {
        Some(self.method.clone())
    }
}

#[derive(Clone)]
pub struct URIResponse(Rc<Value>);

pub struct Headers(Rc<Value>);

impl URIResponse {
    pub fn status_code(&self) -> u32 {
        self.0["status"].as_u64().unwrap_or_default() as u32
    }

    pub fn mime_type(&self) -> Option<glib::GString> {
        self.0["mimeType"].as_str().map(Into::into)
    }

    pub fn http_headers(&self) -> Option<Headers> {
        Some(Headers(self.0.clone()))
    }
}

impl Headers {
    fn all(&self) -> impl Iterator<Item = (&str, &str)> {
        let headers = self.0["headers"].as_object().into_iter().flatten();
        headers.filter_map(|(name, value)| Some((name.as_str(), value.as_str()?)))
    }

    pub fn foreach(&self, mut run: impl FnMut(&str, &str)) {
        self.all().for_each(|(name, value)| run(name, value));
    }

    pub fn one(&self, wanted: &str) -> Option<glib::GString> {
        let mut all = self.all();
        let found = all.find(|(name, _)| name.eq_ignore_ascii_case(wanted))?;
        Some(found.1.into())
    }
}

const LONGEST_LAG: Duration = Duration::from_secs(5);

/// One thing a page loads.
#[derive(Clone)]
pub struct WebResource(Rc<Resource>);

struct Resource {
    id: String,
    address: String,
    frame: String,
    /// What a frame shows, not what is in it.
    is_document: bool,
    /// The process that has it. A frame of another site starts in that of the page.
    session: RefCell<Session>,
    protocol: Protocol,
    /// What the clock of the engine has to be moved by to be that of the computer.
    clock: f64,
    /// How long ago that happened which the engine told last.
    lag: Cell<Duration>,
    response: RefCell<Option<URIResponse>>,
    failed: Hooks<dyn Fn(&WebResource, &glib::Error)>,
    finished: Hooks<dyn Fn(&WebResource)>,
}

impl WebResource {
    pub fn response(&self) -> Option<URIResponse> {
        self.0.response.borrow().clone()
    }

    pub fn connect_failed(&self, hook: impl Fn(&Self, &glib::Error) + 'static) {
        self.0.failed.add(Rc::new(hook));
    }

    pub fn connect_finished(&self, hook: impl Fn(&Self) + 'static) {
        self.0.finished.add(Rc::new(hook));
    }

    /// Notes how late this event is. The engine tells everything through several processes.
    fn told(&self, event: &Value) {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.map(|now| now.as_secs_f64()).unwrap_or_default();
        let lag = Duration::try_from_secs_f64(now - moment(event) - self.0.clock);
        // The clock of the computer may have been set in between.
        let lag = lag.unwrap_or_default().min(LONGEST_LAG);
        self.0.lag.set(lag);
    }

    fn finish(&self) {
        self.0.finished.all().iter().for_each(|told| told(self));
    }

    pub async fn data_future(&self) -> Result<Vec<u8>, glib::Error> {
        let (session, protocol) = (self.0.session.borrow().clone(), &self.0.protocol);
        let failed = |why: &str| glib::Error::new(NetworkError::Failed, why);
        let what = json!({"requestId": self.0.id});
        let mut answer = protocol
            .ask_in(&session, "Network.getResponseBody", &what)
            .await;
        // What a page or frame is made of is still in it, in whatever process that is now.
        let what = json!({"frameId": self.0.frame, "url": self.0.address});
        for session in protocol.sessions() {
            if answer.is_err() {
                let method = "Page.getResourceContent";
                answer = protocol.ask_in(&session, method, &what).await;
            }
        }
        let Ok(answer) = answer else {
            // The engine did not keep it, for which the one on Linux has this sign.
            return Ok(vec![0]);
        };
        let body = answer.get("body").or_else(|| answer.get("content"));
        let body = body.and_then(Value::as_str).unwrap_or_default();
        if answer["base64Encoded"] == true {
            BASE64
                .decode(body)
                .map_err(|error| failed(&error.to_string()))
        } else {
            Ok(body.as_bytes().to_vec())
        }
    }
}

fn moment(event: &Value) -> f64 {
    event["timestamp"].as_f64().unwrap_or_default()
}

/// How long ago that happened to a resource which the engine tells of now.
pub fn lag(resource: &WebResource) -> Duration {
    resource.0.lag.get()
}

/// What is being loaded, by the number the engine gives it.
type Open = Rc<RefCell<HashMap<String, WebResource>>>;

/// Watches everything the page and its frames load.
pub fn watch(view: &WebView, protocol: &Protocol) -> windows::core::Result<()> {
    let open = Open::default();
    let (page, line, resources) = (view.downgrade(), protocol.clone(), open.clone());
    protocol.on("Network.requestWillBeSent", move |session, event| {
        if let Some(view) = page.upgrade() {
            sent(&view, &line, &resources, session, event);
        }
    })?;
    let resources = open.clone();
    protocol.on("Network.responseReceived", move |_, event| {
        if let Some(resource) = resources.borrow().get(number(event)) {
            let response = Rc::new(event["response"].clone());
            resource.0.response.replace(Some(URIResponse(response)));
        }
    })?;
    let resources = open.clone();
    protocol.on("Network.loadingFinished", move |session, event| {
        let resource = resources.borrow_mut().remove(number(event));
        if let Some(resource) = resource {
            resource.0.session.replace(session.clone());
            resource.told(event);
            resource.finish();
        }
    })?;
    let resources = open.clone();
    protocol.on("Network.loadingFailed", move |_, event| {
        let resource = resources.borrow_mut().remove(number(event));
        if let Some(resource) = resource {
            let error = failure(event);
            resource.told(event);
            for told in resource.0.failed.all() {
                told(&resource, &error);
            }
            resource.finish();
        }
    })?;
    // A frame may be through before the engine tells anything about its process.
    let resources = open.clone();
    protocol.on("Page.frameStoppedLoading", move |session, event| {
        finish_all(&resources, |resource| {
            let is_it = resource.is_document && event["frameId"] == resource.frame;
            if is_it {
                resource.session.replace(session.clone());
            }
            is_it
        });
    })?;
    protocol.on("Target.detachedFromTarget", move |_, event| {
        let gone = event["sessionId"].as_str();
        finish_all(&open, |resource| Some(&**resource.session.borrow()) == gone);
    })?;
    protocol.everywhere(|protocol, session| {
        // The engine keeps bodies for a while, so that the AI can read them.
        let how = json!({"maxTotalBufferSize": 20_000_000, "maxResourceBufferSize": 5_000_000});
        drop(protocol.send(session, "Network.enable", &how));
    });
    Ok(())
}

fn finish_all(open: &Open, is_over: impl Fn(&Resource) -> bool) {
    let over: Vec<_> = open
        .borrow_mut()
        .extract_if(|_, one| is_over(&one.0))
        .collect();
    // Whoever hears of it may load something else.
    over.iter().for_each(|(_, resource)| resource.finish());
}

fn number(event: &Value) -> &str {
    event["requestId"].as_str().unwrap_or_default()
}

fn sent(view: &WebView, protocol: &Protocol, open: &Open, session: &Session, event: &Value) {
    let request = &event["request"];
    let address = request["url"].as_str().unwrap_or_default();
    let number = number(event);
    // A redirect goes on under the same number, and what is written into the page itself
    // is not loaded from anywhere.
    if address.starts_with("data:") || open.borrow().contains_key(number) {
        return;
    }
    let resource = WebResource(Rc::new(Resource {
        id: number.to_owned(),
        address: address.to_owned(),
        frame: event["frameId"].as_str().unwrap_or_default().to_owned(),
        is_document: event["type"] == "Document",
        session: RefCell::new(session.clone()),
        protocol: protocol.clone(),
        clock: event["wallTime"].as_f64().unwrap_or_default() - moment(event),
        lag: Cell::default(),
        response: RefCell::default(),
        failed: Hooks::default(),
        finished: Hooks::default(),
    }));
    if session.is_empty() && event["type"] == "Document" {
        let frame = event["frameId"].as_str().unwrap_or_default();
        view.imp().loading.meet_frame(frame);
    }
    let is_page = session.is_empty()
        && event["type"] == "Document"
        && event["loaderId"] == event["requestId"]
        && view.imp().loading.is_main(event["frameId"].as_str());
    if is_page {
        view.imp().main.replace(Some(resource.clone()));
    }
    resource.told(event);
    open.borrow_mut()
        .insert(number.to_owned(), resource.clone());
    let request = URIRequest {
        method: request["method"].as_str().unwrap_or("GET").into(),
        address: address.into(),
    };
    for told in view.told().resource.all() {
        told(view, &resource, &request);
    }
}

fn failure(event: &Value) -> glib::Error {
    let text = event["errorText"].as_str().unwrap_or("failed");
    let blocked = event["blockedReason"].as_str();
    if let Some(reason) = blocked.filter(|reason| !reason.is_empty()) {
        return glib::Error::new(NetworkError::Failed, &format!("blocked ({reason})"));
    }
    if event["canceled"] == true || text == "net::ERR_ABORTED" {
        return glib::Error::new(NetworkError::Cancelled, "cancelled");
    }
    glib::Error::new(NetworkError::Failed, text)
}
