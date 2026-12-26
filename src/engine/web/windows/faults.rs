//! What goes wrong in the scripts of a page, for the scripts of the browser in the same frame.
//! The engine tells only the page itself, and whoever listens to its developer channel.

use super::channel::WORLD;
use super::doing::problem_words;
use super::protocol::{Protocol, Session};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// The worlds of one frame, by the number of their context.
#[derive(Default)]
struct Worlds {
    /// Which frame a world of the page belongs to.
    pages: HashMap<(Session, i64), String>,
    /// The worlds of the browser in a frame. The engine may make more than one with its name,
    /// and runs the scripts in only one of them.
    ours: HashMap<(Session, i64), String>,
}

/// Hands every error on for as long as the page is open.
pub fn pass_on(protocol: &Protocol) -> windows::core::Result<()> {
    let worlds: Rc<RefCell<Worlds>> = Rc::default();
    let known = worlds.clone();
    protocol.on("Runtime.executionContextCreated", move |session, event| {
        known.borrow_mut().meet(session, &event["context"]);
    })?;
    let known = worlds.clone();
    protocol.on(
        "Runtime.executionContextDestroyed",
        move |session, event| {
            let gone = event["executionContextId"].as_i64();
            let mut known = known.borrow_mut();
            let stays = |(at, id): &(Session, i64)| at != session || Some(*id) != gone;
            known.pages.retain(|world, _| stays(world));
            known.ours.retain(|world, _| stays(world));
        },
    )?;
    let known = worlds.clone();
    protocol.on("Runtime.executionContextsCleared", move |session, _| {
        let mut known = known.borrow_mut();
        known.pages.retain(|(at, _), _| at != session);
        known.ours.retain(|(at, _), _| at != session);
    })?;
    let line = protocol.clone();
    protocol.on("Runtime.exceptionThrown", move |session, event| {
        let problem = &event["exceptionDetails"];
        for world in worlds.borrow().beside(session, problem) {
            let what = json!({"expression": told(problem), "contextId": world});
            drop(line.send(session, "Runtime.evaluate", &what));
        }
    })
}

impl Worlds {
    fn meet(&mut self, session: &Session, context: &Value) {
        let (id, more) = (context["id"].as_i64(), &context["auxData"]);
        let (Some(id), Some(frame)) = (id, more["frameId"].as_str()) else {
            return;
        };
        let worlds = if context["name"] == WORLD {
            &mut self.ours
        } else if more["isDefault"] == true {
            &mut self.pages
        } else {
            return;
        };
        worlds.insert((session.clone(), id), frame.to_owned());
    }

    /// The worlds of the browser in the frame where that went wrong.
    fn beside(&self, session: &Session, problem: &Value) -> Vec<i64> {
        let context = problem["executionContextId"].as_i64().unwrap_or_default();
        let Some(frame) = self.pages.get(&(session.clone(), context)) else {
            return Vec::new();
        };
        let ours = self.ours.iter();
        ours.filter(|((at, _), beside)| at == session && *beside == frame)
            .map(|((_, world), _)| *world)
            .collect()
    }
}

fn told(problem: &Value) -> String {
    let text = problem["text"].as_str().unwrap_or_default();
    let is_promise = text.contains("(in promise)");
    let words = problem_words(problem);
    let words = if is_promise {
        // As the page would see it, which gets the error itself.
        let kind = problem["exception"]["className"].as_str();
        let kind = format!("{}: ", kind.unwrap_or_default());
        words.strip_prefix(&kind).unwrap_or(&words)
    } else {
        &words
    };
    let address = problem["url"].as_str().unwrap_or_default();
    let line = problem["lineNumber"].as_u64().unwrap_or_default() + 1;
    format!(
        "globalThis.__browaiFault?.({}, {}, {line}, {is_promise})",
        json!(words),
        json!(address)
    )
}
