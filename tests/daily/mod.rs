//! What went wrong when somebody worked with the browser for a whole day.

use super::{Fixture, act};
use browai::ai::session::Session;
use browai::shell::theme;
use serde_json::json;
use std::time::{Duration, Instant};

pub async fn run(fixture: &Fixture) {
    a_stuck_page_is_told_and_left(fixture).await;
    a_slow_page_can_be_waited_for(fixture).await;
    what_does_not_open_is_an_error(fixture).await;
    a_phone_is_one_for_its_pages(fixture).await;
    pages_are_light_or_dark_as_chosen(fixture).await;
    a_script_has_the_time_it_is_given(fixture).await;
}

async fn a_stuck_page_is_told_and_left(fixture: &Fixture) {
    let session = Session::new(fixture.browser.clone());
    // A page that was opened by this one, and is gone again, does not matter.
    fixture.open("/").await;
    fixture.click("Open in new tab").await;
    fixture
        .browser
        .close_tab(fixture.browser.active_tab())
        .unwrap();
    let survey = fixture.open("/stuck.html").await;
    let number = super::number(&survey, "Never ends").unwrap();
    let started = Instant::now();
    let click = json!({"action": "click", "ref": number, "show": "brief"});
    let told = act(&session, click).await.unwrap_err();
    assert!(told.contains("does not answer"), "{told}");
    assert!(started.elapsed() < Duration::from_secs(12), "{told}");

    let look = act(&session, json!({"action": "look"})).await.unwrap_err();
    assert!(look.contains("does not answer"), "{look}");
    let tabs = fixture.browser.tabs().len();
    let started = Instant::now();
    let go = json!({"action": "navigate", "to": format!("{}/second.html", fixture.site)});
    let arrived = act(&session, go).await.unwrap();
    assert!(arrived.contains("\"Second\""), "{arrived}");
    assert!(!arrived.contains("crashed"), "{arrived}");
    assert!(started.elapsed() < Duration::from_secs(5), "{arrived}");
    assert_eq!(fixture.browser.tabs().len(), tabs, "in the same tab");

    // A page that never finishes to load is no different.
    let go = json!({"action": "navigate", "to": format!("{}/stuck.html?at-once", fixture.site)});
    let started = Instant::now();
    let told = act(&session, go).await.unwrap_err();
    assert!(told.contains("does not answer"), "{told}");
    assert!(started.elapsed() < Duration::from_secs(12), "{told}");
    let back = json!({"action": "navigate", "to": format!("{}/stuck.html", fixture.site)});
    act(&session, back).await.unwrap();

    let survey = fixture.look().await;
    let number = super::number(&survey, "Never ends").unwrap();
    let click = json!({"action": "click", "ref": number, "show": "brief"});
    act(&session, click).await.unwrap_err();
    let again = json!({"action": "answer", "accept": true});
    let again = act(&session, again).await.unwrap();
    assert!(again.contains("Never ends"), "loaded again: {again}");
    println!("ok a_stuck_page_is_told_and_left");
}

async fn a_slow_page_can_be_waited_for(fixture: &Fixture) {
    let session = Session::new(fixture.browser.clone());
    let survey = fixture.open("/stuck.html").await;
    let number = super::number(&survey, "Takes long").unwrap();
    let click = json!({"action": "click", "ref": number, "show": "brief"});
    let told = act(&session, click).await.unwrap_err();
    assert!(told.contains("does not answer"), "{told}");
    let page = fixture.browser.page();
    super::comes_true("the question goes when the page answers", || {
        page.prompt().is_none()
    })
    .await;
    let look = act(&session, json!({"action": "look"})).await.unwrap();
    assert!(look.contains("Done after all"), "{look}");
    println!("ok a_slow_page_can_be_waited_for");
}

async fn what_does_not_open_is_an_error(fixture: &Fixture) {
    let session = Session::new(fixture.browser.clone());
    fixture.open("/second.html").await;
    // Nothing listens there, and no name ends like the other one.
    for address in ["http://127.0.0.1:9/", "https://nowhere.invalid/"] {
        let go = json!({"action": "navigate", "to": address});
        let told = act(&session, go).await.unwrap_err();
        assert!(told.contains("did not open"), "{told}");
        assert!(told.contains(address), "{told}");
    }
    let go = json!({"action": "navigate", "to": format!("{}/second.html", fixture.site)});
    let arrived = act(&session, go).await.unwrap();
    assert!(arrived.contains("\"Second\""), "{arrived}");
    assert!(!arrived.contains("failed"), "{arrived}");
    println!("ok what_does_not_open_is_an_error");
}

/// Sites find out in one of these ways whether to show themselves for a finger.
const KIND: &str = "return [
    'ontouchstart' in window, 'ontouchstart' in document.documentElement,
    navigator.maxTouchPoints > 1, matchMedia('(pointer: coarse)').matches,
    matchMedia('(any-hover: hover)').matches === false,
    getComputedStyle(document.querySelector('p'), '::after').content.includes('finger'),
].join(' ')";

async fn a_phone_is_one_for_its_pages(fixture: &Fixture) {
    let session = Session::new(fixture.browser.clone());
    let kind = async |device: &str| {
        let be = json!({"action": "settings", "device": device, "show": "brief"});
        act(&session, be).await.unwrap();
        fixture.open("/kind.html").await;
        let ask = json!({"action": "evaluate", "script": KIND});
        act(&session, ask).await.unwrap()
    };
    for device in ["iPhone 17 Pro", "tablet"] {
        let phone = kind(device).await;
        assert!(phone.contains("true true true true true true"), "{phone}");
    }
    let desktop = kind("desktop").await;
    let mouse = "false false false false false false";
    assert!(desktop.contains(mouse), "{desktop}");
    println!("ok a_phone_is_one_for_its_pages");
}

async fn pages_are_light_or_dark_as_chosen(fixture: &Fixture) {
    let session = Session::new(fixture.browser.clone());
    fixture.open("/kind.html").await;
    // Light comes last, as most desktops of the people who found this are dark.
    for dark in [true, false] {
        let be = json!({"action": "settings", "dark": dark, "show": "brief"});
        act(&session, be).await.unwrap();
        // The page is told by another process.
        let script = "const dark = matchMedia('(prefers-color-scheme: dark)');
            for (let n = 0; n < 40 && dark.matches !== wanted; n++)
                await new Promise(done => setTimeout(done, 50));
            return `is dark: ${dark.matches}`;";
        let script = format!("const wanted = {dark}; {script}");
        let ask = json!({"action": "evaluate", "script": script});
        let page = act(&session, ask).await.unwrap();
        assert!(page.contains(&format!("is dark: {dark}")), "{page}");
        assert_eq!(theme::is_dark(), dark, "the window");
    }
    theme::choose(None);
    println!("ok pages_are_light_or_dark_as_chosen");
}

async fn a_script_has_the_time_it_is_given(fixture: &Fixture) {
    let session = Session::new(fixture.browser.clone());
    fixture.open("/second.html").await;
    let slow = "await new Promise((done) => setTimeout(done, 1500)); return 'there'";
    let ask = |script: &str, seconds: f64| json!({"action": "evaluate", "script": script, "seconds": seconds});
    let told = act(&session, ask(slow, 0.5)).await.unwrap_err();
    assert!(told.contains("did not finish in 0.5 s"), "{told}");
    assert!(!told.contains("does not answer"), "{told}");
    assert!(
        act(&session, ask(slow, 5.0))
            .await
            .unwrap()
            .contains("there")
    );
    // Hard work is not taken for a page that hangs.
    let work = "const end = Date.now() + 8000; while (Date.now() < end); return 'worked'";
    let told = act(&session, ask(work, 20.0)).await.unwrap();
    assert!(told.contains("worked"), "{told}");
    println!("ok a_script_has_the_time_it_is_given");
}
