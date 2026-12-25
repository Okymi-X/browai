//! What somebody wished for after working with the browser for a whole day.

use super::{Fixture, act};
use browai::ai::session::Session;
use browai::control;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

pub async fn run(fixture: &Fixture) {
    things_are_used_by_their_name(fixture).await;
    a_name_is_waited_for_and_never_guessed(fixture).await;
}

fn brief(mut action: Value) -> Value {
    action["show"] = "brief".into();
    action
}

async fn wrote(fixture: &Fixture, line: &str) -> bool {
    let page = fixture.browser.page();
    control::wait_for(&page, line, false, Duration::ZERO)
        .await
        .is_ok()
}

async fn things_are_used_by_their_name(fixture: &Fixture) {
    let session = Session::new(fixture.browser.clone());
    let site = &fixture.site;
    act(&session, brief(json!({"action": "navigate", "to": site})))
        .await
        .unwrap();
    // No look before any of them.
    for action in [
        json!({"action": "click", "name": "Press me"}),
        json!({"action": "click", "text": "shadow button"}),
        json!({"action": "type", "name": "Your name", "text": "Ann", "submit": true}),
        json!({"action": "select", "name": "Fruit", "options": ["Pear"]}),
        json!({"action": "click", "name": "Far below"}),
        json!({"action": "drag", "path": [{"name": "Card"}, {"name": "Slot"}]}),
    ] {
        let told = act(&session, brief(action)).await;
        told.unwrap();
    }
    for line in [
        "pressed true 1",
        "shadow",
        "submitted Ann",
        "fruit Pear",
        "deep",
        "dropped card",
    ] {
        fixture.logged(line).await;
    }
    // In a frame of another site as well, where the one in sight is meant.
    let up = json!({"action": "scroll", "down": -5000.0});
    act(&session, brief(up)).await.unwrap();
    let inside = act(
        &session,
        brief(json!({"action": "click", "name": "Frame button"})),
    )
    .await;
    inside.unwrap();
    fixture.logged("Frame pressed true").await;
    println!("ok things_are_used_by_their_name");
}

async fn a_name_is_waited_for_and_never_guessed(fixture: &Fixture) {
    let session = Session::new(fixture.browser.clone());
    fixture.open("/names.html").await;
    // It only comes a second after the click before it.
    let steps = [
        json!({"action": "click", "name": "Open the menu"}),
        json!({"action": "click", "name": "Delete l'avis"}),
    ];
    for step in steps {
        act(&session, brief(step)).await.unwrap();
    }
    fixture.logged("deleted").await;

    // The whole name goes before a part of one.
    act(&session, brief(json!({"action": "click", "name": "Save"})))
        .await
        .unwrap();
    fixture.logged("saved").await;
    assert!(!wrote(fixture, "put aside").await);

    // Of several, none is taken, and the answer tells them apart.
    let add = brief(json!({"action": "click", "name": "Add to cart"}));
    let told = act(&session, add).await.unwrap_err();
    assert!(told.contains("2 things"), "{told}");
    assert!(
        told.contains("Blue soap") && told.contains("Red soap"),
        "{told}"
    );
    assert!(!wrote(fixture, "added").await);

    // Only fields are typed into, though a heading has the same words.
    let typed = json!({"action": "type", "name": "Your review", "text": "Good"});
    act(&session, brief(typed)).await.unwrap();
    fixture.logged("review Good").await;

    let started = Instant::now();
    let none = brief(json!({"action": "click", "name": "No such thing"}));
    let told = act(&session, none).await.unwrap_err();
    assert!(told.contains("\"No such thing\""), "{told}");
    assert!(started.elapsed() < Duration::from_secs(8), "{told}");
    println!("ok a_name_is_waited_for_and_never_guessed");
}
