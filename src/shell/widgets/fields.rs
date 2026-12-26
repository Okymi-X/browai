//! The pieces a panel of settings is made of. Each shows its own state and tells changes.

use crate::shell::size::px;
use crate::shell::widgets::{Icon, call, clear, icon_button, row, short_label};
use gtk::glib::Propagation;
use gtk::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

/// Characters per line of an explanation.
const HINT: i32 = 44;
/// The least width for the words beside a control.
const WORDS: i32 = 180;
const SPACE: i32 = 16;
/// Between a name and the control below it.
const SPACE_BELOW: i32 = 10;

/// Rows that belong together.
pub fn group() -> gtk::Box {
    let group = gtk::Box::new(gtk::Orientation::Vertical, 0);
    group.style_context().add_class("group");
    group
}

/// A row: what is set, why one would, and the control.
pub fn field(name: &str, hint: &str, control: &impl IsA<gtk::Widget>) -> gtk::Box {
    let words = gtk::Box::new(gtk::Orientation::Vertical, px(2));
    words.set_valign(gtk::Align::Center);
    words.set_size_request(px(WORDS), -1);
    let label = wrapping(name);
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
    let field = row(SPACE, "field");
    field.pack_start(&words, true, true, 0);
    field.pack_end(control, false, false, 0);
    field
}

/// A row whose control is too wide to stand beside its name.
pub fn below(name: &str, control: &impl IsA<gtk::Widget>) -> gtk::Box {
    let field = gtk::Box::new(gtk::Orientation::Vertical, px(SPACE_BELOW));
    field.style_context().add_class("field");
    field.style_context().add_class("below");
    field.add(&wrapping(name));
    field.add(control);
    field
}

pub fn explanation(text: &str) -> gtk::Label {
    let hint = wrapping(text);
    hint.style_context().add_class("hint");
    hint
}

fn wrapping(text: &str) -> gtk::Label {
    let label = short_label(text);
    label.set_ellipsize(gtk::pango::EllipsizeMode::None);
    label.set_line_wrap(true);
    label.set_max_width_chars(HINT);
    label
}

/// Controls in one line.
fn line_up(controls: &[impl IsA<gtk::Widget>], class: &str, space: i32) -> gtk::Grid {
    let line = gtk::Grid::new();
    line.style_context().add_class(class);
    line.set_column_spacing(px(space) as u32);
    line.set_row_spacing(px(space) as u32);
    for (place, control) in controls.iter().enumerate() {
        line.attach(control, place as i32, 0, 1, 1);
    }
    line
}

/// The controls of a line from left to right, also when it is folded.
pub fn in_order(line: &gtk::Grid) -> Vec<gtk::Widget> {
    let mut controls = line.children();
    controls.sort_by_key(|control| {
        (
            line.cell_top_attach(control),
            line.cell_left_attach(control),
        )
    });
    controls
}

/// Makes two lines of one that does not fit.
pub fn fold(line: &gtk::Grid, fits: impl Fn() -> bool) {
    let controls = in_order(line);
    let place = |per_line: usize| {
        for (index, control) in controls.iter().enumerate() {
            line.set_cell_left_attach(control, (index % per_line) as i32);
            line.set_cell_top_attach(control, (index / per_line) as i32);
        }
    };
    place(controls.len().max(1));
    if !fits() {
        place(controls.len().div_ceil(2));
    }
}

/// Arranges the rows of all groups for this width.
pub fn fit(holder: &gtk::Box, room: i32) {
    let children = |parent: gtk::Widget| {
        let parent = parent.downcast::<gtk::Box>().ok();
        parent.map(|parent| parent.children()).unwrap_or_default()
    };
    for field in holder.children().into_iter().flat_map(children) {
        let Ok(field) = field.downcast::<gtk::Box>() else {
            continue;
        };
        let Some(control) = field.children().pop() else {
            continue;
        };
        let fits = || field.preferred_width().0 <= room;
        if !field.style_context().has_class("below") {
            stack(&field, &control, fits);
        } else if let Some(line) = control.downcast_ref::<gtk::Grid>() {
            fold(line, fits);
        }
    }
}

/// Puts a control below its name when there is no room beside it.
fn stack(field: &gtk::Box, control: &gtk::Widget, fits: impl Fn() -> bool) {
    field.set_orientation(gtk::Orientation::Horizontal);
    field.set_spacing(px(SPACE));
    control.set_halign(gtk::Align::Fill);
    if !fits() {
        field.set_orientation(gtk::Orientation::Vertical);
        field.set_spacing(px(SPACE_BELOW));
        control.set_halign(gtk::Align::Start);
    }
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
pub fn choice(names: &[&str], chosen: usize, change: impl Fn(usize) + 'static) -> gtk::Grid {
    let mut buttons: Vec<gtk::RadioButton> = Vec::new();
    for (index, name) in names.iter().enumerate() {
        let button = gtk::RadioButton::with_label(name);
        button.join_group(buttons.first());
        button.set_mode(false);
        button.set_active(index == chosen);
        buttons.push(button);
    }
    let change = Rc::new(change);
    // Only now, or setting them up would already count as changes.
    for (index, button) in buttons.iter().enumerate() {
        let change = change.clone();
        button.connect_toggled(move |button| {
            if button.is_active() {
                change(index);
            }
        });
    }
    let line = line_up(&buttons, "choice", 0);
    line.connect_key_press_event(|line, event| match event.keyval().name().as_deref() {
        Some("Left" | "Up") => choose_beside(line, -1),
        Some("Right" | "Down") => choose_beside(line, 1),
        _ => Propagation::Proceed,
    });
    line
}

/// Arrow keys choose, from one end to the other and also over the fold of the line.
fn choose_beside(line: &gtk::Grid, by: isize) -> Propagation {
    let controls = in_order(line);
    let here = controls.iter().position(|control| control.has_focus());
    let next = here.and_then(|here| here.checked_add_signed(by));
    let next = next.and_then(|next| controls.get(next)?.downcast_ref::<gtk::RadioButton>());
    if let Some(button) = next {
        button.set_active(true);
        button.grab_focus();
    }
    Propagation::Stop
}

/// Several things that can each be on or off.
pub fn chips(names: &[(&str, bool)], change: impl Fn(usize, bool) + 'static) -> gtk::Grid {
    let (mut chips, change) = (Vec::new(), Rc::new(change));
    for (index, (name, is_on)) in names.iter().enumerate() {
        let (chip, change) = (gtk::CheckButton::with_label(name), change.clone());
        chip.set_active(*is_on);
        chip.connect_toggled(move |chip| change(index, chip.is_active()));
        chips.push(chip);
    }
    line_up(&chips, "chips", 6)
}

/// A value that goes up and down in steps. `at` names step number n, or says that there is none.
pub fn stepper(
    start: usize,
    at: impl Fn(usize) -> Option<String> + 'static,
    change: impl Fn(usize) + 'static,
) -> gtk::Box {
    let (stepper, now) = (row(0, "stepper"), Rc::new(Cell::new(start)));
    let value = gtk::Label::new(at(start).as_deref());
    let less = icon_button(Icon::Less, "Less");
    let more = icon_button(Icon::Plus, "More");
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

/// A button for what can only be switched on from here. Afterwards it says how things are.
pub fn done_once(name: &str, done: &str, is_done: bool, act: impl Fn() + 'static) -> gtk::Button {
    let button = gtk::Button::with_label(if is_done { done } else { name });
    button.style_context().add_class("plain");
    button.set_sensitive(!is_done);
    let done = done.to_owned();
    button.connect_clicked(move |button| {
        act();
        button.set_label(&done);
        button.set_sensitive(false);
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
    let button = icon_button(Icon::Close, name);
    call(&button, name);
    button
}
