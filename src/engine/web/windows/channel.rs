//! The private channel to the scripts of the browser. They run in a world of their own in
//! every frame, also of other sites, where the page cannot see them.

use super::protocol::{Protocol, Session};
use serde_json::{Value, json};
use std::rc::Rc;

const WORLD: &str = "browai";
const BINDING: &str = "__browaiSend";
/// Gives the scripts the same way to send as the engine on Linux: a message that is
/// answered later.
const DOOR: &str = r"(() => {
  const send = globalThis.__browaiSend, waiting = new Map();
  let last = 0;
  globalThis.__browaiAnswer = (turn, text) => { waiting.get(turn)?.(text); waiting.delete(turn); };
  const postMessage = (text) => new Promise((done) => {
    waiting.set(++last, done);
    send(JSON.stringify([last, text]));
  });
  globalThis.webkit = { messageHandlers: { browai: { postMessage } } };
})();
";

/// A script that waits for its next command.
pub struct Reply {
    protocol: Protocol,
    session: Session,
    context: i64,
    turn: u64,
}

impl Reply {
    pub fn send(self, text: &str) {
        let expression = format!("__browaiAnswer({}, {})", self.turn, json!(text));
        let what = json!({"expression": expression, "contextId": self.context});
        // A frame that is gone needs no answer.
        drop(self.protocol.send(&self.session, "Runtime.evaluate", &what));
    }
}

/// Installs `script` in every frame and hands each message to `receive`.
pub fn open(
    protocol: &Protocol,
    script: &str,
    receive: impl Fn(&str, Reply) + 'static,
) -> windows::core::Result<()> {
    let line = protocol.clone();
    protocol.on("Runtime.bindingCalled", move |session, event| {
        let payload = event["payload"].as_str().unwrap_or_default();
        let is_ours = event["name"] == BINDING;
        let message = serde_json::from_str::<(u64, String)>(payload).ok();
        let context = event["executionContextId"].as_i64();
        if let (true, Some((turn, text)), Some(context)) = (is_ours, message, context) {
            let reply = Reply {
                protocol: line.clone(),
                session: session.clone(),
                context,
                turn,
            };
            receive(&text, reply);
        }
    })?;
    let source: Rc<str> = format!("{DOOR}{script}").into();
    let (line, text) = (protocol.clone(), source.clone());
    protocol.on("Target.attachedToTarget", move |_, event| {
        if let Some(session) = event["sessionId"].as_str() {
            enter(&line, &session.into(), &text);
        }
    })?;
    enter(protocol, &"".into(), &source);
    Ok(())
}

/// Prepares one frame process. It is not made to wait for this: WebView2 140 then never lets
/// it go on. The script also runs in what is there already.
fn enter(protocol: &Protocol, session: &Session, source: &str) {
    let commands: [(&str, Value); 6] = [
        ("Runtime.enable", json!({})),
        ("Page.enable", json!({})),
        (
            "Runtime.addBinding",
            json!({"name": BINDING, "executionContextName": WORLD}),
        ),
        (
            "Page.addScriptToEvaluateOnNewDocument",
            json!({"source": source, "worldName": WORLD, "runImmediately": true}),
        ),
        (
            "Target.setAutoAttach",
            json!({"autoAttach": true, "waitForDebuggerOnStart": false, "flatten": true}),
        ),
        ("Runtime.runIfWaitingForDebugger", json!({})),
    ];
    for (method, parameters) in commands {
        drop(protocol.send(session, method, &parameters));
    }
}
