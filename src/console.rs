//! Console output of the pages. The engine prints it among its own messages.

use std::cell::RefCell;
use std::collections::VecDeque;

const KEPT: usize = 300;
const MAX_LINE: usize = 600;

#[derive(Default)]
pub struct Console {
    lines: RefCell<VecDeque<String>>,
}

impl Console {
    /// Lines look like "https://a.test/:1:20: CONSOLE LOG text".
    pub fn is_page_message(line: &str) -> bool {
        const KINDS: [&str; 5] = ["CONSOLE ", "NETWORK ", "SECURITY ", "RENDERING ", "MEDIA "];
        // The engine puts the place first, and it may be missing.
        let text = line.split_once(": ").map_or(line, |(_, text)| text);
        KINDS
            .iter()
            .any(|kind| line.starts_with(kind) || text.starts_with(kind))
    }

    pub fn push(&self, line: &str) {
        let text = line.trim_end();
        let mut lines = self.lines.borrow_mut();
        if lines.len() == KEPT {
            lines.pop_front();
        }
        lines.push_back(text.chars().take(MAX_LINE).collect());
    }

    pub fn lines(&self) -> Vec<String> {
        self.lines.borrow().iter().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_latest_console_lines_only() {
        let console = Console::default();
        assert!(!Console::is_page_message(
            "** (process:2): WARNING **: something"
        ));
        assert!(Console::is_page_message(
            "http://a.test/:1:1: CONSOLE LOG x"
        ));
        assert!(Console::is_page_message("CONSOLE JS ERROR x"));
        for n in 0..=KEPT {
            console.push(&format!("http://a.test/:1:1: CONSOLE LOG {n}\n"));
        }
        let lines = console.lines();
        assert_eq!(lines.len(), KEPT);
        assert!(lines[0].ends_with("LOG 1"));
    }
}
