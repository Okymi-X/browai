//! `browai ctl`: a window that stays open and is driven from a terminal, one command at a
//! time. Only a window that was opened this way listens, and only to the same person.

mod door;
mod words;

use crate::ai::server::{self, Told};
use crate::ai::session::Job;
use anyhow::{Context as _, Result, anyhow, bail};
use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use door::Door;
use futures_channel::{mpsc, oneshot};
use gtk::glib;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::ffi::OsString;
use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt};

pub const WORD: &str = "ctl";
/// Starts a window that listens to `browai ctl`. Not meant to be typed.
pub const LISTEN: &str = "--listen-to-terminal";
/// No profile has a dot in its name, so none is mistaken for it.
const PRIVATE: &str = ".private";
const CLOSE: &str = "close";

/// A new window has to answer within this time.
const STARTING: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(100);
/// No command is longer. A batch with long texts is far below.
const LONGEST: u64 = 4 << 20;

const HELP: &str = "\
browai ctl - drives a window that stays open, one command at a time

  browai ctl open [address] [options]   Open the window; all options of browai work
  browai ctl <action> [words] [field=value ...]
  browai ctl close                      Close it
  browai ctl help <action>              What an action takes

With --profile <name> or --private in front of the command there can be several windows.

  browai ctl open localhost:3000 --device phone
  browai ctl click Send
  browai ctl type 'Your name' Ann submit=true
  browai ctl look on=phone,tablet,desktop
  browai ctl batch '{\"steps\": [{\"action\": \"click\", \"name\": \"Next\"}, {\"action\": \"look\"}]}'

Pictures are written to files that the next command replaces; their paths are printed. Text
between <web-...> marks comes from websites.

Actions:
";

#[derive(Serialize, Deserialize)]
struct Request {
    tool: String,
    arguments: Map<String, Value>,
}

/// The folder of one window: its door, its last pictures and what it had to complain about.
struct Room {
    name: String,
    folder: PathBuf,
}

impl Room {
    fn of(profile: Option<&Path>) -> Result<Self> {
        let name = match profile {
            Some(folder) => folder.file_name().and_then(|name| name.to_str()),
            None => Some(PRIVATE),
        };
        Ok(Self::named(name.context("this profile has no name")?))
    }

    fn named(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            folder: glib::user_runtime_dir().join("browai").join(name),
        }
    }

    fn prepare(&self) -> Result<()> {
        door::make_private(&self.folder)
            .with_context(|| format!("cannot use the folder {}", self.folder.display()))
    }

    fn log(&self) -> PathBuf {
        self.folder.join("window.log")
    }

    fn picture(&self, number: usize) -> PathBuf {
        self.folder.join(format!("picture-{number}.jpg"))
    }
}

/// The window's side: takes one command per connection until one of them closes the window.
pub fn listen(profile: Option<&Path>, jobs: mpsc::UnboundedSender<Job>) -> Result<()> {
    let room = Room::of(profile)?;
    room.prepare()?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let mut door = Door::open(&room.name, &room.folder)?;
        let (closing, mut closed) = tokio::sync::mpsc::channel::<()>(1);
        loop {
            let caller = tokio::select! {
                caller = door.next() => caller?,
                _ = closed.recv() => return Ok(()),
            };
            let (jobs, closing) = (jobs.clone(), closing.clone());
            tokio::spawn(async move {
                // A caller who leaves in the middle only loses the answer.
                if let Ok(true) = answer(caller, &jobs).await {
                    let _ = closing.send(()).await;
                }
            });
        }
    })
}

/// Nothing of a window outlasts it.
pub fn leave(profile: Option<&Path>) {
    if let Ok(room) = Room::of(profile) {
        let _ = std::fs::remove_dir_all(room.folder);
    }
}

/// Answers one caller. Returns whether the window is to be closed.
async fn answer(
    caller: impl tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    jobs: &mpsc::UnboundedSender<Job>,
) -> Result<bool> {
    let (reader, mut writer) = tokio::io::split(caller);
    let mut lines = tokio::io::BufReader::new(reader.take(LONGEST));
    let mut line = String::new();
    lines.read_line(&mut line).await?;
    let request: Request = serde_json::from_str(&line)?;
    let is_last = request.tool == CLOSE;
    let told = if is_last {
        Told::default()
    } else {
        match server::steps(&request.tool, request.arguments) {
            Err(problem) => Told::problem(problem),
            Ok(steps) => {
                let (done, finished) = oneshot::channel();
                jobs.unbounded_send(Job { steps, done })?;
                let mut more = [0];
                tokio::select! {
                    finished = finished => Told::from(finished?),
                    // The caller was stopped, and with it what it asked for.
                    _ = lines.read(&mut more) => return Ok(false),
                }
            }
        }
    };
    let mut line = serde_json::to_vec(&told)?;
    line.push(b'\n');
    writer.write_all(&line).await?;
    writer.shutdown().await?;
    Ok(is_last)
}

/// The terminal's side: runs one command.
pub fn run(arguments: impl IntoIterator<Item = OsString>) -> Result<ExitCode> {
    let mut words = Vec::new();
    for word in arguments {
        let word = word.into_string();
        words.push(word.map_err(|word| anyhow!("{word:?} is not readable text"))?);
    }
    let mut words = words.into_iter().peekable();
    let mut window = Vec::new();
    while let Some(option) = words.next_if(|word| word.starts_with("--") && word != "--help") {
        window.push(match option.as_str() {
            "--private" => vec![option],
            "--profile" => vec![option, words.next().context("--profile needs a name")?],
            _ => bail!("{option} goes behind open"),
        });
    }
    let name = match &window[..] {
        [] => "default".into(),
        [one] if one[0] == "--private" => PRIVATE.to_owned(),
        [one] => crate::settings::config::profile_name(&one[1])?,
        _ => bail!("give one of --profile and --private"),
    };
    let command = words.next().unwrap_or_else(|| "help".into());
    let rest: Vec<_> = words.collect();
    match command.as_str() {
        "help" | "--help" | "-h" => help(rest.first().map(String::as_str)),
        "open" => open(&Room::named(&name), window.concat(), &rest),
        tool => {
            let arguments = if tool == CLOSE {
                Map::new()
            } else {
                words::arguments(tool, rest)?
            };
            let tool = tool.to_owned();
            tell(&Room::named(&name), &Request { tool, arguments })
        }
    }
}

fn help(action: Option<&str>) -> Result<ExitCode> {
    let mut text = String::new();
    if let Some(action) = action {
        let tool = server::tool(action)?;
        let _ = writeln!(text, "{action} - {}\n", tool.about);
        for field in words::fields(&tool.schema) {
            let _ = writeln!(text, "  {}={}", field.name, field.takes());
            if !field.about.is_empty() {
                let _ = writeln!(text, "      {}", field.about);
            }
        }
        let given = words::usual(action).join("> <");
        if !given.is_empty() {
            let _ = writeln!(text, "\nIn short: browai ctl {action} <{given}>");
        }
    } else {
        text.push_str(HELP);
        for (name, about) in server::names() {
            let _ = writeln!(text, "  {name:<10} {about}");
        }
    }
    print!("{text}");
    Ok(ExitCode::SUCCESS)
}

/// Opens the window, or another address in the one that is open.
fn open(room: &Room, window: Vec<String>, rest: &[String]) -> Result<ExitCode> {
    if door::call(&room.name, &room.folder).is_ok() {
        let [address] = rest else {
            if rest.is_empty() {
                println!("The window is open already.");
                return Ok(ExitCode::SUCCESS);
            }
            bail!("this window is open already; change it with: browai ctl settings");
        };
        let tool = String::from("navigate");
        let arguments = words::arguments(&tool, vec![address.clone()])?;
        return tell(room, &Request { tool, arguments });
    }
    room.prepare()?;
    let log = std::fs::File::create(room.log())?;
    let mut started = Command::new(std::env::current_exe()?);
    started
        .arg(LISTEN)
        .args(window)
        .args(rest)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log);
    door::set_free(&mut started);
    let mut child = started.spawn().context("cannot start the window")?;
    let since = Instant::now();
    while door::call(&room.name, &room.folder).is_err() {
        let complaint = || std::fs::read_to_string(room.log()).unwrap_or_default();
        if let Some(status) = child.try_wait()? {
            bail!("the window did not open ({status})\n{}", complaint().trim());
        }
        if since.elapsed() > STARTING {
            bail!("the window does not answer\n{}", complaint().trim());
        }
        std::thread::sleep(POLL);
    }
    println!("The window is open. It stays until: browai ctl close");
    Ok(ExitCode::SUCCESS)
}

/// Sends one command to the window and prints what came of it.
fn tell(room: &Room, request: &Request) -> Result<ExitCode> {
    let mut window = door::call(&room.name, &room.folder)
        .map_err(|_| anyhow!("no window is open; open one with: browai ctl open"))?;
    let mut line = serde_json::to_vec(request)?;
    line.push(b'\n');
    window.write_all(&line)?;
    let mut answer = String::new();
    BufReader::new(window).read_line(&mut answer)?;
    if answer.is_empty() {
        bail!("the window was closed");
    }
    let told: Told = serde_json::from_str(&answer)?;
    if !told.text.is_empty() {
        println!("{}", told.text);
    }
    for (index, picture) in told.pictures.iter().enumerate() {
        let path = room.picture(index + 1);
        std::fs::write(&path, BASE64_STANDARD.decode(picture)?)?;
        println!("Picture: {}", path.display());
    }
    Ok(if told.failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}
