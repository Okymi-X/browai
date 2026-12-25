//! Links of other programs. The window that is already open takes them over the message bus
//! of the desktop, and the person can make Browai what the desktop opens links with.

use super::Browser;
use crate::settings::policy;
use anyhow::{Context, Result, bail};
use gtk::gio::{self, prelude::*};
use gtk::glib::{self, Variant, VariantDict, variant::ToVariant};
use std::path::Path;
use std::rc::Rc;

/// The part of the desktop's own interface for programs that is about opening things.
const METHODS: &str = "<node><interface name='org.freedesktop.Application'>
    <method name='Activate'><arg type='a{sv}' direction='in'/></method>
    <method name='Open'><arg type='as' direction='in'/><arg type='a{sv}' direction='in'/></method>
</interface></node>";
const INTERFACE: &str = "org.freedesktop.Application";
const OBJECT: &str = "/browai";
const PATIENCE_MS: i32 = 3000;
const TOKEN: &str = "activation-token";
const TOKEN_VARIABLES: [&str; 2] = ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"];
const LAUNCHER: &str = "browai.desktop";
const SCHEMES: [&str; 2] = ["https", "http"];

/// The name on the bus belongs to one profile, as every profile can have a window.
fn bus_name(profile: &Path) -> Option<String> {
    let name = profile.file_name()?.to_str()?;
    Some(format!("browai.profile-{name}"))
}

/// Gives an address to the window that has this profile, or only brings that to the front.
/// Returns false when there is none, or when it is the AI's.
pub fn pass_on(profile: &Path, address: Option<&str>) -> bool {
    let token = TOKEN_VARIABLES
        .iter()
        .find_map(|name| std::env::var(name).ok());
    let details = VariantDict::new(None);
    if let Some(token) = token {
        details.insert(TOKEN, token);
    }
    let details = details.end();
    let (method, arguments) = match address {
        Some(address) => {
            let parts = [vec![address].to_variant(), details];
            ("Open", Variant::tuple_from_iter(parts))
        }
        None => ("Activate", Variant::tuple_from_iter([details])),
    };
    let Some(name) = bus_name(profile) else {
        return false;
    };
    let nothing = gio::Cancellable::NONE;
    let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, nothing) else {
        return false;
    };
    let flags = gio::DBusCallFlags::NO_AUTO_START;
    bus.call_sync(
        Some(&name),
        OBJECT,
        INTERFACE,
        method,
        Some(&arguments),
        None,
        flags,
        PATIENCE_MS,
        nothing,
    )
    .is_ok()
}

/// Takes links from now on. Not being able to is no reason not to start.
pub fn receive(browser: &Rc<Browser>) {
    let profile = browser.config.profile_dir.as_deref();
    let Some(name) = profile.and_then(bus_name) else {
        return;
    };
    let owner = Rc::downgrade(browser);
    let offer = move |bus: gio::DBusConnection, _: &str| {
        let owner = owner.clone();
        let interface = gio::DBusNodeInfo::for_xml(METHODS)
            .ok()
            .and_then(|node| node.lookup_interface(INTERFACE));
        let Some(interface) = interface else {
            return;
        };
        let answer = move |_: gio::DBusConnection,
                           _: Option<&str>,
                           _: &str,
                           _: Option<&str>,
                           _: &str,
                           arguments: Variant,
                           call: gio::DBusMethodInvocation| {
            match owner.upgrade().map(|browser| browser.take(&arguments)) {
                Some(Ok(())) => call.return_value(None),
                _ => call.return_dbus_error("browai.Busy", "this window takes no links"),
            }
        };
        let offered = bus.register_object(OBJECT, &interface);
        if let Err(error) = offered.method_call(answer).build() {
            eprintln!("browai: links of other programs open in a new window: {error}");
        }
    };
    gio::bus_own_name(
        gio::BusType::Session,
        &name,
        gio::BusNameOwnerFlags::DO_NOT_QUEUE,
        offer,
        |_, _| {},
        |_, _| {},
    );
}

impl Browser {
    /// `Open` has the addresses in front of the details, `Activate` only has details.
    fn take(&self, arguments: &Variant) -> Result<()> {
        if self.has_ai() {
            // What the person opens is not the AI's to see.
            bail!("an AI drives this window");
        }
        let count = arguments.n_children();
        let details = count.checked_sub(1).context("details are missing")?;
        let token = VariantDict::new(Some(&arguments.child_value(details)));
        let token = token.lookup::<String>(TOKEN).ok().flatten();
        if count == 2 {
            let typed: Vec<String> = arguments
                .child_value(0)
                .get()
                .context("addresses are missing")?;
            for typed in typed {
                let address = policy::destination(&typed)?;
                let empty = self
                    .current()
                    .filter(|page| page.address().is_empty() && !page.is_loading());
                empty.unwrap_or_else(|| self.new_tab()).visit(&address);
            }
        }
        self.shell.come_forward(token.as_deref());
        Ok(())
    }
}

/// How the desktop knows Browai. `None` when it is not installed.
fn launcher() -> Option<gio::AppInfo> {
    let mut known = gio::AppInfo::all().into_iter();
    known.find(|app| app.id().as_deref() == Some(LAUNCHER))
}

/// Whether the desktop opens links here. `None` when it cannot, as Browai is not installed.
pub(crate) fn is_default() -> Option<bool> {
    launcher()?;
    let opens = |scheme: &&str| {
        let app = gio::AppInfo::default_for_uri_scheme(scheme);
        app.and_then(|app| app.id()).as_deref() == Some(LAUNCHER)
    };
    Some(SCHEMES.iter().all(opens))
}

pub(crate) fn become_default() -> Result<(), glib::Error> {
    let Some(launcher) = launcher() else {
        return Ok(());
    };
    for scheme in SCHEMES {
        launcher.set_as_default_for_type(&format!("x-scheme-handler/{scheme}"))?;
    }
    Ok(())
}
