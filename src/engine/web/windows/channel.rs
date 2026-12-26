//! The private channel to the scripts of the browser. They run in a world of their own in
//! every frame, also of other sites, where the page cannot see them.

use super::faults;
use super::filter::{Fence, Filter};
use super::protocol::{Protocol, Session};
use super::settings::UserStyleSheet;
use gtk::glib;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub const WORLD: &str = "browai";
const BINDING: &str = "__browaiSend";
/// Gives the scripts the same way to send as the engine on Linux: a message that is
/// answered later.
const DOOR: &str = include_str!("door.js");

/// A script that waits for its next command.
pub struct Reply {
    protocol: Protocol,
    session: Session,
    context: i64,
    turn: u64,
}

impl Reply {
    /// Whether the page it leads to is still open. One that is closed says no goodbye.
    pub fn is_open(&self) -> bool {
        !self.protocol.is_closed()
    }

    pub fn send(self, text: &str) {
        let expression = format!("__browaiAnswer({}, {})", self.turn, json!(text));
        let what = json!({"expression": expression, "contextId": self.context});
        if !self.protocol.has_inputs() {
            // A frame that is gone needs no answer.
            drop(self.protocol.send(&self.session, "Runtime.evaluate", &what));
            return;
        }
        // What was clicked or typed before is there first, as the person would expect.
        glib::spawn_future_local(async move {
            self.protocol.inputs_done().await;
            drop(self.protocol.send(&self.session, "Runtime.evaluate", &what));
        });
    }
}

/// A list of options that a page opens while the AI drives, from `door.js`.
pub struct Opened {
    pub protocol: Protocol,
    pub session: Session,
    pub context: i64,
    pub options: Value,
}

type Receiver = Rc<dyn Fn(&str, Reply)>;
type Chooser = Rc<dyn Fn(Opened)>;

/// What the browser puts into pages: its scripts, the person's styles and what they may not
/// load. Pages that open each other share it.
#[derive(Clone)]
pub struct UserContentManager(Rc<Shared>);

struct Shared {
    script: String,
    for_page: Option<String>,
    receive: Receiver,
    doors: RefCell<Vec<Door>>,
    styles: RefCell<Vec<String>>,
    fence: Fence,
}

/// One page that has the scripts.
struct Door {
    protocol: Protocol,
    /// The frames its scripts run in.
    frames: Rc<RefCell<Vec<(Session, i64)>>>,
    /// The script with the styles of the person, in each process.
    dressed: Rc<RefCell<Vec<(Session, String)>>>,
    is_alone: Rc<Cell<bool>>,
}

/// Prepares scripts for a page: `script` for every frame, where the page cannot see it, and
/// `for_page` for the page itself. Each message `script` sends goes to `receive`.
pub fn open_channel(
    script: &str,
    for_page: Option<&str>,
    receive: impl Fn(&str, Reply) + 'static,
) -> UserContentManager {
    UserContentManager(Rc::new(Shared {
        script: format!("{DOOR}{script}"),
        for_page: for_page.map(str::to_owned),
        receive: Rc::new(receive),
        doors: RefCell::default(),
        styles: RefCell::default(),
        fence: Fence::default(),
    }))
}

impl UserContentManager {
    /// Puts everything into one more page. `is_alone` tells whether the AI drives it, whose
    /// lists of options go to `choose`.
    pub(super) fn serve(
        &self,
        protocol: &Protocol,
        is_alone: Rc<Cell<bool>>,
        choose: impl Fn(Opened) + 'static,
    ) -> windows::core::Result<()> {
        let (receive, choose): (Receiver, Chooser) = (self.0.receive.clone(), Rc::new(choose));
        // Weak in effect: the engine drops its listeners with the page.
        let line = protocol.clone();
        protocol.on("Runtime.bindingCalled", move |session, event| {
            if event["name"] == BINDING {
                hear(&line, session, event, &receive, &choose);
            }
        })?;
        let frames: Rc<RefCell<Vec<(Session, i64)>>> = Rc::default();
        let (line, alone, known) = (protocol.clone(), is_alone.clone(), frames.clone());
        protocol.on("Runtime.executionContextCreated", move |session, event| {
            let context = &event["context"];
            if let Some(id) = context["id"].as_i64().filter(|_| context["name"] == WORLD) {
                known.borrow_mut().push((session.clone(), id));
                tell_alone(&line, session, id, alone.get());
            }
        })?;
        faults::pass_on(protocol)?;
        let known = frames.clone();
        protocol.on(
            "Runtime.executionContextDestroyed",
            move |session, event| {
                let gone = event["executionContextId"].as_i64();
                known
                    .borrow_mut()
                    .retain(|(at, id)| at != session || Some(*id) != gone);
            },
        )?;
        let known = frames.clone();
        protocol.on("Runtime.executionContextsCleared", move |session, _| {
            known.borrow_mut().retain(|(at, _)| at != session);
        })?;
        let (script, for_page) = (self.0.script.clone(), self.0.for_page.clone());
        protocol.everywhere(move |protocol, session| {
            enter(protocol, session, &script, for_page.as_deref());
        });
        let door = Door {
            protocol: protocol.clone(),
            frames,
            dressed: Rc::default(),
            is_alone,
        };
        door.dress(&self.0.styles.borrow());
        self.0.doors.borrow_mut().push(door);
        Ok(())
    }

    /// Tells the scripts in one page whether the AI drives.
    pub(super) fn tell_alone(&self, is_alone: &Rc<Cell<bool>>) {
        let doors = self.0.doors.borrow();
        for door in doors
            .iter()
            .filter(|door| Rc::ptr_eq(&door.is_alone, is_alone))
        {
            for (session, context) in door.frames.borrow().iter() {
                tell_alone(&door.protocol, session, *context, is_alone.get());
            }
        }
    }

    /// A page that is closed needs nothing any more.
    pub(super) fn leave(&self, is_alone: &Rc<Cell<bool>>) {
        let mut doors = self.0.doors.borrow_mut();
        doors.retain(|door| !Rc::ptr_eq(&door.is_alone, is_alone));
    }

    pub(super) fn fence(&self) -> &Fence {
        &self.0.fence
    }

    pub(super) fn set_filter(&self, filter: Option<&Filter>) {
        self.0.fence.set(filter);
    }

    pub fn remove_all_style_sheets(&self) {
        if !self.0.styles.take().is_empty() {
            self.dress();
        }
    }

    pub fn add_style_sheet(&self, sheet: &UserStyleSheet) {
        self.0.styles.borrow_mut().push(sheet.0.clone());
        self.dress();
    }

    fn dress(&self) {
        for door in self.0.doors.borrow().iter() {
            door.dress(&self.0.styles.borrow());
        }
    }
}

impl Door {
    /// Replaces the styles of the person, in what is open and in what comes.
    fn dress(&self, styles: &[String]) {
        for (session, script) in self.dressed.take() {
            let what = json!({"identifier": script});
            let method = "Page.removeScriptToEvaluateOnNewDocument";
            drop(self.protocol.send(&session, method, &what));
        }
        if styles.is_empty() {
            // What is open still wears the last ones.
            for (session, context) in self.frames.borrow().iter() {
                let what = json!({"expression": "__browaiDress('')", "contextId": context});
                drop(self.protocol.send(session, "Runtime.evaluate", &what));
            }
            return;
        }
        let source = format!("__browaiDress({})", json!(styles.join("\n")));
        for session in self.protocol.sessions() {
            let (protocol, dressed) = (self.protocol.clone(), self.dressed.clone());
            let what = json!({"source": source, "worldName": WORLD, "runImmediately": true});
            gtk::glib::spawn_future_local(async move {
                let method = "Page.addScriptToEvaluateOnNewDocument";
                let added = protocol.ask_in(&session, method, &what).await;
                if let Some(script) = added
                    .ok()
                    .and_then(|a| a["identifier"].as_str().map(str::to_owned))
                {
                    dressed.borrow_mut().push((session, script));
                }
            });
        }
    }
}

fn hear(
    protocol: &Protocol,
    session: &Session,
    event: &Value,
    receive: &Receiver,
    choose: &Chooser,
) {
    let payload = event["payload"].as_str().unwrap_or_default();
    let Some(context) = event["executionContextId"].as_i64() else {
        return;
    };
    if let Ok((turn, text)) = serde_json::from_str::<(u64, String)>(payload) {
        let reply = Reply {
            protocol: protocol.clone(),
            session: session.clone(),
            context,
            turn,
        };
        receive(&text, reply);
    } else if let Ok(options @ Value::Object(_)) = serde_json::from_str(payload) {
        choose(Opened {
            protocol: protocol.clone(),
            session: session.clone(),
            context,
            options,
        });
    }
}

fn tell_alone(protocol: &Protocol, session: &Session, context: i64, is_alone: bool) {
    let what = json!({"expression": format!("__browaiAlone = {is_alone}"), "contextId": context});
    drop(protocol.send(session, "Runtime.evaluate", &what));
}

/// Prepares one process. The scripts also run in what is there already.
fn enter(protocol: &Protocol, session: &Session, script: &str, for_page: Option<&str>) {
    let mut commands: Vec<(&str, Value)> = vec![
        ("Runtime.enable", json!({})),
        ("Page.enable", json!({})),
        (
            "Runtime.addBinding",
            json!({"name": BINDING, "executionContextName": WORLD}),
        ),
        (
            "Page.addScriptToEvaluateOnNewDocument",
            json!({"source": script, "worldName": WORLD, "runImmediately": true}),
        ),
    ];
    if let Some(script) = for_page.filter(|_| session.is_empty()) {
        let source = format!("if (window === top) {{ {script} }}");
        commands.push((
            "Page.addScriptToEvaluateOnNewDocument",
            json!({"source": source}),
        ));
    }
    for (method, parameters) in commands {
        drop(protocol.send(session, method, &parameters));
    }
}
