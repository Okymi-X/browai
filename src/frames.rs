//! The private channel to the perception script in every frame of one page.
//!
//! Each frame script asks for its next command and waits for the reply, so commands
//! reach cross-origin frames without the page being able to notice.

use crate::raw::Reply;
use anyhow::{Result, anyhow, bail};
use futures_channel::oneshot;
use gtk::glib::{self, prelude::*};
use javascriptcore::{Value as JsValue, ValueExt};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;
use webkit2gtk::{
    UserContentInjectedFrames, UserContentManager, UserContentManagerExt, UserScript,
    UserScriptInjectionTime,
};

const CHANNEL: &str = "browai";
const WORLD: &str = "browai";
const SIGNAL: &str = "script-message-with-reply-received::browai";
const SCRIPT: &str = include_str!("agent.js");
const TIMEOUT: Duration = Duration::from_millis(2500);

/// Identifies one document in one frame. A reload makes a new token.
pub type Token = Rc<str>;

#[derive(Default)]
pub struct Frames {
    entries: RefCell<HashMap<Token, Entry>>,
    next_call: Cell<u64>,
}

struct Entry {
    path: Vec<usize>,
    url: String,
    idle: Option<Reply>,
    waiter: Option<(u64, oneshot::Sender<Outcome>)>,
}

type Outcome = Result<Value, String>;

#[derive(Deserialize)]
struct Message {
    token: String,
    #[serde(default)]
    path: Vec<usize>,
    #[serde(default)]
    url: String,
    #[serde(default)]
    closed: bool,
    id: Option<u64>,
    #[serde(default)]
    result: Value,
    error: Option<String>,
}

/// A frame as last seen.
#[derive(Debug, Clone)]
pub struct Frame {
    pub token: Token,
    pub path: Vec<usize>,
    pub url: String,
}

impl Frames {
    /// Installs the script and the channel; returns what a new web view needs.
    pub fn install() -> (UserContentManager, Rc<Self>) {
        let manager = UserContentManager::new();
        let frames = Rc::new(Self::default());
        manager.register_script_message_handler_with_reply(CHANNEL, Some(WORLD));
        let receiver = frames.clone();
        manager.connect_local(SIGNAL, false, move |values| {
            if let (Some(text), Some(reply)) = (message_text(&values[1]), Reply::take(&values[2])) {
                receiver.receive(&text, reply);
            }
            Some(true.to_value())
        });
        manager.add_script(&UserScript::for_world(
            SCRIPT,
            UserContentInjectedFrames::AllFrames,
            UserScriptInjectionTime::Start,
            WORLD,
            &[],
            &[],
        ));
        (manager, frames)
    }

    fn receive(&self, text: &str, reply: Reply) {
        let Ok(message) = serde_json::from_str::<Message>(text) else {
            eprintln!("browai: ignored a malformed frame message");
            return;
        };
        let mut entries = self.entries.borrow_mut();
        if message.closed {
            entries.remove(message.token.as_str());
            return;
        }
        if message.path.is_empty() && !entries.contains_key(message.token.as_str()) {
            entries.clear();
        }
        let waiter = entries
            .remove(message.token.as_str())
            .and_then(|entry| entry.waiter);
        entries.insert(
            message.token.into(),
            Entry {
                path: message.path,
                url: message.url,
                idle: Some(reply),
                waiter: None,
            },
        );
        drop(entries);
        if let (Some((expected, sender)), Some(id)) = (waiter, message.id)
            && expected == id
        {
            let outcome = message.error.map_or(Ok(message.result), Err);
            // The caller may have given up already; then nobody needs the answer.
            let _ = sender.send(outcome);
        }
    }

    pub fn main(&self) -> Option<Frame> {
        self.all().into_iter().find(|frame| frame.path.is_empty())
    }

    pub fn at(&self, path: &[usize]) -> Option<Frame> {
        self.all().into_iter().find(|frame| frame.path == path)
    }

    pub fn get(&self, token: &str) -> Option<Frame> {
        self.all().into_iter().find(|frame| &*frame.token == token)
    }

    pub fn all(&self) -> Vec<Frame> {
        let describe = |(token, entry): (&Token, &Entry)| Frame {
            token: token.clone(),
            path: entry.path.clone(),
            url: entry.url.clone(),
        };
        self.entries.borrow().iter().map(describe).collect()
    }

    /// Runs one command in one frame. A frame that does not answer is forgotten.
    pub async fn call<T: DeserializeOwned>(
        &self,
        token: &str,
        command: &str,
        args: Value,
    ) -> Result<T> {
        let answer = self.send(token, command, &args)?;
        match glib::future_with_timeout(TIMEOUT, answer).await {
            Ok(Ok(Ok(result))) => Ok(serde_json::from_value(result)?),
            Ok(Ok(Err(error))) => bail!(error),
            Ok(Err(_)) => bail!("the page changed while it was being read"),
            Err(_) => {
                self.entries.borrow_mut().remove(token);
                bail!("the page did not answer in time")
            }
        }
    }

    fn send(&self, token: &str, command: &str, args: &Value) -> Result<oneshot::Receiver<Outcome>> {
        let mut entries = self.entries.borrow_mut();
        let entry = entries
            .get_mut(token)
            .ok_or_else(|| anyhow!("that part of the page is gone"))?;
        let reply = entry
            .idle
            .take()
            .ok_or_else(|| anyhow!("the page is busy"))?;
        let id = self.next_call.get() + 1;
        self.next_call.set(id);
        let (sender, receiver) = oneshot::channel();
        entry.waiter = Some((id, sender));
        reply.send(&json!({ "id": id, "command": command, "args": args }).to_string());
        Ok(receiver)
    }
}

fn message_text(value: &glib::Value) -> Option<String> {
    let message = value.get::<JsValue>().ok()?;
    message.is_string().then(|| message.to_str().to_string())
}
