//! The private channel to the perception script in every frame of one page.
//!
//! Each frame script asks for its next command and waits for the reply, so commands
//! reach cross-origin frames without the page being able to notice.

use crate::engine::web::{self, Reply, UserContentManager, open_channel};
use anyhow::{Result, anyhow, bail};
use futures_channel::oneshot;
use gtk::glib;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

const SCRIPT: &str = concat!(
    include_str!("scripts/news.js"),
    include_str!("scripts/audit.js"),
    include_str!("scripts/signin.js"),
    include_str!("scripts/agent.js")
);
/// For the page itself, where the engine has no passkeys.
const PASSKEYS: &str = include_str!("scripts/passkey.js");
const NO_PASSKEYS: &str = include_str!("scripts/no-passkey.js");
pub(super) const TIMEOUT: Duration = Duration::from_millis(2500);
const TURN: Duration = Duration::from_millis(5);

/// Identifies one document in one frame. A reload makes a new token.
pub type Token = Rc<str>;

#[derive(Default)]
pub struct Frames {
    entries: RefCell<HashMap<Token, Entry>>,
    /// Several tabs use this channel, because one opened the others.
    shared: Cell<bool>,
    arrivals: Cell<u64>,
    next_call: Cell<u64>,
    heard: RefCell<Option<Heard>>,
}

type Heard = Box<dyn Fn(&Token, News)>;

/// What a document tells without being asked.
pub enum News {
    /// The number of script errors changed.
    Errors,
    /// The page itself did not answer in time.
    Silence,
    /// A sign-in was sent.
    Entered { name: String, password: String },
    /// The page asks for a passkey, or takes that back.
    Passkey(Value),
}

struct Entry {
    arrived: u64,
    hidden: bool,
    errors: usize,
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
    #[serde(default)]
    notice: bool,
    #[serde(default)]
    hidden: bool,
    /// Script errors since the document was opened.
    #[serde(default)]
    errors: usize,
    id: Option<u64>,
    #[serde(default)]
    result: Value,
    error: Option<String>,
    entered: Option<Entered>,
    passkey: Option<Value>,
}

#[derive(Deserialize)]
struct Entered {
    name: String,
    password: String,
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
    /// With `passkeys`, pages can ask for them.
    pub fn install(passkeys: bool) -> (UserContentManager, Rc<Self>) {
        let frames = Rc::new(Self::default());
        let receiver = frames.clone();
        let for_page = match (web::HAS_PASSKEYS, passkeys) {
            (false, true) => Some(PASSKEYS),
            (true, false) => Some(NO_PASSKEYS),
            (false, false) | (true, true) => None,
        };
        let manager = open_channel(SCRIPT, for_page, move |text, reply| {
            receiver.receive(text, reply);
        });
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
        if message.notice {
            drop(entries);
            self.hear(message);
            return;
        }
        let known = entries.remove(message.token.as_str());
        if known.is_none() && message.path.is_empty() && !self.shared.get() {
            entries.clear();
        }
        let arrived = known
            .as_ref()
            .map_or_else(|| self.arrivals.get() + 1, |entry| entry.arrived);
        self.arrivals.set(self.arrivals.get().max(arrived));
        let waiter = known.and_then(|entry| entry.waiter);
        entries.insert(
            message.token.into(),
            Entry {
                arrived,
                hidden: message.hidden,
                errors: message.errors,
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

    fn hear(&self, message: Message) {
        let mut news = Vec::new();
        let token: Token = message.token.into();
        if let Some(entry) = self.entries.borrow_mut().get_mut(&token) {
            entry.hidden = message.hidden;
            if std::mem::replace(&mut entry.errors, message.errors) != message.errors {
                news.push(News::Errors);
            }
        } else {
            return;
        }
        if let Some(Entered { name, password }) = message.entered {
            news.push(News::Entered { name, password });
        }
        news.extend(message.passkey.map(News::Passkey));
        if let Some(heard) = &*self.heard.borrow() {
            for one in news {
                heard(&token, one);
            }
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

    /// The process of the pages is gone, and every document with it.
    pub fn forget(&self) {
        self.entries.borrow_mut().clear();
    }

    /// Marks the channel as used by more than one tab.
    pub fn share(&self) {
        self.shared.set(true);
    }

    pub fn on_news(&self, run: impl Fn(&Token, News) + 'static) {
        self.heard.replace(Some(Box::new(run)));
    }

    /// Script errors on the page in front, in all its frames.
    pub fn errors(&self) -> usize {
        let entries = self.entries.borrow();
        let in_front = entries
            .values()
            .filter(|entry| !(self.shared.get() && entry.hidden));
        in_front.map(|entry| entry.errors).sum()
    }

    /// The frames of the tab in front, newest first.
    pub fn all(&self) -> Vec<Frame> {
        self.select(|entry| !(self.shared.get() && entry.hidden))
    }

    /// The frames of every tab on this channel.
    pub fn every(&self) -> Vec<Frame> {
        self.select(|_| true)
    }

    fn select(&self, wanted: impl Fn(&Entry) -> bool) -> Vec<Frame> {
        let entries = self.entries.borrow();
        let is_open = |entry: &Entry| entry.idle.as_ref().is_none_or(Reply::is_open);
        let mut seen: Vec<_> = entries
            .iter()
            .filter(|(_, entry)| is_open(entry) && wanted(entry))
            .collect();
        seen.sort_by_key(|(_, entry)| std::cmp::Reverse(entry.arrived));
        let describe = |(token, entry): (&Token, &Entry)| Frame {
            token: token.clone(),
            path: entry.path.clone(),
            url: entry.url.clone(),
        };
        seen.into_iter().map(describe).collect()
    }

    /// Runs one command in one frame. A frame that does not answer is forgotten.
    pub async fn call<T: DeserializeOwned>(
        &self,
        token: &str,
        command: &str,
        args: Value,
    ) -> Result<T> {
        self.turn(token).await;
        let answer = self.send(token, command, &args)?;
        match glib::future_with_timeout(TIMEOUT, answer).await {
            Ok(Ok(Ok(result))) => Ok(serde_json::from_value(result)?),
            Ok(Ok(Err(error))) => bail!(error),
            Ok(Err(_)) => bail!("the page changed while it was being read"),
            Err(_) => {
                let gone = self.entries.borrow_mut().remove(token);
                if gone.is_some_and(|entry| entry.path.is_empty())
                    && let Some(heard) = &*self.heard.borrow()
                {
                    heard(&token.into(), News::Silence);
                }
                bail!("the page did not answer in time")
            }
        }
    }

    /// Waits while a frame is still busy with the command of somebody else.
    async fn turn(&self, token: &str) {
        let is_busy = || {
            let entries = self.entries.borrow();
            entries.get(token).is_some_and(|entry| entry.idle.is_none())
        };
        let started = Instant::now();
        while is_busy() && started.elapsed() < TIMEOUT {
            glib::timeout_future(TURN).await;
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
