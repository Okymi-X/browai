//! The sign-ins and passkeys that are kept, as rows of the settings.

use crate::browser::Browser;
use crate::keys::vault::Kept;
use crate::shell::widgets::fields::{careful, field, group};
use gtk::glib;
use gtk::prelude::*;

/// Lists what is kept: for the site in front, or everything. The keyring takes a moment to
/// answer, so the rows follow later.
pub fn list(browser: &Browser, only_here: bool) -> gtk::Box {
    let (rows, owner) = (group(), browser.weak());
    let shown = rows.clone();
    rows.set_no_show_all(true);
    glib::spawn_future_local(async move {
        let Some(browser) = owner.upgrade() else {
            return;
        };
        if !browser.vault.is_there() {
            say(&shown, "A private window keeps no sign-ins.");
            return;
        }
        match browser.vault.all().await {
            Ok(all) => {
                let is_wanted = |kept: &Kept| !only_here || browser.is_kept_here(kept);
                for kept in all.into_iter().filter(is_wanted) {
                    shown.add(&row(&browser, kept, only_here));
                }
                if shown.children().is_empty() && !only_here {
                    say(
                        &shown,
                        "No sign-ins and passkeys are kept yet. Browai asks after you signed in to a site.",
                    );
                }
            }
            Err(error) => say(&shown, &error.to_string()),
        }
        if !shown.children().is_empty() {
            shown.set_no_show_all(false);
            shown.show_all();
        }
    });
    rows
}

fn say(rows: &gtk::Box, text: &str) {
    rows.add(&field(
        text,
        "",
        &gtk::Box::new(gtk::Orientation::Horizontal, 0),
    ));
    rows.set_no_show_all(false);
    rows.show_all();
}

fn row(browser: &Browser, kept: Kept, only_here: bool) -> gtk::Box {
    let (site, name) = kept.title();
    let what = match &kept {
        Kept::SignIn { .. } => "Password",
        Kept::Passkey(_) => "Passkey",
    };
    let (title, hint) = if only_here {
        (name.to_owned(), what.to_owned())
    } else {
        (site.to_owned(), format!("{name}, {}", what.to_lowercase()))
    };
    let owner = browser.weak();
    let forget = careful("Forget", "Really forget?", "Forgotten", move || {
        if let Some(browser) = owner.upgrade() {
            browser.forget_kept(kept.clone());
        }
    });
    field(&title, &hint, &forget)
}
