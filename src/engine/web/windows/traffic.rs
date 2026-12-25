//! What a page loads, as the engine tells the tools of developers.

use super::protocol::{Protocol, Session};
use super::view::WebView;
use base64::Engine as _;
use base64::prelude::BASE64_STANDARD as BASE64;
use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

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

/// One thing a page loads.
#[derive(Clone)]
pub struct WebResource(Rc<Resource>);

struct Resource {
    id: String,
    session: Session,
    protocol: Protocol,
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

    pub async fn data_future(&self) -> Result<Vec<u8>, glib::Error> {
        let what = json!({"requestId": self.0.id});
        let protocol = &self.0.protocol;
        let answer = protocol.ask_in(&self.0.session, "Network.getResponseBody", &what);
        let failed = |why: &str| glib::Error::new(NetworkError::Failed, why);
        let answer = answer.await.map_err(|error| failed(&error))?;
        let body = answer["body"].as_str().unwrap_or_default();
        if answer["base64Encoded"] == true {
            BASE64
                .decode(body)
                .map_err(|error| failed(&error.to_string()))
        } else {
            Ok(body.as_bytes().to_vec())
        }
    }
}

type Open = Rc<RefCell<HashMap<(Session, String), WebResource>>>;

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
    protocol.on("Network.responseReceived", move |session, event| {
        if let Some(resource) = resources.borrow().get(&key(session, event)) {
            let response = Rc::new(event["response"].clone());
            resource.0.response.replace(Some(URIResponse(response)));
        }
    })?;
    let resources = open.clone();
    protocol.on("Network.loadingFinished", move |session, event| {
        let resource = resources.borrow_mut().remove(&key(session, event));
        if let Some(resource) = resource {
            resource
                .0
                .finished
                .all()
                .iter()
                .for_each(|told| told(&resource));
        }
    })?;
    protocol.on("Network.loadingFailed", move |session, event| {
        let resource = open.borrow_mut().remove(&key(session, event));
        if let Some(resource) = resource {
            let error = failure(event);
            for told in resource.0.failed.all() {
                told(&resource, &error);
            }
            resource
                .0
                .finished
                .all()
                .iter()
                .for_each(|told| told(&resource));
        }
    })?;
    protocol.everywhere(|protocol, session| {
        // The engine keeps bodies for a while, so that the AI can read them.
        let how = json!({"maxTotalBufferSize": 20_000_000, "maxResourceBufferSize": 5_000_000});
        drop(protocol.send(session, "Network.enable", &how));
    });
    Ok(())
}

fn key(session: &Session, event: &Value) -> (Session, String) {
    let id = event["requestId"].as_str().unwrap_or_default();
    (session.clone(), id.to_owned())
}

fn sent(view: &WebView, protocol: &Protocol, open: &Open, session: &Session, event: &Value) {
    let request = &event["request"];
    let address = request["url"].as_str().unwrap_or_default();
    let key = key(session, event);
    // A redirect goes on under the same number, and what is written into the page itself
    // is not loaded from anywhere.
    if address.starts_with("data:") || open.borrow().contains_key(&key) {
        return;
    }
    let resource = WebResource(Rc::new(Resource {
        id: key.1.clone(),
        session: session.clone(),
        protocol: protocol.clone(),
        response: RefCell::default(),
        failed: Hooks::default(),
        finished: Hooks::default(),
    }));
    let is_page = session.is_empty()
        && event["type"] == "Document"
        && event["loaderId"] == event["requestId"]
        && view.imp().loading.is_main(event["frameId"].as_str());
    if is_page {
        view.imp().main.replace(Some(resource.clone()));
    }
    open.borrow_mut().insert(key, resource.clone());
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
