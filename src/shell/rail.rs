//! The bar over the page: who is driving, what the AI is doing and did, and the way to
//! change places.

use super::brand;
use super::request::Request;
use super::widgets::{call, clear, color, no_help_after_click, row, set_class, short_label};
use crate::activity::{Step, sentence};
use crate::browser::Browser;
use gtk::cairo::{self, LineCap};
use gtk::glib::{self, ControlFlow, Propagation};
use gtk::pango::WrapMode;
use gtk::prelude::*;
use std::cell::Cell;
use std::f64::consts::TAU;
use std::rc::{Rc, Weak};
use std::time::Duration;

const FACE: i32 = 20;
/// The disc behind the face, and the room around it for the ring.
const DISC: i32 = 28;
const RING: i32 = 36;

/// One turn of the ring, in microseconds.
const TURN: f64 = 1_100_000.0;
const REMINDER: Duration = Duration::from_millis(2600);
/// The lines of a step that are shown before it is cut.
const STEP_LINES: i32 = 3;
/// The list of steps; in a narrow window it leaves this much free.
const LIST: (i32, i32) = (420, 340);
const BESIDE_LIST: i32 = 36;

pub struct Rail {
    pub widget: gtk::Box,
    /// The line that is always there; a request of the AI goes below it.
    row: gtk::Box,
    request: Request,
    /// Under the first line, unless a request is shown.
    now: gtk::Box,
    face: Face,
    who: gtk::Label,
    what: gtk::Label,
    pause: gtk::Label,
    steps: Steps,
    switch: gtk::Button,
    switch_text: gtk::Label,
    switch_key: gtk::Label,
    /// Answer a question the AI left open when the person took over.
    yes: gtk::Button,
    no: gtk::Button,
    /// Counts the reminders, so that the timer of an old one leaves a new one alone.
    reminder: Cell<u64>,
    is_reminding: Cell<bool>,
    is_counting: Cell<bool>,
}

/// What the bar says in one situation.
#[derive(Default)]
struct Words {
    who: &'static str,
    what: String,
    pause: String,
    /// Something to read in peace, below the line, instead of `what`.
    request: String,
}

impl Rail {
    pub fn new() -> Rc<Self> {
        let rail = Rc::new(Self {
            widget: gtk::Box::new(gtk::Orientation::Vertical, 0),
            row: row(10, "line"),
            request: Request::new(),
            now: row(8, "now"),
            face: Face::new(),
            who: short_label(""),
            what: short_label(""),
            pause: gtk::Label::new(None),
            steps: Steps::new(),
            switch: gtk::Button::new(),
            switch_text: gtk::Label::new(None),
            switch_key: gtk::Label::new(Some("Esc")),
            yes: gtk::Button::with_label("OK"),
            no: gtk::Button::with_label("Cancel"),
            reminder: Cell::default(),
            is_reminding: Cell::default(),
            is_counting: Cell::default(),
        });
        rail.lay_out();
        rail
    }

    fn lay_out(&self) {
        self.who.style_context().add_class("who");
        self.pause.style_context().add_class("quiet");
        self.now.pack_start(&self.what, false, true, 0);
        self.now.pack_start(&self.pause, false, false, 0);
        let words = gtk::Box::new(gtk::Orientation::Vertical, 0);
        words.set_valign(gtk::Align::Center);
        words.pack_start(&self.who, false, false, 0);
        words.pack_start(&self.now, false, false, 0);

        let labels = row(8, "labels");
        labels.set_halign(gtk::Align::Center);
        labels.add(&self.switch_text);
        labels.add(&self.switch_key);
        self.switch_key.style_context().add_class("key");
        self.switch_key.set_valign(gtk::Align::Center);
        self.switch_key.set_no_show_all(true);
        self.switch.add(&labels);
        self.switch.style_context().add_class("switch");

        self.row.pack_start(&self.face.widget, false, false, 0);
        self.row.pack_start(&words, true, true, 0);
        self.row.pack_end(&self.switch, false, false, 0);
        self.row.pack_end(&self.steps.button, false, false, 0);
        for answer in [&self.yes, &self.no] {
            answer.style_context().add_class("answer");
            answer.set_no_show_all(true);
            self.row.pack_end(answer, false, false, 0);
        }
        for button in [&self.switch, &self.yes, &self.no] {
            button.set_valign(gtk::Align::Center);
        }
        self.steps.button.set_valign(gtk::Align::Center);
        self.widget.style_context().add_class("rail");
        self.widget.pack_start(&self.row, false, false, 0);
        self.widget
            .pack_start(&self.request.widget, false, false, 0);
    }

    pub fn connect(&self, browser: &Weak<Browser>) {
        for (button, accept) in [(&self.yes, true), (&self.no, false)] {
            let owner = browser.clone();
            button.connect_clicked(move |_| {
                if let Some(browser) = owner.upgrade() {
                    browser.answer_for_person(accept);
                }
            });
        }
        let owner = browser.clone();
        self.switch.connect_clicked(move |_| {
            if let Some(browser) = owner.upgrade() {
                browser.hand_over(!browser.person_in_control(), "");
            }
        });
    }

    pub fn update(&self, browser: &Browser) {
        let (person, ai) = (browser.person_in_control(), browser.has_ai());
        let words = self.words(browser);
        self.widget.set_visible(ai || !words.what.is_empty());
        self.face.widget.set_visible(ai);
        let asks = !words.request.is_empty();
        self.face.show(person && !asks);
        self.face
            .turn(ai && !person && browser.activity.is_working());
        self.who.set_visible(ai);
        self.who.set_text(words.who);
        self.say(&words);
        self.steps.update(browser);

        let question = browser.current().and_then(|page| page.prompt());
        let question = question.filter(|_| person);
        let takes_yes = question.as_ref().is_some_and(|q| q.takes_plain_yes());
        self.yes.set_visible(takes_yes);
        self.no.set_visible(question.is_some());

        self.switch.set_visible(ai);
        self.switch_key.set_visible(!person);
        self.switch_text.set_text(if person {
            "Give back to AI"
        } else {
            "Take over"
        });
        set_class(&self.widget, "asks", asks);
        self.now.set_visible(!asks);
        self.request.show(&words.request);
        set_class(&self.switch, "wanted", self.is_reminding.get() && !person);
        self.count(browser);
    }

    fn words(&self, browser: &Browser) -> Words {
        let status = browser.status();
        if !browser.has_ai() {
            return Words {
                what: status,
                ..Words::default()
            };
        }
        if !browser.person_in_control() {
            let (what, pause) = if self.is_reminding.get() {
                let hint = "Take over first to use the page yourself";
                (hint.into(), String::new())
            } else if status.is_empty() || browser.activity.is_working() {
                (browser.activity.now(), browser.activity.pause())
            } else {
                (status, String::new())
            };
            return Words {
                who: "AI is driving",
                what,
                pause,
                ..Words::default()
            };
        }
        if let Some(prompt) = browser.current().and_then(|page| page.prompt()) {
            return Words {
                who: "The page is still asking",
                what: sentence(&prompt.question()),
                ..Words::default()
            };
        }
        let request = browser.request();
        if !request.is_empty() {
            return Words {
                who: "The AI needs you",
                request,
                ..Words::default()
            };
        }
        Words {
            who: "You are driving",
            what: if status.is_empty() {
                "The AI waits until you give control back".into()
            } else {
                status
            },
            ..Words::default()
        }
    }

    fn say(&self, words: &Words) {
        self.what.set_text(&words.what);

        self.pause.set_text(&words.pause);
        self.pause.set_visible(!words.pause.is_empty());
    }

    /// Whether the list of steps is open.
    pub fn is_open(&self) -> bool {
        self.steps.button.is_active()
    }

    /// The person used the page while the AI has it, which does nothing: says why.
    pub fn remind(&self, browser: &Browser) {
        let turn = self.reminder.get() + 1;
        self.reminder.set(turn);
        self.is_reminding.set(true);
        browser.refresh();
        let owner = browser.weak();
        glib::timeout_add_local_once(REMINDER, move || {
            let Some(browser) = owner.upgrade() else {
                return;
            };
            let rail = &browser.shell.rail;
            if rail.reminder.get() == turn {
                rail.is_reminding.set(false);
                browser.refresh();
            }
        });
    }

    /// Keeps the length of a pause up to date while somebody can see it.
    fn count(&self, browser: &Browser) {
        let is_pausing = |rail: &Self, browser: &Browser| {
            rail.widget.is_mapped()
                && !browser.person_in_control()
                && !browser.activity.is_working()
        };
        if !is_pausing(self, browser) || self.is_counting.replace(true) {
            return;
        }
        let owner = browser.weak();
        glib::timeout_add_seconds_local(1, move || {
            let Some(browser) = owner.upgrade() else {
                return ControlFlow::Break;
            };
            let rail = &browser.shell.rail;
            if is_pausing(rail, &browser) {
                rail.say(&rail.words(&browser));
                return ControlFlow::Continue;
            }
            rail.is_counting.set(false);
            ControlFlow::Break
        });
    }
}

/// The face of who is driving. A ring turns around it while the browser carries out a step.
struct Face {
    widget: gtk::Overlay,
    faces: gtk::Stack,
    ring: gtk::DrawingArea,
    is_turning: Rc<Cell<bool>>,
}

impl Face {
    fn new() -> Self {
        let face = Self {
            widget: gtk::Overlay::new(),
            faces: gtk::Stack::new(),
            ring: gtk::DrawingArea::new(),
            is_turning: Rc::default(),
        };
        let person =
            gtk::Image::from_icon_name(Some("avatar-default-symbolic"), gtk::IconSize::Button);
        face.faces.add_named(&brand::icon(FACE), "ai");
        face.faces.add_named(&person, "person");
        face.faces.set_size_request(DISC, DISC);
        face.faces.set_halign(gtk::Align::Center);
        face.faces.set_valign(gtk::Align::Center);
        face.faces.style_context().add_class("face");
        face.widget.set_size_request(RING, RING);
        face.widget.set_valign(gtk::Align::Start);
        face.widget.add(&face.faces);
        face.widget.add_overlay(&face.ring);
        let is_turning = face.is_turning.clone();
        face.ring.connect_draw(move |ring, context| {
            if is_turning.get() {
                // Nothing to be done about a failed drawing but to draw again next time.
                let _ = paint_ring(ring, context);
            }
            Propagation::Proceed
        });
        face
    }

    fn show(&self, person: bool) {
        self.faces
            .set_visible_child_name(if person { "person" } else { "ai" });
        set_class(&self.faces, "person", person);
    }

    fn turn(&self, is_turning: bool) {
        if self.is_turning.replace(is_turning) == is_turning {
            return;
        }
        self.ring.queue_draw();
        if !is_turning || !has_motion() {
            return;
        }
        let goes_on = self.is_turning.clone();
        self.ring.add_tick_callback(move |ring, _| {
            ring.queue_draw();
            if goes_on.get() {
                ControlFlow::Continue
            } else {
                ControlFlow::Break
            }
        });
    }
}

fn has_motion() -> bool {
    gtk::Settings::default().is_none_or(|settings| settings.is_gtk_enable_animations())
}

/// A part of a circle that goes round, or the whole one when the desktop avoids motion.
fn paint_ring(ring: &gtk::DrawingArea, cr: &cairo::Context) -> Result<(), cairo::Error> {
    let middle = f64::from(RING) / 2.0;
    let violet = color(ring, "ai");
    cr.set_source_rgba(violet.red(), violet.green(), violet.blue(), violet.alpha());
    cr.set_line_width(2.0);
    cr.set_line_cap(LineCap::Round);
    let start = if has_motion() {
        (glib::monotonic_time() as f64 / TURN).fract() * TAU
    } else {
        0.0
    };
    let length = if has_motion() { TAU / 3.0 } else { TAU };
    cr.arc(middle, middle, middle - 1.0, start, start + length);
    cr.stroke()
}

/// The last steps of the AI, newest first.
struct Steps {
    button: gtk::MenuButton,
    list: gtk::Box,
    known: Cell<Option<u64>>,
}

impl Steps {
    fn new() -> Self {
        let steps = Self {
            button: gtk::MenuButton::new(),
            list: gtk::Box::new(gtk::Orientation::Vertical, 0),
            known: Cell::default(),
        };
        let icon = gtk::Image::from_icon_name(
            Some("document-open-recent-symbolic"),
            gtk::IconSize::Button,
        );
        steps.button.set_image(Some(&icon));
        call(&steps.button, "What the AI did");
        no_help_after_click(&steps.button);

        steps.button.set_no_show_all(true);
        icon.show();

        let room = gtk::ScrolledWindow::new(None::<&gtk::Adjustment>, None::<&gtk::Adjustment>);
        room.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        room.set_propagate_natural_height(true);
        room.set_max_content_height(LIST.1);
        room.set_size_request(LIST.0, -1);
        room.add(&steps.list);
        let sized = room.clone();
        steps.button.connect_toggled(move |button| {
            let window = button.toplevel().and_downcast::<gtk::Window>();
            let widest = window.map_or(LIST.0, |window| window.size().0 - BESIDE_LIST);
            sized.set_size_request(LIST.0.min(widest), -1);
        });
        let popover = gtk::Popover::new(Some(&steps.button));
        popover.style_context().add_class("steps");
        popover.add(&room);
        room.show_all();
        steps.button.set_popover(Some(&popover));
        steps
    }

    fn update(&self, browser: &Browser) {
        let count = browser.activity.count();
        self.button.set_visible(browser.has_ai() && count > 0);
        if self.known.replace(Some(count)) == Some(count) {
            return;
        }
        clear(&self.list);
        for step in browser.activity.steps() {
            self.list.add(&line(&step));
        }
        self.list.show_all();
    }
}

fn line(step: &Step) -> gtk::Box {
    let time = gtk::Label::new(Some(&step.time));
    time.style_context().add_class("time");
    time.set_valign(gtk::Align::Start);
    let words = gtk::Box::new(gtk::Orientation::Vertical, 0);
    words.add(&wrapped(&step.what));
    if let Some(problem) = &step.problem {
        let problem = wrapped(&format!("Did not work: {problem}"));
        problem.style_context().add_class("quiet");
        words.add(&problem);
    }
    let line = row(12, "step");
    line.pack_start(&time, false, false, 0);
    line.pack_start(&words, true, true, 0);
    line
}

fn wrapped(text: &str) -> gtk::Label {
    let label = short_label(text);
    label.set_line_wrap(true);
    label.set_line_wrap_mode(WrapMode::WordChar);
    label.set_lines(STEP_LINES);
    label
}
