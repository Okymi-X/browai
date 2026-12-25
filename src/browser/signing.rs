//! Saved sign-ins and passkeys: when to keep one, whom to give it to, and what the AI may
//! do with it. The site is always the one in the address of the page, never what it says.

use super::Browser;
use crate::control;
use crate::engine::web::WebViewExt;
use crate::keys::passkey::{self, Verify, Wish};
use crate::keys::vault::Kept;
use crate::keys::{Pin, passkey::Passkey};
use crate::page::Page;
use crate::page::frames::{Frames, News, Token};
use crate::page::prompt::{Answer, Prompt};
use crate::settings::options::{PageOptions, Scope};
use crate::settings::policy;
use anyhow::{Context, Result, bail};
use gtk::glib;
use gtk::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

const LOOK_AGAIN: Duration = Duration::from_millis(400);
/// A sign-in that is still being asked for after this did not work.
const WORKED: Duration = Duration::from_secs(20);
const NEXT_STEP: Duration = Duration::from_secs(10);
/// So many wrong PINs, and passkeys wait for the next start.
const TRIES: u32 = 5;
/// Shorter passwords would blank out ordinary words.
const TELLING: usize = 4;

/// What a page is told and has entered, for as long as it is shown.
#[derive(Default)]
pub struct Signing {
    /// Names that are kept for this site.
    names: RefCell<Vec<String>>,
    /// What the person sent, until it is known whether it was right.
    sent: RefCell<Option<Entered>>,
    /// The AI ran a script in this document, which may still listen.
    pub scripted: Cell<bool>,
    /// The browser entered a password here for the AI.
    pub holds_password: Cell<bool>,
}

#[derive(Clone)]
pub struct Entered {
    pub origin: String,
    pub name: String,
    pub password: String,
    /// The name is kept already, with another password.
    pub is_known: bool,
}

/// A request for a passkey that is allowed to be put to the person.
pub struct PasskeyAsk {
    wish: Wish,
    site: String,
    origin: String,
    token: Token,
    /// Those that would do. When one is made, those that are there already.
    pub keys: Vec<Passkey>,
    pub guard: Guard,
}

/// What the person shows to be known as themselves.
pub enum Guard {
    Nothing,
    Known(Pin),
    /// There is none yet, and the site wants one.
    New,
}

/// Why a page gets no passkey, in the terms of the standard.
struct Refusal(&'static str, String);

#[derive(Deserialize)]
struct Form {
    password: bool,
}

impl PasskeyAsk {
    /// The name on the new key, if one is made.
    pub fn new_name(&self) -> Option<String> {
        self.wish.make.as_ref().map(passkey::Making::plain_name)
    }
}

impl Signing {
    /// The document that was here is gone, and what was entered in it.
    pub fn page_left(&self) {
        self.names.take();
        self.scripted.set(false);
        self.holds_password.set(false);
    }
}

/// The site of a page that passwords can be given to: encrypted, or on this computer.
fn origin(page: &Page) -> Option<String> {
    policy::safe_origin(&page.address())
}

impl Browser {
    /// Something a document told by itself.
    pub(crate) fn told(self: &Rc<Self>, frames: &Rc<Frames>, token: &Token, news: News) {
        // Several pages can share the channel. Only the one in front has the person.
        let page = self
            .current()
            .filter(|page| Rc::ptr_eq(&page.frames, frames));
        let (Some(page), Some(frame)) = (page, frames.get(token)) else {
            return;
        };
        let is_its_own = frame.path.is_empty()
            && policy::safe_origin(&frame.url).is_some_and(|o| Some(o) == origin(&page));
        if !is_its_own || !self.vault.is_there() {
            return;
        }
        match news {
            News::Errors | News::Silence => {}
            News::Entered { name, password } => self.entered(&page, name, password),
            News::Passkey(wish) => self.passkey_wanted(&page, token.clone(), wish),
        }
    }

    /// The accounts that are kept for the site in front.
    pub fn kept_names(&self) -> Vec<String> {
        let page = self.current();
        page.map(|page| page.signing.names.borrow().clone())
            .unwrap_or_default()
    }

    /// Looks up which names are kept for the site of a page.
    pub(crate) fn recall_names(&self, page: &Rc<Page>) {
        let Some(origin) = origin(page).filter(|_| self.vault.is_there()) else {
            return;
        };
        let (owner, page) = (self.weak(), page.clone());
        glib::spawn_future_local(async move {
            let Some(browser) = owner.upgrade() else {
                return;
            };
            // Without a keyring there are none; saving one says what is wrong.
            let names = browser.vault.names(&origin).await.unwrap_or_default();
            if self::origin(&page) == Some(origin) {
                page.signing.names.replace(names);
                browser.refresh();
            }
        });
    }

    /// The person sent a sign-in. Whether to keep it is asked once the site took it.
    fn entered(self: &Rc<Self>, page: &Rc<Page>, name: String, password: String) {
        let Some(origin) = origin(page).filter(|_| self.person_in_control()) else {
            return;
        };
        if password.is_empty() || self.options.at(&origin).keep_sign_ins == Some(false) {
            return;
        }
        let is_known = page.signing.names.borrow().contains(&name);
        let entered = Entered {
            origin,
            name,
            password,
            is_known,
        };
        if page.signing.sent.replace(Some(entered)).is_none() {
            let (owner, page) = (Rc::downgrade(self), page.clone());
            glib::spawn_future_local(async move {
                let worked = has_worked(&page).await;
                let entered = page.signing.sent.take().filter(|_| worked);
                if let Some((browser, entered)) = owner.upgrade().zip(entered) {
                    browser.offer_to_keep(&page, entered).await;
                }
            });
        }
    }

    async fn offer_to_keep(&self, page: &Page, entered: Entered) {
        if entered.is_known {
            let kept = self.vault.password(&entered.origin, &entered.name).await;
            if kept.is_ok_and(|kept| kept.is_some_and(|kept| kept == entered.password)) {
                return;
            }
        }
        if self.person_in_control() {
            page.ask(Prompt::Keep(entered), self);
        }
    }

    /// Never offers to keep a sign-in of this site again.
    pub(crate) fn never_keep(&self, entered: &Entered) {
        let change = PageOptions {
            keep_sign_ins: Some(false),
            ..PageOptions::default()
        };
        self.tell(self.options.choose(Scope::Site, &entered.origin, change));
    }

    /// Enters a kept sign-in for the person, who then sends it.
    pub fn enter_for_person(&self, name: &str) {
        let Some(page) = self.current().filter(|_| self.person_in_control()) else {
            return;
        };
        let (owner, name) = (self.weak(), name.to_owned());
        glib::spawn_future_local(async move {
            let entered = match owner.upgrade() {
                Some(browser) => browser.enter(&page, &name).await,
                None => return,
            };
            page.view.grab_focus();
            if let (Err(error), Some(browser)) = (entered, owner.upgrade()) {
                browser.set_status(&error.to_string());
            }
        });
    }

    /// Fills in the name, and the password if the page asks for it. Returns that password.
    async fn enter(&self, page: &Page, name: &str) -> Result<Option<glib::GString>> {
        let place =
            origin(page).context("a password is only entered over an encrypted connection")?;
        let password = self.vault.password(&place, name).await?;
        let password = password.context("that sign-in is no longer in the keyring")?;
        // The keyring may have asked the person something, and the page went on.
        let frame = page.frames.main().filter(|_| origin(page) == Some(place));
        let frame = frame.context("the page changed in the meantime")?;
        let what = json!({"name": name, "password": password.as_str()});
        let filled: Form = page.frames.call(&frame.token, "fillSignIn", what).await?;
        Ok(filled.password.then_some(password))
    }

    /// Whether this is kept for the site in front.
    pub(crate) fn is_kept_here(&self, kept: &Kept) -> bool {
        let address = self.site().unwrap_or_default();
        match kept {
            Kept::SignIn { origin, .. } => policy::safe_origin(&address).as_ref() == Some(origin),
            Kept::Passkey(key) => {
                let host = policy::host(&address).unwrap_or_default();
                passkey::site_of(&host, Some(&key.site)).is_ok()
            }
        }
    }

    pub(crate) fn forget_kept(&self, kept: Kept) {
        let (owner, page) = (self.weak(), self.current());
        glib::spawn_future_local(async move {
            let Some(browser) = owner.upgrade() else {
                return;
            };
            browser.tell(browser.vault.forget(&kept).await);
            if let Some(page) = page {
                browser.recall_names(&page);
            }
        });
    }

    /// Whether the person lets the AI sign in to this site by itself.
    pub fn ai_may_sign_in(&self, page: &Page) -> bool {
        origin(page).is_some_and(|origin| self.options.at(&origin).ai_signs_in == Some(true))
    }

    /// Signs in for the AI, which gets to know the name but not the password.
    pub async fn sign_in_for_ai(&self, page: &Rc<Page>, account: Option<&str>) -> Result<String> {
        if !self.ai_may_sign_in(page) {
            bail!(
                "the person has not allowed you to sign in here by yourself. Hand off: they can sign in, or save a sign-in and allow it in the settings of this site"
            );
        }
        let place = origin(page).unwrap_or_default();
        let names = self.vault.names(&place).await?;
        let name = match (account, names.as_slice()) {
            (_, []) => bail!("no sign-in is saved for this site; hand off"),
            (None, [only]) => only.clone(),
            (Some(wanted), all) if all.iter().any(|name| name == wanted) => wanted.to_owned(),
            (_, all) => bail!("say which account: {}", all.join(", ")),
        };
        if page.signing.scripted.get() {
            // A script of the AI could be listening on this document.
            page.view.reload();
            page.settle().await;
        }
        let mut password = self.enter_and_send(page, &name).await?;
        if password.is_none() {
            // Many sites ask for the name first and for the password after that.
            let started = Instant::now();
            while password.is_none() && !asks_for_password(page).await.unwrap_or_default() {
                if started.elapsed() > NEXT_STEP {
                    return Ok(format!(
                        "entered the name {name}; no password was asked for yet"
                    ));
                }
                glib::timeout_future(LOOK_AGAIN).await;
            }
            password = self.enter_and_send(page, &name).await?;
        }
        page.settle().await;
        if let Some(password) = password {
            self.take_back(page, &password).await;
        }
        Ok(format!("entered the saved sign-in of {name} and sent it"))
    }

    async fn enter_and_send(&self, page: &Rc<Page>, name: &str) -> Result<Option<glib::GString>> {
        page.signing.holds_password.set(true);
        let password = self.enter(page, name).await?;
        page.signing.holds_password.set(password.is_some());
        if let Some(password) = &password {
            self.hidden.borrow_mut().push(password.to_string());
        }
        control::press(page, "Enter", Duration::ZERO).await?;
        Ok(password)
    }

    /// A site can offer to show the password, so it does not stay in its field.
    async fn take_back(&self, page: &Page, password: &str) {
        if let Some(frame) = page.frames.main() {
            let what = json!({"password": password});
            // A page that went on has no such field any more.
            let _ = page
                .frames
                .call::<bool>(&frame.token, "emptyPasswords", what)
                .await;
        }
    }

    /// Takes passwords that were entered for the AI out of what it is told.
    pub fn blank_out(&self, text: &mut String) {
        for password in self.hidden.borrow().iter() {
            let escaped = glib::Uri::escape_string(password, None, true);
            // Forms write a space as a plus.
            let sent = escaped.replace("%20", "+");
            for form in [password.as_str(), escaped.as_str(), sent.as_str()] {
                if form.len() >= TELLING && text.contains(form) {
                    *text = text.replace(form, "[a saved password]");
                }
            }
        }
    }

    fn passkey_wanted(self: &Rc<Self>, page: &Rc<Page>, token: Token, wish: Value) {
        let turn = wish["turn"].as_u64().unwrap_or_default();
        if wish["cancel"] == true {
            page.withdraw(|prompt| matches!(prompt, Prompt::Passkey(ask) if ask.wish.turn == turn));
            self.refresh();
            return;
        }
        let (owner, page) = (Rc::downgrade(self), page.clone());
        glib::spawn_future_local(async move {
            let Some(browser) = owner.upgrade() else {
                return;
            };
            match browser.consider(&page, token.clone(), wish).await {
                Ok(ask) => page.ask(Prompt::Passkey(Rc::new(ask)), &browser),
                Err(refusal) => reply(&page, &token, turn, Err(refusal)).await,
            }
        });
    }

    /// Checks what a page asks for, and finds the keys it is about.
    async fn consider(
        &self,
        page: &Page,
        token: Token,
        wish: Value,
    ) -> std::result::Result<PasskeyAsk, Refusal> {
        let denied = |name| move |error: anyhow::Error| Refusal(name, error.to_string());
        let wish: Wish =
            serde_json::from_value(wish).map_err(|e| Refusal("TypeError", e.to_string()))?;
        let address = page.address();
        let origin = policy::safe_origin(&address).unwrap_or_default();
        let host = policy::host(&address).unwrap_or_default();
        let site =
            passkey::site_of(&host, wish.site.as_deref()).map_err(denied("SecurityError"))?;
        if wish.make.as_ref().is_some_and(|new| !new.takes_our_kind()) {
            let why = "no kind of key that this browser can make";
            return Err(Refusal("NotSupportedError", why.into()));
        }
        let unusable = "NotAllowedError";
        let mut keys = self.vault.passkeys(&site).await.map_err(denied(unusable))?;
        let fitting = wish.make.as_ref().map_or(&wish.allow, |new| &new.exclude);
        if wish.make.is_some() || !fitting.is_empty() {
            keys.retain(|key| fitting.contains(&key.id));
        }
        let pin = match wish.verify {
            Verify::Discouraged => None,
            _ => self.vault.pin().await.map_err(denied(unusable))?,
        };
        let guard = match (pin, wish.verify) {
            (Some(pin), _) => Guard::Known(pin),
            (None, Verify::Required) => Guard::New,
            (None, _) => Guard::Nothing,
        };
        Ok(PasskeyAsk {
            wish,
            site,
            origin,
            token,
            keys,
            guard,
        })
    }

    /// Does what the person answered about a sign-in or a passkey. An error leaves the
    /// question open.
    pub(super) fn settle_keys(&self, page: &Page, prompt: &Prompt, answer: &Answer) -> Result<()> {
        match prompt {
            Prompt::Keep(entered) if answer.accept => {
                let name = answer.user.as_deref().unwrap_or(&entered.name).trim();
                if name.is_empty() {
                    bail!("Say which name belongs to the password.");
                }
                self.keep(page, entered, name);
            }
            Prompt::Passkey(ask) => {
                let new_pin = if answer.accept {
                    self.unlock(&ask.guard, answer.password.as_deref().unwrap_or_default())?
                } else {
                    None
                };
                self.finish(page, ask, answer, new_pin);
            }
            _ => {}
        }
        Ok(())
    }

    fn keep(&self, page: &Page, entered: &Entered, name: &str) {
        let (owner, entered, name) = (self.weak(), entered.clone(), name.to_owned());
        let page = self.page_of(&page.view);
        glib::spawn_future_local(async move {
            let Some(browser) = owner.upgrade() else {
                return;
            };
            let (vault, password) = (&browser.vault, &entered.password);
            let kept = vault.keep_password(&entered.origin, &name, password).await;
            match kept {
                Ok(()) => browser.set_status("Saved. The key beside the address enters it."),
                Err(error) => browser.set_status(&error.to_string()),
            }
            if let Some(page) = page {
                browser.recall_names(&page);
            }
        });
    }

    /// Returns the PIN that is to be kept from now on, if a new one was chosen.
    fn unlock(&self, guard: &Guard, typed: &str) -> Result<Option<Pin>> {
        match guard {
            Guard::Nothing => Ok(None),
            Guard::New => Pin::choose(typed).map(Some),
            Guard::Known(pin) => {
                let left = TRIES.saturating_sub(self.wrong_pins.get());
                if left == 0 {
                    bail!("That was the wrong PIN too often. Start Browai again to try once more.");
                }
                if pin.is(typed)? {
                    self.wrong_pins.set(0);
                    return Ok(None);
                }
                self.wrong_pins.set(self.wrong_pins.get() + 1);
                bail!("That is not the PIN. {} tries left.", left - 1);
            }
        }
    }

    fn finish(&self, page: &Page, ask: &Rc<PasskeyAsk>, answer: &Answer, new_pin: Option<Pin>) {
        let (owner, ask, accepts) = (self.weak(), ask.clone(), answer.accept);
        let chosen = answer.option.clone();
        let Some(page) = self.page_of(&page.view) else {
            return;
        };
        glib::spawn_future_local(async move {
            let Some(browser) = owner.upgrade() else {
                return;
            };
            let no = || Refusal("NotAllowedError", "The person did not agree.".into());
            let done = if accepts {
                let done = browser.use_key(&ask, chosen.as_deref(), new_pin).await;
                if let Err(Refusal(_, why)) = &done {
                    browser.set_status(why);
                }
                done
            } else {
                Err(no())
            };
            reply(&page, &ask.token, ask.wish.turn, done).await;
        });
    }

    async fn use_key(
        &self,
        ask: &PasskeyAsk,
        chosen: Option<&str>,
        new_pin: Option<Pin>,
    ) -> std::result::Result<Value, Refusal> {
        let failed = |error: anyhow::Error| Refusal("NotAllowedError", error.to_string());
        let is_verified = !matches!(ask.guard, Guard::Nothing);
        if let Some(pin) = new_pin {
            self.vault.keep_pin(&pin).await.map_err(failed)?;
        }
        if let Some(making) = &ask.wish.make {
            if !ask.keys.is_empty() {
                let why = "There is a passkey for this account already.";
                return Err(Refusal("InvalidStateError", why.into()));
            }
            let (key, secret, answer) =
                passkey::make(&ask.wish, making, &ask.site, &ask.origin, is_verified)
                    .map_err(failed)?;
            // One for each account of a site, as the site forgets the one before as well.
            let old = self.vault.passkeys(&ask.site).await.unwrap_or_default();
            self.vault
                .keep_passkey(&key, &secret)
                .await
                .map_err(failed)?;
            for old in old.into_iter().filter(|old| old.user == key.user) {
                self.vault
                    .forget(&Kept::Passkey(old))
                    .await
                    .map_err(failed)?;
            }
            return Ok(answer);
        }
        let mut keys = ask.keys.iter();
        let key = match chosen {
            Some(id) => keys.find(|key| key.id == id),
            None => keys.next(),
        };
        let Some(key) = key else {
            let why = "There is no passkey for this site here.";
            return Err(Refusal("NotAllowedError", why.into()));
        };
        let secret = self.vault.secret_of(key).await.map_err(failed)?;
        passkey::sign(&ask.wish, key, &secret, &ask.origin, is_verified).map_err(failed)
    }
}

/// Waits until a page no longer asks for the password that was sent.
async fn has_worked(page: &Page) -> bool {
    let started = Instant::now();
    while started.elapsed() < WORKED {
        glib::timeout_future(LOOK_AGAIN).await;
        if !page.is_loading() && asks_for_password(page).await == Some(false) {
            return true;
        }
    }
    false
}

/// `None` while the page cannot be asked.
async fn asks_for_password(page: &Page) -> Option<bool> {
    let frame = page.frames.main()?;
    let form = page
        .frames
        .call::<Form>(&frame.token, "signInForm", json!({}));
    Some(form.await.ok()?.password)
}

/// Tells the page what became of its request.
async fn reply(page: &Page, token: &Token, turn: u64, done: std::result::Result<Value, Refusal>) {
    let mut answer =
        done.unwrap_or_else(|Refusal(name, why)| json!({"error": name, "message": why}));
    answer["turn"] = turn.into();
    // A page that is gone needs no answer.
    let _ = page
        .frames
        .call::<bool>(token, "passkeyAnswer", answer)
        .await;
}
