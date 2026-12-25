//! Starts the browser. With an MCP client on standard input the AI drives; started by
//! a person it is an ordinary browser window.

use anyhow::{Context as _, Result};
use browai::ai::server;
use browai::ai::session::{Job, Session};
use browai::browser::{Browser, links};
use browai::devtools::console::Console;
use browai::engine;
use browai::format::Format;
use browai::settings::config::{self, Command, Config, Places};
use browai::shell::Shell;
use browai::shell::developer::inspector;
use futures_channel::mpsc;
use futures_util::StreamExt;
use gtk::glib;
use rustix::fs::FileType;

use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::process::ExitCode;
use std::rc::Rc;
use std::thread;

fn main() -> ExitCode {
    let command =
        Places::from_env().and_then(|places| config::parse(std::env::args_os().skip(1), &places));
    let result = match command {
        Ok(Command::Help) => {
            print!("{}", config::HELP);
            Ok(())
        }
        Ok(Command::Version) => {
            println!("browai {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Ok(Command::Run(config)) => run(config),
        Err(error) => Err(error),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("browai: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(config: Config) -> Result<()> {
    engine::prepare(config.hidden);
    inspector::dress();
    let serving = client_is_connected()?;
    if let (false, Some(profile)) = (serving || config.hidden, &config.profile_dir)
        && links::pass_on(profile, config.open.as_deref())
    {
        return Ok(());
    }
    gtk::init().context("a graphical session is needed, also with --hidden")?;
    let shell = if config.hidden {
        Shell::hidden(config.size)
    } else {
        Shell::window(config.size)
    };
    let (open, device) = (config.open.clone(), config.device);
    let browser = Browser::new(config, shell)?;
    browser.show_as(Format::default().on(device));
    let main_loop = glib::MainLoop::new(None, false);

    if serving {
        browser.attach_ai();
        browser.restore_tabs();
        serve(&browser, Outputs::separate()?, &main_loop)?;
        let owner = Rc::downgrade(&browser);
        browser.shell.on_close(move || {
            if let Some(browser) = owner.upgrade() {
                let owner = Rc::downgrade(&browser);
                browser.leave(move || {
                    if let Some(browser) = owner.upgrade() {
                        browser.person_closed_window();
                        browser.shell.close();
                    }
                });
            }
        });
    } else {
        browser.hand_over(true, "");
        browser.restore_tabs();
        browser.page();
        browser.shell.show();
        links::receive(&browser);
        for notice in browser.take_notices() {
            browser.set_status(&notice);
        }
        let (owner, main_loop) = (Rc::downgrade(&browser), main_loop.clone());
        browser.shell.on_close(move || {
            if let Some(browser) = owner.upgrade() {
                let main_loop = main_loop.clone();
                browser.leave(move || main_loop.quit());
            }
        });
    }
    if let Some(address) = open {
        browser.navigate(&browser.page(), &address)?;
        browser.shell.show();
    }
    main_loop.run();
    browser.close_all();
    Ok(())
}

/// A client connects through a pipe or socket. A terminal or /dev/null means a person.
fn client_is_connected() -> Result<bool> {
    let kind = FileType::from_raw_mode(rustix::fs::fstat(rustix::stdio::stdin())?.st_mode);
    Ok(matches!(kind, FileType::Fifo | FileType::Socket))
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

fn serve(browser: &Rc<Browser>, outputs: Outputs, main_loop: &glib::MainLoop) -> Result<()> {
    let Outputs {
        client,
        errors,
        printed,
    } = outputs;
    let (lines, mut console) = mpsc::unbounded::<String>();
    thread::Builder::new()
        .name("console".into())
        .spawn(move || Outputs::sort(printed, errors, &lines))?;
    let context = glib::MainContext::default();
    let owner = browser.clone();
    context.spawn_local(async move {
        while let Some(line) = console.next().await {
            // What happens while the person drives is theirs.
            if !owner.person_in_control() {
                owner.console.push(&line);
            }
        }
    });

    let (jobs, mut waiting) = mpsc::unbounded::<Job>();
    thread::Builder::new().name("mcp".into()).spawn(move || {
        if let Err(error) = server::serve(client, jobs) {
            eprintln!("browai: the connection ended: {error:#}");
        }
    })?;
    let (session, main_loop) = (Session::new(browser.clone()), main_loop.clone());
    context.spawn_local(async move {
        while let Some(job) = waiting.next().await {
            session.work(job).await;
        }
        // The client is gone, and the browser was there for it.
        main_loop.quit();
    });
    Ok(())
}
