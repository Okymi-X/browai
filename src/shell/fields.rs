//! The pieces a panel of settings is made of. Each shows its own state and tells changes.

use super::widgets::{call, clear, icon_button, row, short_label};
use gtk::glib::Propagation;
use gtk::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

/// Characters per line of an explanation.
const HINT: i32 = 44;

/// Rows that belong together.
pub fn group() -> gtk::Box {
    let group = gtk::Box::new(gtk::Orientation::Vertical, 0);
    group.style_context().add_class("group");
    group
}

/// A row: what is set, why one would, and the control.
pub fn field(name: &str, hint: &str, control: &impl IsA<gtk::Widget>) -> gtk::Box {
    let words = gtk::Box::new(gtk::Orientation::Vertical, 2);
    words.set_valign(gtk::Align::Center);
    let label = short_label(name);
    words.add(&label);
    if !hint.is_empty() {
        words.add(&explanation(hint));
    }
    label.set_mnemonic_widget(Some(control));
    if let Some(accessible) = control.accessible() {
        gtk::atk::prelude::AtkObjectExt::set_name(&accessible, name);
        gtk::atk::prelude::AtkObjectExt::set_description(&accessible, hint);
    }
    control.set_valign(gtk::Align::Center);
    let field = row(16, "field");
    field.pack_start(&words, true, true, 0);
    field.pack_end(control, false, false, 0);
    field
}

/// A row whose control is too wide to stand beside its name.
pub fn below(name: &str, control: &impl IsA<gtk::Widget>) -> gtk::Box {
    let field = gtk::Box::new(gtk::Orientation::Vertical, 10);
    field.style_context().add_class("field");
    field.add(&short_label(name));
    field.add(control);
    field
}

pub fn explanation(text: &str) -> gtk::Label {
    let hint = short_label(text);
    hint.style_context().add_class("hint");
    hint.set_ellipsize(gtk::pango::EllipsizeMode::None);
    hint.set_line_wrap(true);
    hint.set_max_width_chars(HINT);
    hint
}

pub fn switch(is_on: bool, change: impl Fn(bool) + 'static) -> gtk::Switch {
    let switch = gtk::Switch::new();
    switch.set_active(is_on);
    switch.connect_state_set(move |_, is_on| {
        change(is_on);
        Propagation::Proceed
    });
    switch
}

/// A few exclusive choices next to each other.
pub fn choice(names: &[&str], chosen: usize, change: impl Fn(usize) + 'static) -> gtk::Box {
    let (choice, change) = (row(0, "choice"), Rc::new(change));
    let mut first: Option<gtk::RadioButton> = None;
    for (index, name) in names.iter().enumerate() {
        let button = gtk::RadioButton::with_label(name);
        button.join_group(first.as_ref());
        button.set_mode(false);
        button.set_active(index == chosen);
        choice.add(&button);
        first.get_or_insert(button);
    }
    // Only now, or setting them up would already count as changes.
    for (index, button) in choice.children().iter().enumerate() {
        let (Some(button), change) = (button.downcast_ref::<gtk::RadioButton>(), change.clone())
        else {
            continue;
        };
        button.connect_toggled(move |button| {
            if button.is_active() {
                change(index);
            }
        });
    }
    choice
}

/// Several things that can each be on or off.
pub fn chips(names: &[(&str, bool)], change: impl Fn(usize, bool) + 'static) -> gtk::Box {
    let (chips, change) = (row(6, "chips"), Rc::new(change));
    for (index, (name, is_on)) in names.iter().enumerate() {
        let (chip, change) = (gtk::CheckButton::with_label(name), change.clone());
        chip.set_active(*is_on);
        chip.connect_toggled(move |chip| change(index, chip.is_active()));
        chips.add(&chip);
    }
    chips
}

/// A value that goes up and down in steps. `at` names step number n, or says that there is none.
pub fn stepper(
    start: usize,
    at: impl Fn(usize) -> Option<String> + 'static,
    change: impl Fn(usize) + 'static,
) -> gtk::Box {
    let (stepper, now) = (row(0, "stepper"), Rc::new(Cell::new(start)));
    let value = gtk::Label::new(at(start).as_deref());
    let less = icon_button("list-remove-symbolic", "Less");
    let more = icon_button("list-add-symbolic", "More");
    stepper.add(&less);
    stepper.add(&value);
    stepper.add(&more);
    let show = {
        let (less, more, value) = (less.downgrade(), more.downgrade(), value.downgrade());
        move |step: usize| {
            let (Some(less), Some(more), Some(value)) =
                (less.upgrade(), more.upgrade(), value.upgrade())
            else {
                return;
            };
            value.set_text(&at(step).unwrap_or_default());
            less.set_sensitive(step > 0);
            more.set_sensitive(at(step + 1).is_some());
        }
    };
    show(start);
    let step = Rc::new(move |by: isize| {
        let step = now.get().saturating_add_signed(by);
        now.set(step);
        show(step);
        change(step);
    });
    let down = step.clone();
    less.connect_clicked(move |_| down(-1));
    more.connect_clicked(move |_| step(1));
    stepper
}

/// A button for something that cannot be undone: the first click asks, the second does it.
pub fn careful(name: &str, ask: &str, done: &str, act: impl Fn() + 'static) -> gtk::Button {
    let button = gtk::Button::with_label(name);
    button.style_context().add_class("plain");
    let (name, ask, done) = (name.to_owned(), ask.to_owned(), done.to_owned());
    let is_asking = Rc::new(Cell::new(false));
    let asking = is_asking.clone();
    button.connect_clicked(move |button| {
        if asking.replace(!asking.get()) {
            act();
            button.set_label(&done);
        } else {
            button.set_label(&ask);
        }
    });
    button.connect_focus_out_event(move |button, _| {
        is_asking.set(false);
        button.set_label(&name);
        Propagation::Proceed
    });
    button
}

/// Replaces what a holder shows.
pub fn fill(holder: &gtk::Box, parts: &[&gtk::Widget]) {
    clear(holder);
    for part in parts {
        holder.pack_start(*part, false, false, 0);
    }
    holder.show_all();
}

pub fn close_button(name: &str) -> gtk::Button {
    let button = icon_button("window-close-symbolic", name);
    call(&button, name);
    button
}
