//! What the AI gets back after an action.

use crate::actions::Show;
use crate::browser::Browser;
use crate::control::whole_view;
use crate::human;
use crate::page::Page;
use crate::perceive::{self, Element, Survey};
use crate::timeline;
use crate::vision::{self, Mark, Rect, View};
use anyhow::{Result, bail};
use std::fmt::Write as _;
use webkit2gtk::WebViewExt;

const MAX_ENLARGE: f64 = 3.0;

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
    if show == Show::Brief || page.is_frozen() {
        return Ok(text.into());
    }
    if page.view.uri().is_none() {
        text.push_str("This tab is empty. Open something with navigate.\n");
        return Ok(text.into());
    }
    let mut survey = match perceive::survey(page, &browser.refs).await {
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
    if let Ok(Some(check)) = human::look(page).await {
        let _ = writeln!(text, "{}", check.describe());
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
    Ok(Reply { text, images })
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
    if format.device.is_touch() {
        let turned = if format.sideways { ", on its side" } else { "" };
        let _ = writeln!(text, "Shown as on a {}{turned}.", format.device.name());
    }
    let width = page.size().0;
    if let Some((wanted, _)) = browser.shell.page_size()
        && width < f64::from(wanted)
    {
        let _ = writeln!(
            text,
            "The page is {width:.0} px wide instead of {wanted}: the window has no more room."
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
