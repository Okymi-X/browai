//! What somebody wished for after working with the browser for a whole day.

use super::{Fixture, act};
use browai::ai::session::Session;
use browai::control;
use browai::engine::web;
use gtk::gdk_pixbuf::Pixbuf;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

pub async fn run(fixture: &Fixture) {
    things_are_used_by_their_name(fixture).await;
    a_name_is_waited_for_and_never_guessed(fixture).await;
    a_page_is_seen_from_top_to_bottom(fixture).await;
    a_page_is_seen_on_several_screens(fixture).await;
    a_site_gets_another_camera(fixture).await;
}

const RED: [u8; 3] = [200, 0, 0];
const GREEN: [u8; 3] = [0, 130, 0];
const BLUE: [u8; 3] = [0, 0, 200];

/// The answer to an action and its pictures.
async fn seen(session: &Session, action: Value) -> (String, Vec<Pixbuf>) {
    let action = serde_json::from_value(action).unwrap();
    let reply = session.perform(action, false).await.unwrap();
    let pictures = reply.images.into_iter().map(|jpeg| {
        let picture = Pixbuf::from_read(std::io::Cursor::new(jpeg));
        picture.unwrap()
    });
    (reply.text, pictures.collect())
}

/// Whether a picture has nearly this color at a place.
fn is_colored(picture: &Pixbuf, (x, y): (i32, i32), color: [u8; 3]) -> bool {
    let start = y * picture.rowstride() + x * picture.n_channels();
    let bytes = picture.read_pixel_bytes();
    let found = &bytes[start as usize..][..3];
    let is_near = found.iter().zip(color).all(|(a, b)| a.abs_diff(b) < 24);
    if !is_near {
        eprintln!("{found:?} instead of {color:?} at {x},{y}");
    }
    is_near
}

async fn a_page_is_seen_from_top_to_bottom(fixture: &Fixture) {
    let session = Session::new(fixture.browser.clone());
    fixture.open("/long.html").await;
    let page = fixture.browser.page();
    let down = json!({"action": "scroll", "down": 500.0});
    act(&session, brief(down)).await.unwrap();
    let scrolled = fixture.look().await.scroll.y;
    let clickable = page.seen.get();

    let (text, pictures) = seen(&session, json!({"action": "look", "whole": true})).await;
    assert!(text.contains("x4000"), "{text}");
    assert!(pictures.len() > 1, "{text}");
    let (first, last) = (&pictures[0], &pictures[pictures.len() - 1]);
    let middle = first.width() / 2;
    assert!(is_colored(first, (middle, 20), RED));
    assert!(is_colored(last, (middle, last.height() - 20), GREEN));
    assert_eq!(fixture.look().await.scroll.y, scrolled, "back where it was");
    assert_eq!(
        page.seen.get(),
        clickable,
        "clicks still mean the last look"
    );

    let saved = act(&session, json!({"action": "save", "format": "jpeg"}));
    let saved = saved.await.unwrap();
    let path = saved.trim().strip_prefix("saved ").unwrap();
    let saved = Pixbuf::from_file(path).unwrap();
    let pixels = |points: f64| (points * web::density(&page.view)) as i32;
    assert_eq!(saved.height(), pixels(4000.0));
    let middle = saved.width() / 2;
    assert!(is_colored(&saved, (middle, pixels(100.0)), RED));
    // This part only gets its color once it has been in sight.
    assert!(is_colored(&saved, (middle, pixels(2000.0)), BLUE));
    assert!(is_colored(&saved, (middle, pixels(3900.0)), GREEN));
    println!("ok a_page_is_seen_from_top_to_bottom");
}

async fn a_page_is_seen_on_several_screens(fixture: &Fixture) {
    let session = Session::new(fixture.browser.clone());
    fixture.open("/long.html").await;
    let page = fixture.browser.page();
    let before = page.own_size();
    let mark = json!({"action": "evaluate", "script": "window.isTheSame = true"});
    act(&session, mark).await.unwrap();

    let on = json!({"action": "look", "on": ["phone", "tablet", "1280x800"]});
    let (text, pictures) = seen(&session, on).await;
    assert!(text.contains("phone, tablet, 1280x800"), "{text}");
    let [row] = &pictures[..] else {
        panic!("one picture, not {}", pictures.len());
    };
    let widths = [390, 820, 1280];
    let gap = 16;
    let scale = f64::from(row.width() - 4 * gap) / f64::from(widths.iter().sum::<i32>());
    let mut left = gap;
    for (width, color) in widths.into_iter().zip([RED, GREEN, BLUE]) {
        let shown = (f64::from(width) * scale) as i32;
        let down = 36 + (400.0 * scale) as i32;
        assert!(is_colored(row, (left + shown / 2, down), color), "{width}");
        left += shown + gap;
    }
    assert_eq!(page.own_size(), before, "as it was");
    let still = json!({"action": "evaluate", "script": "return window.isTheSame"});
    assert!(act(&session, still).await.unwrap().contains("true"));

    let both = json!({"action": "look", "on": ["phone"], "whole": true});
    let told = act(&session, both).await.unwrap_err();
    assert!(told.contains("one of"), "{told}");
    let unknown = json!({"action": "look", "on": ["fridge"]});
    let told = act(&session, unknown).await.unwrap_err();
    assert!(told.contains("fridge"), "{told}");
    println!("ok a_page_is_seen_on_several_screens");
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

fn is_near(color: &Value, wanted: [u8; 3]) -> bool {
    let mut parts = color.as_array().unwrap().iter().zip(wanted);
    parts.all(|(a, b)| a.as_u64().unwrap().abs_diff(b.into()) < 24)
}

async fn a_site_gets_another_camera(fixture: &Fixture) {
    let session = Session::new(fixture.browser.clone());
    let folder = &fixture.browser.config.upload_roots[0];
    let picture = Pixbuf::new(gtk::gdk_pixbuf::Colorspace::Rgb, false, 8, 300, 400).unwrap();
    picture.fill(0xc800_00ff);
    picture.new_subpixbuf(150, 0, 150, 400).fill(0x0082_00ff);
    let (face, film) = (folder.join("face.png"), folder.join("film.webm"));
    picture.savev(&face, "png", &[]).unwrap();
    std::fs::write(&film, include_bytes!("../site/film.webm")).unwrap();
    let choose = |file: &str| brief(json!({"action": "settings", "camera": file}));
    let take = |wishes: &str| {
        let script = format!("return await start({wishes})");
        act(&session, json!({"action": "evaluate", "script": script}))
    };
    let taken = |text: String| {
        let line = text.lines().find(|line| line.starts_with('{'));
        serde_json::from_str::<Value>(line.unwrap_or(&text)).unwrap()
    };

    let told = act(&session, choose(face.to_str().unwrap())).await.unwrap();
    assert!(told.contains("Simulated camera: face.png"), "{told}");
    fixture.open("/camera.html").await;
    let first = taken(take("").await.unwrap());
    assert_eq!(first["cameras"], json!(["Simulated camera (Browai)"]));
    assert_eq!(first["label"], "Simulated camera (Browai)");
    assert_eq!(first["size"], json!([300, 400]));
    assert_eq!(
        (&first["facing"], &first["sound"]),
        (&json!("user"), &json!(0))
    );
    assert!(
        is_near(&first["left"], RED) && is_near(&first["right"], GREEN),
        "{first}"
    );

    // It is held upright, as the picture is, and brings silence along.
    let wishes = "{width: {ideal: 640}, height: {ideal: 480}, facingMode: 'environment'}, true";
    let second = taken(take(wishes).await.unwrap());
    assert_eq!(second["size"], json!([480, 640]));
    assert_eq!(second["facing"], "environment");
    assert_eq!(second["sound"], 1);
    assert!(fixture.browser.page().prompt().is_none(), "nobody is asked");

    act(&session, choose(film.to_str().unwrap())).await.unwrap();
    fixture.open("/camera.html").await;
    let moving = taken(take("").await.unwrap());
    assert_eq!(moving["size"], json!([320, 240]));
    assert!(is_near(&moving["left"], BLUE), "{moving}");

    // Every computer has it.
    let elsewhere = if cfg!(windows) {
        r"C:\Windows\win.ini"
    } else {
        "/etc/hostname"
    };
    let refused = act(&session, choose(elsewhere)).await.unwrap_err();
    assert!(refused.to_string().contains("outside"), "{refused}");
    act(&session, choose("")).await.unwrap();
    fixture.open("/camera.html").await;
    let script = "return String(navigator.mediaDevices.getUserMedia)";
    let real = act(&session, json!({"action": "evaluate", "script": script}));
    assert!(real.await.unwrap().contains("native code"));
    println!("ok a_site_gets_another_camera");
}
