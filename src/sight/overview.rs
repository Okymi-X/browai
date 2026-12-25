//! More of a page than the window has room for: all of its length, or several screens.

use crate::browser::Browser;
use crate::devtools::resizing::{Resized, arrive_at};
use crate::engine::web::WebViewExt;
use crate::format::{Format, PageSize};
use crate::page::Page;
use crate::settings::config::parse_size;
use crate::sight::vision::{self, Rect, Screen, View};
use anyhow::{Context as _, Result, anyhow, bail};
use gtk::cairo::ImageSurface;
use gtk::glib;
use gtk::prelude::*;
use serde::Deserialize;
use serde_json::json;
use std::rc::Rc;
use std::time::Duration;

/// The engine draws no picture that is higher than this many points of the screen.
const HIGHEST: f64 = 32_000.0;
/// Steps on the way through a page. One that grows while it is read has no end.
const STEPS: usize = 40;
const STEP: Duration = Duration::from_millis(70);
/// A piece of a wide page is this much higher than wide, so that its text can still be read.
const PIECE: f64 = 1.25;
const PIECES: usize = 6;
/// More screens in one picture would be too small to judge.
pub const SCREENS: usize = 4;
/// What "desktop" is where the window is smaller than one.
const DESKTOP: (i32, i32) = (1280, 800);

#[derive(Deserialize)]
struct Reached {
    top: f64,
    height: f64,
    view: f64,
}

/// A page in all its length, with the density of its points.
pub struct Long {
    picture: ImageSurface,
    size: (f64, f64),
}

impl Long {
    /// Draws the page from its beginning to its end. What only loads once it is in sight is
    /// brought there first.
    pub async fn capture(page: &Rc<Page>) -> Result<Self> {
        let length = pass_through(page).await?;
        page.settle().await;
        let scale = page.view.zoom_level() * f64::from(page.view.scale_factor());
        if length * scale > HIGHEST {
            bail!(
                "this page is {length:.0} px long, more than fits in a picture. Save it as pdf, or look at its parts"
            );
        }
        let picture = page.capture_whole().await?;
        let density = f64::from(page.view.scale_factor());
        let size = (
            f64::from(picture.width()) / density,
            f64::from(picture.height()) / density,
        );
        Ok(Self { picture, size })
    }

    /// The whole length in one picture at full size.
    pub fn at_once(&self) -> Result<Vec<u8>> {
        let (width, height) = (self.picture.width(), self.picture.height());
        self.part(0.0, self.size.1, (width as u32, height as u32))
    }

    /// Pictures of its parts from top to bottom, and how much of its length they show.
    pub fn pieces(&self) -> Result<(Vec<Vec<u8>>, f64)> {
        let (width, height) = self.size;
        let highest = (width * PIECE).max(vision::tallest(width));
        let count = (height / highest).ceil().max(1.0);
        let shown = count.min(PIECES as f64);
        let each = height / count;
        let pieces = (0..shown as usize).map(|index| {
            let area = Rect {
                x: 0.0,
                y: 0.0,
                width,
                height: each,
            };
            self.part(index as f64 * each, each, View::new(area, 1.0).image)
        });
        Ok((pieces.collect::<Result<_>>()?, each * shown))
    }

    fn part(&self, top: f64, height: f64, image: (u32, u32)) -> Result<Vec<u8>> {
        let area = Rect {
            x: 0.0,
            y: top,
            width: self.size.0,
            height,
        };
        let view = View { area, image };
        vision::render(&self.picture, self.size.0, &view, &[], None)
    }

    pub fn size(&self) -> (f64, f64) {
        self.size
    }
}

/// Scrolls through the page once and back to where it was. Returns its length.
async fn pass_through(page: &Page) -> Result<f64> {
    let main = page.frames.main().context("the page is not ready yet")?;
    let go = async |top: f64| -> Result<Reached> {
        let args = json!({ "top": top });
        page.frames.call(&main.token, "scrollTo", args).await
    };
    let start = go(-1.0).await?;
    let mut now = go(0.0).await?;
    for _ in 0..STEPS {
        if now.top + now.view >= now.height - 1.0 {
            break;
        }
        glib::timeout_future(STEP).await;
        now = go(now.top + now.view).await?;
    }
    glib::timeout_future(STEP).await;
    Ok(go(start.top).await?.height)
}

/// What a screen is called and its size, from the name of a device or from "1280x800".
fn screen(browser: &Browser, name: &str) -> Result<(String, (i32, i32))> {
    if let Ok(size) = parse_size(name) {
        return Ok((String::new(), size));
    }
    let format = Format::default().on(Format::parse(name)?);
    let size = format
        .size()
        .and_then(|size| Some((size.width, size.height?)));
    let size = size.unwrap_or_else(|| (browser.widest().max(DESKTOP.0), DESKTOP.1));
    Ok((format.describe(), size))
}

/// The page on several screens next to each other, in the state it is in.
pub async fn side_by_side(browser: &Browser, page: &Rc<Page>, names: &[String]) -> Result<Vec<u8>> {
    if names.len() > SCREENS {
        bail!("at most {SCREENS} screens fit next to each other");
    }
    let wanted = names.iter().map(|name| screen(browser, name));
    let wanted = wanted.collect::<Result<Vec<_>>>()?;
    let resized = Resized::new(browser);
    let mut screens = Vec::with_capacity(wanted.len());
    for (name, size) in wanted {
        resized.show_whole(PageSize::exact(size));
        arrive_at(page, size.0).await?;
        page.settle().await;
        if page.is_frozen() {
            return Err(anyhow!(
                "the page is waiting for an answer; answer it first"
            ));
        }
        let picture = page.capture().await?;
        screens.push(Screen {
            name,
            size,
            picture,
        });
    }
    drop(resized);
    if let Some(width) = page_width(browser) {
        // The picture after this one shows the page as it was.
        arrive_at(page, width).await?;
    }
    vision::row(&screens)
}

fn page_width(browser: &Browser) -> Option<i32> {
    Some(match browser.shell.page_size() {
        Some(size) => size.width,
        None => browser.widest(),
    })
}
