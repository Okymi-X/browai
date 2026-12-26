//! Runs the browser against the fixture site. GTK needs the main thread, so this file
//! has its own `main` instead of the test harness.

mod asked;
mod daily;
mod signing;
mod support;

use browai::ai::session::Session;
use browai::browser::Browser;
use browai::browser::downloads::State;
use browai::control::{self, At, Click, Typing};
use browai::devtools;
use browai::engine::web;
#[cfg(target_os = "linux")]
use browai::engine::web::{WebInspectorExt, WebViewExt};
use browai::page::Page;
use browai::page::prompt::Answer;
use browai::settings::config::Config;
use browai::settings::options::{PageOptions, Scope};
use browai::settings::policy;
#[cfg(target_os = "linux")]
use browai::shell::developer::looks;
use browai::shell::{Shell, style_sheet};
use browai::sight::perceive::{self, Survey};
use gtk::glib;
use gtk::prelude::*;
use serde_json::{Value, json};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};
use support::Scratch;

struct Fixture {
    browser: Rc<Browser>,
    site: String,
    scratch: Scratch,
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

    async fn click(&self, name: &str) -> Rc<Page> {
        let survey = self.look().await;
        let at = At::Ref(number(&survey, name).unwrap_or_else(|| panic!("no {name}")));
        let page = self.browser.page();
        control::click(&self.browser, &page, at, Click::default())
            .await
            .unwrap();
        let page = self.browser.page();
        page.settle().await;
        page
    }

    /// Waits for a line the fixture page writes when something happened.
    async fn logged(&self, line: &str) {
        let page = self.browser.page();
        let limit = Duration::from_secs(3);
        if control::wait_for(&page, line, false, limit).await.is_err() {
            let text = perceive::outline(&page, &self.browser.refs).await.unwrap();
            let (address, title) = (page.address(), page.title());
            panic!("\"{line}\" did not happen at {address} \"{title}\":\n{text}");
        }
    }

    async fn look(&self) -> Survey {
        perceive::survey(&self.browser.page(), &self.browser.refs)
            .await
            .unwrap()
    }

    /// How far down the page is, once it no longer moves.
    async fn depth(&self) -> i64 {
        let mut depth = self.look().await.scroll.y;
        loop {
            glib::timeout_future(Duration::from_millis(150)).await;
            let now = self.look().await.scroll.y;
            if now == depth {
                return depth;
            }
            depth = now;
        }
    }
}

/// For a second browser. Only a program that was started for it can have a hidden one.
fn another_shell(fixture: &Fixture) -> Shell {
    const SIZE: (i32, i32) = (800, 600);
    if fixture.browser.config.hidden {
        Shell::hidden(SIZE)
    } else {
        Shell::window(SIZE)
    }
}

/// Ends a second browser as closing its window does.
fn quit(browser: &Browser) {
    browser.close_all();
    browser.shell.close();
}

fn number(survey: &Survey, name: &str) -> Option<u32> {
    survey
        .elements
        .iter()
        .find(|e| e.about.name == name)
        .map(|e| e.number)
}

fn main() {
    let scratch = Scratch::new("pages");
    signing::use_own_keyring(&scratch.join(""));
    prepare_devices();
    let port = support::serve();
    // The same scenarios run in the visible window, for example under Xvfb.
    let hidden = std::env::var_os("BROWAI_TEST_WINDOW").is_none();
    browai::engine::prepare(hidden);
    gtk::init().expect("a display is needed");
    let uploads = scratch.join("uploads");
    std::fs::create_dir_all(&uploads).unwrap();
    std::fs::write(uploads.join("note.txt"), "hello upload").unwrap();
    let config = Config {
        profile_dir: None,
        hidden,
        size: if hidden { (1280, 800) } else { (1400, 940) },
        upload_roots: vec![uploads.clone()],
        downloads: scratch.join("downloads"),
        device: None,
        live_tabs: Some(2),
        proxy: None,
        bring_checks: false,
        own_checks: false,
        notify: false,
        open: None,
    };
    let shell = if hidden {
        Shell::hidden(config.size)
    } else {
        Shell::window(config.size)
    };
    let browser = Browser::new(config, shell).unwrap();
    browser.attach_ai();
    browser.shell.show();
    if cfg!(windows) && !hidden {
        // Places in the tests need the room of a window of 1280 x 800, which a screen that
        // enlarges everything only has as a whole.
        let windows = gtk::Window::list_toplevels().into_iter();
        let windows = windows.filter_map(|window| window.downcast::<gtk::Window>().ok());
        windows
            .filter(|w| w.is_visible())
            .for_each(|w| w.maximize());
    }
    let fixture = Fixture {
        browser,
        site: format!("http://127.0.0.1:{port}"),
        scratch,
    };
    // One group alone, while working on what it is about.
    let context = glib::MainContext::default();
    match std::env::var("BROWAI_TEST_ONLY").as_deref() {
        Ok("daily") => return context.block_on(daily::run(&fixture)),
        Ok("asked") => return context.block_on(asked::run(&fixture)),
        _ => {}
    }
    context.block_on(async {
        the_window_has_its_look();
        sees_elements_everywhere(&fixture).await;
        reads_and_finds(&fixture).await;
        captures_the_page(&fixture).await;
        idle_tabs_sleep_and_wake(&fixture).await;
        tabs_are_kept_and_grouped(&fixture).await;
        a_profile_comes_back(&fixture).await;
        clicks_reach_every_kind_of_place(&fixture).await;
        types_and_fills_forms(&fixture).await;
        drags_and_scrolls(&fixture).await;
        answers_prompts(&fixture).await;
        uploads_and_downloads(&fixture).await;
        opens_and_refuses_addresses(&fixture).await;
        a_page_cannot_borrow_a_name(&fixture).await;
        a_site_is_prepared_before_it_arrives(&fixture).await;
        sessions_report_and_debug(&fixture).await;
        formats_change_size_and_input(&fixture).await;
        swipes_scroll(&fixture).await;
        devices_have_their_true_size(&fixture).await;
        clicks_land_at_every_zoom(&fixture).await;
        settings_change_pages(&fixture).await;
        a_site_keeps_its_settings(&fixture).await;
        changes_are_told_with_their_reason(&fixture).await;
        sound_and_video_are_told(&fixture).await;
        sites_find_what_they_need(&fixture).await;
        calls_connect(&fixture).await;
        the_ai_gives_no("Camera on", &fixture).await;
        the_ai_gives_no("Share screen", &fixture).await;
        watching_shows_the_moments(&fixture).await;
        crashed_pages_come_back(&fixture).await;
        the_page_asked_for_arrives(&fixture).await;
        busy_pages_are_understood(&fixture).await;
        sign_ins_are_never_shown(&fixture).await;
        signing::run(&fixture).await;
        daily::run(&fixture).await;
        asked::run(&fixture).await;
        human_checks_are_left_to_people(&fixture).await;
        own_checks_can_be_operated(&fixture).await;
        allowed_checks_come_by_themselves(&fixture).await;
        nothing_works_while_the_person_drives(&fixture).await;
        the_person_can_follow_the_steps(&fixture).await;
        faults_are_found_at_every_width(&fixture).await;
        errors_of_the_person_stay_theirs(&fixture).await;
        #[cfg(target_os = "linux")]
        the_inspector_has_its_look();
        the_inspector_stays_in_the_window(&fixture).await;
        questions_go_to_the_person(&fixture).await;
        closing_the_window_asks(&fixture).await;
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
        (0.0..page.size().1).contains(&target.point.1),
        "it was scrolled into view"
    );

    fixture.open("/second.html").await;
    let stale = perceive::locate(&fixture.browser.page(), refs, found[0].number).await;
    assert!(stale.is_err_and(|e| e.to_string().contains("Look again")));
    println!("ok reads_and_finds");
}

async fn captures_the_page(fixture: &Fixture) {
    fixture.open("/").await;
    let page = fixture.browser.page();
    let capture = page.capture().await.unwrap();
    // A picture has every pixel of the screen, of which a point can take several.
    let points = |pixels: i32| f64::from(pixels) / web::density(&page.view);
    let size = (points(capture.width()), points(capture.height()));
    // Where the screen has no whole number of pixels for a point, one can be cut.
    let (width, height) = page.size();
    let is_whole = (size.0 - width).abs() < 1.0 && (size.1 - height).abs() < 1.0;
    assert!(is_whole, "{size:?} of {width} x {height}");
    println!("ok captures_the_page");
}

async fn idle_tabs_sleep_and_wake(fixture: &Fixture) {
    let browser = &fixture.browser;
    fixture.open("/second.html").await;
    fixture.open("/").await;
    let first = browser.tabs()[0].id;
    control::scroll(browser, &browser.page(), None, (0.0, 500.0))
        .await
        .unwrap();
    let scrolled = fixture.depth().await;
    assert!(scrolled > 400);
    for _ in 0..2 {
        browser.new_tab();
        fixture.open("/second.html").await;
    }
    glib::timeout_future(Duration::from_millis(300)).await;
    let tabs = browser.tabs();
    assert!(
        tabs[0].asleep && !tabs[1].asleep && !tabs[2].asleep,
        "{tabs:?}"
    );
    assert_eq!(tabs[0].title, "Fixture");
    let page = browser.select_tab(first).unwrap();
    page.settle().await;
    assert_eq!(page.title(), "Fixture");
    assert_eq!(
        fixture.depth().await,
        scrolled,
        "scroll position survives sleep"
    );
    browser.navigate(&page, "back").unwrap();
    page.settle().await;
    assert_eq!(page.title(), "Second", "history survives sleep");
    let survey = fixture.open("/").await;
    let into = number(&survey, "Your name").map(At::Ref);
    let typing = Typing {
        text: "half done".into(),
        into,
        ..Typing::default()
    };
    control::type_text(browser, &page, &typing).await.unwrap();
    for tab in browser.tabs().iter().skip(1) {
        browser.select_tab(tab.id).unwrap().settle().await;
    }
    glib::timeout_future(Duration::from_millis(300)).await;
    let tabs = browser.tabs();
    assert!(!tabs[0].asleep, "typed text is not thrown away: {tabs:?}");
    browser.select_tab(first).unwrap();
    println!("ok idle_tabs_sleep_and_wake");
}

async fn tabs_are_kept_and_grouped(fixture: &Fixture) {
    let (browser, session) = (&fixture.browser, Session::new(fixture.browser.clone()));
    let survey = fixture.open("/").await;
    let first = browser.active_tab();
    let link = number(&survey, "Second page").unwrap();
    let behind = json!({"action": "click", "ref": link, "button": "middle"});
    act(&session, behind).await.unwrap();
    assert_eq!(browser.active_tab(), first, "a middle click stays here");
    let second = browser.tabs().last().unwrap().id;
    assert_ne!(second, first);

    let tabs = |what: &str, id: u32| json!({"action": "tabs", "do": what, "id": id});
    act(&session, tabs("split", second)).await.unwrap();
    glib::timeout_future(Duration::from_millis(300)).await;
    let half = browser.page().size().0;
    assert!(half < 700.0, "two pages share the window, {half}");
    fixture.click("Press me").await;
    fixture.logged("pressed true 1").await;
    act(&session, tabs("switch", second)).await.unwrap();
    assert!(browser.is_split(), "both stay on screen");
    assert_eq!(browser.page().title(), "Second");
    act(&session, tabs("unsplit", 0)).await.unwrap();

    act(&session, tabs("pin", first)).await.unwrap();
    let work = json!({"action": "tabs", "do": "space", "to": "Work"});
    act(&session, work).await.unwrap();
    let listed: Vec<u32> = browser.listed().iter().map(|tab| tab.id).collect();
    assert_eq!(listed.len(), 2, "the pinned tab and an empty one");
    assert!(listed.contains(&first) && !listed.contains(&second));
    let list = act(&session, json!({"action": "tabs"})).await.unwrap();
    assert!(
        list.contains("Space \"Work\"") && list.contains("(pinned)"),
        "{list}"
    );

    act(&session, tabs("close", second)).await.unwrap();
    act(&session, json!({"action": "tabs", "do": "reopen"}))
        .await
        .unwrap();
    assert_eq!(browser.page().title(), "Second");
    assert_eq!(browser.spaces()[0].id, browser.current_space());

    act(&session, json!({"action": "library", "what": "keep"}))
        .await
        .unwrap();
    let marks = json!({"action": "library", "what": "bookmarks", "filter": "second"});
    assert!(act(&session, marks).await.unwrap().contains("/second.html"));
    let visits = json!({"action": "library", "what": "history"});
    assert!(
        act(&session, visits)
            .await
            .unwrap()
            .contains("/second.html")
    );

    let work = browser.spaces()[1].id;
    browser.remove_space(work).unwrap();
    browser.pin_tab(first, false).unwrap();
    for tab in browser.tabs() {
        if tab.id != first {
            browser.close_tab(tab.id).unwrap();
        }
    }
    println!("ok tabs_are_kept_and_grouped");
}

/// A second browser with a profile on disk, closed and started again.
async fn a_profile_comes_back(fixture: &Fixture) {
    let profile = fixture.scratch.join("profile");
    let start = |ai: bool| {
        let config = Config {
            profile_dir: Some(profile.clone()),
            hidden: fixture.browser.config.hidden,
            ..fixture.browser.config.clone()
        };
        let browser = Browser::new(config, another_shell(fixture)).unwrap();
        if ai {
            browser.attach_ai();
        } else {
            browser.hand_over(true, "");
        }
        browser.restore_tabs();
        browser
    };
    let person = start(false);
    let address = |path: &str| format!("{}{path}", fixture.site);
    let ordinary = person.page();
    person
        .navigate(&ordinary, &address("/second.html"))
        .unwrap();
    ordinary.settle().await;
    let pinned = person.new_tab();
    person.navigate(&pinned, &address("/frame.html")).unwrap();
    pinned.settle().await;
    person.pin_tab(person.active_tab(), true).unwrap();
    quit(&person);
    drop((person, ordinary, pinned));

    let ai = start(true);
    let tabs = ai.tabs();
    assert_eq!(tabs.len(), 1, "an AI gets the pinned tab only");
    assert!(tabs[0].asleep && tabs[0].address.ends_with("/frame.html"));
    assert!(
        ai.library.history("", false, 9).is_empty(),
        "nor their history"
    );
    quit(&ai);
    drop(ai);

    let again = start(false);
    assert_eq!(again.tabs().len(), 2, "the person gets everything back");
    assert_eq!(again.library.history("second", true, 9).len(), 1);
    let page = again.select_tab(again.tabs()[0].id).unwrap();
    page.settle().await;
    assert!(page.address().starts_with(&fixture.site));
    quit(&again);
    drop((again, page));
    println!("ok a_profile_comes_back");
}

async fn clicks_reach_every_kind_of_place(fixture: &Fixture) {
    fixture.open("/").await;
    fixture.click("Press me").await;
    fixture.logged("pressed true 1").await;
    fixture.click("Drawn switch").await;
    fixture.logged("switch true").await;
    fixture.click("Tiny choice").await;
    fixture.logged("tiny").await;
    fixture.click("Shadow button").await;
    fixture.logged("shadow").await;
    fixture.click("Frame button").await;
    fixture.logged("Frame pressed true").await;
    let page = fixture.browser.page();
    let far = perceive::find(&page, &fixture.browser.refs, "Far below")
        .await
        .unwrap()[0]
        .number;
    control::click(&fixture.browser, &page, At::Ref(far), Click::default())
        .await
        .unwrap();
    fixture.logged("deep").await;
    println!("ok clicks_reach_every_kind_of_place");
}

async fn types_and_fills_forms(fixture: &Fixture) {
    let survey = fixture.open("/").await;
    let (browser, page) = (&fixture.browser, fixture.browser.page());
    let at = |name: &str| Some(At::Ref(number(&survey, name).unwrap()));
    let typing = |text: &str, into, replace, submit| Typing {
        text: text.into(),
        into,
        replace,
        submit,
    };
    control::type_text(
        browser,
        &page,
        &typing("wrong", at("Your name"), false, false),
    )
    .await
    .unwrap();
    let name = "Zo\u{eb} O'Neil @#{}<> \u{4f60}\u{597d}";
    control::type_text(browser, &page, &typing(name, at("Your name"), true, true))
        .await
        .unwrap();
    fixture.logged(&format!("submitted {name}")).await;
    control::type_text(
        browser,
        &page,
        &typing("2026-12-24", at("Day"), false, false),
    )
    .await
    .unwrap();
    fixture.logged("day 2026-12-24").await;
    let fruit = number(&survey, "Fruit").unwrap();
    control::choose(browser, &page, fruit, &["Pear".into()])
        .await
        .unwrap();
    fixture.logged("fruit Pear").await;
    assert!(
        control::choose(browser, &page, fruit, &["Rock".into()])
            .await
            .is_err()
    );
    control::press(&page, "ctrl+k", Duration::ZERO)
        .await
        .unwrap();
    fixture.logged("key ctrl+k KeyK").await;
    let frame = Some(At::Ref(number(&survey, "Frame field").unwrap()));
    control::type_text(browser, &page, &typing("inside", frame, false, false))
        .await
        .unwrap();
    let field = fixture.look().await;
    let field = field
        .elements
        .iter()
        .find(|e| e.about.name == "Frame field")
        .unwrap();
    assert_eq!(field.about.state, "value \"inside\"");
    println!("ok types_and_fills_forms");
}

async fn drags_and_scrolls(fixture: &Fixture) {
    fixture.open("/").await;
    let (browser, page) = (&fixture.browser, fixture.browser.page());
    let path = [
        At::Image(460.0, 400.0),
        At::Image(500.0, 450.0),
        At::Image(560.0, 420.0),
    ];
    control::drag(browser, &page, &path).await.unwrap();
    fixture.logged("20,20 120,40").await;
    let card = [At::Image(740.0, 400.0), At::Image(880.0, 420.0)];
    control::drag(browser, &page, &card).await.unwrap();
    fixture.logged("dropped card").await;
    // The same held step by step, looking in between.
    let session = Session::new(browser.clone());
    let mouse = async |step: Value| {
        let mut fields = step;
        fields["action"] = "mouse".into();
        fields["show"] = "brief".into();
        act(&session, fields).await
    };
    let start = json!({"do": "press", "x": 470, "y": 410});
    mouse(start.clone()).await.unwrap();
    assert!(mouse(start).await.unwrap_err().contains("still held"));
    mouse(json!({"x": 520, "y": 430, "seconds": 0.2}))
        .await
        .unwrap();
    fixture.look().await;
    let click = json!({"action": "click", "x": 500, "y": 400});
    assert!(
        act(&session, click)
            .await
            .unwrap_err()
            .contains("still held")
    );
    mouse(json!({"do": "release", "x": 600, "y": 440}))
        .await
        .unwrap();
    fixture.logged("30,30 160,60").await;
    let nothing = mouse(json!({"do": "release"})).await.unwrap_err();
    assert!(nothing.contains("no mouse button"), "{nothing}");
    control::scroll(browser, &page, None, (0.0, 600.0))
        .await
        .unwrap();
    page.settle().await;
    let moved = fixture.depth().await;
    assert!((560..=640).contains(&moved), "asked for 600, moved {moved}");
    println!("ok drags_and_scrolls");
}

async fn answers_prompts(fixture: &Fixture) {
    fixture.open("/").await;
    let browser = &fixture.browser;
    let page = fixture.click("Ask").await;
    assert!(page.is_frozen() && page.prompt().unwrap().describe().contains("Delete it?"));
    browser
        .answer(
            &page,
            &Answer {
                accept: true,
                ..Answer::default()
            },
        )
        .unwrap();
    fixture.logged("confirm true").await;
    let page = fixture.click("Ask age").await;
    browser
        .answer(
            &page,
            &Answer {
                text: Some("41".into()),
                ..Answer::default()
            },
        )
        .unwrap();
    fixture.logged("prompt 41").await;
    let page = fixture.click("Where am I").await;
    assert!(page.prompt().unwrap().describe().contains("location"));
    browser.answer(&page, &Answer::default()).unwrap();
    fixture.logged("geo 1").await;
    let page = fixture.click("Fruit").await;
    assert!(
        page.prompt()
            .unwrap()
            .describe()
            .contains("Apple / Pear / Plum")
    );
    browser
        .answer(
            &page,
            &Answer {
                option: Some("Plum".into()),
                ..Answer::default()
            },
        )
        .unwrap();
    fixture.logged("fruit Plum").await;
    assert!(
        browser.answer(&page, &Answer::default()).is_err(),
        "nothing is open now"
    );

    browser
        .navigate(&page, &format!("{}/private", fixture.site))
        .unwrap();
    page.settle().await;
    assert!(page.prompt().unwrap().describe().contains("vault"));
    let sign_in = Answer {
        user: Some("ann".into()),
        password: Some("pw".into()),
        ..Answer::default()
    };
    browser.answer(&page, &sign_in).unwrap();
    fixture.logged("welcome ann").await;
    println!("ok answers_prompts");
}

async fn uploads_and_downloads(fixture: &Fixture) {
    fixture.open("/").await;
    let browser = &fixture.browser;
    let page = fixture.click("File").await;
    let file = browser.config.upload_roots[0].join("note.txt");
    let files = vec![policy::upload(file.to_str().unwrap(), &browser.config.upload_roots).unwrap()];
    browser
        .answer(
            &page,
            &Answer {
                files,
                ..Answer::default()
            },
        )
        .unwrap();
    fixture.logged("file note.txt hello upload").await;

    fixture.click("Download report").await;
    let saved = browser.downloads.files();
    for _ in 0..40 {
        if *saved[0].state.borrow() == State::Done {
            break;
        }
        glib::timeout_future(Duration::from_millis(50)).await;
    }
    let path = saved[0].path.borrow().clone();
    assert_eq!(path.parent(), Some(browser.config.downloads.as_path()));
    assert_eq!(std::fs::read_to_string(path).unwrap(), "report body");
    println!("ok uploads_and_downloads");
}

async fn opens_and_refuses_addresses(fixture: &Fixture) {
    fixture.open("/").await;
    let before = fixture.browser.tabs().len();
    let page = fixture.click("Mail").await;
    assert!(
        page.take_notes()
            .iter()
            .any(|note| note.contains("mailto:a@b.test"))
    );
    let page = fixture.click("Open in new tab").await;
    assert_eq!(page.title(), "Second");
    assert_eq!(fixture.browser.tabs().len(), before + 1);
    assert!(
        number(&fixture.look().await, "Home").is_some(),
        "the new tab can be read"
    );
    let closed = Rc::downgrade(&page);
    drop(page);
    let id = fixture
        .browser
        .tabs()
        .into_iter()
        .find(|tab| tab.active)
        .unwrap()
        .id;
    fixture.browser.close_tab(id).unwrap();
    fixture.browser.page().settle().await;
    assert!(
        number(&fixture.look().await, "Press me").is_some(),
        "and so can its opener"
    );
    comes_true("the closed page is freed", || closed.strong_count() == 0).await;

    // The engine does not treat "localhost" as secure, like any plain http site.
    let plain = fixture.site.replace("127.0.0.1", "localhost");
    fixture
        .browser
        .navigate(&fixture.browser.page(), &plain)
        .unwrap();
    fixture.browser.page().settle().await;
    assert!(number(&fixture.look().await, "Press me").is_some());

    // Every engine refuses this port, but not every one says so.
    let session = Session::new(fixture.browser.clone());
    let refused = json!({"action": "navigate", "to": "http://127.0.0.1:9/"});
    let told = act(&session, refused).await.unwrap_err();
    assert!(
        told.starts_with("http://127.0.0.1:9/ did not open: "),
        "{told}"
    );
    println!("ok opens_and_refuses_addresses");
}

/// While a page is on its way, everything goes by the one that is still shown. Otherwise a
/// site could pass for another by sending the page there slowly.
async fn a_page_cannot_borrow_a_name(fixture: &Fixture) {
    let (browser, site) = (&fixture.browser, &fixture.site);
    let run = |script: &'static str| async move {
        let session = Session::new(browser.clone());
        let action = json!({"action": "evaluate", "script": script, "show": "none"});
        act(&session, action).await.unwrap();
    };
    fixture.open("/second.html").await;
    let page = browser.page();
    let first = format!("{site}/second.html");
    hop(&page);
    comes_true("the redirect is on its way", || {
        page.coming_address().contains("localhost")
    })
    .await;
    assert_eq!(
        (page.address(), page.place()),
        (first.clone(), first.clone())
    );
    comes_true("the late page is shown", || {
        page.address().ends_with("/late")
    })
    .await;

    browser.navigate(&page, &first).unwrap();
    assert_eq!(page.place(), first, "what the person typed shows at once");
    assert!(page.address().ends_with("/late"), "but it is not there yet");
    page.settle().await;
    let part = format!("{first}#part");
    browser.navigate(&page, &part).unwrap();
    comes_true("the address follows", || page.address() == part).await;
    run("history.pushState(0, '', '/pushed')").await;
    comes_true("the pushed address is shown", || {
        page.place() == format!("{site}/pushed")
    })
    .await;
    run("history.replaceState(0, '', '/replaced')").await;
    comes_true("the replaced address is shown", || {
        page.place() == format!("{site}/replaced")
    })
    .await;
    let unused = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let silent = format!("http://{}/", unused.local_addr().unwrap());
    drop(unused);
    browser.navigate(&page, &silent).unwrap();
    page.settle().await;
    assert_eq!(page.place(), silent, "nothing answers there");
    println!("ok a_page_cannot_borrow_a_name");
}

/// Follows a redirect to a page of another host that takes its time.
fn hop(page: &Page) {
    begin_script(page, "location.href = '/hop'");
}

/// Runs a script in the page and does not wait for it.
fn begin_script(page: &Page, script: &'static str) {
    let view = page.view.clone();
    glib::spawn_future_local(async move { web::run_script(&view, script).await });
}

/// Gives pages a camera and a screen that the engine draws itself.
#[cfg(target_os = "linux")]
fn pretend_devices(page: &Page) {
    use webkit2gtk::SettingsExt;
    let settings = WebViewExt::settings(&page.view).unwrap();
    settings.set_enable_mock_capture_devices(true);
}

/// Here the engine is told so when it starts; see `prepare_devices`.
#[cfg(windows)]
fn pretend_devices(_: &Page) {}

/// Before any thread starts.
fn prepare_devices() {
    let name = "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS";
    // SAFETY: among the first things `main` does, so nothing else reads the environment yet.
    unsafe { std::env::set_var(name, "--use-fake-device-for-media-stream") }
}

/// Its settings are also on when a redirect leads there, which nobody knows beforehand.
async fn a_site_is_prepared_before_it_arrives(fixture: &Fixture) {
    let session = Session::new(fixture.browser.clone());
    let set = |action: Value| act(&session, action);
    for (scripts, title) in [(true, "Late and alive"), (false, "Late")] {
        fixture.open("/second.html").await;
        let page = fixture.browser.page();
        hop(&page);
        comes_true("the late page is shown", || {
            page.address().ends_with("/late")
        })
        .await;
        page.settle().await;
        assert_eq!(page.title(), title);
        let change = json!({"action": "settings", "for": "site", "javascript": !scripts});
        set(change).await.unwrap();
    }
    set(json!({"action": "settings", "for": "site", "reset": true}))
        .await
        .unwrap();
    println!("ok a_site_is_prepared_before_it_arrives");
}

async fn act(session: &Session, action: Value) -> Result<String, String> {
    let action = serde_json::from_value(action).expect("a valid action");
    session
        .perform(action, false)
        .await
        .map(|reply| reply.text)
        .map_err(|error| format!("{error:#}"))
}

async fn sessions_report_and_debug(fixture: &Fixture) {
    let session = Session::new(fixture.browser.clone());
    let opened = act(&session, json!({"action": "navigate", "to": fixture.site}))
        .await
        .unwrap();
    assert!(
        opened.contains("\"Fixture\"") && opened.contains("Press me"),
        "{opened}"
    );
    let zoomed = json!({"action": "look", "region": [440, 380, 200, 120]});
    act(&session, zoomed).await.unwrap();
    let dot = json!({"action": "click", "x": 300, "y": 150, "show": "brief"});
    act(&session, dot).await.unwrap();
    fixture.logged("stroke 1 100,50").await;

    let sum = json!({"action": "evaluate", "script": "return {sum: await Promise.resolve(1 + 2)}"});
    assert_eq!(act(&session, sum).await.unwrap(), "{\"sum\":3}");
    let broken = json!({"action": "evaluate", "script": "return nope()"});
    assert!(act(&session, broken).await.unwrap_err().contains("nope"));
    let dialog = json!({"action": "evaluate", "script": "alert('hi')"});
    assert!(
        act(&session, dialog)
            .await
            .unwrap()
            .contains("alert dialog: \"hi\"")
    );
    let look = act(&session, json!({"action": "look"})).await.unwrap_err();
    assert!(look.contains("waiting for an answer"), "{look}");
    act(&session, json!({"action": "answer", "accept": true}))
        .await
        .unwrap();

    let network = act(
        &session,
        json!({"action": "inspect", "what": "network", "filter": "frame.html"}),
    )
    .await
    .unwrap();
    assert!(network.contains("200 text/html"), "{network}");
    let id: u32 = network.split(' ').next().unwrap().parse().unwrap();
    let body = act(
        &session,
        json!({"action": "inspect", "what": "response", "id": id}),
    )
    .await
    .unwrap();
    assert!(body.contains("did not keep this body"), "{body}");
    let main = json!({"action": "inspect", "what": "network", "filter": "GET 200 text/html"});
    let id: u32 = act(&session, main)
        .await
        .unwrap()
        .split(' ')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let body = act(
        &session,
        json!({"action": "inspect", "what": "response", "id": id}),
    )
    .await
    .unwrap();
    assert!(body.contains("<title>Fixture"), "{body}");

    for format in ["pdf", "mhtml", "jpeg"] {
        let saved = act(&session, json!({"action": "save", "format": format}))
            .await
            .unwrap();
        let file = saved.trim_start_matches("saved ");
        let size = std::fs::metadata(file).unwrap().len();
        assert!(size > 1000, "{format} has {size} bytes");
        // Only the desktop of Linux hears of what is printed.
        #[cfg(target_os = "linux")]
        if format == "pdf" {
            stays_off_the_recent_files(file).await;
        }
    }
    act(&session, json!({"action": "settings", "size": "390x844"}))
        .await
        .unwrap();
    act(&session, json!({"action": "navigate", "to": "reload"}))
        .await
        .unwrap();
    let width = json!({"action": "evaluate", "script": "return innerWidth"});
    assert_eq!(act(&session, width).await.unwrap(), "390");
    act(
        &session,
        json!({"action": "settings", "size": "auto", "clear_data": true}),
    )
    .await
    .unwrap();
    println!("ok sessions_report_and_debug");
}

/// The desktop lists every printed file as recent, except those of a private window.
#[cfg(target_os = "linux")]
async fn stays_off_the_recent_files(file: &str) {
    let address = glib::filename_to_uri(file, None).unwrap();
    let recent = gtk::RecentManager::default().unwrap();
    let changes = Rc::new(Cell::new(0));
    let counter = changes.clone();
    let watch = recent.connect_changed(move |_| counter.set(counter.get() + 1));
    glib::timeout_future(Duration::from_millis(900)).await;
    recent.disconnect(watch);
    assert!(changes.get() > 0, "GTK did not list the file at all");
    assert!(!recent.has_item(&address), "{address} is still listed");
}

/// A place on a device, which is shown smaller where the screen has no room for all of it.
fn part_of(page: &Page, across: f64, down: f64) -> Value {
    let (width, height) = page.size();
    json!({"x": width * across, "y": height * down})
}

async fn formats_change_size_and_input(fixture: &Fixture) {
    let session = Session::new(fixture.browser.clone());
    let run = |script: &str| json!({"action": "evaluate", "script": script});
    fixture.open("/touch.html").await;
    fixture.click("Tap me").await;
    fixture.logged("click mouse only").await;
    let phone = json!({"action": "settings", "device": "phone"});
    let shown = act(&session, phone).await.unwrap();
    assert!(
        shown.contains("Shown as on this device: iPhone 17e."),
        "{shown}"
    );
    assert_eq!(
        act(&session, run("return innerWidth")).await.unwrap(),
        "390"
    );
    let agent = act(&session, run("return navigator.userAgent"))
        .await
        .unwrap();
    assert!(agent.contains("iPhone"), "{agent}");

    fixture.click("Tap me").await;
    fixture.logged("click after touch").await;
    let survey = fixture.look().await;
    let field = number(&survey, "Field").unwrap();
    let typing = json!({"action": "type", "ref": field, "text": "hi", "submit": true});
    act(&session, typing).await.unwrap();
    fixture.logged("entered hi").await;
    let page = fixture.browser.page();
    let path = [part_of(&page, 0.8, 0.6), part_of(&page, 0.15, 0.6)];
    let swipe = json!({"action": "drag", "path": path});
    act(&session, swipe).await.unwrap();
    fixture.logged("swiped left").await;

    let turned = json!({"action": "settings", "sideways": true});
    act(&session, turned).await.unwrap();
    glib::timeout_future(Duration::from_millis(300)).await;
    assert_eq!(
        act(&session, run("return innerWidth")).await.unwrap(),
        "844"
    );
    let back = json!({"action": "settings", "device": "desktop", "sideways": false});
    act(&session, back).await.unwrap();
    let agent = act(&session, run("return navigator.userAgent"))
        .await
        .unwrap();
    assert!(!agent.contains("iPhone"), "{agent}");
    fixture.click("Tap me").await;
    fixture.logged("click mouse only").await;
    println!("ok formats_change_size_and_input");
}

async fn swipes_scroll(fixture: &Fixture) {
    let session = Session::new(fixture.browser.clone());
    fixture.open("/touch.html").await;
    act(&session, json!({"action": "settings", "device": "phone"}))
        .await
        .unwrap();
    let script = "document.body.style.height = '4000px'; window.clicks = 0;
        addEventListener('click', () => clicks++)";
    act(&session, json!({"action": "evaluate", "script": script}))
        .await
        .unwrap();
    let page = fixture.browser.page();
    let path = [part_of(&page, 0.7, 0.8), part_of(&page, 0.7, 0.25)];
    act(&session, json!({"action": "drag", "path": path}))
        .await
        .unwrap();
    let ask = json!({"action": "evaluate", "script": "return [scrollY > 300, clicks]"});
    let there = act(&session, ask).await.unwrap();
    assert_eq!(there, "[true,0]", "a swipe scrolls and is no tap");
    act(&session, json!({"action": "settings", "device": "desktop"}))
        .await
        .unwrap();
    println!("ok swipes_scroll");
}

/// Every device has its true size, also where the window has no room for it.
async fn devices_have_their_true_size(fixture: &Fixture) {
    let session = Session::new(fixture.browser.clone());
    let ask = "return [innerWidth, innerHeight, matchMedia(`(width: ${innerWidth}px)`).matches, \
               navigator.userAgent.includes('Android')].join()";
    fixture.open("/touch.html").await;
    for (device, sideways, unfolded, expected) in [
        ("iPhone 16 Pro Max", false, false, "440,956,true,false"),
        ("iPhone Duo", false, false, "382,618,true,false"),
        ("iPhone Duo", false, true, "951,620,true,false"),
        ("iPhone Duo", true, true, "669,902,true,false"),
        ("Galaxy Z Fold7", false, true, "750,832,true,true"),
        ("iPad Pro 13", false, false, "1032,1376,true,false"),
        ("iPad Pro 13", true, false, "1376,1032,true,false"),
    ] {
        let set = json!({"action": "settings", "device": device, "sideways": sideways,
            "unfolded": unfolded});
        act(&session, set).await.unwrap();
        let ask = json!({"action": "evaluate", "script": ask});
        let mut seen = String::new();
        for _ in 0..40 {
            glib::timeout_future(Duration::from_millis(50)).await;
            seen = act(&session, ask.clone()).await.unwrap();
            // The height may miss a pixel where the page is shown smaller.
            if close(&seen, expected) {
                break;
            }
        }
        assert!(close(&seen, expected), "{device}: {seen}, not {expected}");
        fixture.click("Tap me").await;
        fixture.logged("click after touch").await;
    }
    let wrong = json!({"action": "settings", "device": "Nokia 3310"});
    let error = act(&session, wrong).await.unwrap_err();
    assert!(error.contains("Galaxy Z Fold7"), "{error}");
    let back = json!({"action": "settings", "device": "desktop", "sideways": false,
        "unfolded": false});
    act(&session, back).await.unwrap();
    println!("ok devices_have_their_true_size");
}

fn close(seen: &str, expected: &str) -> bool {
    let apart = |text: &str| {
        text.trim_matches('"')
            .split(',')
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let (seen, expected) = (apart(seen), apart(expected));
    let height = |parts: &[String]| parts[1].parse::<i32>().unwrap_or(0);
    seen.len() == expected.len()
        && seen[0] == expected[0]
        && seen[2..] == expected[2..]
        && (height(&seen) - height(&expected)).abs() <= 2
}

async fn clicks_land_at_every_zoom(fixture: &Fixture) {
    let session = Session::new(fixture.browser.clone());
    for zoom in [0.5, 1.1, 1.0] {
        let change = json!({"action": "settings", "zoom": zoom});
        act(&session, change).await.unwrap();
        fixture.open("/").await;
        fixture.click("Press me").await;
        fixture.logged("pressed true 1").await;
        fixture.click("Frame button").await;
        fixture.logged("Frame pressed true").await;
        let survey = fixture.look().await;
        let card = At::Ref(number(&survey, "Card").unwrap());
        let path = [card, At::Image(830.0 * zoom, 420.0 * zoom)];
        let page = fixture.browser.page();
        control::drag(&fixture.browser, &page, &path).await.unwrap();
        fixture.logged("dropped card").await;
    }
    let far = json!({"action": "settings", "zoom": 40});
    assert!(
        act(&session, far)
            .await
            .unwrap_err()
            .contains("zoom must be")
    );
    println!("ok clicks_land_at_every_zoom");
}

/// The lines of a reply that tell a change with this text.
fn told<'a>(reply: &'a str, text: &str) -> &'a str {
    let line = reply
        .lines()
        .find(|line| line.trim_start().starts_with('+') && line.contains(text));
    line.unwrap_or_else(|| panic!("nothing told about {text}:\n{reply}"))
}

async fn changes_are_told_with_their_reason(fixture: &Fixture) {
    let session = Session::new(fixture.browser.clone());
    let site = &fixture.site;
    let open = json!({"action": "navigate", "to": format!("{site}/live.html"), "show": "text"});
    let first = act(&session, open).await.unwrap();
    assert!(!first.contains("Changed since"), "{first}");
    assert!(first.contains("Section: \"Shop\""), "{first}");
    let click = async |name: &str| {
        let number = number(&fixture.look().await, name).unwrap();
        act(
            &session,
            json!({"action": "click", "ref": number, "show": "text"}),
        )
        .await
        .unwrap()
    };

    let added = click("Add to cart").await;
    let dialog = told(&added, "dialog");
    assert!(
        dialog.contains("Added") && dialog.contains(", at "),
        "{dialog}"
    );
    assert!(
        dialog.contains("after the answer to GET /slow, which was sent after you clicked"),
        "{dialog}"
    );
    let total = told(&added, "0 items");
    assert!(
        total.contains("is now text \"1 item\" in \"Shop\""),
        "{total}"
    );
    assert!(added.contains("In front: dialog \"Added\""), "{added}");

    // Also when nothing was shown of this page before.
    let again = json!({"action": "navigate", "to": format!("{site}/live.html"), "show": "brief"});
    act(&session, again).await.unwrap();
    let menu = click("Menu").await;
    let shown = told(&menu, "Account settings");
    assert!(
        shown.contains("appeared") && shown.contains("after you clicked"),
        "{shown}"
    );
    let closed = click("Menu").await;
    assert!(told(&closed, "Account settings").contains("went away"));
    assert!(told(&click("Remove offer").await, "Special offer").contains("went away"));
    let calm = act(&session, json!({"action": "look"})).await.unwrap();
    assert!(!calm.contains("Changed since"), "{calm}");

    // What happens while the person drives is theirs.
    fixture.browser.hand_over(true, "");
    let page = fixture.browser.page();
    devtools::evaluate(
        &page,
        "document.getElementById('total').textContent = 'private'",
        devtools::SCRIPT_LIMIT,
    )
    .await
    .unwrap();
    glib::timeout_future(Duration::from_millis(50)).await;
    fixture.browser.hand_over(false, "");
    let after = act(&session, json!({"action": "look"})).await.unwrap();
    assert!(!after.contains("Changed since"), "{after}");
    let story = json!({"action": "inspect", "what": "timeline"});
    let story = act(&session, story).await.unwrap();
    assert!(!story.contains("Add to cart"), "{story}");
    println!("ok changes_are_told_with_their_reason");
}

async fn settings_change_pages(fixture: &Fixture) {
    let session = Session::new(fixture.browser.clone());
    let set = async |mut fields: Value| {
        fields["action"] = "settings".into();
        act(&session, fields).await
    };
    set(json!({"reset": true})).await.unwrap();
    let listed = set(json!({})).await.unwrap();
    assert!(listed.contains("device=desktop"), "{listed}");
    assert!(listed.contains("now: nothing set"), "{listed}");

    fixture.open("/").await;
    let style = json!({"style": "button { visibility: hidden }"});
    set(style).await.unwrap();
    assert_eq!(number(&fixture.look().await, "Press me"), None);
    set(json!({"style": ""})).await.unwrap();
    assert!(number(&fixture.look().await, "Press me").is_some());

    set(json!({"block": ["localhost"]})).await.unwrap();
    assert_eq!(number(&fixture.open("/").await, "Frame button"), None);
    set(json!({"block": ["ads"]})).await.unwrap();
    assert!(number(&fixture.open("/").await, "Frame button").is_some());
    assert!(set(json!({"block": ["a/b"]})).await.is_err());

    set(json!({"refuse": ["location"]})).await.unwrap();
    let page = fixture.click("Where am I").await;
    assert!(page.prompt().is_none());
    fixture.logged("geo 1").await;

    set(json!({"languages": ["fr-FR", "en"]})).await.unwrap();
    fixture.open("/language").await;
    fixture.logged("fr-FR").await;
    set(json!({"languages": []})).await.unwrap();

    fixture.open("/live.html#start").await;
    fixture.logged("NotAllowedError").await;
    set(json!({"autoplay": "allow"})).await.unwrap();
    fixture.open("/second.html").await;
    fixture.open("/live.html#start").await;
    let look = json!({"action": "look", "mode": "text"});
    let playing = act(&session, look).await.unwrap();
    assert!(playing.contains("Media: audio playing"), "{playing}");

    set(json!({"reset": true})).await.unwrap();
    let listed = set(json!({})).await.unwrap();
    assert!(listed.contains("now: nothing set"), "{listed}");
    println!("ok settings_change_pages");
}

/// Also after a restart, and only on that site. The second start goes through a proxy.
async fn a_site_keeps_its_settings(fixture: &Fixture) {
    let profile = fixture.scratch.join("profile-of-sites");
    let start = |proxy: Option<String>| {
        let config = Config {
            profile_dir: Some(profile.clone()),
            hidden: fixture.browser.config.hidden,
            proxy,
            ..fixture.browser.config.clone()
        };
        let browser = Browser::new(config, another_shell(fixture)).unwrap();
        browser.attach_ai();
        browser
    };
    let open = async |browser: &Browser, address: &str| {
        let page = browser.page();
        browser.navigate(&page, address).unwrap();
        page.settle().await;
        page
    };
    let first = start(None);
    open(&first, &format!("{}/second.html", fixture.site)).await;
    let session = Session::new(first.clone());
    let change = json!({"action": "settings", "for": "site", "zoom": 1.5, "block": ["localhost"]});
    act(&session, change).await.unwrap();
    quit(&first);
    drop((session, first));

    let again = start(None);
    let page = open(&again, &fixture.site).await;
    assert_eq!(page.view.zoom_level(), 1.5);
    let survey = perceive::survey(&page, &again.refs).await.unwrap();
    assert_eq!(number(&survey, "Frame button"), None);
    let elsewhere = fixture.site.replace("127.0.0.1", "localhost");
    let page = open(&again, &format!("{elsewhere}/second.html")).await;
    assert_eq!(page.view.zoom_level(), 1.0);
    let text = perceive::outline(&page, &again.refs).await.unwrap();
    assert!(text.contains("Second page"), "{text}");
    quit(&again);
    drop((again, page));

    let far = start(Some(fixture.site.clone()));
    let page = open(&far, "http://shop.example/").await;
    let text = perceive::outline(&page, &far.refs).await.unwrap();
    assert!(text.contains("through the proxy"), "{text}");
    quit(&far);
    drop((far, page));
    println!("ok a_site_keeps_its_settings");
}

async fn sound_and_video_are_told(fixture: &Fixture) {
    let session = Session::new(fixture.browser.clone());
    fixture.open("/live.html").await;
    let play = async || {
        let number = number(&fixture.look().await, "Play sound");
        let click = json!({"action": "click", "ref": number, "show": "text"});
        act(&session, click).await.unwrap()
    };
    let playing = play().await;
    assert!(playing.contains("Media: audio playing, 0:0"), "{playing}");
    let paused = play().await;
    assert!(paused.contains("Media: audio paused"), "{paused}");
    assert!(
        told(&paused, "audio is now paused").contains("after you clicked"),
        "{paused}"
    );
    println!("ok sound_and_video_are_told");
}

/// What sites expect of every browser, and the engine does not give by itself.
async fn sites_find_what_they_need(fixture: &Fixture) {
    let session = Session::new(fixture.browser.clone());
    fixture.open("/clip.html").await;
    let page = fixture.browser.page();
    let script = "const clip = document.querySelector('video');
        for (let i = 0; i < 60 && !clip.error && clip.currentTime < 0.4; i++) await new Promise(r => setTimeout(r, 50));
        return [clip.currentTime > 0, (await navigator.storage.estimate()).quota > 0]";
    let found = act(&session, json!({"action": "evaluate", "script": script})).await;
    let found = found.unwrap();
    assert!(found.contains("[true,true]"), "{found}");
    let mut capture = page.capture().await.unwrap();
    let at = (50 * capture.stride() + 100 * 4) as usize;
    let data = capture.data().unwrap();
    let (blue, green, red) = (data[at], data[at + 1], data[at + 2]);
    assert!(
        red > 200 && green < 60 && blue < 60,
        "{red} {green} {blue}: the video has no picture"
    );
    println!("ok sites_find_what_they_need");
}

/// Not every engine is built with calls; there it only has to say so.
async fn calls_connect(fixture: &Fixture) {
    let session = Session::new(fixture.browser.clone());
    fixture.open("/call.html").await;
    let script = "return [await call(), typeof requestIdleCallback]";
    let call = json!({"action": "evaluate", "script": script});
    let nothing = act(&session, call.clone()).await.unwrap();
    assert_eq!(nothing, r#"["no calls","function"]"#, "off until allowed");
    let theirs = json!({"action": "settings", "for": "site", "calls": true});
    let refused = act(&session, theirs).await.unwrap_err();
    assert!(refused.contains("only the person"), "{refused}");

    let browser = &fixture.browser;
    let calls = |is_on| PageOptions {
        calls: Some(is_on),
        ..PageOptions::default()
    };
    browser.choose(Scope::Site, calls(true));
    fixture.open("/call.html").await;
    let answer = act(&session, call).await.unwrap();
    let is_built_in = browai::engine::can_call();
    let expected = if is_built_in {
        "hello, green"
    } else {
        "no calls"
    };
    assert!(answer.contains(expected), "{answer}");
    browser.choose(Scope::Site, calls(false));
    println!("ok calls_connect: {expected}");
}

async fn the_ai_gives_no(name: &str, fixture: &Fixture) {
    let session = Session::new(fixture.browser.clone());
    fixture.open("/call.html").await;
    let page = fixture.browser.page();
    pretend_devices(&page);
    fixture.click(name).await;
    let told = json!({"action": "evaluate", "script": "return told.textContent"});
    for _ in 0..100 {
        if page.prompt().is_some() {
            break;
        }
        glib::timeout_future(Duration::from_millis(50)).await;
    }
    if page.prompt().is_none() {
        let told = act(&session, told).await.unwrap();
        // The engine of Windows does not always pretend to have a camera.
        assert!(
            cfg!(windows) && told.contains("NotFoundError"),
            "nothing was asked after {name}; the page was told: {told}"
        );
        println!("not tried, as this computer has no camera: the_ai_gives_no: {name}");
        return;
    }
    let allow = json!({"action": "answer", "accept": true});
    let refused = act(&session, allow).await.unwrap_err();
    assert!(refused.contains("only the person"), "{refused}");
    assert!(page.prompt().is_some(), "the person can still answer it");
    let refuse = json!({"action": "answer", "accept": false});
    act(&session, refuse).await.unwrap();
    let told = json!({"action": "wait", "text": "NotAllowedError", "seconds": 5});
    act(&session, told).await.unwrap();
    println!("ok the_ai_gives_no: {name}");
}

async fn watching_shows_the_moments(fixture: &Fixture) {
    let session = Session::new(fixture.browser.clone());
    fixture.open("/live.html").await;
    let watch = async |arguments: serde_json::Value| {
        let mut fields = arguments;
        fields["action"] = "watch".into();
        let action = serde_json::from_value(fields).unwrap();
        session.perform(action, false).await.unwrap()
    };
    let calm = watch(json!({"until": "calm", "seconds": 10})).await;
    assert!(calm.text.contains("until it is calm"), "{}", calm.text);
    assert!(
        calm.images.is_empty(),
        "nothing moved, so there is no strip"
    );

    fixture.click("Start clock").await;
    let change = watch(json!({"until": "change", "seconds": 10})).await;
    assert!(
        change.text.contains("until something changed"),
        "{}",
        change.text
    );
    assert!(
        told(&change.text, "Time is up").contains("by itself"),
        "{}",
        change.text
    );

    fixture.click("Start captions").await;
    let talk = watch(json!({"seconds": 4})).await.text;
    let captions = "text kept changing";
    assert_eq!(talk.matches(captions).count(), 1, "{talk}");
    assert!(
        talk.contains("\"one two\" / \"three four\" / \"five six\""),
        "{talk}"
    );

    fixture.click("Start drawing").await;
    let drawing = watch(json!({"seconds": 4.5, "show": "image"})).await;
    assert_eq!(drawing.images.len(), 2, "{}", drawing.text);
    assert!(
        drawing.text.contains("Moving picture: canvas at 700,175"),
        "{}",
        drawing.text
    );
    assert!(
        drawing
            .images
            .iter()
            .all(|jpeg| jpeg.starts_with(&[0xFF, 0xD8]))
    );
    if let Some(folder) = std::env::var_os("BROWAI_TEST_IMAGES") {
        std::fs::write(
            std::path::Path::new(&folder).join("strip.jpg"),
            &drawing.images[0],
        )
        .unwrap();
    }

    fixture.click("Start clock").await;
    let words = watch(json!({"text": "Go to checkout", "seconds": 0.5})).await;
    assert!(
        words.text.contains("until the time is over"),
        "{}",
        words.text
    );
    println!("ok watching_shows_the_moments");
}

async fn crashed_pages_come_back(fixture: &Fixture) {
    let session = Session::new(fixture.browser.clone());
    fixture.open("/second.html").await;
    let page = fixture.browser.page();
    page.view.terminate_web_process();
    glib::timeout_future(Duration::from_millis(200)).await;
    let look = act(&session, json!({"action": "look"})).await.unwrap();
    assert!(look.contains("crashed and was loaded again"), "{look}");
    assert_eq!(page.title(), "Second");
    page.view.terminate_web_process();
    glib::timeout_future(Duration::from_millis(200)).await;
    let brief = json!({"action": "wait", "seconds": 0, "show": "brief"});
    let again = act(&session, brief).await.unwrap();
    assert!(again.contains("crashed again"), "{again}");
    fixture.open("/").await;
    println!("ok crashed_pages_come_back");
}

/// A page that loads itself again while the next one is on its way takes its place.
async fn the_page_asked_for_arrives(fixture: &Fixture) {
    let session = Session::new(fixture.browser.clone());
    let restless =
        json!({"action": "navigate", "to": format!("{}/restless", fixture.site), "show": "brief"});
    act(&session, restless).await.unwrap();
    let late =
        json!({"action": "navigate", "to": format!("{}/late", fixture.site), "show": "brief"});
    let late = act(&session, late).await.unwrap();
    assert!(late.contains("Late and alive"), "{late}");
    let timeline = json!({"action": "inspect", "what": "timeline"});
    let timeline = act(&session, timeline).await.unwrap();
    let went = timeline
        .lines()
        .filter(|line| line.contains("went to") && line.ends_with("/restless"));
    // The second time may be overtaken by what was asked for, and the engine of Windows does
    // not let the page have its way in the first place.
    assert!((1..=2).contains(&went.count()), "{timeline}");
    println!("ok the_page_asked_for_arrives");
}

async fn busy_pages_are_understood(fixture: &Fixture) {
    let (browser, session) = (&fixture.browser, Session::new(fixture.browser.clone()));
    let go = json!({"action": "navigate", "to": format!("{}/busy", fixture.site), "show": "text"});
    let busy = act(&session, go).await.unwrap();
    for named in [
        "link \"to /second.html#part\"",
        "button \"called open-menu\"",
        "link \"Twice\"",
        "button \"Inside\"",
        "clickable \"Card Inside\"",
        "button \"Buy\" (for \"Red shoe\")",
        "button \"Buy\" (for \"Blue hat\")",
    ] {
        assert!(busy.contains(named), "{named} in {busy}");
    }
    assert!(!busy.contains("clickable \"Twice\""), "{busy}");
    let found = act(&session, json!({"action": "find", "text": "plain"})).await;
    let found = found.unwrap();
    assert!(found.contains("heading \"Plain heading\""), "{found}");
    assert!(found.contains("text \"Plain words\""), "{found}");

    // The request that never ends must not slow down every step from now on.
    glib::timeout_future(Duration::from_secs(3)).await;
    let started = Instant::now();
    let press = json!({"action": "press", "keys": "Tab", "show": "brief"});
    act(&session, press).await.unwrap();
    assert!(started.elapsed() < Duration::from_millis(1500));

    let loose = json!({"action": "evaluate", "script": "document.activeElement.blur()"});
    act(&session, loose).await.unwrap();
    let words = json!({"action": "type", "text": "abc", "show": "brief"});
    let lost = act(&session, words).await.unwrap();
    assert!(lost.contains("no field has the focus"), "{lost}");

    let new = json!({"action": "tabs", "do": "new", "show": "brief"});
    act(&session, new).await.unwrap();
    let front = browser.active_tab();
    let close = json!({"action": "tabs", "do": "close", "show": "brief"});
    let closed = act(&session, close).await.unwrap();
    assert!(closed.contains(&format!("closed tab {front}")), "{closed}");
    println!("ok busy_pages_are_understood");
}

async fn sign_ins_are_never_shown(fixture: &Fixture) {
    let session = Session::new(fixture.browser.clone());
    let to = fixture.site.replace("://", "://ann:pw@") + "/private";
    let go = json!({"action": "navigate", "to": to, "show": "text"});
    let mut told = act(&session, go).await.unwrap();
    assert!(told.contains("\"Private\""), "{told}");
    for what in ["timeline", "network"] {
        let inspect = json!({"action": "inspect", "what": what});
        told += &act(&session, inspect).await.unwrap();
    }
    told += &fixture.browser.page().coming_address();
    assert!(!told.contains("ann:"), "{told}");
    println!("ok sign_ins_are_never_shown");
}

async fn human_checks_are_left_to_people(fixture: &Fixture) {
    let (browser, session) = (&fixture.browser, Session::new(fixture.browser.clone()));
    let go = |path: &str| json!({"action": "navigate", "to": format!("{}{path}", fixture.site), "show": "text"});
    let easy = act(&session, go("/check.html?easy")).await.unwrap();
    assert!(
        easy.contains("You are through") || easy.contains("\"Second\""),
        "{easy}"
    );
    assert!(!easy.contains("HUMAN CHECK"), "{easy}");

    let widget = act(&session, go("/widget.html")).await.unwrap();
    assert!(
        widget.contains("HUMAN CHECK by Cloudflare Turnstile"),
        "{widget}"
    );
    assert!(
        !widget.contains("I am human") && widget.contains("Other button"),
        "{widget}"
    );
    let click = |x: u32, y: u32| json!({"action": "click", "x": x, "y": y, "show": "text"});
    let refused = act(&session, click(100, 60)).await.unwrap_err();
    assert!(refused.contains("Only the person"), "{refused}");
    fixture.click("Other button").await;
    fixture.logged("other").await;
    let solve = "document.querySelector('.cf-turnstile button').click()";
    act(&session, json!({"action": "evaluate", "script": solve}))
        .await
        .unwrap();
    let after = act(&session, json!({"action": "look"})).await.unwrap();
    assert!(!after.contains("HUMAN CHECK"), "{after}");
    let needless = json!({"action": "handoff", "reason": "x", "check": true});
    let answer = act(&session, needless).await.unwrap();
    assert!(answer.contains("no human check"), "{answer}");

    let passes = act(&session, go("/challenge?soon")).await.unwrap();
    assert!(passes.contains("\"Second\""), "{passes}");
    let brief =
        json!({"action": "navigate", "to": format!("{}/challenge", fixture.site), "show": "brief"});
    let brief = act(&session, brief).await.unwrap();
    assert!(brief.contains("HUMAN CHECK by Cloudflare."), "{brief}");
    let look = act(&session, json!({"action": "look"})).await.unwrap();
    assert!(!look.contains("Verify"), "{look}");
    assert!(act(&session, click(60, 60)).await.is_err());
    let covered = act(&session, go("/covered")).await.unwrap();
    assert!(covered.contains("in front of the whole page"), "{covered}");

    let hard = act(&session, go("/check.html?hard")).await.unwrap();
    assert!(hard.contains("in front of the whole page"), "{hard}");
    assert!(act(&session, click(60, 60)).await.is_err());
    let press = json!({"action": "press", "keys": "Tab"});
    assert!(
        act(&session, press)
            .await
            .unwrap_err()
            .contains("HUMAN CHECK")
    );
    if !browser.shell.hidden {
        let (person, behind) = (browser.clone(), format!("{}/second.html", fixture.site));
        glib::timeout_add_local_once(Duration::from_millis(1500), move || {
            assert!(person.person_in_control(), "the person drives now");
            person.navigate(&person.page(), &behind).unwrap();
        });
        let handoff =
            json!({"action": "handoff", "reason": "Please pass the check", "check": true});
        let returned = act(&session, handoff).await.unwrap();
        assert!(returned.contains("in control again"), "{returned}");
        assert!(!browser.person_in_control());
    }
    println!("ok human_checks_are_left_to_people");
}

/// For testing one's own site: the person started the browser for that.
async fn own_checks_can_be_operated(fixture: &Fixture) {
    let config = Config {
        hidden: fixture.browser.config.hidden,
        own_checks: true,
        ..fixture.browser.config.clone()
    };
    let browser = Browser::new(config, another_shell(fixture)).unwrap();
    browser.attach_ai();
    let session = Session::new(browser.clone());
    let address = format!("{}/widget.html", fixture.site);
    let go = json!({"action": "navigate", "to": address, "show": "text"});
    let widget = act(&session, go).await.unwrap();
    assert!(!widget.contains("HUMAN CHECK"), "{widget}");
    let survey = perceive::survey(&browser.page(), &browser.refs)
        .await
        .unwrap();
    let click = json!({"action": "click", "ref": number(&survey, "I am human"), "show": "text"});
    act(&session, click).await.unwrap();
    let state = "return document.getElementById('answer').value === 'yes'";
    let state = act(&session, json!({"action": "evaluate", "script": state}));
    assert_eq!(state.await.unwrap(), "true");
    quit(&browser);
    println!("ok own_checks_can_be_operated");
}

/// Needs a window, where a person could be.
async fn allowed_checks_come_by_themselves(fixture: &Fixture) {
    if fixture.browser.shell.hidden {
        return;
    }
    let config = Config {
        bring_checks: true,
        ..fixture.browser.config.clone()
    };
    let browser = Browser::new(config, Shell::window((900, 700))).unwrap();
    browser.attach_ai();
    let mut session = Session::new(browser.clone());
    session.patience = Duration::from_secs(20);
    let go = |path: &str| json!({"action": "navigate", "to": format!("{}{path}", fixture.site), "show": "text"});
    let person_does = |act: fn(&Browser)| {
        let person = browser.clone();
        glib::timeout_add_local_once(Duration::from_millis(1500), move || {
            assert!(person.person_in_control(), "the check came to the person");
            act(&person);
        });
    };

    act(&session, go("/widget.html")).await.unwrap();
    assert!(!browser.person_in_control(), "it is in nobody's way yet");
    person_does(|person| {
        let solve = "document.querySelector('.cf-turnstile button').click()";
        begin_script(&person.page(), solve);
    });
    let click = json!({"action": "click", "x": 100, "y": 60, "show": "text"});
    let passed = act(&session, click).await.unwrap();
    assert!(passed.contains("The person passed"), "{passed}");
    assert!(passed.starts_with("Not done"), "{passed}");

    session.patience = Duration::from_secs(1);
    let alone = act(&session, go("/check.html?hard")).await.unwrap_err();
    assert!(alone.contains("nobody came"), "{alone}");
    assert!(!browser.person_in_control(), "the AI can go on elsewhere");
    let again = act(&session, json!({"action": "look", "mode": "text"}));
    assert!(again.await.unwrap().contains("HUMAN CHECK"));
    quit(&browser);
    println!("ok allowed_checks_come_by_themselves");
}

async fn nothing_works_while_the_person_drives(fixture: &Fixture) {
    let session = Session::new(fixture.browser.clone());
    let browser = fixture.browser.clone();
    glib::timeout_add_local_once(Duration::from_millis(300), move || {
        browser.hand_over(true, "")
    });
    let waiting = act(&session, json!({"action": "wait", "seconds": 20})).await;
    assert!(
        waiting.unwrap_err().contains("the person took over"),
        "a running action stops"
    );
    for action in [
        json!({"action": "look"}),
        json!({"action": "read"}),
        json!({"action": "press", "keys": "a"}),
        json!({"action": "inspect", "what": "network"}),
        json!({"action": "tabs"}),
        json!({"action": "evaluate", "script": "return 1"}),
    ] {
        let refused = act(&session, action).await.unwrap_err();
        assert!(refused.contains("the person is driving"), "{refused}");
    }
    let steps = fixture.browser.activity.steps();
    assert_eq!(steps[0].what, "Waiting for the page");
    assert_eq!(
        steps[0].problem.as_deref(),
        Some("stopped halfway"),
        "the person sees what they interrupted"
    );
    fixture.browser.hand_over(false, "");
    act(&session, json!({"action": "look"})).await.unwrap();
    println!("ok nothing_works_while_the_person_drives");
}

async fn the_person_can_follow_the_steps(fixture: &Fixture) {
    let session = Session::new(fixture.browser.clone());
    let activity = &fixture.browser.activity;
    let before = activity.count();
    act(&session, json!({"action": "look"})).await.unwrap();
    assert_eq!(activity.now(), "Looked at the page");
    act(&session, json!({"action": "click", "ref": 999_999}))
        .await
        .unwrap_err();
    assert_eq!(activity.now(), "Did not work: clicking");
    assert_eq!(activity.count() - before, 2);
    assert!(!activity.is_working());
    println!("ok the_person_can_follow_the_steps");
}

async fn faults_are_found_at_every_width(fixture: &Fixture) {
    let session = Session::new(fixture.browser.clone());
    let faults = format!("{}/faults.html", fixture.site);
    act(&session, json!({"action": "navigate", "to": faults}))
        .await
        .unwrap();
    let before = fixture.browser.page().size();
    let ask = json!({"action": "inspect", "what": "audit"});
    let audit = act(&session, ask).await.unwrap();
    for expected in [
        "Checked at 360, 820 and ",
        "Script errors (",
        "notThere",
        "Unhandled promise: no answer",
        "Failed requests (1):\n  answered 404; ",
        "Wider than the page (1):",
        "it is 700 px wide; at 360 px; div.wide",
        "Broken pictures (1):",
        "gone.png; img#gone",
        "Missing names (3):",
        "only a placeholder",
        "nothing says what this is for",
        "the picture has no alt text",
        "Low contrast (1):",
        "p \"Faint words\": 2.84:1, needs 4.5:1 (#999999 on #ffffff",
        "; 2 times",
        "Small targets (2):",
        "12x12 px",
        "None: page.",
        "The contrast of 1 texts over pictures",
    ] {
        assert!(audit.contains(expected), "no {expected:?} in\n{audit}");
    }
    assert_eq!(fixture.browser.page().size(), before);
    println!("ok faults_are_found_at_every_width");
}

async fn errors_of_the_person_stay_theirs(fixture: &Fixture) {
    let browser = &fixture.browser;
    let page = browser.page();
    browser.hand_over(true, "");
    page.view.load_uri(&format!("{}/faults.html", fixture.site));
    while page.frames.errors() < 2 || page.view.is_loading() {
        glib::timeout_future(Duration::from_millis(20)).await;
    }
    let mine = browai::devtools::audit::check(browser, &page, 0)
        .await
        .unwrap();
    assert_eq!(mine.of(browai::devtools::audit::Kind::Script).count(), 2);
    assert_eq!(page.network.tally().failed(), 1);
    // A little later, because the clock counts in milliseconds.
    glib::timeout_future(Duration::from_millis(5)).await;
    browser.hand_over(false, "");
    let session = Session::new(browser.clone());
    let ask = json!({"action": "inspect", "what": "audit"});
    let audit = act(&session, ask).await.unwrap();
    assert!(
        audit.contains("None: script errors, failed requests"),
        "{audit}"
    );
    println!("ok errors_of_the_person_stay_theirs");
}

fn the_window_has_its_look() {
    for dark in [false, true] {
        let loaded = gtk::CssProvider::new().load_from_data(style_sheet(dark).as_bytes());
        loaded.unwrap_or_else(|error| panic!("shell.css, dark {dark}: {error}"));
    }
    println!("ok the_window_has_its_look");
}

async fn comes_true(what: &str, is_so: impl Fn() -> bool) {
    for _ in 0..100 {
        if is_so() {
            return;
        }
        glib::timeout_future(Duration::from_millis(50)).await;
    }
    panic!("{what}: did not come true within 5 seconds");
}

/// Everything of one kind that the window shows now.
fn on_screen<W: IsA<gtk::Widget>>(browser: &Browser) -> Vec<W> {
    let mut open = vec![browser.page().view.toplevel().unwrap()];
    let mut found = Vec::new();
    while let Some(widget) = open.pop().filter(|widget| widget.is_mapped()) {
        if let Some(holder) = widget.downcast_ref::<gtk::Container>() {
            open.extend(
                holder
                    .children()
                    .into_iter()
                    .filter(|child| child.is_mapped()),
            );
        }
        found.extend(widget.downcast::<W>().ok());
    }
    found
}

fn button(browser: &Browser, name: &str) -> Option<gtk::Button> {
    let mut buttons = on_screen::<gtk::Button>(browser).into_iter();
    buttons.find(|button| {
        let names = [button.label(), button.tooltip_text()];
        names.iter().flatten().any(|text| text == name)
    })
}

/// The person presses a button as soon as it is there and can be pressed.
async fn press(browser: &Browser, name: &str) {
    let ready = || button(browser, name).filter(|button| button.is_sensitive());
    comes_true(name, || ready().is_some()).await;
    ready().unwrap().clicked();
}

/// The card with the question is part of the visible window. The AI has left the questions
/// open here, because pages want a real click before they may ask.
async fn closing_the_window_asks(fixture: &Fixture) {
    let browser = &fixture.browser;
    fixture.open("/").await;
    fixture.click("Guard").await;
    let guarded = browser.page();
    browser.new_tab();
    browser.hand_over(true, "");
    let tabs = browser.tabs().len();
    let closed = Rc::new(Cell::new(false));
    let leave = || {
        let closed = closed.clone();
        browser.leave(move || closed.set(true));
    };
    let answer = |accept| {
        let answer = Answer {
            accept,
            ..Answer::default()
        };
        browser.answer(&guarded, &answer).unwrap();
    };
    leave();
    comes_true("a question", || guarded.prompt().is_some()).await;
    answer(false);
    glib::timeout_future(Duration::from_millis(300)).await;
    assert!(!closed.get(), "one page keeps the window");
    assert_eq!(browser.tabs().len(), tabs, "no tab is gone");
    leave();
    comes_true("a question", || guarded.prompt().is_some()).await;
    answer(true);
    comes_true("the end", || closed.get()).await;
    assert_eq!(browser.tabs().len(), tabs, "they come back next time");
    browser.hand_over(false, "");
    println!("ok closing_the_window_asks");
}

async fn questions_go_to_the_person(fixture: &Fixture) {
    let browser = &fixture.browser;
    if browser.shell.hidden {
        return;
    }
    let session = Session::new(browser.clone());
    let leave_open = async |button: &str| {
        browser.hand_over(false, "");
        fixture.click(button).await;
        browser.hand_over(true, "");
    };
    fixture.open("/").await;
    leave_open("Ask").await;
    press(browser, "OK").await;
    fixture.logged("confirm true").await;

    leave_open("Ask age").await;
    let field = || {
        let mut fields = on_screen::<gtk::Entry>(browser).into_iter();
        fields.find(|field| field.text() == "30")
    };
    comes_true("a field with the suggested answer", || field().is_some()).await;
    let field = field().unwrap();
    field.set_text("41");
    field.emit_activate();
    fixture.logged("prompt 41").await;

    leave_open("Where am I").await;
    comes_true("a question", || button(browser, "Allow").is_some()).await;
    let allow = button(browser, "Allow").unwrap();
    assert!(!allow.is_sensitive(), "not in the first moment");
    press(browser, "Never on this site").await;
    fixture.logged("geo 1").await;
    browser.hand_over(false, "");
    let page = fixture.click("Where am I").await;
    assert!(page.prompt().is_none(), "it has been answered for good");
    let look = act(&session, json!({"action": "look"})).await.unwrap();
    assert!(!look.contains("Delete it?"), "{look}");

    leave_open("Guard").await;
    let (page, tab) = (browser.page(), browser.active_tab());
    let elsewhere = format!("{}/second.html", fixture.site);
    browser.navigate(&page, &elsewhere).unwrap();
    press(browser, "Stay").await;
    assert_eq!(page.address(), format!("{}/", fixture.site));
    assert!(!page.is_loading(), "nothing is on its way any more");
    let close = format!("Close {}", page.title());
    press(browser, &close).await;
    press(browser, "Stay").await;
    assert_eq!(browser.active_tab(), tab);
    press(browser, &close).await;
    press(browser, "Leave").await;
    comes_true("the tab is closed", || {
        browser.tabs().iter().all(|other| other.id != tab)
    })
    .await;
    browser.hand_over(false, "");
    println!("ok questions_go_to_the_person");
}

#[cfg(target_os = "linux")]
fn the_inspector_has_its_look() {
    let style = looks::original_style().unwrap();
    let style = String::from_utf8_lossy(&style);
    for part in ["--tab-bar-height", ".tab-bar", "#main", ".scope-bar"] {
        assert!(style.contains(part), "inspector.css is made for {part}");
    }
}

/// A window of its own would lie over the page and the bar below it.
async fn the_inspector_stays_in_the_window(fixture: &Fixture) {
    if fixture.browser.shell.hidden {
        return;
    }
    fixture.open("/").await;
    let page = fixture.browser.page();
    let inspector = page.view.inspector().unwrap();
    let height = page.view.allocated_height();
    inspector.show();
    // Its view is asked for only once it is in place: before that nobody else holds it, and
    // the bindings would take it over and destroy it again.
    let is_smaller = || page.view.allocated_height() < height;
    comes_true("the page makes room", is_smaller).await;
    let tools = inspector.web_view().unwrap();
    assert_eq!(tools.toplevel(), page.view.toplevel());
    let (_, bottom) = page
        .view
        .translate_coordinates(&tools, 0, page.view.allocated_height())
        .unwrap();
    assert!(
        bottom <= 0,
        "the page ends above it, not {bottom} px inside"
    );
    inspector.close();
    let is_back = || page.view.allocated_height() == height;
    comes_true("the page has its room back", is_back).await;
    assert!(tools.parent().is_none());
    println!("ok the_inspector_stays_in_the_window");
}
