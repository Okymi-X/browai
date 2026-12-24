//! What each action is called in the window.

use crate::actions::{Action, Shelf, TabAction};
use crate::policy;

/// What is going on. Actions with a target say it again once they know its name.
pub fn doing(action: &Action) -> String {
    let words = match action {
        Action::Navigate(go) => return opening(&go.to),
        Action::Find(find) => return format!("searching the page for \"{}\"", find.text),
        Action::Look(_) => "looking at the page",
        Action::Read(_) => "reading the page",
        Action::Watch(_) => "watching the page",
        Action::Wait(_) => "waiting for the page",
        Action::Answer(_) => "answering the page",
        Action::Tabs(tabs) if tabs.act == TabAction::List => "looking at the tabs",
        Action::Tabs(_) => "changing the tabs",
        Action::Library(ask) if matches!(ask.what, Shelf::Keep | Shelf::Drop) => {
            "changing the bookmarks"
        }
        Action::Library(_) => "looking at history and bookmarks",
        Action::Evaluate(_) => "running a script on the page",
        Action::Inspect(_) => "inspecting the page",
        Action::Save(_) => "saving the page",
        Action::Settings(_) => "changing the settings",
        Action::Click(_) => "clicking",
        Action::Hover(_) => "pointing",
        Action::Drag(_) => "dragging",
        Action::Mouse(_) => "moving the mouse",
        Action::Scroll(_) => "scrolling",
        Action::Type(_) => "typing",
        Action::Press(_) => "pressing keys",
        Action::Select(_) => "choosing",
        Action::Handoff(_) => "",
    };
    words.into()
}

fn opening(to: &str) -> String {
    match to.trim() {
        "back" => "going back".into(),
        "forward" => "going forward".into(),
        "reload" => "loading the page again".into(),
        to => match policy::destination(to) {
            Ok(address) if address.starts_with(policy::SEARCH) => {
                format!("searching the web for \"{to}\"")
            }
            Ok(address) => format!("opening {}", policy::host(&address).unwrap_or_default()),
            Err(_) => "opening a page".into(),
        },
    }
}

/// What was done by an action that only reads.
pub fn done(action: &Action) -> String {
    let words = match action {
        Action::Find(find) => return format!("searched the page for \"{}\"", find.text),
        Action::Look(_) => "looked at the page",
        Action::Read(_) => "read the page",
        Action::Watch(_) => "watched the page",
        Action::Tabs(_) => "looked at the tabs",
        Action::Library(ask) => match ask.what {
            Shelf::Keep => "bookmarked the page",
            Shelf::Drop => "removed the bookmark",
            Shelf::History => "looked at its history",
            Shelf::Bookmarks => "looked at the bookmarks",
        },
        Action::Evaluate(_) => "ran a script on the page",
        Action::Inspect(_) => "inspected the page",
        Action::Save(_) => "saved the page",
        Action::Settings(_) => "looked at the settings",
        _ => "done",
    };
    words.into()
}

#[cfg(test)]
mod tests {
    use super::opening;

    #[test]
    fn addresses_are_told_by_their_host() {
        assert_eq!(opening("https://a.test/b?token=c"), "opening a.test");
        assert_eq!(opening("back"), "going back");
        assert_eq!(
            opening("hermit crabs"),
            "searching the web for \"hermit crabs\""
        );
        assert_eq!(opening("file:///etc/passwd"), "opening a page");
    }
}
