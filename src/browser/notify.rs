//! The notice on the desktop that the AI waits for the person.

use gtk::gio::{self, SignalSubscription, prelude::*};
use gtk::glib::{self, Variant};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

const SERVICE: &str = "org.freedesktop.Notifications";
const OBJECT: &str = "/org/freedesktop/Notifications";
const ANSWER_MS: i32 = 3_000;
/// It stays until the person comes or is not needed any more.
const FOREVER: i32 = 0;
const CLICK: &str = "default";

/// At most one is there. It goes with the browser.
#[derive(Default)]
pub struct Notice(Rc<State>);

#[derive(Default)]
struct State {
    shown: RefCell<Option<Shown>>,
    /// Counts up, so that one that is no longer wanted when it appears is taken back.
    latest: Cell<u32>,
}

struct Shown {
    bus: gio::DBusConnection,
    number: u32,
    _heard: SignalSubscription,
}

impl Notice {
    /// Shows a message. A click on it runs `on_click` with the desktop's leave to come to the
    /// front, if it gives one. Without a notification service nothing happens; the window
    /// asks for attention as well.
    pub fn show(&self, title: &str, text: &str, on_click: impl Fn(Option<&str>) + 'static) {
        self.withdraw();
        if cfg!(windows) {
            // Asking for the bus there would start a program for it that nobody listens to.
            return;
        }
        let message = message(title, text);
        let (state, mine) = (self.0.clone(), self.0.latest.get());
        glib::spawn_future_local(async move {
            let Ok(bus) = gio::bus_get_future(gio::BusType::Session).await else {
                return;
            };
            let Some(number) = send(&bus, message).await else {
                return;
            };
            let heard = listen(&bus, number, on_click);
            let shown = Shown {
                bus,
                number,
                _heard: heard,
            };
            if state.latest.get() == mine {
                state.shown.replace(Some(shown));
            } else {
                shown.close();
            }
        });
    }

    pub fn withdraw(&self) {
        self.0.latest.set(self.0.latest.get().wrapping_add(1));
        if let Some(shown) = self.0.shown.take() {
            shown.close();
        }
    }
}

impl Drop for Notice {
    fn drop(&mut self) {
        self.withdraw();
    }
}

impl Shown {
    fn close(self) {
        let number = (self.number,).to_variant();
        self.bus.call(
            Some(SERVICE),
            OBJECT,
            SERVICE,
            "CloseNotification",
            Some(&number),
            None,
            gio::DBusCallFlags::NO_AUTO_START,
            ANSWER_MS,
            gio::Cancellable::NONE,
            // One that the person closed is not there any more.
            |_| {},
        );
        // The browser may be about to end, and the notice would stay without it.
        let _ = self.bus.flush_sync(gio::Cancellable::NONE);
    }
}

fn message(title: &str, text: &str) -> Variant {
    let hints = HashMap::from([("desktop-entry", "browai".to_variant())]);
    let actions = vec![CLICK, "Show the window"];
    (
        "Browai", 0_u32, "browai", title, text, actions, hints, FOREVER,
    )
        .to_variant()
}

async fn send(bus: &gio::DBusConnection, message: Variant) -> Option<u32> {
    let sent = bus.call_future(
        Some(SERVICE),
        OBJECT,
        SERVICE,
        "Notify",
        Some(&message),
        None,
        gio::DBusCallFlags::NONE,
        ANSWER_MS,
    );
    let (number,) = sent.await.ok()?.get::<(u32,)>()?;
    Some(number)
}

fn listen(
    bus: &gio::DBusConnection,
    number: u32,
    on_click: impl Fn(Option<&str>) + 'static,
) -> SignalSubscription {
    let token = RefCell::new(None);
    bus.subscribe_to_signal(
        Some(SERVICE),
        Some(SERVICE),
        None,
        Some(OBJECT),
        None,
        gio::DBusSignalFlags::NONE,
        move |signal| {
            let told = signal.parameters.get::<(u32, String)>();
            let Some((_, word)) = told.filter(|(which, _)| *which == number) else {
                return;
            };
            match signal.signal_name {
                "ActivationToken" => drop(token.replace(Some(word))),
                "ActionInvoked" => on_click(token.take().as_deref()),
                _ => {}
            }
        },
    )
}
