//! What the AI asks the person to do, set as a message to read and not as a status line:
//! first what to do, then the rest, in lines of a comfortable length.

use super::widgets::short_label;
use gtk::pango::{AttrFloat, AttrList, EllipsizeMode, WrapMode};
use gtk::prelude::*;

/// Characters per line. Longer lines are hard to follow, also when there is room.
const MEASURE: i32 = 68;
const LINE_HEIGHT: f64 = 1.3;
/// A first sentence longer than this is no headline.
const LEAD: usize = 160;

pub struct Request {
    pub widget: gtk::Box,
    lead: gtk::Label,
    rest: gtk::Label,
}

impl Request {
    pub fn new() -> Self {
        let request = Self {
            widget: gtk::Box::new(gtk::Orientation::Vertical, 6),
            lead: paragraph("lead"),
            rest: paragraph("rest"),
        };
        request.widget.style_context().add_class("request");
        request.widget.set_no_show_all(true);
        request.widget.add(&request.lead);
        request.widget.add(&request.rest);
        request
    }

    pub fn show(&self, text: &str) {
        let (lead, rest) = parts(text);
        self.lead.set_text(lead);
        self.rest.set_text(rest);
        self.lead.set_visible(!lead.is_empty());
        self.rest.set_visible(!rest.is_empty());
        self.widget.set_visible(!lead.is_empty());
    }
}

fn paragraph(class: &str) -> gtk::Label {
    let label = short_label("");
    label.style_context().add_class(class);
    label.set_ellipsize(EllipsizeMode::None);
    label.set_line_wrap(true);
    label.set_line_wrap_mode(WrapMode::WordChar);
    label.set_max_width_chars(MEASURE);
    label.set_halign(gtk::Align::Start);
    // An address or a code to copy is often part of a request.
    label.set_selectable(true);
    label.set_can_focus(false);
    let spacing = AttrList::new();
    spacing.insert(AttrFloat::new_line_height(LINE_HEIGHT));
    label.set_attributes(Some(&spacing));
    label
}

/// The first sentence or line, which says what to do, and everything after it.
fn parts(text: &str) -> (&str, &str) {
    let text = text.trim();
    let line = text.find('\n').unwrap_or(text.len());
    let end = sentence_end(&text[..line]).unwrap_or(line);
    if text[..end].chars().count() > LEAD {
        return (text, "");
    }
    (text[..end].trim_end(), text[end..].trim_start())
}

/// Where the first sentence ends, if another one follows. A point inside a sentence, as
/// in "e.g.", is not followed by a capital letter.
fn sentence_end(line: &str) -> Option<usize> {
    line.match_indices(['.', '!', '?']).find_map(|(at, mark)| {
        let end = at + mark.len();
        let next = line[end..].strip_prefix(' ')?.chars().next()?;
        next.is_uppercase().then_some(end)
    })
}

#[cfg(test)]
mod tests {
    use super::parts;

    #[test]
    fn what_to_do_comes_first() {
        assert_eq!(
            parts("Please sign in. The site sends a code."),
            ("Please sign in.", "The site sends a code.")
        );
        assert_eq!(
            parts("Pick a size, e.g. 42, and go on."),
            ("Pick a size, e.g. 42, and go on.", "")
        );
        assert_eq!(
            parts("Please do this:\n1. Sign in\n2. Open the orders"),
            ("Please do this:", "1. Sign in\n2. Open the orders")
        );
        assert_eq!(parts("  "), ("", ""));
        let long = "word ".repeat(60) + "end. Next one.";
        assert_eq!(parts(&long), (long.as_str(), ""));
    }
}
