//! From what the AI says about a place to the place: a number, a position, or the words on it.

use super::Session;
use crate::ai::actions::Place;
use crate::control::At;
use crate::page::Page;
use crate::sight::perceive::{self, Found, Seeking};
use anyhow::{Result, anyhow, bail};
use gtk::glib;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

/// So long something that was named may take to appear, for example after the click before it.
const APPEARING: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(150);

impl Session {
    pub(super) async fn at(&self, page: &Page, place: Place, seeking: Seeking) -> Result<At> {
        self.optional(page, place, seeking)
            .await?
            .ok_or_else(|| anyhow!("say where: name, ref, or x and y"))
    }

    pub(super) async fn optional(
        &self,
        page: &Page,
        place: Place,
        seeking: Seeking,
    ) -> Result<Option<At>> {
        match (place.name, place.number, place.x, place.y) {
            (Some(name), None, None, None) => {
                Ok(Some(At::Ref(self.named(page, &name, seeking).await?)))
            }
            (None, Some(number), None, None) => Ok(Some(At::Ref(number))),
            (None, None, Some(x), Some(y)) => Ok(Some(At::Image(x, y))),
            (None, None, None, None) => Ok(None),
            _ => bail!("give one of name, ref, or x and y together"),
        }
    }

    /// The number of the one thing with this name, as soon as it is there.
    pub(super) async fn named(&self, page: &Page, name: &str, seeking: Seeking) -> Result<u32> {
        if name.trim().is_empty() {
            bail!("give the words on it as its name");
        }
        let started = Instant::now();
        loop {
            let found = perceive::named(page, &self.browser.refs, name, seeking).await;
            match &found[..] {
                [] if started.elapsed() < APPEARING && !page.is_frozen() => {}
                [] => bail!(
                    "nothing on this page is called \"{name}\". Look, or use find, to see what is there"
                ),
                all => return the_one(all, name),
            }
            glib::timeout_future(POLL).await;
        }
    }
}

/// Whoever names something means what is in sight, where only one of several is.
fn the_one(all: &[Found], name: &str) -> Result<u32> {
    let mut visible = all.iter().filter(|one| one.on_screen);
    match (all, visible.next(), visible.next()) {
        ([only], ..) | (_, Some(only), None) => Ok(only.number),
        _ => {
            let mut text = format!(
                "there are {} things called \"{name}\"; say which by ref:",
                all.len()
            );
            for one in all {
                let about = &one.about;
                let _ = write!(text, "\n[{}] {} \"{}\"", one.number, about.role, about.name);
                if !about.state.is_empty() {
                    let _ = write!(text, " ({})", about.state);
                }
                if !one.on_screen {
                    text.push_str(" off screen");
                }
            }
            bail!(text)
        }
    }
}
