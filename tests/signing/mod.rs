//! Saved sign-ins and passkeys, with a keyring in a file instead of that of the system.

use super::{Fixture, act, comes_true, number};
use browai::ai::session::Session;
use browai::browser::Browser;
use browai::control::{self, At, Click, Typing};
use browai::page::Page;
use browai::page::prompt::{Answer, Prompt};
use browai::settings::config::Config;
use browai::settings::options::{PageOptions, Scope};
use browai::sight::perceive;
use gtk::glib;
use serde_json::json;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

const SECRET: &str = "correct horse";
const ANN: &str = "ann@example.org";

/// Keeps the tests away from the keyring of whoever runs them. Before any thread starts.
pub fn use_own_keyring(folder: &Path) {
    let file = folder.join("test.keyring");
    for (name, value) in [
        ("SECRET_BACKEND", "file".as_ref()),
        ("SECRET_FILE_TEST_PATH", file.as_os_str()),
        ("SECRET_FILE_TEST_PASSWORD", "test".as_ref()),
    ] {
        // SAFETY: the first thing `main` does, so nothing else reads the environment yet.
        unsafe { std::env::set_var(name, value) }
    }
}

/// A browser with a profile of its own, at a site with a name.
struct Place {
    browser: Rc<Browser>,
    site: String,
}

impl Place {
    fn new(fixture: &Fixture) -> Self {
        let config = Config {
            profile_dir: Some(fixture.scratch.join("signing")),
            hidden: fixture.browser.config.hidden,
            ..fixture.browser.config.clone()
        };
        let browser = Browser::new(config, super::another_shell(fixture)).unwrap();
        browser.shell.show();
        browser.attach_ai();
        browser.hand_over(true, "");
        Self {
            browser,
            site: fixture.site.replace("127.0.0.1", "localhost"),
        }
    }

    async fn open(&self, path: &str) -> Rc<Page> {
        let page = self.browser.page();
        let address = format!("{}{path}", self.site);
        self.browser.navigate(&page, &address).unwrap();
        page.settle().await;
        page
    }

    async fn at(&self, name: &str) -> At {
        let page = self.browser.page();
        let survey = perceive::survey(&page, &self.browser.refs).await.unwrap();
        At::Ref(number(&survey, name).unwrap_or_else(|| panic!("no {name}")))
    }

    async fn click(&self, name: &str) {
        let (at, page) = (self.at(name).await, self.browser.page());
        let click = control::click(&self.browser, &page, at, Click::default());
        click.await.unwrap();
    }

    async fn write(&self, field: &str, text: &str, submit: bool) {
        let typing = Typing {
            text: text.into(),
            into: Some(self.at(field).await),
            replace: true,
            submit,
        };
        let page = self.browser.page();
        let typed = control::type_text(&self.browser, &page, &typing);
        typed.await.unwrap();
    }

    async fn asked(&self) -> Rc<Prompt> {
        let page = self.browser.page();
        comes_true("a question", || page.prompt().is_some()).await;
        page.prompt().unwrap()
    }

    fn answer(&self, accept: bool, password: Option<&str>) -> anyhow::Result<()> {
        let answer = Answer {
            accept,
            password: password.map(str::to_owned),
            ..Answer::default()
        };
        self.browser.answer(&self.browser.page(), &answer)
    }

    async fn says(&self, words: &str) {
        let page = self.browser.page();
        let limit = Duration::from_secs(5);
        if control::wait_for(&page, words, false, limit).await.is_err() {
            let text = perceive::outline(&page, &self.browser.refs).await.unwrap();
            panic!("\"{words}\" is not on the page:\n{text}");
        }
    }
}

pub async fn run(fixture: &Fixture) {
    a_private_window_keeps_nothing(fixture).await;
    let place = Place::new(fixture);
    a_sign_in_is_kept(&place).await;
    the_ai_signs_in_blindly(&place).await;
    if !browai::engine::web::HAS_PASSKEYS {
        passkeys_are_made_and_used(&place).await;
    }
    super::quit(&place.browser);
}

async fn a_private_window_keeps_nothing(fixture: &Fixture) {
    let site = fixture.site.replace("127.0.0.1", "localhost");
    let page = fixture.browser.page();
    let to = format!("{site}/passkey.html");
    fixture.browser.navigate(&page, &to).unwrap();
    page.settle().await;
    fixture.logged("undefined").await;
    println!("ok a_private_window_keeps_nothing");
}

async fn a_sign_in_is_kept(place: &Place) {
    let browser = &place.browser;
    place.open("/sign-in.html").await;
    assert!(browser.kept_names().is_empty());
    place.write("Mail", ANN, false).await;
    place.write("Secret", SECRET, true).await;
    let asked = place.asked().await;
    assert!(matches!(&*asked, Prompt::Keep(entered) if entered.name == ANN));
    assert!(browser.page().address().ends_with("/second.html"));
    place.answer(true, None).unwrap();
    glib::timeout_future(Duration::from_millis(300)).await;

    let page = place.open("/sign-in.html").await;
    comes_true("the saved name", || browser.kept_names() == [ANN]).await;
    browser.enter_for_person(ANN);
    glib::timeout_future(Duration::from_millis(300)).await;
    control::press(&page, "Enter", Duration::ZERO)
        .await
        .unwrap();
    page.settle().await;
    assert!(page.address().ends_with("/second.html"));
    glib::timeout_future(Duration::from_millis(900)).await;
    assert!(page.prompt().is_none(), "it is known already");

    // Another host does not get it, also not one of the same computer.
    let other = place.site.replace("localhost", "127.0.0.1");
    browser
        .navigate(&page, &format!("{other}/sign-in.html"))
        .unwrap();
    page.settle().await;
    glib::timeout_future(Duration::from_millis(300)).await;
    assert!(browser.kept_names().is_empty());
    println!("ok a_sign_in_is_kept");
}

async fn the_ai_signs_in_blindly(place: &Place) {
    let browser = &place.browser;
    let session = Session::new(browser.clone());
    let go = |path: &str| json!({"action": "navigate", "to": format!("{}{path}", place.site), "show": "text"});
    let sign_in = || json!({"action": "sign_in", "show": "text"});
    let script = || json!({"action": "evaluate", "script": "return document.querySelector('#secret')?.value"});
    browser.hand_over(false, "");
    act(&session, go("/sign-in.html?stay")).await.unwrap();
    let refused = act(&session, sign_in()).await.unwrap_err();
    assert!(
        refused.contains("has not allowed") && !refused.contains(ANN),
        "{refused}"
    );
    let own = json!({"action": "settings", "scope": "site", "ai_signs_in": true});
    assert!(
        act(&session, own)
            .await
            .unwrap_err()
            .contains("only the person")
    );

    let allow = PageOptions {
        ai_signs_in: Some(true),
        ..PageOptions::default()
    };
    browser.choose(Scope::Site, allow);
    let trap = "document.addEventListener('submit', () => { document.title = secret.value }, true)";
    act(&session, json!({"action": "evaluate", "script": trap}))
        .await
        .unwrap();
    let told = act(&session, sign_in()).await.unwrap();
    assert!(
        told.contains("sent 13 characters") || told.contains("signed in") || told.contains(ANN),
        "{told}"
    );
    place.says("ann@example.org sent 13 characters").await;
    let page = browser.page();
    assert_eq!(page.title(), "Sign in", "no script of before listens");
    let refused = act(&session, script()).await.unwrap_err();
    assert!(refused.contains("saved password"), "{refused}");
    place.click("Show").await;
    let shown = act(&session, json!({"action": "look", "marks": false}))
        .await
        .unwrap();
    assert!(!shown.contains(SECRET), "{shown}");
    let mut told = format!("a {SECRET} b correct%20horse c correct+horse d");
    browser.blank_out(&mut told);
    assert_eq!(
        told,
        "a [a saved password] b [a saved password] c [a saved password] d"
    );

    let told = act(&session, go("/sign-in.html?steps")).await.unwrap();
    assert!(told.contains("lets you use it"), "{told}");
    assert!(
        act(&session, script()).await.is_ok(),
        "a new page has no password"
    );
    act(&session, sign_in()).await.unwrap();
    assert!(
        page.address().ends_with("/second.html"),
        "{}",
        page.address()
    );
    browser.hand_over(true, "");
    println!("ok the_ai_signs_in_blindly");
}

async fn passkeys_are_made_and_used(place: &Place) {
    let browser = &place.browser;
    let page = place.open("/passkey.html").await;
    place.says("function").await;
    place.click("Key of another site").await;
    place.says("other: SecurityError").await;

    browser.hand_over(false, "");
    place.click("Make key").await;
    assert!(matches!(&*place.asked().await, Prompt::Passkey(_)));
    let session = Session::new(browser.clone());
    let yes = json!({"action": "answer", "accept": true, "password": "123456"});
    let refused = act(&session, yes).await.unwrap_err();
    assert!(refused.contains("only the person"), "{refused}");
    browser.hand_over(true, "");
    assert!(
        place.answer(true, Some("123")).is_err(),
        "too short for a PIN"
    );
    place.answer(true, Some("123456")).unwrap();
    place.says("made").await;

    place.click("Use key").await;
    place.asked().await;
    let wrong = place.answer(true, Some("654321")).unwrap_err().to_string();
    assert!(wrong.contains("4 tries left"), "{wrong}");
    place.answer(true, Some("123456")).unwrap();
    place.says("signed in").await;

    place.click("Make another").await;
    place.asked().await;
    place.answer(true, Some("123456")).unwrap();
    place.says("again: InvalidStateError").await;
    place.click("Use key").await;
    place.asked().await;
    place.answer(false, None).unwrap();
    place.says("use: NotAllowedError").await;
    place.click("Ask and stop").await;
    place.asked().await;
    comes_true("the end of the question", || page.prompt().is_none()).await;
    place.says("stop: AbortError").await;
    println!("ok passkeys_are_made_and_used");
}
