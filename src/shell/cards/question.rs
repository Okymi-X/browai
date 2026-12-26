//! What a page asks the person, as a card over that page and in the look of the window. The
//! first line is the browser's own and says who asks; what the page says stands below it.

use crate::browser::Browser;
use crate::browser::signing::{Guard, PasskeyAsk};
use crate::engine::web::{
    AuthenticationRequest, AuthenticationRequestExt, FileChooserRequest, FileChooserRequestExt,
    ScriptDialog, ScriptDialogType,
};
use crate::page::Page;
use crate::page::prompt::{Answer, Prompt, option_labels};
use crate::settings::options::Permission;
use crate::settings::policy::is_this_computer;
use crate::shell::size::px;
use crate::shell::widgets::{
    clear, hinted, host, keep_keyboard, paragraph, row, set_class, short_label,
};
use gtk::gdk::EventMask;
use gtk::glib::{self, Propagation};
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::Duration;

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
    pin: Field,
    /// The accounts to choose from, when there are several.
    accounts: gtk::Box,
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
    /// The page chose the moment.
    is_sudden: bool,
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
            pin: Field::new("PIN for passkeys"),
            accounts: gtk::Box::new(gtk::Orientation::Vertical, px(6)),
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
        for field in [&self.password, &self.pin] {
            field.entry.set_visibility(false);
            field.entry.set_input_purpose(gtk::InputPurpose::Password);
        }
        self.scroller
            .set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        self.scroller.add(&self.says);

        self.buttons.set_homogeneous(true);
        for button in [&self.no, &self.yes] {
            self.buttons.pack_start(button, true, true, 0);
        }
        let column = gtk::Box::new(gtk::Orientation::Vertical, px(10));
        column.style_context().add_class("question");
        for part in [
            self.title.upcast_ref::<gtk::Widget>(),
            self.scroller.upcast_ref(),
            self.hint.upcast_ref(),
            self.line.holder.upcast_ref(),
            self.name.holder.upcast_ref(),
            self.password.holder.upcast_ref(),
            self.accounts.upcast_ref(),
            self.pin.holder.upcast_ref(),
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
        for field in self.fields() {
            let question = Rc::downgrade(self);
            field.entry.connect_activate(move |entry| {
                let Some(question) = question.upgrade() else {
                    return;
                };
                if *entry == question.name.entry && question.password.holder.is_visible() {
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
        for field in self.fields() {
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
            let who = if prompt.is_for_the_person() {
                "Only you can allow this. Take over to answer."
            } else {
                "The AI answers this."
            };
            format!("{}\n{who}", words.hint).trim().into()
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
        self.show_fields(prompt, person, &words.title);
        self.buttons.set_visible(person);
        for (button, text) in [(&self.no, words.no), (&self.yes, words.yes)] {
            button.set_label(text);
            button.set_visible(!text.is_empty());
        }
        set_class(&self.no, "main", words.is_risky);
        set_class(&self.yes, "main", !words.is_risky);
        let can_refuse = !kinds(prompt).is_empty() || matches!(prompt, Prompt::Keep(_));
        self.never
            .set_visible(person && can_refuse && site != NOWHERE);
        self.wait_for_eyes(words.is_risky || words.is_sudden);
        self.lie(prompt);
    }

    /// What the person can write or choose for an answer.
    fn show_fields(&self, prompt: &Prompt, person: bool, title: &str) {
        let default = default_line(prompt);
        self.line.holder.set_visible(person && default.is_some());
        self.line.entry.set_text(&default.unwrap_or_default());
        let signs_in = person && matches!(prompt, Prompt::SignIn(_));
        self.name
            .holder
            .set_visible(signs_in || (person && matches!(prompt, Prompt::Keep(_))));
        if let Prompt::Keep(entered) = prompt {
            self.name.entry.set_text(&entered.name);
        }
        let passkey = match prompt {
            Prompt::Passkey(ask) if person => Some(&**ask),
            _ => None,
        };
        self.ask_for_passkey(passkey);
        self.password.holder.set_visible(signs_in);
        if let Prompt::SignIn(request) = prompt
            && request.is_retry()
            && let Some((_, name)) = self.tried.take().filter(|(who, _)| *who == title)
        {
            self.name.entry.set_text(&name);
        }
    }

    /// Behind a question that only wants to know something, the page goes on.
    fn lie(&self, prompt: &Prompt) {
        let is_beside = matches!(
            prompt,
            Prompt::Permission { .. } | Prompt::Keep(_) | Prompt::Passkey(_)
        );
        let (across, down) = if is_beside {
            (gtk::Align::Center, gtk::Align::Start)
        } else {
            (gtk::Align::Fill, gtk::Align::Fill)
        };
        set_class(&self.widget, "behind", !is_beside);
        self.widget.set_halign(across);
        self.widget.set_valign(down);
    }

    fn fields(&self) -> [&Field; 4] {
        [&self.line, &self.name, &self.password, &self.pin]
    }

    /// Lets the person choose the account and prove that it is them.
    fn ask_for_passkey(&self, ask: Option<&PasskeyAsk>) {
        clear(&self.accounts);
        let is_guarded = ask.is_some_and(|ask| !matches!(ask.guard, Guard::Nothing));
        self.pin
            .holder
            .set_visible(is_guarded && ask.is_some_and(can_go_on));
        let keys = ask.filter(|ask| ask.new_name().is_none() && ask.keys.len() > 1);
        let mut first: Option<gtk::RadioButton> = None;
        for key in keys.iter().flat_map(|ask| &ask.keys) {
            let button = gtk::RadioButton::new();
            button.add(&short_label(&key.name));
            button.join_group(first.as_ref());
            button.set_widget_name(&key.id);
            self.accounts.add(&button);
            first.get_or_insert(button);
        }
        self.accounts.show_all();
        self.accounts.set_visible(keys.is_some());
    }

    fn chosen_account(&self) -> Option<String> {
        let buttons = self.accounts.children().into_iter();
        let mut buttons = buttons.filter_map(|child| child.downcast::<gtk::RadioButton>().ok());
        let chosen = buttons.find(|button| button.is_active())?;
        Some(chosen.widget_name().into())
    }

    /// A page can choose the moment of a question, so that a click meant for the page would
    /// land on the button that allows something.
    fn wait_for_eyes(self: &Rc<Self>, is_sudden: bool) {
        self.yes.set_sensitive(!is_sudden);
        if !is_sudden {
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
        let mut fields = [&self.line, first, &self.pin].into_iter();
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
        let width = px(WIDTH).min(width - 2 * px(MARGIN));
        self.card.set_size_request(width, -1);
        self.card
            .set_margin_top((height / 8).clamp(px(MARGIN), px(TOP)));
        // As high as the text needs, up to a third of the page.
        let (_, needed) = self.says.preferred_height_for_width(width - self.inset());
        self.scroller
            .set_size_request(-1, needed.min((height / 3).max(px(MARGIN))));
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
            Prompt::Keep(_) if accept => answer.user = Some(self.name.text()),
            Prompt::Passkey(_) if accept => {
                answer.password = Some(self.pin.text());
                answer.option = self.chosen_account();
            }
            prompt if accept && default_line(prompt).is_some() => {
                answer.text = Some(self.line.text());
            }
            _ => {}
        }
        if let Some(problem) = browser.answer_for_person(&page, &asked.prompt, &answer) {
            self.hint.set_text(&problem);
            self.hint.show();
            self.pin.entry.set_text("");
            self.focus();
        }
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
            match &*asked.prompt {
                Prompt::Keep(entered) => browser.never_keep(entered),
                prompt => browser.refuse_for_site(&page.address(), kinds(prompt)),
            }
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
        Prompt::Keep(entered) => Words {
            hint: "It is kept in the keyring of this computer.".into(),
            ..card(
                if entered.is_known {
                    format!("Save the new password for {site}?")
                } else {
                    format!("Save this sign-in for {site}?")
                },
                "Not now",
                "Save",
            )
        },
        Prompt::Stuck => Words {
            hint: "One of its scripts does not come to an end. Loading the page again loses what you entered there.".into(),
            is_risky: true,
            ..card(format!("{site} does not answer"), "Keep waiting", "Load again")
        },
        Prompt::Passkey(ask) => Words {
            is_sudden: true,
            ..passkey_words(ask, site)
        },
    }
}

/// There is something to answer yes to.
fn can_go_on(ask: &PasskeyAsk) -> bool {
    ask.new_name().is_some() || !ask.keys.is_empty()
}

fn passkey_words(ask: &PasskeyAsk, site: &str) -> Words {
    let new_pin = if matches!(ask.guard, Guard::New) {
        "\nThis site wants to be sure that it is you: choose a PIN with at least 6 characters. All your passkeys here share it."
    } else {
        ""
    };
    if let Some(name) = ask.new_name() {
        return Words {
            title: format!("Make a passkey for {site}?"),
            says: name,
            hint: format!(
                "You then sign in there without a password. It is kept in the keyring of this computer.{new_pin}"
            ),
            no: "Cancel",
            yes: "Make passkey",
            ..Words::default()
        };
    }
    let (says, hint, yes) = match ask.keys.as_slice() {
        [] => (
            String::new(),
            "There is none for this site here.".to_owned(),
            "",
        ),
        [only] => (only.name.clone(), new_pin.trim().to_owned(), "Sign in"),
        _ => (String::new(), new_pin.trim().to_owned(), "Sign in"),
    };
    Words {
        title: format!("Sign in to {site} with a passkey?"),
        says,
        hint,
        no: if yes.is_empty() { "Close" } else { "Cancel" },
        yes,
        ..Words::default()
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
