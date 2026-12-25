//! What happened to a page and when, and the most likely reason for each change. Actions
//! and page loads are recorded here, requests come from the network log, and changes from
//! the frame scripts.

use crate::engine::web::{URIResponseExt, WebResourceExt, WebViewExt};
use crate::page::Page;
use crate::page::frames::Token;
use crate::sight::perceive;
use crate::sight::refs::Refs;
use futures_util::future::join_all;
use serde::Deserialize;
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::fmt::Write as _;
use std::time::{SystemTime, UNIX_EPOCH};

const KEPT: usize = 120;
/// How long after an action, an answer or a load a change still counts as caused by it.
const AFTER_ACTION: u64 = 1000;
/// Most scripts only read, so what follows one is rarely its doing.
const AFTER_SCRIPT: u64 = 150;
const AFTER_ANSWER: u64 = 250;
const AFTER_LOAD: u64 = 1500;
/// This many versions of one text, such as captions, are going on by themselves.
const RUNNING: usize = 3;
/// How many versions of such a text are told.
const VERSIONS: usize = 12;
/// How far back a text is looked for when it changes again.
const RECENT: usize = 20;
/// Frame scripts and this process read the same clock a little apart.
const SLACK: u64 = 30;

/// Milliseconds since 1970, the clock that pages use too.
pub fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |time| time.as_millis() as u64)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    Appeared,
    Went,
    Text,
    State,
}

/// Something in the page that is different now.
#[derive(Debug, Clone, Deserialize)]
pub struct Change {
    pub at: u64,
    what: What,
    kind: String,
    text: String,
    was: String,
    state: String,
    /// The named part of the page it is in.
    inside: String,
    /// Where it is, in view pixels once `perceive::changes` returned it.
    pub area: [f64; 4],
    /// The element's own number in its frame, and later the one the AI uses.
    pub id: Option<u32>,
}

#[derive(Debug, Clone)]
enum Event {
    /// The AI did something; the time is its start.
    Act {
        until: u64,
        /// How long afterwards a change still counts as its doing.
        reach: u64,
        what: String,
    },
    /// A new document.
    Opened(String),
    Loaded,
    Noted(String),
    Change {
        change: Change,
        place: String,
        /// What it said before, when the same place keeps changing.
        said: Vec<String>,
        times: usize,
    },
}

/// A request that may explain a change.
#[derive(Debug, Clone)]
struct Asked {
    at: u64,
    answered: Option<u64>,
    about: String,
    status: String,
}

#[derive(Default)]
pub struct Timeline {
    events: RefCell<VecDeque<(u64, Event)>>,
    /// The document whose changes are being noticed.
    begun: RefCell<Option<Token>>,
    /// Nothing before this is told, because the person was driving.
    since: Cell<u64>,
}

impl Timeline {
    pub fn acted(&self, started: u64, what: &str) {
        self.act(started, what, AFTER_ACTION);
    }

    pub fn ran_script(&self) {
        self.act(now(), "ran a script", AFTER_SCRIPT);
    }

    fn act(&self, started: u64, what: &str, reach: u64) {
        let what = what.to_owned();
        let until = now();
        self.add(started, Event::Act { until, reach, what });
    }

    pub fn opened(&self, address: &str) {
        self.add(now(), Event::Opened(address.to_owned()));
    }

    pub fn loaded(&self) {
        self.add(now(), Event::Loaded);
    }

    pub fn noted(&self, text: &str) {
        self.add(now(), Event::Noted(text.to_owned()));
    }

    /// Forgets everything up to now.
    pub fn restart(&self) {
        self.events.borrow_mut().clear();
        self.since.set(now());
    }

    fn add(&self, at: u64, event: Event) {
        push(&mut self.events.borrow_mut(), at, event);
    }
}

fn push(events: &mut VecDeque<(u64, Event)>, at: u64, event: Event) {
    if events.len() == KEPT {
        events.pop_front();
    }
    events.push_back((at, event));
}

/// Adds a change. Captions, counters and other texts that keep changing in one place stay
/// one event, unless the older part is from before `floor` and was told already.
fn add_change(events: &mut VecDeque<(u64, Event)>, floor: u64, change: Change, place: String) {
    for (at, event) in events.iter_mut().rev().take(RECENT) {
        let Event::Change {
            change: known,
            said,
            times,
            ..
        } = event
        else {
            continue;
        };
        if *at < floor {
            break;
        }
        let is_old = |text: &String| text.contains(&change.text);
        if change.what == What::Went && (is_old(&known.text) || said.iter().any(is_old)) {
            return;
        }
        if known.is_same_text(&change) {
            *times += 1;
            // A text that only grew says everything in its last version.
            if !change.text.contains(&known.text) && said.len() < VERSIONS {
                said.push(known.text.clone());
            }
            known.text = change.text;
            return;
        }
    }
    let at = change.at;
    let (said, times) = (Vec::new(), 1);
    push(
        events,
        at,
        Event::Change {
            change,
            place,
            said,
            times,
        },
    );
}

impl Change {
    /// Whether both are versions of one short text, such as a caption.
    fn is_same_text(&self, other: &Self) -> bool {
        let is_text = |change: &Self| {
            change.kind == "text" && matches!(change.what, What::Appeared | What::Text)
        };
        let [x, y, width, height] = self.area;
        let [left, top, across, down] = other.area;
        is_text(self)
            && is_text(other)
            && height.max(down) < 200.0
            && x < left + across
            && left < x + width
            && y < top + down
            && top < y + height
    }
}

/// Starts noticing changes, so that the first action on a page is told in full.
pub async fn begin(page: &Page, refs: &Refs) {
    let Some(main) = page.frames.main().filter(|_| !page.is_frozen()) else {
        return;
    };
    let before = page.timeline.begun.replace(Some(main.token.clone()));
    if before != Some(main.token) {
        perceive::changes(page, refs, now()).await;
    }
}

/// Collects what changed since the last time and says it in lines, times counted from
/// `from` or else from the last action.
pub async fn news(page: &Page, refs: &Refs, from: Option<u64>) -> Vec<String> {
    let line = &page.timeline;
    let (changes, more) = perceive::changes(page, refs, line.since.get()).await;
    let view = page
        .seen
        .get()
        .unwrap_or_else(|| crate::control::whole_view(page));
    let start = from.or_else(|| last_act(&line.events.borrow()));
    let (floor, asked) = (start.unwrap_or_default(), asked(page, line.since.get()));
    let mut fresh = VecDeque::new();
    for change in changes {
        let place = place(&change, &view);
        add_change(&mut fresh, 0, change.clone(), place.clone());
        add_change(&mut line.events.borrow_mut(), floor, change, place);
    }
    let events = line.events.borrow();
    let mut told: Vec<String> = fresh
        .iter()
        .map(|(at, event)| {
            let when = if at + SLACK < floor {
                "earlier".into()
            } else {
                offset(*at, start.unwrap_or(*at))
            };
            format!("{when} {}", tell(*at, event, &events, &asked))
        })
        .collect();
    match more {
        0 => {}
        1..50 => told.push(format!("and {more} smaller changes")),
        _ => told.push("and many smaller changes".into()),
    }
    told
}

fn tell(at: u64, event: &Event, events: &VecDeque<(u64, Event)>, asked: &[Asked]) -> String {
    match event {
        Event::Act { what, .. } => format!("YOU {what}"),
        Event::Opened(address) => format!("went to {address}"),
        Event::Loaded => "the page finished loading".into(),
        Event::Noted(text) => text.clone(),
        Event::Change {
            change,
            place,
            said,
            times,
        } if *times >= RUNNING => {
            let said = said.iter().chain([&change.text]);
            let said: Vec<_> = said.map(|text| format!("\"{text}\"")).collect();
            format!("text kept changing{place}: {}", said.join(" / "))
        }
        Event::Change { change, place, .. } => {
            format!(
                "{}{place} - {}",
                describe(change),
                reason(at, events, asked)
            )
        }
    }
}

/// Everything that happened, oldest first, with requests in their place.
pub fn report(page: &Page, from: Option<u64>) -> Vec<String> {
    let events = page.timeline.events.borrow();
    let since = from.unwrap_or_else(|| page.timeline.since.get());
    let asked = asked(page, since);
    let mut lines: Vec<(u64, String)> = asked
        .iter()
        .map(|request| {
            let took = request.answered.map_or_else(
                || " (no answer yet)".into(),
                |at| {
                    format!(
                        " -> {} after {} ms",
                        request.status,
                        at.saturating_sub(request.at)
                    )
                },
            );
            (
                request.at,
                format!(
                    "asked {}{took} - {}",
                    request.about,
                    reason(request.at, &events, &[])
                ),
            )
        })
        .collect();
    for (at, event) in events.iter().filter(|(at, _)| *at >= since) {
        let text = tell(*at, event, &events, &asked);
        lines.push((*at, text));
    }
    lines.sort_by_key(|(at, _)| *at);
    let start = from.or_else(|| lines.first().map(|(at, _)| *at));
    let start = start.unwrap_or_default();
    lines
        .into_iter()
        .map(|(at, text)| format!("{} {text}", offset(at, start)))
        .collect()
}

/// Seconds between two moments, signed.
pub fn offset(at: u64, start: u64) -> String {
    let seconds = (at as f64 - start as f64) / 1000.0;
    format!("{seconds:+.2}s")
}

fn last_act(events: &VecDeque<(u64, Event)>) -> Option<u64> {
    let act = events
        .iter()
        .rev()
        .find(|(_, event)| matches!(event, Event::Act { .. }));
    act.map(|(at, _)| *at)
}

fn describe(change: &Change) -> String {
    let number = change.id.map(|id| format!("[{id}] ")).unwrap_or_default();
    let name = match change.text.as_str() {
        "" => String::new(),
        text => format!(" \"{text}\""),
    };
    let thing = format!("{number}{}{name}", change.kind);
    let mut text = match change.what {
        What::Appeared => format!("appeared: {thing}"),
        What::Went => format!("went away: \"{}\"", change.text),
        What::Text if change.was.is_empty() => format!("new text: {thing}"),
        What::Text => format!("text changed: \"{}\" is now {thing}", change.was),
        What::State => format!("{thing} is now {}", change.state),
    };
    if !change.inside.is_empty() && change.inside != change.text {
        let _ = write!(text, " in \"{}\"", change.inside);
    }
    text
}

/// Where a change is, in positions of the image the AI sees.
fn place(change: &Change, view: &crate::sight::vision::View) -> String {
    let [x, y, width, height] = change.area;
    if change.what == What::Went || width < 1.0 || height < 1.0 {
        return String::new();
    }
    let middle = view.to_image(x + width / 2.0, y + height / 2.0);
    let size = (f64::from(view.image.0), f64::from(view.image.1));
    match middle {
        (_, down) if down < 0.0 => ", above the visible part".into(),
        (_, down) if down >= size.1 => ", below the visible part".into(),
        (across, _) if across < 0.0 || across >= size.0 => ", beside the visible part".into(),
        (across, down) => format!(", at {across:.0},{down:.0}"),
    }
}

/// The best explanation the order of events allows. It is a conclusion from timing, so it
/// says "after", and "by itself" when nothing known came before.
fn reason(at: u64, events: &VecDeque<(u64, Event)>, asked: &[Asked]) -> String {
    let act = events.iter().rev().find_map(|(start, event)| match event {
        Event::Act { until, reach, what } if at + SLACK >= *start && at <= until + reach => {
            Some(what)
        }
        _ => None,
    });
    let answer = asked
        .iter()
        .filter(|request| {
            request
                .answered
                .is_some_and(|answered| at + SLACK >= answered && at <= answered + AFTER_ANSWER)
        })
        .max_by_key(|request| request.answered);
    if let Some(request) = answer {
        let first = reason(request.at, events, &[]);
        let first = first
            .strip_prefix("after you ")
            .map(|act| format!(", which was sent after you {act}"));
        return format!(
            "after the answer to {}{}",
            request.about,
            first.unwrap_or_default()
        );
    }
    if let Some(what) = act {
        return format!("after you {what}");
    }
    let loading = events.iter().rev().any(|(start, event)| {
        matches!(event, Event::Opened(_) | Event::Loaded)
            && at + SLACK >= *start
            && at <= start + AFTER_LOAD
    });
    if loading {
        "while the page loaded"
    } else {
        "by itself"
    }
    .into()
}

/// Requests for data. Pictures, styles and scripts explain nothing a person would notice.
fn asked(page: &Page, since: u64) -> Vec<Asked> {
    let page_address = page.address();
    let own = page_address
        .split('/')
        .nth(2)
        .unwrap_or_default()
        .to_owned();
    let entries = page.network.entries();
    entries
        .iter()
        .filter(|request| request.started >= since && request.address != page_address)
        .filter_map(|request| {
            let response = request.resource.response();
            let kind = response.as_ref().and_then(|r| r.mime_type());
            let kind = kind.as_deref().unwrap_or_default();
            let is_material = ["image/", "font/", "text/css", "video/", "audio/"]
                .iter()
                .any(|material| kind.starts_with(material))
                || kind.contains("javascript")
                || kind.contains("font");
            (!is_material).then(|| Asked {
                at: request.started,
                answered: request
                    .took
                    .get()
                    .map(|took| request.started + took.as_millis() as u64),
                about: format!("{} {}", request.method, brief(&request.address, &own)),
                status: response.map_or_else(
                    || "an error".into(),
                    |response| response.status_code().to_string(),
                ),
            })
        })
        .collect()
}

/// An address without what is known already and without its long tail.
fn brief(address: &str, own_host: &str) -> String {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let rest = rest.split('?').next().unwrap_or(rest);
    let path = rest.strip_prefix(own_host).filter(|_| !own_host.is_empty());
    crate::devtools::shorten(path.unwrap_or(rest), 80)
}

/// Where on the page one is, as far as it has names.
pub async fn whereabouts(page: &Page) -> String {
    #[derive(Deserialize)]
    struct Where {
        dialog: String,
        section: String,
    }
    let Some(main) = page.frames.main() else {
        return String::new();
    };
    let here = page.frames.call::<Where>(&main.token, "where", json!({}));
    match here.await {
        Ok(here) if !here.dialog.is_empty() => {
            format!("In front: dialog \"{}\"\n", here.dialog)
        }
        Ok(here) if !here.section.is_empty() && here.section != page.title() => {
            format!("Section: \"{}\"\n", here.section)
        }
        // Where the page has no names there is nothing to say.
        _ => String::new(),
    }
}

/// What plays on the page and how far it is.
pub async fn playing(page: &Page) -> String {
    #[derive(Deserialize)]
    struct Playing {
        media: Vec<String>,
    }
    let calls = page.frames.all().into_iter().map(|frame| async move {
        let ask = page
            .frames
            .call::<Playing>(&frame.token, "media", json!({}));
        ask.await.map_or_else(|_| Vec::new(), |answer| answer.media)
    });
    let media = join_all(calls).await.concat();
    if !media.is_empty() {
        return format!("Media: {}\n", media.join("; "));
    }
    if page.view.is_playing_audio() {
        return "The page is playing sound.\n".into();
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn events() -> VecDeque<(u64, Event)> {
        let act = |until, what: &str| Event::Act {
            until,
            reach: AFTER_ACTION,
            what: what.into(),
        };
        VecDeque::from([
            (1000, Event::Opened("https://a.test/".into())),
            (10_000, act(10_100, "clicked Add")),
        ])
    }

    fn cart(at: u64, answered: u64) -> Asked {
        Asked {
            at,
            answered: Some(answered),
            about: "GET /cart".into(),
            status: "200".into(),
        }
    }

    #[test]
    fn a_change_is_explained_by_what_came_before_it() {
        let events = events();
        assert_eq!(reason(1200, &events, &[]), "while the page loaded");
        assert_eq!(reason(10_200, &events, &[]), "after you clicked Add");
        assert_eq!(reason(30_000, &events, &[]), "by itself");
        assert_eq!(
            reason(12_050, &events, &[cart(10_050, 12_000)]),
            "after the answer to GET /cart, which was sent after you clicked Add"
        );
        assert_eq!(
            reason(30_050, &events, &[cart(29_000, 30_000)]),
            "after the answer to GET /cart"
        );
        // An answer that comes later explains nothing.
        assert_eq!(
            reason(29_500, &events, &[cart(29_000, 30_000)]),
            "by itself"
        );
    }

    #[test]
    fn a_text_that_keeps_changing_is_one_event() {
        let caption = |at, what, text: &str| Change {
            at,
            what,
            kind: "text".into(),
            text: text.into(),
            was: String::new(),
            state: String::new(),
            inside: String::new(),
            area: [100.0, 500.0, 300.0, 40.0],
            id: None,
        };
        let mut events = VecDeque::new();
        for (at, what, text) in [
            (1, What::Appeared, "I no"),
            (2, What::Text, "I no dey form"),
            (3, What::Went, "I no dey form"),
            (4, What::Appeared, "too righteous"),
        ] {
            add_change(&mut events, 0, caption(at, what, text), String::new());
        }
        assert_eq!(events.len(), 1);
        let (at, event) = &events[0];
        assert_eq!(
            tell(*at, event, &events, &[]),
            "text kept changing: \"I no dey form\" / \"too righteous\""
        );
        // What was told already stays as it is.
        add_change(
            &mut events,
            9,
            caption(9, What::Text, "next"),
            String::new(),
        );
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn addresses_are_told_short() {
        assert_eq!(brief("https://a.test/api/cart?x=1", "a.test"), "/api/cart");
        assert_eq!(brief("https://b.test/api", "a.test"), "b.test/api");
    }
}
