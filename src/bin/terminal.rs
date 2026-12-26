//! `browai` in a terminal on Windows. A program with a window has no terminal there, and one
//! with a terminal opens it beside its window, so there are two: this one passes on what is
//! typed and waits. It is delivered as `browai.com`, which Windows takes for `browai`.

use std::env;
use std::io::{IsTerminal, stdin};
use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    let words: Vec<_> = env::args_os().skip(1).collect();
    // Whoever only wants a window gets the terminal back at once.
    let is_window = stdin().is_terminal()
        && words.first().is_none_or(|word| {
            let answers = ["ctl", "--help", "-h", "--version", "-V"];
            !answers.iter().any(|answer| word == answer)
        });
    let started = env::current_exe()
        .map(|own| own.with_file_name("Browai.exe"))
        .and_then(|browser| Command::new(browser).args(words).spawn());
    let ended = started.and_then(|mut browser| {
        if is_window {
            return Ok(ExitCode::SUCCESS);
        }
        let status = browser.wait()?;
        let code = status.code().and_then(|code| u8::try_from(code).ok());
        Ok(code.map_or(ExitCode::FAILURE, ExitCode::from))
    });
    ended.unwrap_or_else(|error| {
        eprintln!("browai: Browai.exe does not start: {error}");
        ExitCode::FAILURE
    })
}
