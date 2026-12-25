//! On Linux the engine prints what pages say, to the same outputs.

use crate::devtools::console::Console;
use crate::shell::developer::inspector;
use anyhow::Result;
use futures_channel::mpsc;
use rustix::fs::FileType;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::thread;

/// Every program has the outputs of its terminal here.
pub fn find_terminal() {}

/// A client connects through a pipe or socket. A terminal or /dev/null means a person.
pub fn client_is_connected() -> Result<bool> {
    let kind = FileType::from_raw_mode(rustix::fs::fstat(rustix::stdio::stdin())?.st_mode);
    Ok(matches!(kind, FileType::Fifo | FileType::Socket))
}

/// The output that leads to the client. From now on `console` gets what pages say.
pub fn take(console: mpsc::UnboundedSender<String>) -> Result<File> {
    let Outputs {
        client,
        errors,
        printed,
    } = Outputs::separate()?;
    thread::Builder::new()
        .name("console".into())
        .spawn(move || Outputs::sort(printed, errors, &console))?;
    Ok(client)
}

/// The real outputs, and a pipe that everything printed goes to from now on.
struct Outputs {
    client: File,
    errors: File,
    printed: File,
}

impl Outputs {
    /// Standard output belongs to the client, and the engine prints page messages, so
    /// file descriptors 1 and 2 have to lead elsewhere before the engine starts.
    fn separate() -> Result<Self> {
        let client = rustix::io::fcntl_dupfd_cloexec(rustix::stdio::stdout(), 3)?;
        let errors = rustix::io::fcntl_dupfd_cloexec(rustix::stdio::stderr(), 3)?;
        let (printed, writer) = rustix::pipe::pipe_with(rustix::pipe::PipeFlags::CLOEXEC)?;
        rustix::stdio::dup2_stdout(&writer)?;
        rustix::stdio::dup2_stderr(&writer)?;
        Ok(Self {
            client: client.into(),
            errors: errors.into(),
            printed: printed.into(),
        })
    }

    /// Passes page messages on and everything else to the real error output.
    fn sort(printed: File, mut errors: File, console: &mpsc::UnboundedSender<String>) {
        for line in BufReader::new(printed).split(b'\n').map_while(Result::ok) {
            let line = String::from_utf8_lossy(&line).into_owned();
            let delivered = if Console::is_page_message(&line) {
                console.unbounded_send(line).is_ok()
            } else if line.contains(inspector::NOTICE) {
                true
            } else {
                writeln!(errors, "{line}").is_ok()
            };
            if !delivered {
                break;
            }
        }
    }
}
