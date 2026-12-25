//! The name of the space in front: a button that opens its menu, and in the same place a
//! field while the person names a space.

use crate::browser::Browser;
use crate::shell::widgets::{filling_label, hinted};
use gtk::glib::Propagation;
use gtk::prelude::*;
use std::cell::Cell;
use std::rc::{Rc, Weak};

pub struct SpaceName {
    pub widget: gtk::Box,
    pub button: gtk::Button,
    label: gtk::Label,
    entry: gtk::Entry,
    field: gtk::Overlay,
    /// What the field is for while it is open.
    goal: Cell<Option<Goal>>,
}

#[derive(Clone, Copy)]
pub enum Goal {
    New,
    Rename(u32),
}

impl SpaceName {
    pub fn new() -> Rc<Self> {
        let entry = gtk::Entry::new();
        let name = Rc::new(Self {
            widget: gtk::Box::new(gtk::Orientation::Vertical, 0),
            button: gtk::Button::new(),
            label: filling_label(""),
            field: hinted(&entry, "Name of the space"),
            entry,
            goal: Cell::default(),
        });
        name.button.add(&name.label);
        name.button.style_context().add_class("space");
        name.field.style_context().add_class("naming");
        name.widget.add(&name.button);
        name.widget.add(&name.field);
        name.widget.show_all();
        name.field.hide();
        name.field.set_no_show_all(true);
        name
    }

    pub fn connect(self: &Rc<Self>, browser: &Weak<Browser>) {
        let end = {
            let (name, owner) = (Rc::downgrade(self), browser.clone());
            move |is_meant: bool| {
                if let Some((name, browser)) = name.upgrade().zip(owner.upgrade()) {
                    name.end(&browser, is_meant);
                }
            }
        };
        let done = end.clone();
        self.entry.connect_activate(move |_| done(true));
        let cancel = end.clone();
        self.entry.connect_key_press_event(move |_, event| {
            if event.keyval().name().as_deref() != Some("Escape") {
                return Propagation::Proceed;
            }
            cancel(false);
            Propagation::Stop
        });
        let name = Rc::downgrade(self);
        self.entry.connect_focus_out_event(move |_, _| {
            // A new name counts, as it does in a list of files. A new space would take the
            // person away from what they have just clicked.
            let goal = name.upgrade().and_then(|name| name.goal.get());
            end(matches!(goal, Some(Goal::Rename(_))));
            Propagation::Proceed
        });
    }

    pub fn show(&self, name: &str) {
        self.label.set_text(name);
    }

    pub fn is_open(&self) -> bool {
        self.goal.get().is_some()
    }

    /// Puts the field in the place of the name.
    pub fn ask(&self, browser: &Browser, goal: Goal) {
        browser.shell.drawer.hold();
        self.goal.set(Some(goal));
        let old = match goal {
            Goal::New => "".into(),
            Goal::Rename(_) => self.label.text(),
        };
        self.entry.set_text(&old);
        self.button.hide();
        self.field.show();
        self.entry.grab_focus();
    }

    /// Takes the field away again, which also happens when the AI takes over.
    pub fn end(&self, browser: &Browser, is_meant: bool) {
        // Hiding the field takes the keyboard from it, which would end it a second time.
        let Some(goal) = self.goal.take() else {
            return;
        };
        let had_keyboard = self.entry.has_focus();
        self.field.hide();
        self.button.show();
        if had_keyboard {
            browser.shell.focus_page(browser);
        }
        browser.shell.drawer.release();
        let name = self.entry.text();
        if is_meant && !name.trim().is_empty() {
            browser.tell(match goal {
                Goal::New => browser.open_space(&name),
                Goal::Rename(space) => browser.rename_space(space, &name),
            });
        }
    }
}
