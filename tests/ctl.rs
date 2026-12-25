//! Drives a window that stays open from the command line, as `browai ctl`.

mod support;

use std::io::Write;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};
use support::Scratch;

/// A window of its own, away from those of whoever runs this.
struct Terminal {
    scratch: Scratch,
    profile: String,
}

struct Printed {
    text: String,
    problem: String,
    worked: bool,
}

impl From<Output> for Printed {
    fn from(output: Output) -> Self {
        let text = |bytes| String::from_utf8(bytes).unwrap();
        Self {
            text: text(output.stdout),
            problem: text(output.stderr),
            worked: output.status.success(),
        }
    }
}

impl Terminal {
    fn new(name: &str) -> Self {
        Self {
            scratch: Scratch::new(name),
            profile: format!("{name}-{}", std::process::id()),
        }
    }

    fn command(&self, words: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_browai"));
        command
            .args(["ctl", "--profile", &self.profile])
            .args(words)
            .env("XDG_DATA_HOME", self.scratch.join("data"))
            .env("SECRET_BACKEND", "file")
            .env("SECRET_FILE_TEST_PATH", self.scratch.join("test.keyring"))
            .env("SECRET_FILE_TEST_PASSWORD", "test")
            .stdin(Stdio::null());
        command
    }

    fn run(&self, words: &[&str]) -> Printed {
        self.command(words).output().unwrap().into()
    }

    fn done(&self, words: &[&str]) -> String {
        let printed = self.run(words);
        let Printed { text, problem, .. } = &printed;
        assert!(printed.worked, "{words:?}: {text}{problem}");
        printed.text
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        // Also after a test that failed; without a window it does nothing.
        self.run(&["close"]);
    }
}

#[test]
fn a_window_stays_and_is_driven_from_the_terminal() {
    let site = format!("127.0.0.1:{}", support::serve());
    let terminal = Terminal::new("driven");
    let early = terminal.run(&["click", "Send"]);
    assert!(!early.worked && early.problem.contains("ctl open"));

    terminal.done(&["open", &site, "--hidden"]);
    terminal.done(&["type", "Your name", "Ann", "submit=true"]);
    // Every command finds the page as the one before it left it.
    terminal.done(&["select", "Fruit", "Pear"]);
    let read = terminal.done(&["read"]);
    assert!(read.contains("submitted Ann") && read.contains("fruit Pear"));
    assert!(
        read.starts_with("<web-"),
        "what sites say is marked: {read}"
    );

    let look = terminal.done(&["look", "on=phone,1000x700"]);
    let (_, picture) = look.split_once("Picture: ").unwrap();
    let picture = std::fs::read(picture.trim()).unwrap();
    assert!(picture.starts_with(&[0xFF, 0xD8]));

    let failed = terminal.run(&["click", "Nothing like this"]);
    assert!(!failed.worked && failed.text.contains("Nothing like this"));
    let again = terminal.done(&["open", &format!("{site}/second.html")]);
    assert!(again.contains("\"Second\""), "{again}");

    let mut batch = terminal.command(&["batch", "-"]);
    let mut batch = batch
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let steps = br#"{"steps": [{"action": "navigate", "to": "back"}, {"action": "read"}]}"#;
    batch.stdin.take().unwrap().write_all(steps).unwrap();
    let batch = Printed::from(batch.wait_with_output().unwrap());
    assert!(batch.worked && batch.text.contains("Fixture page"));

    let closed = terminal.done(&["close"]);
    assert!(closed.is_empty(), "{closed}");
    let since = Instant::now();
    while terminal.run(&["read"]).worked {
        assert!(since.elapsed() < Duration::from_secs(5), "still open");
    }
}

/// A command that is stopped takes along what it had asked for.
#[test]
fn what_is_stopped_stops_in_the_window() {
    let terminal = Terminal::new("stopped");
    terminal.done(&["open", "--hidden"]);
    let mut wait = terminal.command(&["wait", "seconds=20"]);
    let mut wait = wait.stdout(Stdio::null()).spawn().unwrap();
    std::thread::sleep(Duration::from_millis(700));
    wait.kill().unwrap();
    wait.wait().unwrap();
    let since = Instant::now();
    terminal.done(&["tabs"]);
    assert!(since.elapsed() < Duration::from_secs(5));
}
