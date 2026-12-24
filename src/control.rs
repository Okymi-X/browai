//! What the AI's hands can do on a page.

use crate::browser::Browser;
use crate::human;
use crate::input::{self, Button, Finger, Key};
use crate::page::Page;
use crate::perceive::{self, Target};
use crate::vision::{Rect, View};
use anyhow::{Result, bail};
use gtk::gdk::ModifierType;
use gtk::glib;
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use webkit2gtk::WebViewExt;

const GLIDE_STEPS: u32 = 10;
const FRAME: Duration = Duration::from_millis(8);
/// How long the news that it has the keyboard takes to reach a page.
const FOCUSED: Duration = Duration::from_millis(60);
const PRESS: Duration = Duration::from_millis(35);
const KEYSTROKE: Duration = Duration::from_millis(9);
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
            None => format!("{:.0},{:.0}", self.point.0, self.point.1),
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

/// Moves the pointer the way a hand does: along the way, slowing down at the end.
async fn glide(page: &Page, to: (f64, f64), state: ModifierType) -> Result<()> {
    move_along(page, to, |place| input::motion(&page.view, place, state)).await
}

async fn move_along(
    page: &Page,
    to: (f64, f64),
    go: impl Fn((f64, f64)) -> Result<()>,
) -> Result<()> {
    let (width, height) = page.size();
    let from = page.pointer.get().unwrap_or((width / 2.0, height / 2.0));
    for step in 1..=GLIDE_STEPS {
        let progress = f64::from(step) / f64::from(GLIDE_STEPS);
        let eased = 1.0 - (1.0 - progress).powi(2);
        let along = |from: f64, to: f64| from + (to - from) * eased;
        go((along(from.0, to.0), along(from.1, to.1)))?;
        glib::timeout_future(FRAME).await;
    }
    page.pointer.set(Some(to));
    Ok(())
}

async fn take_keyboard(page: &Page) -> Result<()> {
    if input::focus(&page.view)? {
        glib::timeout_future(FOCUSED).await;
    }
    Ok(())
}

pub async fn hover(browser: &Browser, page: &Page, at: At) -> Result<String> {
    let spot = spot(browser, page, at).await?;
    glide(page, spot.point, ModifierType::empty()).await?;
    Ok(format!("pointing at {}", spot.describe()))
}

pub async fn click(browser: &Browser, page: &Page, at: At, click: Click) -> Result<String> {
    let spot = spot(browser, page, at).await?;
    click_at(page, spot.point, click).await?;
    Ok(format!("clicked {}", spot.describe()))
}

async fn click_at(page: &Page, point: (f64, f64), click: Click) -> Result<()> {
    take_keyboard(page).await?;
    if page.touch.get() && click.button == Button::Left {
        return tap(page, point, click).await;
    }
    glide(page, point, click.modifiers).await?;
    for _ in 0..click.count.clamp(1, 3) {
        input::button(&page.view, point, click.button, true, click.modifiers)?;
        glib::timeout_future(PRESS.max(click.hold.min(MAX_HOLD))).await;
        let held = click.modifiers | click.button.mask();
        input::button(&page.view, point, click.button, false, held)?;
        glib::timeout_future(PRESS).await;
    }
    Ok(())
}

async fn tap(page: &Page, point: (f64, f64), click: Click) -> Result<()> {
    for _ in 0..click.count.clamp(1, 3) {
        input::touch(&page.view, point, Finger::Down)?;
        glib::timeout_future(PRESS.max(click.hold.min(MAX_HOLD))).await;
        input::touch(&page.view, point, Finger::Up)?;
        glib::timeout_future(PRESS).await;
    }
    page.pointer.set(Some(point));
    Ok(())
}

async fn swipe(page: &Page, start: (f64, f64), points: &[(f64, f64)]) -> Result<()> {
    input::touch(&page.view, start, Finger::Down)?;
    page.pointer.set(Some(start));
    for point in points {
        move_along(page, *point, |place| {
            input::touch(&page.view, place, Finger::Moves)
        })
        .await?;
    }
    glib::timeout_future(PRESS).await;
    input::touch(
        &page.view,
        points.last().copied().unwrap_or(start),
        Finger::Up,
    )
}

/// Presses at the first place, moves through the others and releases at the last.
pub async fn drag(browser: &Browser, page: &Page, path: &[At]) -> Result<String> {
    let [first, .., _] = path else {
        bail!("a drag needs at least a start and an end");
    };
    let start = spot(browser, page, *first).await?.point;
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
    take_keyboard(page).await?;
    if page.touch.get() {
        swipe(page, start, &points).await?;
        return Ok("swiped".into());
    }
    glide(page, start, ModifierType::empty()).await?;
    input::button(&page.view, start, Button::Left, true, ModifierType::empty())?;
    for point in points {
        glide(page, point, ModifierType::BUTTON1_MASK).await?;
    }
    glib::timeout_future(PRESS).await;
    input::button(
        &page.view,
        end,
        Button::Left,
        false,
        ModifierType::BUTTON1_MASK,
    )?;
    Ok("dragged".into())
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
    glide(page, point, ModifierType::empty()).await?;
    let notch = notch_length(height);
    let steps = (dx.abs().max(dy.abs()) / notch).ceil().clamp(1.0, 60.0);
    for _ in 0..steps as u32 {
        input::wheel(&page.view, point, (dx / notch / steps, dy / notch / steps))?;
        glib::timeout_future(FRAME * 2).await;
    }
    Ok(format!("scrolled by {dx:.0},{dy:.0}"))
}

/// WebKitGTK moves this far per wheel notch, depending on the page height.
fn notch_length(height: f64) -> f64 {
    height.powf(2.0 / 3.0)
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
            take_keyboard(page).await?;
            String::new()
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
            KEYSTROKE,
        )
        .await?;
    }
    if typing.submit {
        press(page, "Enter", Duration::ZERO).await?;
    }
    Ok(format!("typed {length} characters{target}"))
}

async fn stroke(page: &Page, state: ModifierType, key: Key, hold: Duration) -> Result<()> {
    input::key(&page.view, key, true, state)?;
    glib::timeout_future(hold).await;
    input::key(&page.view, key, false, state)
}

/// Presses a key or combination and holds it for `hold`.
pub async fn press(page: &Page, combination: &str, hold: Duration) -> Result<String> {
    let (state, key) = input::combination(combination)?;
    human::keep_off(page, None).await?;
    take_keyboard(page).await?;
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
