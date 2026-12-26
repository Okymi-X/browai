//! Starts the browser. With an MCP client on standard input the AI drives; started by
//! a person it is an ordinary browser window.

// On Windows a program with a console would open one beside its window.
#![cfg_attr(windows, windows_subsystem = "windows")]

use anyhow::{Context as _, Result};
use browai::ai::pipes;
use browai::ai::server;
use browai::ai::session::{Job, Session};
use browai::ai::terminal;
use browai::browser::{Browser, links};
use browai::engine;
use browai::format::Format;
use browai::settings::config::{self, Command, Config, Places};
use browai::shell::Shell;
#[cfg(target_os = "linux")]
use browai::shell::developer::looks;
use futures_channel::mpsc;
use futures_util::StreamExt;
use gtk::glib;
use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;
use std::thread;

fn main() -> ExitCode {
    pipes::find_terminal();
    let mut arguments = std::env::args_os().skip(1).peekable();
    if arguments.next_if(|word| word == terminal::WORD).is_some() {
        return terminal::run(arguments).unwrap_or_else(complain);
    }
    let command = Places::from_env().and_then(|places| config::parse(arguments, &places));
    let result = match command {
        Ok(Command::Help) => {
            print!("{}", config::HELP);
            Ok(())
        }
        Ok(Command::Version) => {
            println!("browai {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Ok(Command::Run(config)) => pipes::client_is_connected().and_then(|is_client| {
            let driver = if is_client {
                Driver::Client
            } else {
                Driver::Person
            };
            run(config, driver)
        }),
        Ok(Command::Listen(config)) => run(config, Driver::Terminal),
        Err(error) => Err(error),
    };
    result.map_or_else(complain, |()| ExitCode::SUCCESS)
}

fn complain(error: anyhow::Error) -> ExitCode {
    eprintln!("browai: {error:#}");
    ExitCode::FAILURE
}

/// Who the browser is started for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Driver {
    Person,
    /// An AI over MCP on standard input and output.
    Client,
    /// Commands of `browai ctl`.
    Terminal,
}

fn run(config: Config, driver: Driver) -> Result<()> {
    engine::prepare(config.hidden);
    #[cfg(target_os = "linux")]
    looks::dress();
    let is_person = driver == Driver::Person;
    if let (true, Some(profile)) = (is_person && !config.hidden, &config.profile_dir)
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
    // The window is private if its profile is in use, but keeps its place for the terminal.
    let room = config.profile_dir.clone();
    let browser = Browser::new(config, shell)?;
    browser.show_as(Format::default().on(device));
    let main_loop = glib::MainLoop::new(None, false);

    if !is_person {
        browser.attach_ai();
        browser.restore_tabs();
        serve(&browser, &main_loop, driver, room.clone())?;
    }
    if driver == Driver::Client {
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
        if is_person {
            browser.hand_over(true, "");
            browser.restore_tabs();
            links::receive(&browser);
        }
        browser.page();
        browser.shell.show();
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
    if driver == Driver::Terminal {
        terminal::leave(room.as_deref());
    }
    browser.close_all();
    Ok(())
}

fn serve(
    browser: &Rc<Browser>,
    main_loop: &glib::MainLoop,
    driver: Driver,
    room: Option<PathBuf>,
) -> Result<()> {
    let (lines, mut console) = mpsc::unbounded::<String>();
    let client = pipes::take(lines)?;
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
        let served = if driver == Driver::Terminal {
            terminal::listen(room.as_deref(), jobs)
        } else {
            server::serve(client, jobs)
        };
        if let Err(error) = served {
            eprintln!("browai: the connection ended: {error:#}");
        }
    })?;
    let (session, main_loop) = (Session::new(browser.clone()), main_loop.clone());
    let first = browser.config.open.is_some().then(|| browser.clone());
    context.spawn_local(async move {
        // Whoever starts with an address means that page, and it can take a while.
        if let Some(browser) = first {
            let page = browser.page();
            page.answered().await;
            page.settle().await;
        }
        while let Some(job) = waiting.next().await {
            session.work(job).await;
        }
        // The client is gone, and the browser was there for it.
        main_loop.quit();
    });
    Ok(())
}
