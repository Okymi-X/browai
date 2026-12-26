//! What a page asks: dialogs of its scripts, sign-in, certificates, files, and which option
//! of a list. Each question waits until it is answered or nobody has it any more.

use super::calls::{text, tried, value};
use super::channel::Opened;
use super::context::TlsCertificate;
use super::protocol::{Protocol, Session};
use super::view::{Core, WebView};
use super::{loading, policy};
use gtk::gio::TlsCertificateFlags;
use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{
    BasicAuthenticationRequestedEventHandler, ScriptDialogOpeningEventHandler,
    ServerCertificateErrorDetectedEventHandler,
};
use windows::core::{HSTRING, Interface, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptDialogType {
    Alert,
    Confirm,
    Prompt,
    BeforeUnloadConfirm,
}

#[derive(Clone)]
pub struct ScriptDialog(Rc<Dialog>);

struct Dialog {
    kind: ScriptDialogType,
    message: String,
    default: String,
    answer: RefCell<Option<String>>,
    is_confirmed: Cell<bool>,
    asked: ICoreWebView2ScriptDialogOpeningEventArgs,
    waits: Cell<Option<ICoreWebView2Deferral>>,
    view: glib::WeakRef<WebView>,
}

impl ScriptDialog {
    pub fn dialog_type(&self) -> ScriptDialogType {
        self.0.kind
    }

    pub fn message(&self) -> Option<glib::GString> {
        Some(self.0.message.as_str().into())
    }

    pub fn prompt_get_default_text(&self) -> Option<glib::GString> {
        Some(self.0.default.as_str().into())
    }

    pub fn prompt_set_text(&self, text: &str) {
        self.0.answer.replace(Some(text.to_owned()));
    }

    pub fn confirm_set_confirmed(&self, is_confirmed: bool) {
        self.0.is_confirmed.set(is_confirmed);
    }

    pub fn close(&self) {
        self.0.close();
    }
}

impl Dialog {
    fn close(&self) {
        let Some(waits) = self.waits.take() else {
            return;
        };
        if let Some(view) = self.view.upgrade() {
            view.after_question();
        }
        let answer = self.answer.take();
        let is_yes = self.is_confirmed.get() || answer.is_some();
        if self.kind == ScriptDialogType::BeforeUnloadConfirm
            && !is_yes
            && let Some(view) = self.view.upgrade()
        {
            view.imp().loading.stay();
        }
        let given = match answer {
            Some(line) => com!(self.asked.SetResultText(&HSTRING::from(line))),
            None => Ok(()),
        };
        let accepted = given.and_then(|()| {
            if is_yes {
                com!(self.asked.Accept())
            } else {
                Ok(())
            }
        });
        tried(
            accepted.and_then(|()| com!(waits.Complete())),
            "close a dialog",
        );
    }
}

impl Drop for Dialog {
    fn drop(&mut self) {
        self.close();
    }
}

pub fn connect(view: &WebView, core: &Core) -> Result<()> {
    let mut token = 0;
    let page = view.downgrade();
    let asks = ScriptDialogOpeningEventHandler::create(Box::new(move |_, asked| {
        match page.upgrade().zip(asked) {
            Some((view, asked)) => open_dialog(&view, asked),
            None => Ok(()),
        }
    }));
    com!(core.view.add_ScriptDialogOpening(&asks, &mut token))?;
    let page = view.downgrade();
    let asks =
        BasicAuthenticationRequestedEventHandler::create(Box::new(move |_, asked| {
            match page.upgrade().zip(asked) {
                Some((view, asked)) => ask_who(&view, asked),
                None => Ok(()),
            }
        }));
    let engine = core.view.cast::<ICoreWebView2_10>()?;
    com!(engine.add_BasicAuthenticationRequested(&asks, &mut token))?;
    let page = view.downgrade();
    let asks = ServerCertificateErrorDetectedEventHandler::create(Box::new(move |_, asked| {
        match page.upgrade().zip(asked) {
            Some((view, asked)) => check(&view, &asked),
            None => Ok(()),
        }
    }));
    let engine = core.view.cast::<ICoreWebView2_14>()?;
    com!(engine.add_ServerCertificateErrorDetected(&asks, &mut token))?;
    let (page, line) = (view.downgrade(), core.protocol.clone());
    core.protocol
        .on("Page.fileChooserOpened", move |session, event| {
            if let Some(view) = page.upgrade() {
                want_files(&view, &line, session, event);
            }
        })
}

fn open_dialog(view: &WebView, asked: ICoreWebView2ScriptDialogOpeningEventArgs) -> Result<()> {
    view.before_question();
    let kind = match value(|kind| com!(asked.Kind(kind))) {
        COREWEBVIEW2_SCRIPT_DIALOG_KIND_ALERT => ScriptDialogType::Alert,
        COREWEBVIEW2_SCRIPT_DIALOG_KIND_CONFIRM => ScriptDialogType::Confirm,
        COREWEBVIEW2_SCRIPT_DIALOG_KIND_PROMPT => ScriptDialogType::Prompt,
        _ => ScriptDialogType::BeforeUnloadConfirm,
    };
    let dialog = ScriptDialog(Rc::new(Dialog {
        kind,
        message: text(|t| com!(asked.Message(t))),
        default: text(|t| com!(asked.DefaultText(t))),
        answer: RefCell::default(),
        is_confirmed: Cell::default(),
        waits: Cell::new(Some(com!(asked.GetDeferral())?)),
        asked,
        view: view.downgrade(),
    }));
    let all = view.told().dialog.all();
    let _ = all.iter().any(|told| told(view, &dialog));
    Ok(())
}

/// A site that asks for a user name and password before it answers.
#[derive(Clone)]
pub struct AuthenticationRequest(Rc<Gate>);

struct Gate {
    address: String,
    /// What was answered before was not right.
    is_retry: bool,
    realm: String,
    asked: ICoreWebView2BasicAuthenticationRequestedEventArgs,
    waits: Cell<Option<ICoreWebView2Deferral>>,
}

impl AuthenticationRequest {
    pub fn host(&self) -> Option<glib::GString> {
        Some(host(&self.0.address).into())
    }

    /// Nothing when it is the usual one.
    pub fn port(&self) -> u32 {
        let place = self.0.address.split('/').nth(2).unwrap_or_default();
        let port = place
            .rsplit_once(':')
            .and_then(|(_, port)| port.parse().ok());
        port.unwrap_or_default()
    }

    pub fn is_retry(&self) -> bool {
        self.0.is_retry
    }

    /// The engine tells no difference; the address is then the one of the proxy.
    pub fn is_for_proxy(&self) -> bool {
        false
    }

    pub fn security_origin(&self) -> Option<Origin> {
        Some(Origin(self.0.address.clone()))
    }

    pub fn realm(&self) -> Option<glib::GString> {
        Some(self.0.realm.as_str().into())
    }

    pub fn cancel(&self) {
        self.0.answer(None);
    }
}

pub struct Origin(String);

impl Origin {
    pub fn to_str(&self) -> glib::GString {
        policy::origin(&self.0).into()
    }
}

impl Gate {
    fn answer(&self, who: Option<(&str, &str)>) {
        let Some(waits) = self.waits.take() else {
            return;
        };
        let given = match who {
            Some((user, password)) => com!(self.asked.Response()).and_then(|response| {
                com!(response.SetUserName(&HSTRING::from(user)))?;
                com!(response.SetPassword(&HSTRING::from(password)))
            }),
            None => com!(self.asked.SetCancel(true)),
        };
        tried(given.and_then(|()| com!(waits.Complete())), "sign in");
    }
}

impl Drop for Gate {
    fn drop(&mut self) {
        self.answer(None);
    }
}

/// Answers a site that asks for a user name and password. The engine keeps them until it ends.
pub fn sign_in(request: &AuthenticationRequest, user: &str, password: &str) {
    request.0.answer(Some((user, password)));
}

fn ask_who(
    view: &WebView,
    asked: ICoreWebView2BasicAuthenticationRequestedEventArgs,
) -> Result<()> {
    let address = text(|t| com!(asked.Uri(t)));
    let challenge = text(|t| com!(asked.Challenge(t)));
    let realm = challenge.split("realm=").nth(1).unwrap_or_default();
    let request = AuthenticationRequest(Rc::new(Gate {
        is_retry: view.imp().loading.asks_again(&address),
        address,
        realm: realm
            .trim_start_matches('"')
            .split('"')
            .next()
            .unwrap_or_default()
            .to_owned(),
        waits: Cell::new(Some(com!(asked.GetDeferral())?)),
        asked,
    }));
    let all = view.told().sign_in.all();
    let _ = all.iter().any(|told| told(view, &request));
    Ok(())
}

fn host(address: &str) -> &str {
    let place = address.split('/').nth(2).unwrap_or_default();
    place.split(':').next().unwrap_or_default()
}

fn check(
    view: &WebView,
    asked: &ICoreWebView2ServerCertificateErrorDetectedEventArgs,
) -> Result<()> {
    let address = text(|t| com!(asked.RequestUri(t)));
    let certificate = com!(asked.ServerCertificate())?;
    let certificate = TlsCertificate(text(|t| com!(certificate.ToPemEncoding(t))));
    let context = view.engine_context();
    if context.is_some_and(|context| context.trusts(host(&address), &certificate)) {
        return com!(asked.SetAction(COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_ALWAYS_ALLOW));
    }
    com!(asked.SetAction(COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_CANCEL))?;
    let flaws = match value(|why| com!(asked.ErrorStatus(why))) {
        COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_COMMON_NAME_IS_INCORRECT => {
            TlsCertificateFlags::BAD_IDENTITY
        }
        COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_EXPIRED => TlsCertificateFlags::EXPIRED,
        COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_REVOKED => TlsCertificateFlags::REVOKED,
        _ => TlsCertificateFlags::UNKNOWN_CA,
    };
    loading::doubt(view, &address, &certificate, flaws);
    Ok(())
}

/// A field for files was clicked. The engine only says so while the AI drives; the person
/// gets the window for files of the desktop.
#[derive(Clone)]
pub struct FileChooserRequest(Rc<Field>);

struct Field {
    protocol: Protocol,
    session: Session,
    node: i64,
    takes_several: bool,
    types: RefCell<Vec<glib::GString>>,
}

impl FileChooserRequest {
    pub fn selects_multiple(&self) -> bool {
        self.0.takes_several
    }

    pub fn mime_types(&self) -> Vec<glib::GString> {
        self.0.types.borrow().clone()
    }

    pub fn mime_types_filter(&self) -> Option<gtk::FileFilter> {
        let types = self.0.types.borrow();
        let filter = gtk::FileFilter::new();
        for kind in types.iter() {
            if kind.starts_with('.') {
                filter.add_pattern(&format!("*{kind}"));
            } else {
                filter.add_mime_type(kind);
            }
        }
        (!types.is_empty()).then_some(filter)
    }

    pub fn select_files(&self, files: &[&str]) {
        let what = json!({"files": files, "backendNodeId": self.0.node});
        let field = &self.0;
        drop(
            field
                .protocol
                .send(&field.session, "DOM.setFileInputFiles", &what),
        );
    }

    pub fn cancel(&self) {}
}

fn want_files(view: &WebView, protocol: &Protocol, session: &Session, event: &Value) {
    let Some(node) = event["backendNodeId"].as_i64() else {
        return;
    };
    let request = FileChooserRequest(Rc::new(Field {
        protocol: protocol.clone(),
        session: session.clone(),
        node,
        takes_several: event["mode"] == "selectMultiple",
        types: RefCell::default(),
    }));
    let page = view.downgrade();
    glib::spawn_future_local(async move {
        let what = json!({"backendNodeId": node});
        let field = &request.0;
        let about = field
            .protocol
            .ask_in(&field.session, "DOM.describeNode", &what);
        let about = about.await.unwrap_or_default();
        field.types.replace(accepted(&about["node"]["attributes"]));
        if let Some(view) = page.upgrade() {
            let all = view.told().files.all();
            let _ = all.iter().any(|told| told(&view, &request));
        }
    });
}

/// The engine lists attributes as name, value, name, value.
fn accepted(attributes: &Value) -> Vec<glib::GString> {
    let attributes = attributes.as_array().map(Vec::as_slice).unwrap_or_default();
    let mut pairs = attributes.as_chunks::<2>().0.iter();
    let accept = pairs.find(|[name, _]| name == "accept");
    let accept = accept.and_then(|[_, value]| value.as_str());
    let accept = accept.unwrap_or_default();
    let kinds = accept.split(',').map(str::trim);
    kinds
        .filter(|kind| !kind.is_empty())
        .map(Into::into)
        .collect()
}

/// A list a page has opened, for the AI.
#[derive(Clone)]
pub struct OptionMenu(Rc<Opened>);

pub struct OptionMenuItem {
    label: String,
    is_enabled: bool,
}

impl OptionMenu {
    fn options(&self) -> &[Value] {
        let options = self.0.options["options"].as_array();
        options.map(Vec::as_slice).unwrap_or_default()
    }

    pub fn n_items(&self) -> u32 {
        self.options().len() as u32
    }

    pub fn item(&self, index: u32) -> Option<OptionMenuItem> {
        let option = self.options().get(index as usize)?;
        Some(OptionMenuItem {
            label: option[0].as_str().unwrap_or_default().to_owned(),
            is_enabled: option[1] != true,
        })
    }

    pub fn activate_item(&self, index: u32) {
        let opened = &self.0;
        let what = json!({
            "expression": format!("__browaiChoose({index})"),
            "contextId": opened.context,
        });
        drop(
            opened
                .protocol
                .send(&opened.session, "Runtime.evaluate", &what),
        );
    }

    pub fn close(&self) {}
}

impl OptionMenuItem {
    // On Linux these need the item for themselves, and callers are written for that.
    pub fn is_enabled(&mut self) -> bool {
        self.is_enabled
    }

    pub fn is_group_label(&mut self) -> bool {
        false
    }

    pub fn label(&mut self) -> Option<glib::GString> {
        Some(self.label.as_str().into())
    }
}

/// Something the script in the page has noticed: a list to choose from, or a link that is to
/// open behind this page.
pub fn wanted(view: &WebView, opened: Opened) {
    if let Some(address) = opened.options["behind"].as_str() {
        policy::behind(view, address);
        return;
    }
    if opened.options["scroll"].is_array() {
        view.imp().trail.scrolled(&opened.options["scroll"]);
        return;
    }
    let menu = OptionMenu(Rc::new(opened));
    let all = view.told().options.all();
    let _ = all.iter().any(|told| told(view, &menu, (), ()));
}
