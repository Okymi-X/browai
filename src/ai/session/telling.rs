//! What each action is called in the window.

use crate::ai::actions::{Action, Shelf, TabAction};
use crate::settings::policy;

/// Parts of a page as people call them. The AI gets the words of the accessibility standard.
const PARTS: [(&str, &str); 14] = [
    ("textbox", "field"),
    ("searchbox", "search field"),
    ("spinbutton", "number field"),
    ("input", "field"),
    ("combobox", "list"),
    ("listbox", "list"),
    ("select", "list"),
    ("menuitem", "menu entry"),
    ("treeitem", "entry"),
    ("listitem", "entry"),
    ("radio", "choice"),
    ("gridcell", "cell"),
    ("img", "picture"),
    ("clickable", "part of the page"),
];

/// What was done, for the person: without the terms and coordinates that the AI needs.
pub fn plainly(what: &str) -> String {
    let (before, named) = what.split_at(what.find('"').unwrap_or(what.len()));
    let before = before
        .split_once("the page at ")
        .map_or(before.to_owned(), |(start, _)| format!("{start}the page"));
    let known = |word: &str| PARTS.iter().find(|(part, _)| *part == word);
    let words: Vec<_> = before
        .split(' ')
        .map(|word| known(word).map_or(word, |(_, plain)| plain))
        .collect();
    let named = named.strip_prefix("\"\"").unwrap_or(named);
    format!("{}{named}", words.join(" ")).trim_end().to_owned()
}

/// What is going on. Actions with a target say it again once they know its name.
pub fn doing(action: &Action) -> String {
    match action {
        Action::Navigate(go) => opening(&go.to),
        Action::Find(find) => format!("searching the page for \"{}\"", find.text),
        _ => words(action).0.into(),
    }
}

/// What was done by an action that only reads.
pub fn done(action: &Action) -> String {
    match action {
        Action::Find(find) => format!("searched the page for \"{}\"", find.text),
        _ => words(action).1.into(),
    }
}

/// Whether the AI looks at the page for this and leaves it as it is.
pub fn only_reads(action: &Action) -> bool {
    matches!(
        action,
        Action::Look(_)
            | Action::Read(_)
            | Action::Watch(_)
            | Action::Find(_)
            | Action::Inspect(_)
            | Action::Wait(_)
    )
}

/// While it happens, and afterwards. Actions that change the page tell the second themselves.
type Words = (&'static str, &'static str);

fn words(action: &Action) -> Words {
    pointing(action)
        .or_else(|| reading(action))
        .unwrap_or_else(|| managing(action))
}

fn pointing(action: &Action) -> Option<Words> {
    let doing = match action {
        Action::Click(_) => "clicking",
        Action::Hover(_) => "pointing",
        Action::Drag(_) => "dragging",
        Action::Mouse(_) => "moving the mouse",
        Action::Scroll(_) => "scrolling",
        Action::Type(_) => "typing",
        Action::Press(_) => "pressing keys",
        Action::Select(_) => "choosing",
        _ => return None,
    };
    Some((doing, ""))
}

fn reading(action: &Action) -> Option<Words> {
    Some(match action {
        Action::Look(_) => ("looking at the page", "looked at the page"),
        Action::Read(_) => ("reading the page", "read the page"),
        Action::Watch(_) => ("watching the page", "watched the page"),
        Action::Inspect(_) => ("inspecting the page", "inspected the page"),
        Action::SignIn(_) => ("signing in with a saved account", "signed in"),
        Action::Save(_) => ("saving the page", "saved the page"),
        Action::Wait(_) => ("waiting for the page", ""),
        Action::Answer(_) => ("answering the page", ""),
        Action::Evaluate(_) => ("running a script on the page", "ran a script on the page"),
        _ => return None,
    })
}

fn managing(action: &Action) -> Words {
    match action {
        Action::Tabs(tabs) if tabs.act == TabAction::List => {
            ("looking at the tabs", "looked at the tabs")
        }
        Action::Tabs(_) => ("changing the tabs", ""),
        Action::Library(ask) => match ask.what {
            Shelf::Keep => ("bookmarking the page", "bookmarked the page"),
            Shelf::Drop => ("removing the bookmark", "removed the bookmark"),
            Shelf::History => ("looking at its history", "looked at its history"),
            Shelf::Bookmarks => ("looking at the bookmarks", "looked at the bookmarks"),
        },
        Action::Settings(_) => ("changing the settings", "looked at the settings"),
        _ => ("", ""),
    }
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

#[cfg(test)]
mod tests {
    use super::{opening, plainly};

    #[test]
    fn the_person_reads_plain_words() {
        assert_eq!(
            plainly("clicked textbox \"Your name\""),
            "clicked field \"Your name\""
        );
        assert_eq!(
            plainly("clicked clickable \"\""),
            "clicked part of the page"
        );
        assert_eq!(plainly("clicked the page at 640,300"), "clicked the page");
        // Names stay as they are, whatever they say.
        let named = "clicked button \"textbox the page at 1,2\"";
        assert_eq!(plainly(named), named);
        assert_eq!(plainly("went back"), "went back");
    }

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
