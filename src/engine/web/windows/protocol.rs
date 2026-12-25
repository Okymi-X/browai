//! The line to the engine: commands and events of its inspector protocol. They go through
//! the program itself, so no port is opened. Every frame that runs in a process of its own
//! has its own session.

use futures_channel::oneshot;
use gtk::glib;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2_11, ICoreWebView2DevToolsProtocolEventReceivedEventArgs2,
};
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler, CoTaskMemPWSTR,
    DevToolsProtocolEventReceivedEventHandler,
};
use windows::core::{Interface, PWSTR};

const PATIENCE: Duration = Duration::from_millis(500);
const POLL: Duration = Duration::from_millis(5);

/// Names a frame process. The page itself has an empty one.
pub type Session = Rc<str>;

type Preparation = Rc<dyn Fn(&Protocol, &Session)>;

#[derive(Clone)]
pub struct Protocol {
    view: ICoreWebView2_11,
    /// The page and every frame process, as they come and go.
    sessions: Rc<RefCell<Vec<Session>>>,
    preparations: Rc<RefCell<Vec<Preparation>>>,
    /// Clicks and keys that are on their way into the page.
    inputs: Rc<Cell<usize>>,
    is_closed: Rc<Cell<bool>>,
}

impl Protocol {
    pub fn new(view: &ICoreWebView2) -> windows::core::Result<Self> {
        let protocol = Self {
            view: view.cast()?,
            sessions: Rc::new(RefCell::new(vec!["".into()])),
            preparations: Rc::default(),
            inputs: Rc::default(),
            is_closed: Rc::default(),
        };
        let line = Rc::downgrade(&protocol.sessions);
        let (view, preparations) = (protocol.view.clone(), protocol.preparations.clone());
        let (inputs, is_closed) = (protocol.inputs.clone(), protocol.is_closed.clone());
        protocol.on("Target.attachedToTarget", move |_, event| {
            let Some((session, sessions)) = event["sessionId"].as_str().zip(line.upgrade()) else {
                return;
            };
            let session: Session = session.into();
            sessions.borrow_mut().push(session.clone());
            let protocol = Self {
                view: view.clone(),
                sessions,
                preparations: preparations.clone(),
                inputs: inputs.clone(),
                is_closed: is_closed.clone(),
            };
            for prepare in preparations.borrow().iter() {
                prepare(&protocol, &session);
            }
            protocol.enter(&session);
        })?;
        let sessions = Rc::downgrade(&protocol.sessions);
        protocol.on("Target.detachedFromTarget", move |_, event| {
            if let Some(sessions) = sessions.upgrade() {
                let gone = event["sessionId"].as_str();
                sessions.borrow_mut().retain(|one| Some(&**one) != gone);
            }
        })?;
        protocol.enter(&"".into());
        Ok(protocol)
    }

    /// Asks for the frames below this one that have a process of their own. They are not made
    /// to wait: WebView2 140 then never lets them go on.
    fn enter(&self, session: &Session) {
        let how = json!({"autoAttach": true, "waitForDebuggerOnStart": false, "flatten": true});
        drop(self.send(session, "Target.setAutoAttach", &how));
        drop(self.send(session, "Runtime.runIfWaitingForDebugger", &json!({})));
    }

    /// Does something in the page and in every frame process, now and whenever one comes.
    pub fn everywhere(&self, prepare: impl Fn(&Self, &Session) + 'static) {
        for session in self.sessions() {
            prepare(self, &session);
        }
        self.preparations.borrow_mut().push(Rc::new(prepare));
    }

    pub fn sessions(&self) -> Vec<Session> {
        self.sessions.borrow().clone()
    }

    /// The page is about to go. What is still sent leads nowhere.
    pub fn close(&self) {
        self.is_closed.set(true);
    }

    pub fn is_closed(&self) -> bool {
        self.is_closed.get()
    }

    /// Sends a command to the page itself, whose answer nobody needs.
    pub fn tell(&self, method: &str, parameters: &Value) {
        drop(self.send(&"".into(), method, parameters));
    }

    /// Sends a click, a key or the like. The engine answers when the page has it.
    pub fn input(&self, method: &str, parameters: &Value) {
        let (answer, inputs) = (
            self.send(&"".into(), method, parameters),
            self.inputs.clone(),
        );
        inputs.set(inputs.get() + 1);
        glib::spawn_future_local(async move {
            // Whether the page did something with it shows in the page.
            let _ = answer.await;
            inputs.set(inputs.get() - 1);
        });
    }

    pub fn has_inputs(&self) -> bool {
        self.inputs.get() > 0
    }

    /// Waits until the page has every input so far. One that shows a question takes them only
    /// after the answer.
    pub async fn inputs_done(&self) {
        let started = Instant::now();
        while self.has_inputs() && started.elapsed() < PATIENCE {
            glib::timeout_future(POLL).await;
        }
    }

    /// Sends a command to the page itself and waits for the answer.
    pub async fn ask(&self, method: &str, parameters: &Value) -> Result<Value, String> {
        self.ask_in(&"".into(), method, parameters).await
    }

    pub async fn ask_in(
        &self,
        session: &Session,
        method: &str,
        parameters: &Value,
    ) -> Result<Value, String> {
        let answer = self.send(session, method, parameters).await;
        answer.unwrap_or_else(|_| Err("the page is gone".into()))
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
        if self.is_closed() {
            return receiver;
        }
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
            [&**session, method, &parameters.to_string()].map(CoTaskMemPWSTR::from);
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
    Some(answer["error"]["message"].as_str()?.to_owned())
}
