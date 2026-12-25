//! Combines what the frame scripts see into one view of the page.

use crate::engine::web::WebViewExt;
use crate::page::Page;
use crate::page::frames::{Frame, Token};
use crate::sight::refs::Refs;
use crate::sight::timeline::Change;
use crate::sight::vision::{Rect, overlap};
use anyhow::{Context, Result, anyhow, bail};
use futures_util::future::join_all;
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;

const MAX_MARKS: usize = 150;
const MAX_FOUND: usize = 20;
/// Of things with the same name, as many are told apart.
const MAX_NAMED: usize = 8;
const MAX_DEPTH: usize = 6;

#[derive(Debug, Clone, Deserialize)]
pub struct Described {
    id: u32,
    pub role: String,
    pub name: String,
    pub state: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Scroll {
    pub y: i64,
    pub height: i64,
    #[serde(rename = "viewHeight")]
    pub view_height: i64,
}

#[derive(Deserialize)]
struct RawMark {
    #[serde(flatten)]
    element: Described,
    rect: [f64; 4],
    point: [f64; 2],
}

#[derive(Deserialize)]
struct RawFrame {
    index: i64,
    #[serde(rename = "box")]
    area: [f64; 4],
}

#[derive(Deserialize)]
struct Collected {
    marks: Vec<RawMark>,
    frames: Vec<RawFrame>,
    hidden: usize,
    focused: Option<Described>,
    scroll: Scroll,
}

impl Collected {
    /// Frame scripts measure in the page's own units; everything else is in view pixels.
    fn zoomed(mut self, zoom: f64) -> Self {
        for mark in &mut self.marks {
            mark.rect = mark.rect.map(|side| side * zoom);
            mark.point = mark.point.map(|side| side * zoom);
        }
        for frame in &mut self.frames {
            frame.area = frame.area.map(|side| side * zoom);
        }
        self
    }
}

/// An element the model can refer to.
#[derive(Debug, Clone)]
pub struct Element {
    pub number: u32,
    pub about: Described,
    pub rect: Rect,
    pub point: (f64, f64),
}

pub struct Survey {
    pub elements: Vec<Element>,
    pub hidden: usize,
    pub focused: Option<(u32, Described)>,
    pub scroll: Scroll,
}

#[derive(Deserialize)]
struct Outline {
    text: String,
}

#[derive(Deserialize)]
struct RawFound {
    #[serde(flatten)]
    element: Described,
    text: String,
    #[serde(rename = "onScreen")]
    on_screen: bool,
}

#[derive(Deserialize)]
struct FoundList {
    found: Vec<RawFound>,
}

pub struct Found {
    pub number: u32,
    pub about: Described,
    pub text: String,
    pub on_screen: bool,
}

impl Found {
    fn new(refs: &Refs, token: &Token, raw: RawFound) -> Self {
        Self {
            number: refs.number(token, raw.element.id),
            about: raw.element,
            text: raw.text,
            on_screen: raw.on_screen,
        }
    }
}

#[derive(Deserialize)]
struct Placement {
    point: [f64; 2],
}

#[derive(Deserialize)]
struct Revealed {
    place: Option<Placement>,
    area: [f64; 4],
    tag: String,
    #[serde(rename = "type")]
    kind: String,
    draggable: bool,
    #[serde(rename = "byValue")]
    by_value: bool,
    #[serde(flatten)]
    about: Described,
}

#[derive(Deserialize)]
struct FrameBox {
    #[serde(rename = "box")]
    area: [f64; 4],
}

/// An element brought into view, ready for input.
pub struct Target {
    pub token: Token,
    pub local: u32,
    pub point: (f64, f64),
    pub area: Rect,
    pub tag: String,
    pub kind: String,
    pub draggable: bool,
    pub by_value: bool,
    pub about: Described,
}

/// Lists the interactive elements that are visible right now, across all frames.
pub async fn survey(page: &Page, refs: &Refs) -> Result<Survey> {
    let main = page.frames.main().context("the page is not ready yet")?;
    let calls = page.frames.all().into_iter().map(|frame| async move {
        let args = json!({ "limit": MAX_MARKS });
        let seen = page
            .frames
            .call::<Collected>(&frame.token, "collect", args)
            .await;
        let zoom = page.view.zoom_level();
        (frame.token, seen.map(|seen| seen.zoomed(zoom)))
    });
    let mut seen: HashMap<Token, Collected> = HashMap::new();
    let mut failure = None;
    for (token, collected) in join_all(calls).await {
        match collected {
            Ok(collected) => drop(seen.insert(token, collected)),
            Err(error) if token == main.token => failure = Some(error),
            // A subframe that went away or hangs only loses its own elements.
            Err(_) => {}
        }
    }
    let top = seen.remove(&main.token).ok_or_else(|| {
        failure.unwrap_or_else(|| anyhow!("the page changed while it was being read"))
    })?;
    let mut survey = Survey {
        elements: Vec::new(),
        hidden: 0,
        focused: None,
        scroll: top.scroll.clone(),
    };
    let mut waiting = vec![(main, top, (0.0, 0.0), whole(page))];
    while let Some((frame, collected, origin, clip)) = waiting.pop() {
        for child in &collected.frames {
            let path = child_path(&frame, child.index);
            let area = shifted(child.area, origin);
            let known = page
                .frames
                .at(&path)
                .and_then(|f| Some((seen.remove(&f.token)?, f)));
            if let (Some((inside, child)), Some(clip)) = (known, overlap(area, clip)) {
                waiting.push((child, inside, (area.x, area.y), clip));
            }
        }
        survey.add(&frame, collected, origin, clip, refs);
    }
    Ok(survey)
}

impl Survey {
    fn add(&mut self, frame: &Frame, seen: Collected, origin: (f64, f64), clip: Rect, refs: &Refs) {
        self.hidden += seen.hidden;
        if let Some(focused) = seen.focused {
            self.focused = Some((refs.number(&frame.token, focused.id), focused));
        }
        for mark in seen.marks {
            let point = (mark.point[0] + origin.0, mark.point[1] + origin.1);
            let visible = overlap(shifted(mark.rect, origin), clip);
            let Some(rect) = visible.filter(|_| holds(clip, point)) else {
                continue;
            };
            if self.elements.len() == MAX_MARKS {
                self.hidden += 1;
                continue;
            }
            let number = refs.number(&frame.token, mark.element.id);
            self.elements.push(Element {
                number,
                about: mark.element,
                rect,
                point,
            });
        }
    }
}

/// The whole page as text, frames in place, with refs on everything interactive.
pub async fn outline(page: &Page, refs: &Refs) -> Result<String> {
    let main = page.frames.main().context("the page is not ready yet")?;
    let mut text = frame_outline(page, &main, refs).await?;
    for _ in 0..MAX_DEPTH {
        let Some((before, path, after)) = next_frame(&text) else {
            break;
        };
        let inside = match page.frames.at(&path) {
            Some(frame) => frame_outline(page, &frame, refs).await.unwrap_or_default(),
            None => String::new(),
        };
        text = format!("{before}{inside}{after}");
    }
    Ok(text)
}

const FRAME_OPEN: char = '\u{E002}';
const REF_OPEN: char = '\u{E000}';
const CLOSE: char = '\u{E001}';

async fn frame_outline(page: &Page, frame: &Frame, refs: &Refs) -> Result<String> {
    let outline: Outline = page.frames.call(&frame.token, "outline", json!({})).await?;
    let path: Vec<_> = frame.path.iter().map(ToString::to_string).collect();
    let mut text = String::with_capacity(outline.text.len());
    for part in outline.text.split_inclusive(CLOSE) {
        let Some((before, marker)) = part.rsplit_once([REF_OPEN, FRAME_OPEN]) else {
            text.push_str(part);
            continue;
        };
        let value = marker.trim_end_matches(CLOSE);
        text.push_str(before);
        if part[before.len()..].starts_with(FRAME_OPEN) {
            let full = path
                .iter()
                .map(String::as_str)
                .chain([value])
                .collect::<Vec<_>>()
                .join(".");
            text.push_str(&format!("{FRAME_OPEN}{full}{CLOSE}"));
        } else if let Ok(local) = value.parse() {
            text.push_str(&format!("[{}]", refs.number(&frame.token, local)));
        }
    }
    Ok(text)
}

fn next_frame(text: &str) -> Option<(&str, Vec<usize>, &str)> {
    let (before, rest) = text.split_once(FRAME_OPEN)?;
    let (path, after) = rest.split_once(CLOSE)?;
    let path = path
        .split('.')
        .map(|step| step.parse().unwrap_or(usize::MAX))
        .collect();
    Some((before, path, after))
}

/// Searches names and text everywhere on the page, also outside the visible part.
pub async fn find(page: &Page, refs: &Refs, text: &str) -> Result<Vec<Found>> {
    if text.trim().is_empty() {
        bail!("give some text to look for");
    }
    let mut frames = page.frames.all();
    frames.sort_by(|a, b| a.path.cmp(&b.path));
    let calls = frames.into_iter().map(|frame| async move {
        let args = json!({ "text": text, "limit": MAX_FOUND });
        let list = page
            .frames
            .call::<FoundList>(&frame.token, "find", args)
            .await;
        // A subframe that went away simply has no matches.
        (frame.token, list.map(|list| list.found).unwrap_or_default())
    });
    let lists = join_all(calls).await;
    let found = lists
        .into_iter()
        .flat_map(|(token, list)| list.into_iter().map(move |item| (token.clone(), item)));
    Ok(found
        .take(MAX_FOUND)
        .map(|(token, item)| Found::new(refs, &token, item))
        .collect())
}

/// What something that is named has to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seeking {
    Anything,
    /// It takes what is typed.
    Field,
    /// It has options to choose from.
    List,
}

impl Seeking {
    fn word(self) -> &'static str {
        match self {
            Self::Anything => "any",
            Self::Field => "field",
            Self::List => "list",
        }
    }
}

/// What fits a name best, in all frames. Several only when they fit equally well.
pub async fn named(page: &Page, refs: &Refs, name: &str, seeking: Seeking) -> Vec<Found> {
    #[derive(Deserialize)]
    struct Named {
        rank: i32,
        found: Vec<RawFound>,
    }
    let calls = page.frames.all().into_iter().map(|frame| async move {
        let args = json!({ "text": name, "kind": seeking.word(), "limit": MAX_NAMED });
        let named = page.frames.call::<Named>(&frame.token, "named", args).await;
        // A subframe that went away has nothing of that name.
        let mut named = named.ok().filter(|named| !named.found.is_empty())?;
        let is_seen = matches!(placed(page, &frame.path).await, Some((_, Some(_))));
        for one in &mut named.found {
            one.on_screen &= is_seen;
        }
        Some((frame.token, named))
    });
    let all: Vec<_> = join_all(calls).await.into_iter().flatten().collect();
    let best = all.iter().map(|(_, named)| named.rank).min();
    all.into_iter()
        .filter(|(_, named)| Some(named.rank) == best)
        .flat_map(|(token, named)| named.found.into_iter().map(move |one| (token.clone(), one)))
        .map(|(token, item)| Found::new(refs, &token, item))
        .collect()
}

/// Scrolls an element into view and says where to click it.
pub async fn locate(page: &Page, refs: &Refs, number: u32) -> Result<Target> {
    let stale =
        || anyhow!("[{number}] is not on this page any more. Look again to get current numbers");
    let (token, local) = refs.place(number).ok_or_else(stale)?;
    let frame = page.frames.get(&token).ok_or_else(stale)?;
    let (zoom, mut origin) = (page.view.zoom_level(), (0.0, 0.0));
    for depth in 0..frame.path.len() {
        let parent = page.frames.at(&frame.path[..depth]).ok_or_else(stale)?;
        let args = json!({ "index": frame.path[depth] });
        let place: FrameBox = page
            .frames
            .call(&parent.token, "revealFrame", args)
            .await
            .map_err(|_| stale())?;
        origin = (origin.0 + place.area[0], origin.1 + place.area[1]);
    }
    let revealed: Revealed = page
        .frames
        .call(&token, "reveal", json!({ "id": local }))
        .await
        .map_err(|_| stale())?;
    let Some(place) = revealed.place else {
        bail!(
            "[{number}] {} \"{}\" is hidden or covered by something else",
            revealed.about.role,
            revealed.about.name
        );
    };
    let [x, y, width, height] = revealed.area.map(|side| side * zoom);
    let area = Rect {
        x: x + origin.0 * zoom,
        y: y + origin.1 * zoom,
        width,
        height,
    };
    Ok(Target {
        token,
        local,
        area,
        point: (
            (place.point[0] + origin.0) * zoom,
            (place.point[1] + origin.1) * zoom,
        ),
        tag: revealed.tag,
        kind: revealed.kind,
        draggable: revealed.draggable,
        by_value: revealed.by_value,
        about: revealed.about,
    })
}

/// What changed in every frame since the last time, in view pixels, and how much more.
pub async fn changes(page: &Page, refs: &Refs, since: u64) -> (Vec<Change>, usize) {
    #[derive(Deserialize)]
    struct News {
        changes: Vec<Change>,
        more: usize,
    }
    let calls = page.frames.all().into_iter().map(|frame| async move {
        let args = json!({ "since": since });
        let news = page.frames.call::<News>(&frame.token, "changes", args);
        // A frame that is gone has nothing to tell any more.
        let news = news.await.ok()?;
        let origin = if news.changes.is_empty() {
            Some((0.0, 0.0))
        } else {
            origin(page, &frame.path).await
        };
        Some((frame, news, origin))
    });
    let zoom = page.view.zoom_level();
    let (mut all, mut more) = (Vec::new(), 0);
    for (frame, news, origin) in join_all(calls).await.into_iter().flatten() {
        more += news.more;
        for mut change in news.changes {
            let area = change.area.map(|side| side * zoom);
            change.area = match origin {
                Some((x, y)) => [area[0] + x, area[1] + y, area[2], area[3]],
                None => [0.0; 4],
            };
            change.id = change.id.map(|id| refs.number(&frame.token, id));
            all.push(change);
        }
    }
    all.sort_by_key(|change| change.at);
    (all, more)
}

/// Where a frame begins in the view, or nothing when it is not shown.
async fn origin(page: &Page, path: &[usize]) -> Option<(f64, f64)> {
    Some(placed(page, path).await?.0)
}

/// Where a frame begins in the view, and what of it is in sight.
async fn placed(page: &Page, path: &[usize]) -> Option<((f64, f64), Option<Rect>)> {
    let zoom = page.view.zoom_level();
    let mut start = (0.0, 0.0);
    let mut in_sight = Some(whole(page));
    for depth in 0..path.len() {
        let parent = page.frames.at(&path[..depth])?;
        let index = json!({ "index": path[depth] });
        let found = page
            .frames
            .call::<Option<FrameBox>>(&parent.token, "frameBox", index);
        let area = found.await.ok()??.area.map(|side| side * zoom);
        let area = shifted(area, start);
        start = (area.x, area.y);
        in_sight = in_sight.and_then(|part| overlap(area, part));
    }
    Some((start, in_sight))
}

fn whole(page: &Page) -> Rect {
    let (width, height) = page.size();
    Rect {
        x: 0.0,
        y: 0.0,
        width,
        height,
    }
}

fn child_path(frame: &Frame, index: i64) -> Vec<usize> {
    let mut path = frame.path.clone();
    path.push(usize::try_from(index).unwrap_or(usize::MAX));
    path
}

fn shifted([x, y, width, height]: [f64; 4], origin: (f64, f64)) -> Rect {
    Rect {
        x: x + origin.0,
        y: y + origin.1,
        width,
        height,
    }
}

fn holds(area: Rect, (x, y): (f64, f64)) -> bool {
    (area.x..area.x + area.width).contains(&x) && (area.y..area.y + area.height).contains(&y)
}
