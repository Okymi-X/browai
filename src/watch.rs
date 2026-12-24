//! Watching a page over time: the moments at which it changed, as one image, and what
//! happened in words.

use crate::actions::{Show, Until, Watch};
use crate::browser::Browser;
use crate::control::{page_contains, whole_view};
use crate::motion::Grid;
use crate::observe::{self, Reply};
use crate::page::Page;
use crate::timeline::{self, now, offset};
use crate::vision::{self, Rect, Still};
use anyhow::{Result, bail};
use gtk::glib;
use serde::Deserialize;
use serde_json::json;
use std::fmt::Write as _;
use std::time::Duration;
use webkit2gtk::WebViewExt;

const PAUSE: Duration = Duration::from_millis(120);
const LONGEST: f64 = 30.0;
/// Without a change for this long a page counts as calm.
const CALM: u64 = 1000;
/// Time for a change to finish drawing before it is shown.
const DRAWN: Duration = Duration::from_millis(250);
const MOMENTS: usize = 6;
const LINES: usize = 40;

/// Collects the most telling moments while time passes.
struct Reel {
    stills: Vec<(f64, Still)>,
    last: Grid,
}

pub async fn watch(browser: &Browser, page: &Page, ask: &Watch) -> Result<Reply> {
    let limit = ask.seconds.unwrap_or(5.0).clamp(0.2, LONGEST);
    let area = match ask.region {
        Some(region) => observe::region_area(page, region)?,
        None => whole_view(page).area,
    };
    if page.view.uri().is_none() {
        bail!("this tab is empty; open something with navigate");
    }
    // Starts the watch in the frames; what came before belongs to the last answer.
    timeline::news(page, &browser.refs, None).await;
    page.seen.set(Some(whole_view(page)));
    let playing = timeline::playing(page).await;
    let start = now();
    let mut reel = Reel::start(page, area).await?;
    let (mut changed, mut news) = (start, Vec::new());
    let ended = loop {
        glib::timeout_future(PAUSE).await;
        if page.is_frozen() {
            break "a dialog opened";
        }
        let told = timeline::news(page, &browser.refs, Some(start)).await;
        let moved = reel.add(page, area, start).await?;
        if moved || !told.is_empty() || page.view.is_loading() {
            changed = now();
        }
        let is_news = moved || !told.is_empty();
        news.extend(told);
        match ask.until {
            Until::Time => {}
            Until::Change if is_news => {
                glib::timeout_future(DRAWN).await;
                news.extend(timeline::news(page, &browser.refs, Some(start)).await);
                reel.add(page, area, start).await?;
                break "something changed";
            }
            Until::Calm if now() - changed >= CALM => break "it is calm",
            Until::Change | Until::Calm => {}
        }
        if let Some(text) = &ask.text
            && page_contains(page, text).await
        {
            break "the text is there";
        }
        if (now() - start) as f64 >= limit * 1000.0 {
            break "the time is over";
        }
    };
    let took = (now() - start) as f64 / 1000.0;
    let mut text = format!("Watched for {took:.1}s, until {ended}.\n");
    if !playing.is_empty() {
        let _ = write!(text, "At the start - {playing}");
    }
    let strip = reel.finish(page, &mut text, start).await?;
    let mut lines = timeline::report(page, Some(start));
    if lines.is_empty() {
        lines.push("nothing happened in the page itself".into());
    }
    if lines.len() > LINES {
        let left = lines.len() - LINES;
        lines.truncate(LINES);
        lines.push(format!("and {left} more; inspect timeline has them"));
    }
    let _ = writeln!(text, "What happened (seconds since the start):");
    for line in lines {
        let _ = writeln!(text, "{line}");
    }

    let show = ask.show.unwrap_or(Show::Text);
    let now = observe::page(browser, page, show, !page.view.is_loading()).await?;
    let _ = write!(text, "\nNow:\n{}", now.text);
    let mut images = strip.into_iter().collect::<Vec<_>>();
    images.extend(now.images);
    Ok(Reply { text, images })
}

impl Reel {
    async fn start(page: &Page, area: Rect) -> Result<Self> {
        let capture = page.capture().await?;
        let width = page.size().0;
        let still = Still::take(&capture, width, area, 0.0, Vec::new())?;
        Ok(Self {
            stills: vec![(f64::MAX, still)],
            last: Grid::of(&capture, width)?,
        })
    }

    /// Looks again and keeps the picture when it differs. Returns whether it did.
    async fn add(&mut self, page: &Page, area: Rect, start: u64) -> Result<bool> {
        let capture = page.capture().await?;
        let (width, at) = (page.size().0, now());
        let grid = Grid::of(&capture, width)?;
        let places: Vec<Rect> = grid
            .changes(&self.last)
            .into_iter()
            .filter_map(|place| vision::overlap(place, area))
            .collect();
        if places.is_empty() {
            return Ok(false);
        }
        self.last = grid;
        let amount = places.iter().map(|p| p.width * p.height).sum();
        let seconds = (at - start) as f64 / 1000.0;
        let still = Still::take(&capture, width, area, seconds, places)?;
        self.stills.push((amount, still));
        if self.stills.len() > MOMENTS {
            self.thin_out();
        }
        Ok(true)
    }

    /// Drops the moment that says least: a small change close to the one before. The
    /// first and the newest always stay.
    fn thin_out(&mut self) {
        let worth = |index: usize| {
            let gap = self.stills[index + 1].1.at - self.stills[index - 1].1.at;
            self.stills[index].0 * gap
        };
        let least = (1..self.stills.len() - 1).min_by(|a, b| worth(*a).total_cmp(&worth(*b)));
        if let Some(index) = least {
            self.stills.remove(index);
        }
    }

    async fn finish(self, page: &Page, text: &mut String, start: u64) -> Result<Option<Vec<u8>>> {
        let stills: Vec<Still> = self.stills.into_iter().map(|(_, still)| still).collect();
        if stills.len() < 2 {
            text.push_str("The picture did not change.\n");
            return Ok(None);
        }
        let _ = writeln!(
            text,
            "The strip shows {} moments, each with its time and yellow frames around what changed since the one before. It is for looking only: positions for clicks come from the full page image.",
            stills.len()
        );
        let mut named = Vec::new();
        for still in &stills {
            for place in &still.places {
                if let Some(name) = drawn(page, *place).await
                    && !named.contains(&name)
                {
                    let _ = writeln!(
                        text,
                        "Moving picture: {name}, since {}",
                        offset(start + (still.at * 1000.0) as u64, start)
                    );
                    named.push(name);
                }
            }
        }
        vision::strip(&stills).map(Some)
    }
}

/// Names what is drawn in a place, when it is a video, canvas or image of the main page.
async fn drawn(page: &Page, place: Rect) -> Option<String> {
    #[derive(Deserialize)]
    struct Drawn {
        kind: String,
        text: String,
        area: [f64; 4],
    }
    let (zoom, main) = (page.view.zoom_level(), page.frames.main()?);
    let point = json!({
        "x": (place.x + place.width / 2.0) / zoom,
        "y": (place.y + place.height / 2.0) / zoom,
    });
    let drawn = page
        .frames
        .call::<Option<Drawn>>(&main.token, "drawn", point);
    let drawn = drawn.await.ok()??;
    let [x, y, width, height] = drawn.area.map(|side| side * zoom);
    let (x, y) = whole_view(page).to_image(x + width / 2.0, y + height / 2.0);
    Some(match drawn.text.as_str() {
        "" => format!("{} at {x:.0},{y:.0}", drawn.kind),
        text => format!("{} ({text}) at {x:.0},{y:.0}", drawn.kind),
    })
}
