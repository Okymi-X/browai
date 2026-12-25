//! How large the window's own parts are. Sizes are written in points, for a screen that
//! enlarges nothing, and the desktop may want them larger than GTK can by itself.

use crate::engine::web::{WebView, scale};
use gtk::prelude::*;

/// The pixels of the window that so many points take.
pub fn px(points: i32) -> i32 {
    (f64::from(points) * scale()).round() as i32
}

/// Pixels that a part has room in however they are divided.
pub fn room_for((width, height): (i32, i32)) -> (i32, i32) {
    let whole = |points: i32| (f64::from(points) * scale()).ceil() as i32;
    (whole(width), whole(height))
}

pub fn points(px: i32) -> f64 {
    f64::from(px) / scale()
}

/// How many whole points there is room for.
pub fn whole_points((width, height): (i32, i32)) -> (i32, i32) {
    (points(width) as i32, points(height) as i32)
}

/// The pixels of a page that is to count so many points. The engine takes a part of a point
/// for a whole one, so a pixel more would be a point more.
pub fn of_page((width, height): (i32, i32)) -> (i32, i32) {
    let pixels = |points: i32| (f64::from(points) * scale()) as i32;
    (pixels(width), pixels(height))
}

/// Where a page begins on a layer that lies over it, in points as places on the page are.
pub fn corner_on(layer: &impl IsA<gtk::Widget>, view: &WebView) -> Option<(f64, f64)> {
    let (left, top) = view.translate_coordinates(layer, 0, 0)?;
    Some((points(left), points(top)))
}

/// A style sheet with everything in it as large as the desktop wants it.
pub fn styled(sheet: String) -> String {
    if scale() == 1.0 {
        return sheet;
    }
    enlarged(&sheet, scale())
}

fn enlarged(sheet: &str, scale: f64) -> String {
    let Some((lengths, rest)) = sheet.rsplit_once("px") else {
        return sheet.to_owned();
    };
    let larger: String = lengths
        .split("px")
        .map(|piece| larger(piece, scale))
        .collect();
    larger + rest
}

/// Enlarges the length at the end of this piece. Letters may have any size, and everything
/// else ends where a pixel does.
fn larger(piece: &str, scale: f64) -> String {
    let is_of_number = |sign: char| sign.is_ascii_digit() || matches!(sign, '.' | '-');
    let before = piece.trim_end_matches(is_of_number);
    let Ok(length) = piece[before.len()..].parse::<f64>() else {
        return format!("{piece}px");
    };
    let length = length * scale;
    if before.trim_end().ends_with("font-size:") {
        format!("{before}{length}px")
    } else {
        format!("{before}{}px", length.round())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_length_of_a_style_is_enlarged() {
        let sheet =
            "a { padding: 0 10px 5px; font-size: 13px; outline-offset: -2px; }\nb { margin: 1px }";
        let larger = "a { padding: 0 15px 8px; font-size: 19.5px; outline-offset: -3px; }\nb { margin: 2px }";
        assert_eq!(enlarged(sheet, 1.5), larger);
        assert_eq!(enlarged(sheet, 1.0), sheet);
    }

    #[test]
    fn the_style_of_the_window_can_be_enlarged() {
        let sheet = crate::shell::style_sheet(false);
        let larger = enlarged(&sheet, 1.25);
        assert_eq!(larger.matches("px").count(), sheet.matches("px").count());
        assert!(!larger.contains("NaN"));
    }
}
