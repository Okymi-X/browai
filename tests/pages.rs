//! Runs the browser against the fixture site. GTK needs the main thread, so this file
//! has its own `main` instead of the test harness.

mod support;

use browai::browser::Browser;
use browai::config::Config;
use browai::perceive::{self, Survey};
use browai::shell::Shell;
use gtk::glib;
use std::rc::Rc;

struct Fixture {
    browser: Rc<Browser>,
    site: String,
}

impl Fixture {
    async fn open(&self, path: &str) -> Survey {
        let page = self.browser.page();
        self.browser
            .navigate(&page, &format!("{}{path}", self.site))
            .unwrap();
        assert!(page.settle().await, "the page kept loading");
        self.look().await
    }

    async fn look(&self) -> Survey {
        perceive::survey(&self.browser.page(), &self.browser.refs)
            .await
            .unwrap()
    }
}

fn number(survey: &Survey, name: &str) -> Option<u32> {
    survey
        .elements
        .iter()
        .find(|e| e.about.name == name)
        .map(|e| e.number)
}

fn main() {
    let port = support::serve();
    gtk::init().expect("a display is needed");
    let config = Config {
        profile_dir: None,
        hidden: true,
        size: (1280, 800),
        upload_roots: vec![],
        downloads: std::env::temp_dir().join(format!("browai-test-{}", std::process::id())),
        live_tabs: 2,
        open: None,
    };
    let shell = Shell::hidden(config.size);
    let browser = Browser::new(config, shell).unwrap();
    let fixture = Fixture {
        browser,
        site: format!("http://127.0.0.1:{port}"),
    };
    glib::MainContext::default().block_on(async {
        sees_elements_everywhere(&fixture).await;
        reads_and_finds(&fixture).await;
        captures_the_page(&fixture).await;
        idle_tabs_sleep_and_wake(&fixture).await;
    });
    println!("all page tests passed");
}

async fn sees_elements_everywhere(fixture: &Fixture) {
    let survey = fixture.open("/").await;
    for name in [
        "Press me",
        "Shadow button",
        "Frame button",
        "Your name",
        "Fruit",
        "Card",
    ] {
        assert!(number(&survey, name).is_some(), "{name} is missing");
    }
    assert_eq!(
        number(&survey, "Covered"),
        None,
        "a covered button cannot be clicked"
    );
    assert_eq!(
        number(&survey, "Far below"),
        None,
        "it is outside the visible part"
    );
    let secret = survey
        .elements
        .iter()
        .find(|e| e.about.name == "Secret")
        .unwrap();
    assert_eq!(secret.about.state, "filled");
    let button = survey
        .elements
        .iter()
        .find(|e| e.about.name == "Frame button")
        .unwrap();
    assert!(
        (300.0..460.0).contains(&button.point.1),
        "frame offset: {:?}",
        button.point
    );
    let again = fixture.look().await;
    assert_eq!(
        number(&survey, "Frame button"),
        number(&again, "Frame button")
    );
    println!("ok sees_elements_everywhere");
}

async fn reads_and_finds(fixture: &Fixture) {
    let survey = fixture.open("/").await;
    let page = fixture.browser.page();
    let refs = &fixture.browser.refs;
    let text = perceive::outline(&page, refs).await.unwrap();
    let press = format!(
        "[{}] button \"Press me\"",
        number(&survey, "Press me").unwrap()
    );
    for expected in [
        "# Fixture page",
        &press,
        "Shadow button",
        "Text inside the frame.",
        "hidden treasure",
    ] {
        assert!(text.contains(expected), "{expected} is missing in:\n{text}");
    }
    assert!(!text.contains("hunter2"), "a password must not be shown");

    let found = perceive::find(&page, refs, "far BELOW").await.unwrap();
    assert_eq!(found.len(), 1);
    assert!(!found[0].on_screen);
    let target = perceive::locate(&page, refs, found[0].number)
        .await
        .unwrap();
    assert!(
        (0.0..800.0).contains(&target.point.1),
        "it was scrolled into view"
    );

    fixture.open("/second.html").await;
    let stale = perceive::locate(&fixture.browser.page(), refs, found[0].number).await;
    assert!(stale.is_err_and(|e| e.to_string().contains("Look again")));
    println!("ok reads_and_finds");
}

async fn captures_the_page(fixture: &Fixture) {
    fixture.open("/").await;
    let capture = fixture.browser.page().capture().await.unwrap();
    assert_eq!((capture.width(), capture.height()), (1280, 800));
    println!("ok captures_the_page");
}

async fn idle_tabs_sleep_and_wake(fixture: &Fixture) {
    let browser = &fixture.browser;
    fixture.open("/second.html").await;
    fixture.open("/").await;
    let first = browser.tabs()[0].id;
    for _ in 0..2 {
        browser.new_tab();
        fixture.open("/second.html").await;
    }
    let tabs = browser.tabs();
    assert!(
        tabs[0].asleep && !tabs[1].asleep && !tabs[2].asleep,
        "{tabs:?}"
    );
    assert_eq!(tabs[0].title, "Fixture");
    let page = browser.select_tab(first).unwrap();
    page.settle().await;
    assert_eq!(page.title(), "Fixture");
    browser.navigate(&page, "back").unwrap();
    page.settle().await;
    assert_eq!(page.title(), "Second", "history survives sleep");
    println!("ok idle_tabs_sleep_and_wake");
}
