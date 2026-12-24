//! Small pieces the parts of the window share.

use gtk::cairo::{Context, Format, ImageSurface, Surface};
use gtk::gdk::RGBA;
use gtk::prelude::*;

pub fn icon_button(icon: &str, name: &str) -> gtk::Button {
    let button = gtk::Button::from_icon_name(Some(icon), gtk::IconSize::Button);
    call(&button, name);
    button
}

pub fn icon(name: &str) -> gtk::Image {
    gtk::Image::from_icon_name(Some(name), gtk::IconSize::Button)
}

/// Gives a control without words a name, for the tooltip and for screen readers.
pub fn call(widget: &impl IsA<gtk::Widget>, name: &str) {
    widget.set_tooltip_text(Some(name));
    if let Some(accessible) = widget.accessible() {
        gtk::atk::prelude::AtkObjectExt::set_name(&accessible, name);
    }
}

pub fn set_class(widget: &impl IsA<gtk::Widget>, class: &str, on: bool) {
    let style = widget.style_context();
    if on {
        style.add_class(class);
    } else {
        style.remove_class(class);
    }
}

/// One of the colours defined for the window.
pub fn color(widget: &impl IsA<gtk::Widget>, name: &str) -> RGBA {
    let color = widget.style_context().lookup_color(name);
    color.unwrap_or(RGBA::WHITE)
}

pub fn row(space: i32, class: &str) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, space);
    row.style_context().add_class(class);
    row
}

pub fn short_label(text: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    label.set_xalign(0.0);
    label
}

/// A label that takes the room it is given and never asks for more.
pub fn filling_label(text: &str) -> gtk::Label {
    let label = short_label(text);
    label.set_max_width_chars(1);
    label
}

pub fn clear(holder: &impl IsA<gtk::Container>) {
    for child in holder.children() {
        holder.remove(&child);
    }
}

/// The icon of a site, or the first letter of its name when it has none.
pub fn site_icon(icon: Option<&Surface>, name: &str, size: i32) -> gtk::Widget {
    if let Some(image) = icon.and_then(|icon| scaled(icon, size)) {
        return gtk::Image::from_surface(Some(&image)).upcast();
    }
    let letter = name.chars().find(|c| c.is_alphanumeric());
    let label = gtk::Label::new(Some(&letter.unwrap_or('+').to_uppercase().to_string()));
    label.style_context().add_class("letter");
    label.set_size_request(size, size);
    label.set_halign(gtk::Align::Center);
    label.set_valign(gtk::Align::Center);
    label.upcast()
}

fn scaled(icon: &Surface, size: i32) -> Option<ImageSurface> {
    let icon = ImageSurface::try_from(icon.clone()).ok()?;
    let longest = icon.width().max(icon.height());
    if longest < 1 {
        return None;
    }
    let scale = f64::from(size) / f64::from(longest);
    let small = ImageSurface::create(Format::ARgb32, size, size).ok()?;
    let context = Context::new(&small).ok()?;
    context.scale(scale, scale);
    context.set_source_surface(&icon, 0.0, 0.0).ok()?;
    context.paint().ok()?;
    drop(context);
    Some(small)
}

/// The part of an address that says where one is.
pub fn host(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    host.strip_prefix("www.").unwrap_or(host)
}

#[cfg(test)]
mod tests {
    use super::host;

    #[test]
    fn hosts_are_shown_short() {
        assert_eq!(host("https://www.a.test/b?c"), "a.test");
        assert_eq!(host("http://127.0.0.1:80/"), "127.0.0.1:80");
        assert_eq!(host(""), "");
    }
}
