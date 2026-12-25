//! The line to the engine: commands and events of its inspector protocol. They go through
//! the program itself, so no port is opened. Every frame that runs in a process of its own
//! has its own session.

use futures_channel::oneshot;
use serde_json::Value;
use std::cell::RefCell;
use std::rc::Rc;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2_11, ICoreWebView2DevToolsProtocolEventReceivedEventArgs2,
};
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, CoTaskMemPWSTR,
    DevToolsProtocolEventReceivedEventHandler,
};
use windows::core::{Interface, PWSTR};

/// Names a frame process. The page itself has an empty one.
pub type Session = Rc<str>;

type Listener = Rc<dyn Fn(&Session, &Value)>;

#[derive(Clone)]
pub struct Protocol {
    view: ICoreWebView2_11,
    listeners: Rc<RefCell<Vec<Listener>>>,
}

impl Protocol {
    pub fn new(view: &ICoreWebView2) -> windows::core::Result<Self> {
        Ok(Self {
            view: view.cast()?,
            listeners: Rc::default(),
        })
    }

    /// Sends a command. Commands arrive in the order they are sent. The answer may be left
    /// alone; an error is text of the engine.
    pub fn send(
        &self,
        session: &Session,
        method: &str,
        parameters: &Value,
    ) -> oneshot::Receiver<Result<Value, String>> {
        let (sender, receiver) = oneshot::channel();
        let sender = RefCell::new(Some(sender));
        let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
            move |code, answer: String| {
                let outcome = match code {
                    Ok(()) => Ok(serde_json::from_str(&answer).unwrap_or_default()),
                    Err(error) => Err(told(&answer).unwrap_or_else(|| error.message())),
                };
                if let Some(sender) = sender.take() {
                    // Whoever asked may have stopped waiting.
                    let _ = sender.send(outcome);
                }
                Ok(())
            },
        ));
        let [session, method, parameters] =
            [&**session, method, &parameters.to_string()].map(|text| CoTaskMemPWSTR::from(text));
        // SAFETY: the texts live until the call returns, which copies them, and the engine
        // holds its own reference to the handler.
        let sent = unsafe {
            self.view.CallDevToolsProtocolMethodForSession(
                *session.as_ref().as_pcwstr(),
                *method.as_ref().as_pcwstr(),
                *parameters.as_ref().as_pcwstr(),
                &done,
            )
        };
        if let Err(error) = sent {
            eprintln!("browai: the engine refused a command: {error}");
        }
        receiver
    }

    /// Runs `listener` for every event of this name, in any session.
    pub fn on(
        &self,
        event: &str,
        listener: impl Fn(&Session, &Value) + 'static,
    ) -> windows::core::Result<()> {
        let listener: Listener = Rc::new(listener);
        self.listeners.borrow_mut().push(listener.clone());
        let heard = DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, event| {
            let Some(event) = event else { return Ok(()) };
            let mut text = PWSTR::null();
            // SAFETY: both calls return text that is ours to free, which `take` does.
            let (parameters, session) = unsafe {
                event.ParameterObjectAsJson(&mut text)?;
                let parameters = CoTaskMemPWSTR::from(text).to_string();
                let mut text = PWSTR::null();
                event
                    .cast::<ICoreWebView2DevToolsProtocolEventReceivedEventArgs2>()?
                    .SessionId(&mut text)?;
                (parameters, CoTaskMemPWSTR::from(text).to_string())
            };
            listener(
                &session.into(),
                &serde_json::from_str(&parameters).unwrap_or_default(),
            );
            Ok(())
        }));
        let name = CoTaskMemPWSTR::from(event);
        let mut token = 0;
        // SAFETY: as above; the listener stays as long as the view.
        unsafe {
            self.view
                .GetDevToolsProtocolEventReceiver(*name.as_ref().as_pcwstr())?
                .add_DevToolsProtocolEventReceived(&heard, &mut token)
        }
    }
}

/// What the engine says about a command that failed.
fn told(answer: &str) -> Option<String> {
    let answer: Value = serde_json::from_str(answer).ok()?;
    Some(answer["message"].as_str()?.to_owned())
}
