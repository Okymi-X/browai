//! From the start of a page to its end: making it, where it goes, what it shows, and
//! closing it.

use super::calls::{text, tried, value};
use super::context::{TlsCertificate, WebContext};
use super::policy::{
    AutoplayPolicy, NavigationAction, NavigationType, Outcome, PolicyDecision, PolicyDecisionType,
};
use super::protocol::Protocol;
use super::traffic::{NetworkError, PolicyError};
use super::view::{Core, LoadEvent, WebView, aside};
use super::{asking, doing, download, failing, history, icon, keys, menu, permission, traffic};
use futures_channel::oneshot;
use gtk::gio::TlsCertificateFlags;
use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::Win32::Foundation::ERROR_INVALID_STATE;
use windows::core::{Interface, Result};

const NOWHERE: &str = "about:blank";

/// Where a page is on its way.
/// How long the browser waits for one that was here before it, and how often it looks.
const PATIENCE: Duration = Duration::from_secs(15);
const PAUSE: Duration = Duration::from_millis(100);

#[derive(Default)]
pub struct State {
    /// The name the engine has for the main frame.
    main: RefCell<String>,
    /// The page was asked whether it can be left, and is closed when it agrees.
    is_leaving: Cell<bool>,
    /// What is coming has begun to arrive.
    has_arrived: Cell<bool>,
    /// Its certificate is a question of its own.
    is_doubted: Cell<bool>,
    /// It became a file.
    is_file: Cell<bool>,
    autoplay: Cell<Option<AutoplayPolicy>>,
    /// The way that is being gone now. One it has replaced also tells that it is over.
    going: Cell<Option<u64>>,
    /// The address that asked for a name and password last.
    gate: RefCell<String>,
}

impl State {
    /// A document of this frame is loaded. The first one of all belongs to the page itself.
    pub fn meet_frame(&self, frame: &str) {
        let mut main = self.main.borrow_mut();
        if main.is_empty() {
            frame.clone_into(&mut main);
        }
    }

    pub fn is_main(&self, frame: Option<&str>) -> bool {
        Some(self.main.borrow().as_str()) == frame
    }

    /// The person stays on the page.
    pub fn stay(&self) {
        self.is_leaving.set(false);
    }

    /// Whether this address asked for a name and password already, and asks once more.
    pub fn asks_again(&self, address: &str) -> bool {
        self.gate.replace(address.to_owned()) == address
    }

    pub fn became_file(&self) {
        self.is_file.set(true);
    }
}

/// Has the engine make a page, which is there some time later.
pub fn begin(view: &WebView, context: &WebContext) {
    let (page, owner) = (view.downgrade(), context.clone());
    context.with_engine(move |engine| {
        let (engine, started) = (engine.clone(), Instant::now());
        glib::spawn_future_local(async move {
            loop {
                match made(&engine, &owner).await {
                    // Another start of the browser with other arguments is not over yet.
                    Err(error)
                        if error.code() == ERROR_INVALID_STATE.to_hresult()
                            && started.elapsed() < PATIENCE =>
                    {
                        glib::timeout_future(PAUSE).await;
                    }
                    Err(error) => return tried(Err(error), "make a page"),
                    Ok(controller) => {
                        let ready = match page.upgrade() {
                            Some(view) => set_up(&view, &owner, controller),
                            None => com!(controller.Close()),
                        };
                        return tried(ready, "make a page");
                    }
                }
            }
        });
    });
}

async fn made(
    engine: &ICoreWebView2Environment,
    context: &WebContext,
) -> Result<ICoreWebView2Controller> {
    let (sender, receiver) = oneshot::channel();
    let sender = Cell::new(Some(sender));
    let told =
        CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |code, controller| {
            let made = code.and_then(|()| controller.ok_or_else(windows::core::Error::empty));
            if let Some(sender) = sender.take() {
                // Nobody stops waiting for it.
                let _ = sender.send(made);
            }
            Ok(())
        }));
    ask_for(engine, context, &told)?;
    let answer = receiver.await;
    answer.unwrap_or_else(|_| Err(windows::core::Error::empty()))
}

fn ask_for(
    engine: &ICoreWebView2Environment,
    context: &WebContext,
    made: &ICoreWebView2CreateCoreWebView2ControllerCompletedHandler,
) -> Result<()> {
    let engine = engine.cast::<ICoreWebView2Environment10>()?;
    let options = com!(engine.CreateCoreWebView2ControllerOptions())?;
    com!(options.SetIsInPrivateModeEnabled(context.is_private()))?;
    com!(engine.CreateCoreWebView2ControllerWithOptions(aside(), &options, made))
}

/// Connects a new page to everything the browser wants to know and decide.
fn set_up(view: &WebView, context: &WebContext, controller: ICoreWebView2Controller) -> Result<()> {
    let engine = com!(controller.CoreWebView2())?;
    let core = Core {
        protocol: Protocol::new(&engine)?,
        controller,
        view: engine,
    };
    let sized = core.controller.cast::<ICoreWebView2Controller3>()?;
    // The window decides about sizes, for pages as for everything else in it.
    com!(sized.SetShouldDetectMonitorScaleChanges(false))?;
    com!(sized.SetRasterizationScale(f64::from(view.scale_factor())))?;

    let inside = view.imp();
    if let Some(settings) = inside.settings.get() {
        settings.begin(&core, context)?;
    }
    traffic::watch(view, &core.protocol)?;
    if let Some(manager) = inside.manager.get() {
        let page = view.downgrade();
        let is_alone = inside.is_alone.clone();
        manager.serve(&core.protocol, is_alone, move |opened| {
            if let Some(view) = page.upgrade() {
                asking::wanted(&view, opened);
            }
        })?;
        manager.fence().guard(view, &core.protocol)?;
    }
    asking::connect(view, &core)?;
    permission::connect(view, &core)?;
    download::connect(view, &core)?;
    menu::connect(view, &core)?;
    keys::connect(view, &core)?;
    failing::connect(view, &core)?;
    doing::listen(view, &core.protocol)?;
    connect_way(view, &core)?;
    connect_look(view, &core)?;
    find_main_frame(view, &core.protocol);
    if let Ok(profile) = core
        .view
        .cast::<ICoreWebView2_13>()
        .and_then(|view| com!(view.Profile()))
    {
        context.meet_profile(&core.protocol, profile);
    }
    view.meet(core);
    Ok(())
}

fn find_main_frame(view: &WebView, protocol: &Protocol) {
    let (page, protocol) = (view.downgrade(), protocol.clone());
    glib::spawn_future_local(async move {
        let tree = protocol.ask("Page.getFrameTree", &json!({})).await;
        if let (Some(view), Ok(tree)) = (page.upgrade(), tree) {
            let main = tree["frameTree"]["frame"]["id"].as_str();
            let known = &view.imp().loading.main;
            known.replace(main.unwrap_or_default().to_owned());
        }
    });
}

fn connect_way(view: &WebView, core: &Core) -> Result<()> {
    let mut token = 0;
    let page = view.downgrade();
    let starts = NavigationStartingEventHandler::create(Box::new(move |_, way| {
        match page.upgrade().zip(way) {
            Some((view, way)) => set_out(&view, &way),
            None => Ok(()),
        }
    }));
    com!(core.view.add_NavigationStarting(&starts, &mut token))?;
    let page = view.downgrade();
    let arrives = ContentLoadingEventHandler::create(Box::new(move |engine, _| {
        if let Some((view, engine)) = page.upgrade().zip(engine) {
            let state = &view.imp().loading;
            state.has_arrived.set(true);
            view.forget_capture();
            show_place(&view, &engine);
            history::arrived(&view);
            tell(&view, LoadEvent::Committed);
        }
        Ok(())
    }));
    com!(core.view.add_ContentLoading(&arrives, &mut token))?;
    let page = view.downgrade();
    let ends = NavigationCompletedEventHandler::create(Box::new(move |_, way| {
        match page.upgrade().zip(way) {
            Some((view, way)) => arrive(&view, &way),
            None => Ok(()),
        }
    }));
    com!(core.view.add_NavigationCompleted(&ends, &mut token))?;
    // Also for a jump within the page, which loads nothing.
    let page = view.downgrade();
    let moves = SourceChangedEventHandler::create(Box::new(move |engine, change| {
        let Some(((view, engine), change)) = page.upgrade().zip(engine).zip(change) else {
            return Ok(());
        };
        if !value(|is_new| com!(change.IsNewDocument(is_new))).as_bool() {
            show_place(&view, &engine);
            if view.imp().loading.going.get().is_none() {
                // The address that was asked for turned out to be in the same document.
                view.set_loading(false);
            }
        }
        Ok(())
    }));
    com!(core.view.add_SourceChanged(&moves, &mut token))?;
    let page = view.downgrade();
    let changes = HistoryChangedEventHandler::create(Box::new(move |_, _| {
        if let Some(view) = page.upgrade() {
            history::learn(&view);
        }
        Ok(())
    }));
    com!(core.view.add_HistoryChanged(&changes, &mut token))?;
    let page = view.downgrade();
    let closes = WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
        if let Some(view) = page.upgrade() {
            close(&view);
        }
        Ok(())
    }));
    com!(core.view.add_WindowCloseRequested(&closes, &mut token))?;
    let page = view.downgrade();
    let opens = NewWindowRequestedEventHandler::create(Box::new(move |_, window| {
        match page.upgrade().zip(window) {
            Some((view, window)) => open(&view, window),
            None => Ok(()),
        }
    }));
    com!(core.view.add_NewWindowRequested(&opens, &mut token))
}

fn connect_look(view: &WebView, core: &Core) -> Result<()> {
    let mut token = 0;
    let page = view.downgrade();
    let named = DocumentTitleChangedEventHandler::create(Box::new(move |engine, _| {
        if let Some((view, engine)) = page.upgrade().zip(engine) {
            let title = text(|title| com!(engine.DocumentTitle(title)));
            view.imp().title.replace(title);
            view.notify("title");
        }
        Ok(())
    }));
    com!(core.view.add_DocumentTitleChanged(&named, &mut token))?;
    let page = view.downgrade();
    let sounds = IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |engine, _| {
        if let Some((view, engine)) = page.upgrade().zip(engine) {
            let engine = engine.cast::<ICoreWebView2_8>()?;
            let plays = value(|plays| com!(engine.IsDocumentPlayingAudio(plays)));
            view.imp().is_playing.set(plays.as_bool());
            view.notify("is-playing-audio");
        }
        Ok(())
    }));
    let heard = core.view.cast::<ICoreWebView2_8>()?;
    com!(heard.add_IsDocumentPlayingAudioChanged(&sounds, &mut token))?;
    let page = view.downgrade();
    let fills = ContainsFullScreenElementChangedEventHandler::create(Box::new(move |engine, _| {
        if let Some((view, engine)) = page.upgrade().zip(engine) {
            let is_full = value(|is_full| com!(engine.ContainsFullScreenElement(is_full)));
            let told = view.told();
            let hooks = if is_full.as_bool() {
                told.enter_full.all()
            } else {
                told.leave_full.all()
            };
            let _ = hooks.iter().any(|told| told(&view));
        }
        Ok(())
    }));
    com!(
        core.view
            .add_ContainsFullScreenElementChanged(&fills, &mut token)
    )?;
    let page = view.downgrade();
    let icons = FaviconChangedEventHandler::create(Box::new(move |engine, _| {
        if let Some((view, engine)) = page.upgrade().zip(engine) {
            icon::fetch(&view, &engine)?;
        }
        Ok(())
    }));
    let marked = core.view.cast::<ICoreWebView2_15>()?;
    com!(marked.add_FaviconChanged(&icons, &mut token))
}

/// Whatever was loading does not count any more.
pub fn abandon(view: &WebView) {
    view.imp().loading.going.set(None);
}

fn tell(view: &WebView, event: LoadEvent) {
    for told in view.told().load_changed.all() {
        told(view, event);
    }
}

/// Notes the address of what is shown now.
fn show_place(view: &WebView, engine: &ICoreWebView2) {
    let place = text(|place| com!(engine.Source(place)));
    view.imp().shown.replace(place.clone());
    view.set_uri(&place);
}

/// Asks the browser about an address before the engine goes there.
pub fn decide(view: &WebView, decision: &PolicyDecision, kind: PolicyDecisionType) -> Outcome {
    let all = view.told().decide.all();
    let _ = all.iter().any(|decide| decide(view, decision, kind));
    decision.outcome()
}

fn set_out(view: &WebView, way: &ICoreWebView2NavigationStartingEventArgs) -> Result<()> {
    let address = text(|address| com!(way.Uri(address)));
    let state = &view.imp().loading;
    if state.is_leaving.take() && address == NOWHERE {
        // The page agreed to be left. It goes with its tab.
        com!(way.SetCancel(true))?;
        close(view);
        return Ok(());
    }
    let is_redirected = value(|is| com!(way.IsRedirected(is))).as_bool();
    let kind = if value(|is| com!(way.IsUserInitiated(is))).as_bool() {
        NavigationType::LinkClicked
    } else {
        NavigationType::Other
    };
    let decision = PolicyDecision::going(NavigationAction {
        address: address.clone(),
        kind,
        button: 0,
        modifiers: 0,
    });
    match decide(view, &decision, PolicyDecisionType::NavigationAction) {
        Outcome::Stay => {
            if state.going.get().is_none() {
                view.set_loading(false);
                view.set_uri(&view.imp().shown.borrow());
            }
            return com!(way.SetCancel(true));
        }
        Outcome::Go => state.autoplay.set(None),
        Outcome::GoWith(policy) => state.autoplay.set(Some(policy)),
    }
    if let Some(context) = view.engine_context() {
        let may_play = state.autoplay.get() == Some(AutoplayPolicy::Allow);
        permission::let_play(context, &address, may_play);
    }
    state
        .going
        .set(Some(value(|id| com!(way.NavigationId(id)))));
    let kind = way.cast::<ICoreWebView2NavigationStartingEventArgs3>()?;
    let kind = value(|kind_| com!(kind.NavigationKind(kind_)));
    if kind == COREWEBVIEW2_NAVIGATION_KIND_NEW_DOCUMENT {
        view.imp().trail.set_out();
    }
    state.has_arrived.set(false);
    state.is_doubted.set(false);
    state.is_file.set(false);
    state.gate.take();
    view.set_uri(&address);
    view.set_loading(true);
    tell(
        view,
        if is_redirected {
            LoadEvent::Redirected
        } else {
            LoadEvent::Started
        },
    );
    // What is set for a site has to be there before its page is.
    let arrival = PolicyDecision::arriving(&address);
    decide(view, &arrival, PolicyDecisionType::Response);
    Ok(())
}

fn arrive(view: &WebView, way: &ICoreWebView2NavigationCompletedEventArgs) -> Result<()> {
    let state = &view.imp().loading;
    if state.going.get() != Some(value(|id| com!(way.NavigationId(id)))) {
        return Ok(());
    }
    state.going.set(None);
    let is_success = value(|is| com!(way.IsSuccess(is))).as_bool();
    let answer = way.cast::<ICoreWebView2NavigationCompletedEventArgs2>()?;
    let status = value(|status| com!(answer.HttpStatusCode(status)));
    // The engine also calls it a failure when a site answers that there is no such page.
    if !is_success && status == 0 {
        let why = value(|why| com!(way.WebErrorStatus(why)));
        let address = view.uri().unwrap_or_default();
        if !state.is_doubted.get() {
            fail(view, &address, &reason(why, state.is_file.get()));
        }
        if !state.has_arrived.get() {
            // The page before it is still there.
            let shown = view.imp().shown.borrow().clone();
            view.set_uri(&shown);
        }
    }
    tell(view, LoadEvent::Finished);
    view.set_loading(false);
    history::scroll_back(view);
    Ok(())
}

fn reason(why: COREWEBVIEW2_WEB_ERROR_STATUS, is_file: bool) -> glib::Error {
    if is_file {
        let error = PolicyError::FrameLoadInterruptedByPolicyChange;
        return glib::Error::new(error, "it is saved as a file");
    }
    let words = match why {
        COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED => {
            return glib::Error::new(NetworkError::Cancelled, "cancelled");
        }
        COREWEBVIEW2_WEB_ERROR_STATUS_HOST_NAME_NOT_RESOLVED => "there is no site of that name",
        COREWEBVIEW2_WEB_ERROR_STATUS_CANNOT_CONNECT
        | COREWEBVIEW2_WEB_ERROR_STATUS_SERVER_UNREACHABLE => "the site cannot be reached",
        COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT => "the site did not answer in time",
        COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED
        | COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_RESET => "the connection was cut",
        COREWEBVIEW2_WEB_ERROR_STATUS_DISCONNECTED => "this computer has no connection",
        COREWEBVIEW2_WEB_ERROR_STATUS_REDIRECT_FAILED => "the site sends visitors in a circle",
        COREWEBVIEW2_WEB_ERROR_STATUS_ERROR_HTTP_INVALID_SERVER_RESPONSE => {
            "the site answered with nothing a browser can read"
        }
        COREWEBVIEW2_WEB_ERROR_STATUS_VALID_AUTHENTICATION_CREDENTIALS_REQUIRED => {
            "the site wants a user name and password"
        }
        _ => "it did not load",
    };
    glib::Error::new(NetworkError::Failed, words)
}

fn fail(view: &WebView, address: &str, error: &glib::Error) {
    let all = view.told().load_failed.all();
    let is_seen_to = all
        .iter()
        .any(|told| told(view, LoadEvent::Committed, address, error));
    let is_over = error.matches(NetworkError::Cancelled)
        || error.matches(PolicyError::FrameLoadInterruptedByPolicyChange);
    if !is_seen_to && !is_over {
        failing::explain(view, address, error.message());
    }
}

/// The engine does not even try to go there.
pub fn refused(view: &WebView, address: &str, why: &windows::core::Error) {
    let error = glib::Error::new(NetworkError::Failed, &why.message());
    fail(view, address, &error);
    tell(view, LoadEvent::Finished);
    view.set_loading(false);
}

/// A certificate nobody trusts. What it belongs to is not loaded before someone does.
pub fn doubt(
    view: &WebView,
    address: &str,
    certificate: &TlsCertificate,
    flaws: TlsCertificateFlags,
) {
    let is_page = view.uri().is_some_and(|uri| same_site(&uri, address));
    if !is_page || view.imp().loading.is_doubted.replace(true) {
        return;
    }
    let (page, address) = (view.downgrade(), address.to_owned());
    let certificate = certificate.clone();
    // The engine waits for this call to end before it goes on.
    glib::idle_add_local_once(move || {
        if let Some(view) = page.upgrade() {
            let all = view.told().tls_failed.all();
            let _ = all
                .iter()
                .any(|told| told(&view, &address, &certificate, flaws));
        }
    });
}

fn same_site(one: &str, other: &str) -> bool {
    one.split('/').take(3).eq(other.split('/').take(3))
}

/// Closes the page if it does not object. The engine asks it before it goes elsewhere, so it
/// is sent to an empty page, which it never reaches.
pub fn leave(view: &WebView) {
    let is_new = view.imp().shown.borrow().is_empty();
    if is_new || view.core().is_none() {
        close(view);
        return;
    }
    view.imp().loading.is_leaving.set(true);
    view.with_core(|view, core| {
        let there = windows::core::HSTRING::from(NOWHERE);
        if com!(core.view.Navigate(&there)).is_err() {
            close(view);
        }
    });
}

/// Not at once, because the engine may be in the middle of telling something.
fn close(view: &WebView) {
    let page = view.downgrade();
    glib::idle_add_local_once(move || {
        if let Some(view) = page.upgrade() {
            view.told().close.all().iter().for_each(|told| told(&view));
            if view.parent().is_none() {
                view.end();
            }
        }
    });
}

/// A page opens another one. Only after a click or a key of someone.
fn open(view: &WebView, window: ICoreWebView2NewWindowRequestedEventArgs) -> Result<()> {
    com!(window.SetHandled(true))?;
    if !value(|is| com!(window.IsUserInitiated(is))).as_bool() {
        return Ok(());
    }
    let waits = com!(window.GetDeferral())?;
    let page = view.downgrade();
    glib::idle_add_local_once(move || {
        let hooks = page.upgrade().map(|view| (view.told().create.all(), view));
        let made = hooks.and_then(|(all, view)| all.iter().find_map(|create| create(&view, ())));
        let Some(made) = made.and_downcast::<WebView>() else {
            tried(com!(waits.Complete()), "refuse a window");
            return;
        };
        let goal = text(|goal| com!(window.Uri(goal)));
        made.set_loading(!goal.is_empty() && goal != NOWHERE);
        made.set_uri(if goal.is_empty() { NOWHERE } else { &goal });
        made.with_core(move |_, core| {
            let given = com!(window.SetNewWindow(&core.view));
            tried(given.and_then(|()| com!(waits.Complete())), "open a window");
        });
    });
    Ok(())
}
