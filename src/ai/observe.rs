//! What the AI gets back after an action.

use crate::ai::actions::Show;
use crate::browser::Browser;
use crate::control::human;
use crate::control::whole_view;
use crate::page::Page;
use crate::sight::perceive::{self, Element, Survey};
use crate::sight::timeline;
use crate::sight::vision::{self, Mark, Rect, View};
use anyhow::{Result, bail};
use gtk::glib;
use std::fmt::Write as _;
use std::time::Duration;
use crate::engine::web::WebViewExt;

const MAX_ENLARGE: f64 = 3.0;
const STILL_NEW: Duration = Duration::from_secs(20);
const SECOND_LOOK: Duration = Duration::from_millis(900);

#[derive(Default)]
pub struct Reply {
    pub text: String,
    /// Positions for clicks refer to the last one.
    pub images: Vec<Vec<u8>>,
}

impl From<String> for Reply {
    fn from(text: String) -> Self {
        Self {
            text,
            images: Vec::new(),
        }
    }
}

/// Describes the page in front, with or without an image.
pub async fn page(browser: &Browser, page: &Page, show: Show, loaded: bool) -> Result<Reply> {
    let mut text = headline(browser, page, loaded);
    if !page.is_frozen() {
        text.push_str(&timeline::playing(page).await);
    }
    let check = known_check(page).await;
    if let Some(check) = &check {
        let _ = writeln!(text, "{}", check.describe());
    }
    if show == Show::Brief || page.is_frozen() {
        return Ok(text.into());
    }
    if page.view.uri().is_none() {
        text.push_str("This tab is empty. Open something with navigate.\n");
        return Ok(text.into());
    }
    let mut survey = match survey(browser, page).await {
        Ok(survey) => survey,
        Err(error) => {
            // Error pages and plain files have no frame script; the image still helps.
            let _ = writeln!(text, "Elements could not be listed: {error}");
            let images = if show == Show::Image {
                vec![image(page, whole_view(page), &[]).await?]
            } else {
                Vec::new()
            };
            return Ok(Reply { text, images });
        }
    };
    if let Some(check) = check {
        // Its controls are not for the AI.
        survey.elements.retain(|e| !check.covers_middle(e.rect));
    }
    let images = match show {
        Show::Image => vec![image(page, whole_view(page), &survey.elements).await?],
        _ => Vec::new(),
    };
    text.push_str(&timeline::whereabouts(page).await);
    let news = timeline::news(page, &browser.refs, None).await;
    if !news.is_empty() {
        text.push_str("Changed since your last view:\n");
        for line in news {
            let _ = writeln!(text, "  {line}");
        }
    }
    describe(&mut text, &survey);
    if can_sign_in(browser, page, &survey) {
        text.push_str("The person saved a sign-in for this site and lets you use it: sign_in\n");
    }
    Ok(Reply { text, images })
}

/// Whether the page asks for a sign-in that the person has saved and lets the AI use.
fn can_sign_in(browser: &Browser, page: &Page, survey: &Survey) -> bool {
    let asks = |role: &str| role == "password input" || role == "email input";
    let is_asked = survey.elements.iter().any(|e| asks(&e.about.role));
    is_asked && browser.ai_may_sign_in(page) && !browser.kept_names().is_empty()
}

/// The human check on the page. One that cannot be asked has none that is known.
async fn known_check(page: &Page) -> Option<human::Check> {
    if page.is_frozen() {
        return None;
    }
    human::look(page).await.ok().flatten()
}

/// What can be used on the page. A new page without anything is often only just appearing, so
/// it gets a second look.
async fn survey(browser: &Browser, page: &Page) -> Result<Survey> {
    let survey = perceive::survey(page, &browser.refs).await?;
    if survey.elements.is_empty() && page.network.age() < STILL_NEW {
        glib::timeout_future(SECOND_LOOK).await;
        return perceive::survey(page, &browser.refs).await;
    }
    Ok(survey)
}

/// An enlarged part of the page, given in pixels of the latest image.
pub async fn region(
    browser: &Browser,
    page: &Page,
    region: [f64; 4],
    marks: bool,
) -> Result<Reply> {
    let area = region_area(page, region)?;
    let view = View::new(area, MAX_ENLARGE);
    let elements = if marks {
        perceive::survey(page, &browser.refs).await?.elements
    } else {
        Vec::new()
    };
    let jpeg = image(page, view, &elements).await?;
    let text = format!(
        "Zoomed in. Positions now refer to this {}x{} image.\n",
        view.image.0, view.image.1
    );
    Ok(Reply {
        text,
        images: vec![jpeg],
    })
}

/// The part of the page a region of the latest image shows.
pub fn region_area(page: &Page, region: [f64; 4]) -> Result<Rect> {
    let [x, y, width, height] = region;
    if width < 4.0 || height < 4.0 {
        bail!("the region is too small");
    }
    let seen = page.seen.get().unwrap_or_else(|| whole_view(page));
    let (left, top) = seen.to_page(x, y)?;
    let (right, bottom) = seen.to_page(
        (x + width).min(f64::from(seen.image.0) - 1.0),
        (y + height).min(f64::from(seen.image.1) - 1.0),
    )?;
    Ok(Rect {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    })
}

pub async fn image(page: &Page, view: View, elements: &[Element]) -> Result<Vec<u8>> {
    let capture = page.capture().await?;
    let marks: Vec<_> = elements
        .iter()
        .map(|e| Mark {
            id: e.number,
            rect: e.rect,
        })
        .collect();
    page.seen.set(Some(view));
    vision::render(&capture, page.size().0, &view, &marks, page.pointer.get())
}

fn headline(browser: &Browser, page: &Page, loaded: bool) -> String {
    let tabs = browser.tabs();
    let place = tabs.iter().find(|tab| tab.active).map_or(0, |tab| tab.id);
    let mut text = format!(
        "Tab {place}{}: \"{}\" {}\n",
        match tabs.len() {
            0 | 1 => String::new(),
            count => format!(" ({count} open)"),
        },
        page.title(),
        page.address()
    );
    if let Some(status) = page.status().filter(|status| *status >= 400) {
        let _ = writeln!(text, "The site answered with error {status}.");
    }
    let format = browser.format();
    if format.is_touch() {
        let _ = writeln!(text, "Shown as on this device: {}.", format.describe());
    }
    if let Some(percent) = browser.shrunk(page) {
        let (width, height) = page.own_size();
        let _ = writeln!(
            text,
            "This page of {width}x{height} is shown at {percent} % of its size, as the window has no more room."
        );
    }
    if !loaded {
        text.push_str("Still loading; wait or look again.\n");
    }
    for note in browser.take_notices().into_iter().chain(page.take_notes()) {
        let _ = writeln!(text, "Note: {note}");
    }
    for note in browser.downloads.news() {
        let _ = writeln!(text, "Download: {note}");
    }
    if let Some(prompt) = page.prompt() {
        let _ = writeln!(text, "WAITING FOR AN ANSWER - {}", prompt.describe());
    }
    text
}

fn describe(text: &mut String, survey: &Survey) {
    let scroll = &survey.scroll;
    if scroll.height > scroll.view_height {
        let below = (scroll.height - scroll.y - scroll.view_height).max(0);
        let _ = writeln!(text, "Scroll: {} px above, {below} px below", scroll.y);
    }
    if let Some((number, about)) = &survey.focused {
        let _ = writeln!(text, "Focus: [{number}] {} \"{}\"", about.role, about.name);
    }
    text.push_str("Elements:\n");
    for element in &survey.elements {
        let about = &element.about;
        let _ = write!(
            text,
            "[{}] {} \"{}\"",
            element.number, about.role, about.name
        );
        let _ = if about.state.is_empty() {
            writeln!(text)
        } else {
            writeln!(text, " ({})", about.state)
        };
    }
    if survey.elements.is_empty() {
        text.push_str("none found; use the image and positions\n");
    }
    if survey.hidden > 0 {
        let _ = writeln!(text, "and {} more; use find or zoom in", survey.hidden);
    }
}
