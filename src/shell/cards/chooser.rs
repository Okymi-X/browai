//! The card to choose what pages are shown on: a width, or one of the devices.

use crate::browser::Browser;
use crate::engine::web;
use crate::format::devices::{Kind, Model};
use crate::shell::size::{points, px};
use crate::shell::widgets::fields::{choice, field, in_order, switch};
use crate::shell::widgets::{clear, color, filling_label, row, set_class, short_label};
use gtk::cairo::Context;
use gtk::glib::Propagation;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::f64::consts::{FRAC_PI_2, PI};
use std::rc::{Rc, Weak};

const WIDTH: i32 = 380;
/// The least that stays free beside it.
const MARGIN: i32 = 40;
/// The most its list takes, as a part of the window.
const LIST_PART: f64 = 0.55;
/// The height of a line, as in shell.css.
const LINE: i32 = 44;
/// Room for the outlines of a device.
const OUTLINES: (i32, i32) = (46, 34);
/// Between the two outlines of a foldable.
const APART: f64 = 4.0;
/// Widths worth looking at, and what they stand for.
const WIDTHS: [(i32, &str); 7] = [
    (360, "Small phone"),
    (390, "Phone"),
    (768, "Small tablet"),
    (820, "Tablet"),
    (1024, "Tablet on its side"),
    (1280, "Laptop"),
    (1440, "Desktop"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Widths,
    Devices(Kind),
}

const PARTS: [(Part, &str); 4] = [
    (Part::Widths, "Widths"),
    (Part::Devices(Kind::Phone), "Phones"),
    (Part::Devices(Kind::Foldable), "Foldables"),
    (Part::Devices(Kind::Tablet), "Tablets"),
];

/// What a line of the list stands for.
#[derive(Clone, Copy)]
enum Goal {
    Width(Option<i32>),
    Device(&'static Model),
}

pub struct Chooser {
    popover: gtk::Popover,
    parts: gtk::Box,
    scroller: gtk::ScrolledWindow,
    list: gtk::ListBox,
    foot: gtk::Box,
    goals: RefCell<Vec<Goal>>,
    browser: RefCell<Weak<Browser>>,
    /// The sidebar has slid out and must stay as long as this is open.
    holds: Cell<bool>,
}

impl Chooser {
    pub fn new() -> Rc<Self> {
        let list = gtk::ListBox::new();
        list.set_selection_mode(gtk::SelectionMode::Single);
        let scroller = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        scroller.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scroller.set_propagate_natural_height(true);
        scroller.add(&list);
        let chooser = Self {
            popover: gtk::Popover::new(None::<&gtk::Widget>),
            parts: gtk::Box::new(gtk::Orientation::Vertical, 0),
            scroller,
            list,
            foot: gtk::Box::new(gtk::Orientation::Vertical, 0),
            goals: RefCell::default(),
            browser: RefCell::default(),
            holds: Cell::default(),
        };
        let card = gtk::Box::new(gtk::Orientation::Vertical, px(6));
        card.pack_start(&chooser.scroller, true, true, 0);
        card.pack_start(&chooser.foot, false, false, 0);
        // The card grows upwards, so only here the groups stay under the pointer.
        card.pack_start(&chooser.parts, false, false, 0);
        card.show_all();
        chooser.popover.style_context().add_class("chooser");
        chooser.popover.add(&card);
        web::lie_over_pages(&chooser.popover);
        Rc::new(chooser)
    }

    pub fn connect(self: &Rc<Self>, browser: &Weak<Browser>) {
        self.browser.replace(browser.clone());
        let chooser = Rc::downgrade(self);
        self.list.connect_row_activated(move |_, row| {
            if let Some(chooser) = chooser.upgrade() {
                chooser.go(row.index());
            }
        });
        let chooser = Rc::downgrade(self);
        self.popover.connect_key_press_event(move |_, event| {
            let key = event.keyval().name();
            let chooser = chooser.upgrade();
            match (key.as_deref(), chooser) {
                (Some("Left"), Some(chooser)) => chooser.step(-1),
                (Some("Right"), Some(chooser)) => chooser.step(1),
                (Some("Tab" | "ISO_Left_Tab"), Some(chooser)) => chooser.leave_part(),
                _ => return Propagation::Proceed,
            }
            Propagation::Stop
        });
        let chooser = Rc::downgrade(self);
        self.popover.connect_closed(move |_| {
            let Some(chooser) = chooser.upgrade() else {
                return;
            };
            if let Some(browser) = chooser.browser.borrow().upgrade()
                && chooser.holds.take()
            {
                browser.shell.drawer.release();
            }
        });
    }

    /// Opens beside a button of the sidebar or above one of the developer bar.
    pub fn open(self: &Rc<Self>, browser: &Browser, at: &gtk::Button, in_sidebar: bool) {
        let kind = browser.format().kind();
        let start = kind.map_or(Part::Widths, Part::Devices);
        clear(&self.parts);
        let chosen = PARTS.iter().position(|(part, _)| *part == start);
        let chooser = Rc::downgrade(self);
        let parts = choice(
            &PARTS.map(|(_, name)| name),
            chosen.unwrap_or_default(),
            move |index| {
                if let Some(chooser) = chooser.upgrade() {
                    chooser.show(PARTS[index].0);
                    chooser.reach_chosen();
                }
            },
        );
        parts.set_column_homogeneous(true);
        self.parts.add(&parts);
        self.parts.show_all();
        self.show(start);

        let (width, height) = browser.shell.window_size();
        // The last line is cut in half, which shows that there are more.
        let lines = (f64::from(height) * LIST_PART) as i32 / px(LINE);
        self.scroller
            .set_max_content_height(lines * px(LINE) + px(LINE) / 2);
        self.scroller
            .set_size_request(px(WIDTH).min(width - px(MARGIN)), -1);
        self.popover.set_relative_to(Some(at));
        self.popover.set_position(if in_sidebar {
            gtk::PositionType::Right
        } else {
            gtk::PositionType::Top
        });
        if in_sidebar && !self.holds.replace(true) {
            browser.shell.drawer.hold();
        }
        self.popover.popup();
        self.reach_chosen();
    }

    pub fn close(&self) {
        self.popover.popdown();
    }

    /// The keyboard starts at what is chosen now.
    fn reach_chosen(&self) {
        let row = self.list.selected_row();
        if let Some(row) = row.or_else(|| self.list.row_at_index(0)) {
            row.grab_focus();
        }
    }

    /// Goes to the group beside the one that is shown.
    fn step(&self, by: isize) {
        let buttons = self.part_buttons();
        let shown = buttons.iter().position(gtk::RadioButton::is_active);
        let next = shown.and_then(|shown| shown.checked_add_signed(by));
        if let Some(button) = next.and_then(|next| buttons.get(next)) {
            button.set_active(true);
        }
    }

    fn part_buttons(&self) -> Vec<gtk::RadioButton> {
        let line = self.parts.children().into_iter().next();
        let line = line.and_then(|line| line.downcast::<gtk::Grid>().ok());
        let buttons = line.map(|line| in_order(&line)).unwrap_or_default();
        let buttons = buttons.into_iter().map(|button| button.downcast());
        buttons.filter_map(Result::ok).collect()
    }

    /// From the list to the switch below it, if there is one, and back.
    fn leave_part(&self) {
        let is_below = self.foot.focus_child().is_some();
        if is_below || !self.foot.child_focus(gtk::DirectionType::TabForward) {
            self.foot.set_focus_child(None::<&gtk::Widget>);
            self.reach_chosen();
        }
    }

    fn show(self: &Rc<Self>, part: Part) {
        let Some(browser) = self.browser.borrow().upgrade() else {
            return;
        };
        clear(&self.list);
        clear(&self.foot);
        let goals: Vec<Goal> = match part {
            Part::Widths => std::iter::once(None)
                .chain(WIDTHS.map(|(width, _)| Some(width)))
                .map(Goal::Width)
                .collect(),
            Part::Devices(kind) => kind.models().map(Goal::Device).collect(),
        };
        for goal in &goals {
            let (line, is_chosen) = match goal {
                Goal::Width(width) => (
                    width_line(&browser, *width),
                    browser.chosen_width() == *width,
                ),
                Goal::Device(model) => {
                    let device = browser.format().device;
                    let is_chosen = device.is_some_and(|device| device.model == *model);
                    (device_line(model), is_chosen)
                }
            };
            self.list.add(&line);
            if is_chosen {
                let row = self
                    .list
                    .row_at_index(self.list.children().len() as i32 - 1);
                self.list.select_row(row.as_ref());
            }
        }
        self.list.show_all();
        self.goals.replace(goals);
        if part != Part::Widths {
            self.offer_whole(&browser);
        }
        self.scroller.vadjustment().set_value(0.0);
    }

    fn offer_whole(&self, browser: &Browser) {
        let owner = browser.weak();
        let whole = switch(!browser.cuts_devices(), move |is_whole| {
            if let Some(browser) = owner.upgrade() {
                browser.cut_devices(!is_whole);
            }
        });
        self.foot.add(&field(
            "Show the whole screen",
            "Smaller where the window is too low",
            &whole,
        ));
        self.foot.show_all();
    }

    fn go(&self, index: i32) {
        let goal = usize::try_from(index)
            .ok()
            .and_then(|index| self.goals.borrow().get(index).copied());
        let Some((goal, browser)) = goal.zip(self.browser.borrow().upgrade()) else {
            return;
        };
        self.close();
        match goal {
            Goal::Width(width) => browser.set_width(width),
            Goal::Device(model) => browser.pick_device(model.device()),
        }
        browser.shell.focus_page(&browser);
    }
}

fn width_line(browser: &Browser, width: Option<i32>) -> gtk::Box {
    let name = WIDTHS.iter().find(|(known, _)| Some(*known) == width);
    let usual = match browser.format().device {
        Some(device) => device.name,
        None => "As wide as the window",
    };
    let shown = width.unwrap_or_else(|| browser.natural_width());
    line(name.map_or(usual, |(_, name)| name), &shown.to_string())
}

fn device_line(model: &'static Model) -> gtk::Box {
    let words = gtk::Box::new(gtk::Orientation::Vertical, 0);
    words.set_valign(gtk::Align::Center);
    words.add(&short_label(model.name));
    let mut hints = Vec::new();
    if let Some(inside) = &model.inside {
        hints.push(format!("Unfolded {}", size(inside.usual)));
    }
    if !model.same.is_empty() {
        hints.push(format!("Also {}", model.others()));
    }
    if !hints.is_empty() {
        let hint = filling_label(&hints.join(". "));
        hint.style_context().add_class("hint");
        words.add(&hint);
    }
    let line = row(12, "option");
    line.pack_start(&outlines(model), false, false, 0);
    line.pack_start(&words, true, true, 0);
    line.pack_end(&number(&size(model.screen.usual)), false, false, 0);
    line
}

fn line(name: &str, about: &str) -> gtk::Box {
    let line = row(12, "option");
    line.pack_start(&filling_label(name), true, true, 0);
    line.pack_end(&number(about), false, false, 0);
    line
}

fn number(text: &str) -> gtk::Label {
    let number = short_label(text);
    set_class(&number, "quiet", true);
    number
}

pub fn size((width, height): (i32, i32)) -> String {
    format!("{width} x {height}")
}

/// A device in outline, a foldable closed and open. All of a list have the same scale.
fn outlines(model: &'static Model) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_size_request(px(OUTLINES.0), px(OUTLINES.1));
    area.connect_draw(move |area, context| {
        // A device without its picture still has its name.
        let _ = draw_outlines(area, context, model);
        Propagation::Proceed
    });
    area
}

fn draw_outlines(
    area: &gtk::DrawingArea,
    context: &Context,
    model: &Model,
) -> Result<(), gtk::cairo::Error> {
    let whole = |model: &Model| {
        let (width, height) = model.screen.usual;
        let inside = model.inside.as_ref().map_or(0, |inside| inside.usual.0);
        (width + inside, height)
    };
    let (widest, highest) = model.kind.models().map(whole).fold((1, 1), |most, size| {
        (most.0.max(size.0), most.1.max(size.1))
    });
    let room = (f64::from(OUTLINES.0 - 2) - APART, f64::from(OUTLINES.1 - 2));
    let scale = (room.0 / f64::from(widest)).min(room.1 / f64::from(highest));
    let screens = std::iter::once(&model.screen).chain(&model.inside);
    let sizes: Vec<_> = screens
        .map(|screen| {
            let (width, height) = screen.usual;
            let side = |side: i32| (f64::from(side) * scale).round();
            (side(width), side(height))
        })
        .collect();
    let gaps = APART * (sizes.len() - 1) as f64;
    let all: f64 = sizes.iter().map(|(width, _)| width).sum::<f64>() + gaps;
    let ink = color(area, "ink");
    context.scale(web::scale(), web::scale());
    context.set_source_rgba(ink.red(), ink.green(), ink.blue(), 0.75);
    context.set_line_width(1.5);
    let mut x = ((f64::from(OUTLINES.0) - all) / 2.0).round();
    for (width, height) in sizes {
        let y = ((points(area.allocated_height()) - height) / 2.0).round();
        rounded(context, (x, y), (width, height), 2.5);
        context.stroke()?;
        x += width + APART;
    }
    Ok(())
}

fn rounded(context: &Context, (x, y): (f64, f64), (width, height): (f64, f64), radius: f64) {
    let (right, bottom) = (x + width - radius, y + height - radius);
    let (left, top) = (x + radius, y + radius);
    context.new_sub_path();
    context.arc(right, top, radius, -FRAC_PI_2, 0.0);
    context.arc(right, bottom, radius, 0.0, FRAC_PI_2);
    context.arc(left, bottom, radius, FRAC_PI_2, PI);
    context.arc(left, top, radius, PI, 3.0 * FRAC_PI_2);
    context.close_path();
}
