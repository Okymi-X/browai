//! The mouse or finger of the AI: how it travels, presses, holds and lets go. Everything
//! it does is shown by the cursor in the window, at a speed a person can follow.

use crate::control::input::{self, Button, Finger};
use crate::page::Page;
use crate::shell::driving::life::bow;
use anyhow::{Result, bail};
use gtk::gdk::ModifierType;
use gtk::glib;
use std::time::{Duration, Instant};

/// Nobody watches: just enough steps for a page to notice a movement.
const FAST: Duration = Duration::from_millis(80);
const FRAME: Duration = Duration::from_millis(8);
/// The largest part of a way that is gone in one move.
const LONGEST_MOVE: f64 = 0.2;
/// Somebody watches: longer ways take longer, up to a limit.
const SHORTEST: f64 = 0.16;
const LONGEST: f64 = 0.52;
const PER_PIXEL: f64 = 0.000_45;
/// A line that is drawn takes its time by its length.
const DRAWN_PER_PIXEL: f64 = 0.001_6;
const TAP: Duration = Duration::from_millis(35);
const SHOWN_TAP: Duration = Duration::from_millis(90);
/// How long the news that it has the keyboard takes to reach a page.
const FOCUSED: Duration = Duration::from_millis(60);

pub async fn take_keyboard(page: &Page) -> Result<()> {
    if input::focus(&page.view)? {
        glib::timeout_future(FOCUSED).await;
    }
    Ok(())
}

/// Moves to a place, with whatever is held down.
pub async fn glide(page: &Page, to: (f64, f64), modifiers: ModifierType) -> Result<()> {
    travel(page, to, None, modifiers).await
}

/// Like `glide`, in a time of the caller's choice.
pub async fn travel(
    page: &Page,
    to: (f64, f64),
    time: Option<Duration>,
    modifiers: ModifierType,
) -> Result<()> {
    let (width, height) = page.size();
    let from = page.pointer.get().unwrap_or((width / 2.0, height / 2.0));
    let time = time.unwrap_or_else(|| pace(page, from, to)).max(FRAME);
    let frame = (FRAME.as_secs_f64() / time.as_secs_f64()).min(1.0);
    let (started, mut way) = (Instant::now(), 0.0);
    // By the clock, as not every system wakes up in time. One that is busy still goes there in
    // several moves, which is how sites know a drag.
    while way < 1.0 {
        let due = started.elapsed().as_secs_f64() / time.as_secs_f64() + frame;
        way = due.min(way + frame.max(LONGEST_MOVE)).min(1.0);
        let done = eased(way);
        let along = |from: f64, to: f64| from + (to - from) * done;
        let place = (along(from.0, to.0), along(from.1, to.1));
        // What is dragged stays on the straight way, and so does its cursor.
        let is_free = page.held.get().is_none() && page.cursor.is_followed();
        let aside = is_free.then(|| bow(from, to, done));
        go(page, place, aside.unwrap_or_default(), modifiers)?;
        glib::timeout_future(FRAME).await;
    }
    Ok(())
}

/// Goes along a line without a stop at each of its points, as a hand that draws.
pub async fn draw(page: &Page, line: &[(f64, f64)]) -> Result<()> {
    let per_pixel = if page.cursor.is_followed() {
        DRAWN_PER_PIXEL
    } else {
        DRAWN_PER_PIXEL / 4.0
    };
    for point in line {
        let from = page.pointer.get().unwrap_or(*point);
        let length = (point.0 - from.0).hypot(point.1 - from.1);
        let time = Duration::from_secs_f64((length * per_pixel).min(LONGEST));
        travel(page, *point, Some(time), ModifierType::empty()).await?;
    }
    Ok(())
}

/// Starts and ends gently, as a hand does.
fn eased(progress: f64) -> f64 {
    progress.powi(3) * (10.0 - 15.0 * progress + 6.0 * progress * progress)
}

fn pace(page: &Page, from: (f64, f64), to: (f64, f64)) -> Duration {
    if !page.cursor.is_followed() {
        return FAST;
    }
    let distance = (to.0 - from.0).hypot(to.1 - from.1);
    Duration::from_secs_f64((SHORTEST + distance * PER_PIXEL).min(LONGEST))
}

/// Takes the mouse to a place, and the cursor the person sees `aside` of it.
fn go(page: &Page, place: (f64, f64), aside: (f64, f64), modifiers: ModifierType) -> Result<()> {
    match page.held.get() {
        Some(button) if is_finger(page, button) => {
            input::touch(&page.view, place, Finger::Moves)?;
        }
        // A finger that does not touch cannot be noticed by the page.
        None if page.touch.get() => {}
        held => {
            let held = held.map_or(ModifierType::empty(), Button::mask);
            input::motion(&page.view, place, modifiers | held)?;
        }
    }
    page.pointer.set(Some(place));
    let shown = (place.0 + aside.0, place.1 + aside.1);
    page.cursor.point(&page.view, shown);
    Ok(())
}

/// A finger has only one way to press; the other buttons stay with the mouse.
fn is_finger(page: &Page, button: Button) -> bool {
    page.touch.get() && button == Button::Left
}

/// Presses where the pointer is and holds until `let_go`.
pub fn press(page: &Page, button: Button, modifiers: ModifierType) -> Result<()> {
    free(page)?;
    let place = page.pointer.get().unwrap_or_default();
    if is_finger(page, button) {
        input::touch(&page.view, place, Finger::Down)?;
    } else {
        input::button(&page.view, place, button, true, modifiers)?;
    }
    page.held.set(Some(button));
    page.cursor.press(true);
    Ok(())
}

/// Lets go of what is held. Returns false when nothing was.
pub fn let_go(page: &Page, modifiers: ModifierType) -> Result<bool> {
    let Some(button) = page.held.take() else {
        return Ok(false);
    };
    page.cursor.press(false);
    let place = page.pointer.get().unwrap_or_default();
    if is_finger(page, button) {
        input::touch(&page.view, place, Finger::Up)?;
    } else {
        input::button(&page.view, place, button, false, modifiers | button.mask())?;
    }
    Ok(true)
}

/// Presses and lets go, once or several times.
pub async fn tap(
    page: &Page,
    button: Button,
    count: u32,
    hold: Duration,
    modifiers: ModifierType,
) -> Result<()> {
    let least = if page.cursor.is_followed() {
        SHOWN_TAP
    } else {
        TAP
    };
    for _ in 0..count {
        press(page, button, modifiers)?;
        glib::timeout_future(least.max(hold)).await;
        let_go(page, modifiers)?;
        glib::timeout_future(TAP).await;
    }
    Ok(())
}

/// Refuses while a button is held, because pressing it again would confuse the page.
pub fn free(page: &Page) -> Result<()> {
    if page.held.get().is_some() {
        bail!("the mouse button is still held down; let go first with mouse and do=release");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::eased;

    #[test]
    fn a_way_starts_and_ends_at_rest() {
        assert_eq!((eased(0.0), eased(1.0)), (0.0, 1.0));
        assert!(eased(0.1) < 0.02 && eased(0.9) > 0.98 && eased(0.5) == 0.5);
    }
}
