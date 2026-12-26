//! What the AI's hands can do on a page.

pub mod hand;
pub mod human;
pub mod input;

use crate::ai::actions::MouseAct;
use crate::browser::Browser;
use crate::engine::web::{self, WebViewExt};
use crate::page::Page;
use crate::sight::perceive::{self, Target};
use crate::sight::vision::{Rect, View};
use anyhow::{Context as _, Result, bail};
use gtk::gdk::ModifierType;
use gtk::glib;
use input::{Button, Key};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// Where the cursor looks while it types.
const AT_ITS_TIP: (f64, f64) = (-0.9, -0.7);
/// Between two steps of the wheel.
const NOTCH: Duration = Duration::from_millis(16);
const PRESS: Duration = Duration::from_millis(35);
const KEYSTROKE: Duration = Duration::from_millis(9);
/// For a person watching, unless the text is long.
const SHOWN_KEYSTROKE: Duration = Duration::from_millis(24);
const FOLLOWED: usize = 120;
/// Longer text is pasted into the field in one go after this many typed characters.
const MAX_TYPED: usize = 2000;
const MAX_HOLD: Duration = Duration::from_secs(10);

/// Where to act: an element number, or a position in the last image.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum At {
    Ref(u32),
    Image(f64, f64),
}

pub struct Spot {
    pub point: (f64, f64),
    pub target: Option<Target>,
}

impl Spot {
    fn describe(&self) -> String {
        match &self.target {
            Some(target) => format!("{} \"{}\"", target.about.role, target.about.name),
            None => format!("the page at {:.0},{:.0}", self.point.0, self.point.1),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Click {
    pub button: Button,
    pub count: u32,
    pub modifiers: ModifierType,
    pub hold: Duration,
}

impl Default for Click {
    fn default() -> Self {
        Self {
            button: Button::Left,
            count: 1,
            modifiers: ModifierType::empty(),
            hold: Duration::ZERO,
        }
    }
}

pub fn whole_view(page: &Page) -> View {
    let (width, height) = page.size();
    View::new(
        Rect {
            x: 0.0,
            y: 0.0,
            width,
            height,
        },
        1.0,
    )
}

/// Finds the place to act on, scrolling an element into view when needed. Human checks
/// are no place for the AI.
pub async fn spot(browser: &Browser, page: &Page, at: At) -> Result<Spot> {
    let spot = place(browser, page, at).await?;
    human::keep_off(page, Some(spot.point)).await?;
    Ok(spot)
}

async fn place(browser: &Browser, page: &Page, at: At) -> Result<Spot> {
    match at {
        At::Ref(number) => {
            let target = perceive::locate(page, &browser.refs, number).await?;
            Ok(Spot {
                point: target.point,
                target: Some(target),
            })
        }
        At::Image(x, y) => {
            let view = page.seen.get().unwrap_or_else(|| whole_view(page));
            Ok(Spot {
                point: view.to_page(x, y)?,
                target: None,
            })
        }
    }
}

/// Shows the person what is about to happen, and where.
fn announce(page: &Page, verb: &str, spot: &Spot) {
    let target = spot.target.as_ref();
    let name = target.map_or_else(String::new, |target| match target.about.name.as_str() {
        "" => format!("the {}", target.about.role),
        name => format!("\"{name}\""),
    });
    page.cursor.does(format!("{verb} {name}").trim_end());
    page.cursor
        .aim(&page.view, target.map(|target| target.area));
}

pub async fn hover(browser: &Browser, page: &Page, at: At) -> Result<String> {
    let spot = spot(browser, page, at).await?;
    announce(page, "pointing at", &spot);
    hand::glide(page, spot.point, ModifierType::empty()).await?;
    Ok(format!("pointing at {}", spot.describe()))
}

pub async fn click(browser: &Browser, page: &Page, at: At, click: Click) -> Result<String> {
    hand::free(page)?;
    let spot = spot(browser, page, at).await?;
    let verb = match (click.button, click.count) {
        (Button::Right, _) => "right-clicking",
        (Button::Middle, _) => "middle-clicking",
        (Button::Left, 2) => "double-clicking",
        (Button::Left, _) => "clicking",
    };
    announce(page, verb, &spot);
    click_at(page, spot.point, click).await?;
    Ok(format!("clicked {}", spot.describe()))
}

async fn click_at(page: &Page, point: (f64, f64), click: Click) -> Result<()> {
    hand::take_keyboard(page).await?;
    hand::glide(page, point, click.modifiers).await?;
    let (count, hold) = (click.count.clamp(1, 3), click.hold.min(MAX_HOLD));
    hand::tap(page, click.button, count, hold, click.modifiers).await
}

/// Presses at the first place, moves through the others and releases at the last.
pub async fn drag(browser: &Browser, page: &Page, path: &[At]) -> Result<String> {
    let [first, .., _] = path else {
        bail!("a drag needs at least a start and an end");
    };
    hand::free(page)?;
    let from = spot(browser, page, *first).await?;
    announce(page, "dragging", &from);
    let start = from.point;
    let mut points = Vec::with_capacity(path.len() - 1);
    for at in &path[1..] {
        points.push(spot(browser, page, *at).await?.point);
    }
    let end = points[points.len() - 1];
    if let Some(accepted) = drop_on_page(page, start, end).await? {
        return Ok(if accepted {
            "dragged and dropped".into()
        } else {
            "dragged, but the target did not accept the drop".into()
        });
    }
    hand::take_keyboard(page).await?;
    let none = ModifierType::empty();
    hand::glide(page, start, none).await?;
    hand::press(page, Button::Left, none)?;
    if let [end] = points[..] {
        hand::glide(page, end, none).await?;
    } else {
        hand::draw(page, &points).await?;
    }
    glib::timeout_future(PRESS).await;
    hand::let_go(page, none)?;
    Ok(if page.touch.get() {
        "swiped".into()
    } else {
        "dragged".into()
    })
}

/// Handles elements that use the drag and drop interface; `None` when there is none.
async fn drop_on_page(page: &Page, from: (f64, f64), to: (f64, f64)) -> Result<Option<bool>> {
    #[derive(Deserialize)]
    struct Dropped {
        done: bool,
        #[serde(default)]
        accepted: bool,
    }
    let Some(main) = page.frames.main() else {
        return Ok(None);
    };
    let zoom = page.view.zoom_level();
    let on_page = |(x, y): (f64, f64)| [x / zoom, y / zoom];
    let args = json!({ "from": on_page(from), "to": on_page(to) });
    let dropped: Dropped = page.frames.call(&main.token, "dragDrop", args).await?;
    Ok(dropped.done.then_some(dropped.accepted))
}

/// Turns the wheel over a place, or over the middle of the page.
pub async fn scroll(
    browser: &Browser,
    page: &Page,
    at: Option<At>,
    (dx, dy): (f64, f64),
) -> Result<String> {
    let (width, height) = page.size();
    let point = match at {
        Some(at) => spot(browser, page, at).await?.point,
        None => (width / 2.0, height / 2.0),
    };
    page.cursor.does(match (dx, dy) {
        (_, down) if down > 0.0 => "scrolling down",
        (_, down) if down < 0.0 => "scrolling up",
        _ => "scrolling sideways",
    });
    hand::glide(page, point, ModifierType::empty()).await?;
    let notch = web::notch_length(height);
    let steps = (dx.abs().max(dy.abs()) / notch).ceil().clamp(1.0, 60.0);
    let toward = |by: f64| if by == 0.0 { 0.0 } else { by.signum() };
    for _ in 0..steps as u32 {
        page.cursor.work((toward(dx), toward(dy)));
        input::wheel(&page.view, point, (dx / notch / steps, dy / notch / steps))?;
        glib::timeout_future(NOTCH).await;
    }
    Ok(format!("scrolled {}", way(dx, dy)))
}

/// A distance in words.
fn way(dx: f64, dy: f64) -> String {
    let part = |by: f64, there: &str, back: &str| {
        let to = if by > 0.0 { there } else { back };
        (by.abs() >= 1.0).then(|| format!("{to} by {:.0} px", by.abs()))
    };
    let parts = [part(dy, "down", "up"), part(dx, "right", "left")];
    let parts: Vec<_> = parts.into_iter().flatten().collect();
    if parts.is_empty() {
        "nowhere".to_owned()
    } else {
        parts.join(" and ")
    }
}

#[derive(Debug, Clone, Default)]
pub struct Typing {
    pub text: String,
    pub into: Option<At>,
    /// Replace what the field contains instead of adding to it.
    pub replace: bool,
    pub submit: bool,
}

pub async fn type_text(browser: &Browser, page: &Page, typing: &Typing) -> Result<String> {
    let target = match typing.into {
        Some(at) => {
            let spot = spot(browser, page, at).await?;
            announce(page, "typing into", &spot);
            if let Some(target) = spot.target.as_ref().filter(|target| target.by_value) {
                let args = json!({ "id": target.local, "value": typing.text });
                page.frames
                    .call::<Value>(&target.token, "setValue", args)
                    .await?;
                return Ok(format!("set {}", spot.describe()));
            }
            click_at(page, spot.point, Click::default()).await?;
            format!(" into {}", spot.describe())
        }
        None => {
            page.cursor.does("typing");
            hand::take_keyboard(page).await?;
            // Some pages, such as games and drawings, listen for keys themselves.
            match has_focus(page).await {
                Ok(false) => " to the page itself, as no field has the focus".into(),
                _ => String::new(),
            }
        }
    };
    if typing.replace {
        press(page, "ctrl+a", Duration::ZERO).await?;
        press(page, "Backspace", Duration::ZERO).await?;
    }
    let length = typing.text.chars().count();
    if length > MAX_TYPED {
        bail!("that is {length} characters; type at most {MAX_TYPED} at a time");
    }
    let stroke_time = if page.cursor.is_followed() && length <= FOLLOWED {
        SHOWN_KEYSTROKE
    } else {
        KEYSTROKE
    };
    for (typed, character) in typing.text.chars().enumerate() {
        if page.is_frozen() {
            return Ok(format!(
                "typing stopped after {typed} characters because a dialog opened"
            ));
        }
        stroke(
            page,
            ModifierType::empty(),
            Key::for_char(character),
            stroke_time,
        )
        .await?;
    }
    if typing.submit {
        press(page, "Enter", Duration::ZERO).await?;
    }
    Ok(format!("typed {length} characters{target}"))
}

async fn has_focus(page: &Page) -> Result<bool> {
    let main = page.frames.main().context("the page is not ready yet")?;
    page.frames.call(&main.token, "hasFocus", json!({})).await
}

async fn stroke(page: &Page, state: ModifierType, key: Key, hold: Duration) -> Result<()> {
    input::key(&page.view, key, true, state)?;
    page.cursor.work(AT_ITS_TIP);
    glib::timeout_future(hold).await;
    input::key(&page.view, key, false, state)
}

/// Moves, presses or lets go, one step at a time, so the AI can look in between.
pub async fn mouse(
    browser: &Browser,
    page: &Page,
    act: MouseAct,
    at: Option<At>,
    button: Button,
    time: Option<Duration>,
) -> Result<String> {
    if act == MouseAct::Press {
        hand::free(page)?;
    }
    let none = ModifierType::empty();
    let place = match at {
        Some(at) => {
            let spot = spot(browser, page, at).await?;
            let verb = match (act, page.held.get()) {
                (MouseAct::Press, _) => "holding",
                (_, Some(_)) => "dragging to",
                (_, None) => "moving to",
            };
            announce(page, verb, &spot);
            hand::travel(page, spot.point, time.map(|t| t.min(MAX_HOLD)), none).await?;
            spot.describe()
        }
        None => "the same place".into(),
    };
    Ok(match act {
        MouseAct::Move => format!("moved to {place}"),
        MouseAct::Press => {
            // Without a new place nothing has looked at what is under the pointer yet.
            human::keep_off(page, page.pointer.get()).await?;
            hand::take_keyboard(page).await?;
            hand::press(page, button, none)?;
            format!("holding the button down at {place}; let go with release")
        }
        MouseAct::Release if hand::let_go(page, none)? => format!("let go at {place}"),
        MouseAct::Release => bail!("no mouse button is held down"),
    })
}

/// Presses a key or combination and holds it for `hold`.
pub async fn press(page: &Page, combination: &str, hold: Duration) -> Result<String> {
    let (state, key) = input::combination(combination)?;
    page.cursor.does(&format!("pressing {combination}"));
    human::keep_off(page, None).await?;
    hand::take_keyboard(page).await?;
    stroke(page, state, key, KEYSTROKE.max(hold.min(MAX_HOLD))).await?;
    glib::timeout_future(KEYSTROKE).await;
    Ok(format!("pressed {combination}"))
}

pub async fn choose(
    browser: &Browser,
    page: &Page,
    number: u32,
    options: &[String],
) -> Result<String> {
    let target = perceive::locate(page, &browser.refs, number).await?;
    page.cursor
        .does(&format!("choosing {}", options.join(", ")));
    let args = json!({ "id": target.local, "options": options });
    page.frames
        .call::<Value>(&target.token, "choose", args)
        .await?;
    Ok(format!(
        "chose {} in \"{}\"",
        options.join(", "),
        target.about.name
    ))
}

/// Waits until `text` is on the page, or gone from it.
pub async fn wait_for(page: &Page, text: &str, gone: bool, limit: Duration) -> Result<String> {
    let started = Instant::now();
    loop {
        if page.is_frozen() {
            return Ok("stopped waiting because a dialog opened".into());
        }
        if page_contains(page, text).await != gone {
            return Ok(format!(
                "\"{text}\" is {}",
                if gone { "gone" } else { "there" }
            ));
        }
        if started.elapsed() >= limit {
            bail!(
                "\"{text}\" is still {} after {}s",
                if gone { "there" } else { "missing" },
                limit.as_secs()
            );
        }
        glib::timeout_future(Duration::from_millis(150)).await;
    }
}

pub async fn page_contains(page: &Page, text: &str) -> bool {
    #[derive(Deserialize)]
    struct Contains {
        found: bool,
    }
    for frame in page.frames.all() {
        let answer = page
            .frames
            .call::<Contains>(&frame.token, "contains", json!({ "text": text }))
            .await;
        // A frame that just navigated is asked again on the next round.
        if answer.is_ok_and(|answer| answer.found) {
            return true;
        }
    }
    false
}
