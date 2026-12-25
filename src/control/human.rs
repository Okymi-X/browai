//! Human checks (CAPTCHAs and bot walls). They are recognised, never solved: the browser
//! waits for those that pass by themselves and leaves the rest to the person. Pages of this
//! computer are the exception when the person started the browser to test their own site.

use crate::page::Page;
use crate::sight::vision::Rect;
use anyhow::{Result, bail};
use gtk::glib;
use serde::Deserialize;
use serde_json::json;
use std::time::{Duration, Instant};
use crate::engine::web::WebViewExt;

const POLL: Duration = Duration::from_millis(250);
/// How long a page that checks the browser by itself gets.
pub const PATIENCE: Duration = Duration::from_secs(12);

/// An action of the AI was refused because of a check.
#[derive(Debug)]
pub struct InTheWay(String);

impl std::fmt::Display for InTheWay {
    fn fmt(&self, text: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        text.write_str(&self.0)
    }
}

impl std::error::Error for InTheWay {}

/// A check that is still open on the page.
#[derive(Debug, Clone, Deserialize)]
pub struct Check {
    /// Who runs it.
    pub by: String,
    /// It stands in front of the whole page, not next to other content.
    pub whole: bool,
    boxes: Vec<[f64; 4]>,
}

impl Check {
    pub fn covers(&self, (x, y): (f64, f64)) -> bool {
        self.whole || self.boxes.iter().any(|area| holds(*area, (x, y)))
    }

    pub fn covers_middle(&self, area: Rect) -> bool {
        self.covers((area.x + area.width / 2.0, area.y + area.height / 2.0))
    }

    /// What the AI is told about it.
    pub fn describe(&self) -> String {
        let place = if self.whole {
            "It stands in front of the whole page."
        } else {
            "It is part of this page, so it only matters for what it protects."
        };
        format!(
            "HUMAN CHECK by {}. {place} Only the person may pass it: call handoff with check true, and control comes back by itself afterwards. Do not reload or retry, which makes checks stricter.",
            self.by
        )
    }
}

/// The open check on this page, if there is one. `Err` means the page cannot say now.
pub async fn look(page: &Page) -> Result<Option<Check>> {
    if page.owns_checks && crate::settings::policy::is_this_computer(&page.address()) {
        // The person tests their own site, so its checks are theirs to operate.
        return Ok(None);
    }
    if page.is_challenge() {
        return Ok(Some(Check {
            by: "Cloudflare".into(),
            whole: true,
            boxes: Vec::new(),
        }));
    }
    let Some(main) = page.frames.main() else {
        bail!("the page is not ready yet");
    };
    let mut check: Option<Check> = page.frames.call(&main.token, "check", json!({})).await?;
    let zoom = page.view.zoom_level();
    for area in check.iter_mut().flat_map(|check| &mut check.boxes) {
        *area = area.map(|side| side * zoom);
    }
    Ok(check)
}

/// Gives a check in front of the page time to pass by itself, as it does for most visitors.
pub async fn wait_out(page: &Page) {
    let started = Instant::now();
    while started.elapsed() < PATIENCE {
        match look(page).await {
            Ok(Some(check)) if check.whole => {}
            // Between the check and the real page there is nothing to ask for a moment.
            Err(_) if !page.is_frozen() => {}
            _ => return,
        }
        glib::timeout_future(POLL).await;
    }
}

/// Refuses input of the AI that would land on a check.
pub async fn keep_off(page: &Page, point: Option<(f64, f64)>) -> Result<()> {
    // A page that cannot be asked has no known check; the input itself will show.
    if let Ok(Some(check)) = look(page).await
        && point.map_or(check.whole, |point| check.covers(point))
    {
        return Err(InTheWay(check.describe()).into());
    }
    Ok(())
}

fn holds([x, y, width, height]: [f64; 4], (at_x, at_y): (f64, f64)) -> bool {
    (x..x + width).contains(&at_x) && (y..y + height).contains(&at_y)
}
