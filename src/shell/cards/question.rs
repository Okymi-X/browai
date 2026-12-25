//! What a page asks the person, as a card over that page and in the look of the window. The
//! first line is the browser's own and says who asks; what the page says stands below it.

use crate::browser::Browser;
use crate::page::Page;
use crate::page::prompt::{Answer, Prompt, option_labels};
use crate::settings::options::Permission;
use crate::settings::policy::is_this_computer;
use crate::shell::widgets::{hinted, host, keep_keyboard, paragraph, row, set_class};
use gtk::gdk::EventMask;
use gtk::glib::{self, Propagation};
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::Duration;
use webkit2gtk::{
    AuthenticationRequest, AuthenticationRequestExt, FileChooserRequest, FileChooserRequestExt,
    ScriptDialog, ScriptDialogType,
};

const WIDTH: i32 = 420;
/// The least that stays free beside the card, and the most above it.
const MARGIN: i32 = 12;
const TOP: i32 = 72;
/// The text takes the width of the card and never asks for more.
const MEASURE: i32 = 1;
/// So many options of a list are named while the AI chooses.
const LISTED: usize = 8;
const NOWHERE: &str = "This page";
/// Nobody can mean a button that has only just appeared under the pointer.
const TOO_SOON: Duration = Duration::from_millis(500);

pub struct Question {
    /// Covers a page that cannot go on without the answer, and else only the card's place.
    pub widget: gtk::EventBox,
    card: gtk::EventBox,
    title: gtk::Label,
    says: gtk::Label,
    /// Around what the page says, which can be long.
    scroller: gtk::ScrolledWindow,
    hint: gtk::Label,
    line: Field,
    name: Field,
    password: Field,
    buttons: gtk::Box,
    no: gtk::Button,
    yes: gtk::Button,
    never: gtk::Button,
    asked: RefCell<Option<Asked>>,
    /// The name tried last, and where. It stays when the password was wrong.
    tried: RefCell<Option<(String, String)>>,
    /// Counts the questions, to know whether a delay is still about the same one.
    turn: Cell<u32>,
}

/// What is on the card.
#[derive(Clone)]
struct Asked {
    page: Weak<Page>,
    prompt: Rc<Prompt>,
    is_for_person: bool,
}

struct Field {
    entry: gtk::Entry,
    holder: gtk::Overlay,
}

/// The words on the card. Only `says` comes from the page.
#[derive(Default)]
struct Words {
    title: String,
    says: String,
    hint: String,
    no: &'static str,
    yes: &'static str,
    /// The careful answer is the one in front.
    is_risky: bool,
}

impl Field {
    fn new(hint: &str) -> Self {
        let entry = gtk::Entry::new();
        let holder = hinted(&entry, hint);
        holder.show_all();
        holder.set_no_show_all(true);
        Self { entry, holder }
    }

    fn text(&self) -> String {
        self.entry.text().into()
    }
}

impl Question {
    pub fn new() -> Rc<Self> {
        let question = Rc::new(Self {
            widget: gtk::EventBox::new(),
            card: gtk::EventBox::new(),
            title: paragraph("lead", MEASURE),
            says: paragraph("says", MEASURE),
            scroller: gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE),
            hint: paragraph("hint", MEASURE),
            line: Field::new("Your answer"),
            name: Field::new("Name"),
            password: Field::new("Password"),
            buttons: row(8, "answers"),
            no: gtk::Button::new(),
            yes: gtk::Button::new(),
            never: gtk::Button::with_label("Never on this site"),
            asked: RefCell::default(),
            tried: RefCell::default(),
            turn: Cell::default(),
        });
        question.lay_out();
        question
    }

    fn lay_out(&self) {
        for text in [&self.title, &self.says, &self.hint] {
            text.set_halign(gtk::Align::Fill);
        }
        self.password.entry.set_visibility(false);
        let purpose = gtk::InputPurpose::Password;
        self.password.entry.set_input_purpose(purpose);
        self.scroller
            .set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        self.scroller.add(&self.says);

        self.buttons.set_homogeneous(true);
        for button in [&self.no, &self.yes] {
            self.buttons.pack_start(button, true, true, 0);
        }
        let column = gtk::Box::new(gtk::Orientation::Vertical, 10);
        column.style_context().add_class("question");
        for part in [
            self.title.upcast_ref::<gtk::Widget>(),
            self.scroller.upcast_ref(),
            self.hint.upcast_ref(),
            self.line.holder.upcast_ref(),
            self.name.holder.upcast_ref(),
            self.password.holder.upcast_ref(),
            self.buttons.upcast_ref(),
            self.never.upcast_ref(),
        ] {
            column.pack_start(part, false, false, 0);
        }
        self.card.add(&column);
        self.card.set_halign(gtk::Align::Center);
        self.card.set_valign(gtk::Align::Start);
        self.widget.add(&self.card);
        self.widget.show_all();
        self.widget.hide();
        self.widget.set_no_show_all(true);
        // Clicks end here: neither the page behind it nor the window has a use for them.
        for layer in [&self.widget, &self.card] {
            layer.add_events(EventMask::BUTTON_PRESS_MASK);
            layer.connect_button_press_event(|_, _| Propagation::Stop);
        }
        keep_keyboard(&self.widget, &self.card);
    }

    pub fn connect(self: &Rc<Self>, browser: &Weak<Browser>) {
        let on = |button: &gtk::Button, act: fn(&Self, &Browser)| {
            let (question, owner) = (Rc::downgrade(self), browser.clone());
            button.connect_clicked(move |_| {
                if let Some((question, browser)) = question.upgrade().zip(owner.upgrade()) {
                    act(&question, &browser);
                }
            });
        };
        on(&self.no, |question, browser| {
            question.answer(browser, false)
        });
        on(&self.yes, |question, browser| {
            question.answer(browser, true)
        });
        on(&self.never, Self::refuse_for_good);
        for field in [&self.line, &self.name, &self.password] {
            let question = Rc::downgrade(self);
            field.entry.connect_activate(move |entry| {
                let Some(question) = question.upgrade() else {
                    return;
                };
                if *entry == question.name.entry {
                    question.password.entry.grab_focus();
                } else {
                    question.yes.clicked();
                }
            });
        }
        let question = Rc::downgrade(self);
        self.card.connect_key_press_event(move |_, event| {
            let key = event.keyval().name().unwrap_or_default();
            let is_done = question.upgrade().is_some_and(|q| q.press(&key));
            if is_done {
                Propagation::Stop
            } else {
                Propagation::Proceed
            }
        });
    }

    /// Escape is the careful answer. The other keys move a text that is too long to be seen.
    fn press(&self, key: &str) -> bool {
        let scroll = match key {
            "Escape" => {
                // A dialog that only tells something has one button.
                let mut buttons = [&self.no, &self.yes].into_iter();
                if let Some(button) = buttons.find(|button| button.is_visible()) {
                    button.clicked();
                }
                return true;
            }
            "Up" => gtk::ScrollType::StepUp,
            "Down" => gtk::ScrollType::StepDown,
            "Page_Up" => gtk::ScrollType::PageUp,
            "Page_Down" => gtk::ScrollType::PageDown,
            _ => return false,
        };
        self.scroller.is_visible() && self.scroller.emit_scroll_child(scroll, false)
    }

    /// Shows what the page asks. `takes_keyboard` when nothing else of the window has it.
    pub fn update(
        self: &Rc<Self>,
        browser: &Browser,
        page: Option<&Rc<Page>>,
        takes_keyboard: bool,
    ) {
        let is_for_person = browser.person_in_control();
        let prompt = page.and_then(|page| page.prompt());
        let is_known = match (&*self.asked.borrow(), &prompt) {
            (Some(asked), Some(prompt)) => {
                Rc::ptr_eq(&asked.prompt, prompt) && asked.is_for_person == is_for_person
            }
            (asked, prompt) => asked.is_none() && prompt.is_none(),
        };
        if is_known {
            return;
        }
        self.turn.set(self.turn.get() + 1);
        for field in [&self.line, &self.name, &self.password] {
            field.entry.set_text("");
        }
        let asked = page.zip(prompt).map(|(page, prompt)| Asked {
            page: Rc::downgrade(page),
            prompt,
            is_for_person,
        });
        self.asked.replace(asked.clone());
        self.widget.set_visible(asked.is_some());
        if let (Some(asked), Some(page)) = (asked, page) {
            self.ask(&asked, &site(page));
            self.fit();
            if is_for_person && takes_keyboard {
                self.focus();
            }
        }
    }

    fn ask(self: &Rc<Self>, asked: &Asked, site: &str) {
        let prompt = &*asked.prompt;
        let words = words(prompt, site);
        let hint = if asked.is_for_person {
            words.hint
        } else {
            format!("{}\nThe AI answers this.", words.hint)
                .trim()
                .into()
        };
        for (label, text) in [
            (&self.title, &words.title),
            (&self.says, &words.says),
            (&self.hint, &hint),
        ] {
            label.set_text(text);
            label.set_visible(!text.is_empty());
        }
        self.scroller.set_visible(!words.says.is_empty());

        let person = asked.is_for_person;
        let default = default_line(prompt);
        self.line.holder.set_visible(person && default.is_some());
        self.line.entry.set_text(&default.unwrap_or_default());
        let signs_in = person && matches!(prompt, Prompt::SignIn(_));
        self.name.holder.set_visible(signs_in);
        self.password.holder.set_visible(signs_in);
        if let Prompt::SignIn(request) = prompt
            && request.is_retry()
            && let Some((_, name)) = self.tried.take().filter(|(who, _)| *who == words.title)
        {
            self.name.entry.set_text(&name);
        }

        self.buttons.set_visible(person);
        for (button, text) in [(&self.no, words.no), (&self.yes, words.yes)] {
            button.set_label(text);
            button.set_visible(!text.is_empty());
        }
        set_class(&self.no, "main", words.is_risky);
        set_class(&self.yes, "main", !words.is_risky);
        self.never
            .set_visible(person && !kinds(prompt).is_empty() && site != NOWHERE);
        self.wait_for_eyes(words.is_risky);

        // Behind a question that only wants to know something, the page goes on.
        let is_beside = matches!(prompt, Prompt::Permission { .. });
        set_class(&self.widget, "behind", !is_beside);
        let align = if is_beside {
            gtk::Align::Start
        } else {
            gtk::Align::Fill
        };
        self.widget.set_valign(align);
        self.widget.set_halign(if is_beside {
            gtk::Align::Center
        } else {
            gtk::Align::Fill
        });
    }

    /// A page can choose the moment of a question, so that a click meant for the page would
    /// land on the button that allows something.
    fn wait_for_eyes(self: &Rc<Self>, is_risky: bool) {
        self.yes.set_sensitive(!is_risky);
        if !is_risky {
            return;
        }
        let (question, turn) = (Rc::downgrade(self), self.turn.get());
        glib::timeout_add_local_once(TOO_SOON, move || {
            if let Some(question) = question.upgrade().filter(|q| q.turn.get() == turn) {
                question.yes.set_sensitive(true);
            }
        });
    }

    pub fn is_open(&self) -> bool {
        self.widget.is_visible()
    }

    /// Takes the keyboard to the field to fill, or to the button that does no harm.
    pub fn focus(&self) {
        let has_name = !self.name.text().is_empty();
        let first = if has_name { &self.password } else { &self.name };
        let mut fields = [&self.line, first].into_iter();
        match fields.find(|field| field.holder.is_visible()) {
            Some(field) => field.entry.grab_focus(),
            None if self.no.style_context().has_class("main") => self.no.grab_focus(),
            None => self.yes.grab_focus(),
        }
    }

    /// Follows the size of the page it lies over.
    pub fn fit(&self) {
        let Some(page) = self.widget.parent().filter(|_| self.is_open()) else {
            return;
        };
        let (width, height) = (page.allocated_width(), page.allocated_height());
        let width = WIDTH.min(width - 2 * MARGIN);
        self.card.set_size_request(width, -1);
        self.card.set_margin_top((height / 8).clamp(MARGIN, TOP));
        // As high as the text needs, up to a third of the page.
        let (_, needed) = self.says.preferred_height_for_width(width - self.inset());
        self.scroller
            .set_size_request(-1, needed.min((height / 3).max(MARGIN)));
    }

    /// What the outline and the space inside it take from the width of the card.
    fn inset(&self) -> i32 {
        let Some(column) = self.card.child() else {
            return 0;
        };
        let style = column.style_context();
        let (line, space) = (style.border(style.state()), style.padding(style.state()));
        [line.left, line.right, space.left, space.right]
            .iter()
            .map(|side| i32::from(*side))
            .sum()
    }

    fn answer(&self, browser: &Browser, accept: bool) {
        let asked = self.asked.borrow().clone();
        let Some((page, asked)) = asked.and_then(|asked| Some((asked.page.upgrade()?, asked)))
        else {
            return;
        };
        let mut answer = Answer {
            accept,
            ..Answer::default()
        };
        match &*asked.prompt {
            Prompt::SignIn(_) if accept => {
                let who = self.title.text().into();
                self.tried.replace(Some((who, self.name.text())));
                answer.user = Some(self.name.text());
                answer.password = Some(self.password.text());
            }
            Prompt::Files(request) if accept => {
                answer.files = self.choose_files(request);
                if answer.files.is_empty() {
                    return;
                }
            }
            prompt if accept && default_line(prompt).is_some() => {
                answer.text = Some(self.line.text());
            }
            _ => {}
        }
        browser.answer_for_person(&page, &asked.prompt, &answer);
    }

    /// The person picks files where they always do.
    fn choose_files(&self, request: &FileChooserRequest) -> Vec<PathBuf> {
        let window = self.widget.toplevel().and_downcast::<gtk::Window>();
        let chooser = gtk::FileChooserNative::new(
            Some("Choose what to upload"),
            window.as_ref(),
            gtk::FileChooserAction::Open,
            Some("Choose"),
            Some("Cancel"),
        );
        chooser.set_select_multiple(request.selects_multiple());
        if let Some(filter) = request.mime_types_filter() {
            chooser.set_filter(&filter);
        }
        if chooser.run() == gtk::ResponseType::Accept {
            chooser.filenames()
        } else {
            Vec::new()
        }
    }

    fn refuse_for_good(&self, browser: &Browser) {
        let asked = self.asked.borrow().clone();
        if let Some(asked) = asked
            && let Some(page) = asked.page.upgrade()
        {
            browser.refuse_for_site(&page.address(), kinds(&asked.prompt));
            self.answer(browser, false);
        }
    }
}

/// Names the page that asks. One without an address of its own was made by another page.
fn site(page: &Page) -> String {
    let address = page.address();
    if address.starts_with("http") {
        host(&address).into()
    } else {
        NOWHERE.into()
    }
}

fn kinds(prompt: &Prompt) -> &[Permission] {
    match prompt {
        Prompt::Permission { kinds, .. } => kinds,
        _ => &[],
    }
}

/// What a dialog that asks for a line of text starts with.
fn default_line(prompt: &Prompt) -> Option<String> {
    let Prompt::Dialog(dialog) = prompt else {
        return None;
    };
    let is_line = dialog.dialog_type() == ScriptDialogType::Prompt;
    is_line.then(|| dialog.prompt_get_default_text().unwrap_or_default().into())
}

fn words(prompt: &Prompt, site: &str) -> Words {
    let card = |title: String, no, yes| Words {
        title,
        no,
        yes,
        ..Words::default()
    };
    match prompt {
        Prompt::Dialog(dialog) => dialog_words(dialog, site),
        Prompt::Permission { wants, .. } => Words {
            is_risky: true,
            ..card(format!("{site} wants {wants}"), "Do not allow", "Allow")
        },
        Prompt::SignIn(request) => Words {
            hint: about_sign_in(request),
            ..card(who_signs_in(request), "Cancel", "Sign in")
        },
        Prompt::Certificate { host, problem, .. } => Words {
            hint: format!(
                "Its certificate is not trusted: {problem}. Somebody else could read and change what you do there."
            ),
            is_risky: true,
            ..card(
                format!("{host} cannot prove that it is {host}"),
                "Do not open",
                "Open anyway",
            )
        },
        Prompt::Files(request) => {
            let what = if request.selects_multiple() {
                "files"
            } else {
                "a file"
            };
            card(format!("{site} waits for {what}"), "Cancel", "Choose...")
        }
        Prompt::Options(menu) => Words {
            says: some_of(&option_labels(menu)),
            ..card(format!("{site} shows a list"), "Close", "")
        },
    }
}

fn dialog_words(dialog: &ScriptDialog, site: &str) -> Words {
    let says = dialog.message().unwrap_or_default().into();
    match dialog.dialog_type() {
        ScriptDialogType::Alert => Words {
            title: format!("{site} says"),
            says,
            yes: "OK",
            ..Words::default()
        },
        ScriptDialogType::Confirm | ScriptDialogType::Prompt => Words {
            title: format!("{site} asks"),
            says,
            no: "Cancel",
            yes: "OK",
            ..Words::default()
        },
        _ => Words {
            title: "Leave this page?".into(),
            hint: "What you have entered may be lost.".into(),
            no: "Stay",
            yes: "Leave",
            is_risky: true,
            ..Words::default()
        },
    }
}

fn who_signs_in(request: &AuthenticationRequest) -> String {
    let host = request.host().unwrap_or_default();
    let place = match request.port() {
        0 | 80 | 443 => host.to_string(),
        port => format!("{host}:{port}"),
    };
    let kind = if request.is_for_proxy() {
        "The proxy "
    } else {
        ""
    };
    format!("{kind}{place} asks for your name and password")
}

fn about_sign_in(request: &AuthenticationRequest) -> String {
    let mut lines = Vec::new();
    if request.is_retry() {
        lines.push("That name or password was not right.".to_owned());
    }
    let area = request.realm().unwrap_or_default();
    if !area.trim().is_empty() {
        lines.push(format!("For \"{}\".", area.trim()));
    }
    let origin = request.security_origin().map(|origin| origin.to_str());
    if origin.is_some_and(|origin| origin.starts_with("http:") && !is_this_computer(&origin)) {
        lines.push("The connection is not encrypted, so others can read what you type.".into());
    }
    lines.join("\n")
}

fn some_of(options: &[(u32, String)]) -> String {
    let named: Vec<&str> = options
        .iter()
        .take(LISTED)
        .map(|(_, l)| l.as_str())
        .collect();
    let named = named.join(", ");
    match options.len().saturating_sub(LISTED) {
        0 => named,
        more => format!("{named} and {more} more"),
    }
}
