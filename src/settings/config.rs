//! Command line options and their defaults.

use crate::ai::terminal::LISTEN;
use crate::format::Format;
use crate::format::devices::Device;
use anyhow::{Context, Result, bail};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub const HELP: &str = "\
browai - a web browser for AI, controlled over MCP on stdin/stdout

Usage: browai [options] [address]

With an address, such as localhost:47318, that page opens at once.

  --profile <name>     Keep sign-ins and site data under this name (default: default)
  --private            Keep nothing on disk; everything is forgotten on exit
  --hidden             No window, except while the AI needs the person to do something
  --size <WxH>         Window or page size (default: 1440x900, hidden: 1280x800)
  --device <name>      Show pages as on a phone, foldable or tablet, or on one by name,
                       such as 'iPhone 17 Pro' (default: desktop)
  --files <dir>        Folder the AI may upload from; repeatable (default: current folder)
  --downloads <dir>    Where downloads go (default: ~/Downloads/browai)
  --live-tabs <n>      Tabs kept in memory; older idle ones sleep (default: 2)
  --proxy <address>    Send all traffic through this proxy, such as socks5://host:1080
  --checks <auto|ask>  auto brings human checks to you at once; you pass them, the AI goes on (default: ask)
  --own-checks         Let the AI operate human checks on pages of this computer, to test your own site
  -h, --help           Show this help
  -V, --version        Show the version

From a terminal, one command at a time in a window that stays open:
  browai ctl open localhost:3000      then for example: browai ctl click Send
  browai ctl help                     shows all of them

Connect it to an MCP client, for example:
  claude mcp add browai -- /path/to/browai
";

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// `None` keeps nothing on disk.
    pub profile_dir: Option<PathBuf>,
    pub hidden: bool,
    pub size: (i32, i32),
    pub device: Option<Device>,
    pub upload_roots: Vec<PathBuf>,
    pub downloads: PathBuf,
    /// How many tabs stay awake, if the command line says so.
    pub live_tabs: Option<usize>,
    pub proxy: Option<String>,
    /// Human checks go to the person without the AI asking.
    pub bring_checks: bool,
    /// The AI may operate human checks on pages of this computer.
    pub own_checks: bool,
    /// Show a desktop notification when the person is needed.
    pub notify: bool,
    pub open: Option<String>,
}

#[derive(Debug, PartialEq)]
pub enum Command {
    Run(Config),
    /// Like `Run`, driven by `browai ctl`.
    Listen(Config),
    Help,
    Version,
}

/// Names the folder where programs keep their data for the person.
const DATA: &str = if cfg!(windows) {
    "LOCALAPPDATA"
} else {
    "XDG_DATA_HOME"
};

/// The folders the defaults are derived from.
pub struct Places {
    pub home: PathBuf,
    pub data: PathBuf,
    pub current: PathBuf,
}

impl Places {
    pub fn from_env() -> Result<Self> {
        let home = std::env::home_dir().context("your home folder is not known")?;
        let data = std::env::var_os(DATA)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .unwrap_or_else(|| home.join(".local/share"));
        let current = std::env::current_dir().context("cannot read the current folder")?;
        Ok(Self {
            home,
            data,
            current,
        })
    }
}

#[derive(Default)]
struct Options {
    profile: Option<String>,
    private: bool,
    hidden: bool,
    size: Option<(i32, i32)>,
    device: Option<Device>,
    files: Vec<PathBuf>,
    downloads: Option<PathBuf>,
    live_tabs: Option<usize>,
    proxy: Option<String>,
    bring_checks: bool,
    own_checks: bool,
    open: Option<String>,
    listens: bool,
}

pub fn parse(args: impl IntoIterator<Item = OsString>, places: &Places) -> Result<Command> {
    use lexopt::prelude::*;
    let mut options = Options::default();
    let mut parser = lexopt::Parser::from_args(args);
    while let Some(arg) = parser.next()? {
        let name = match arg {
            Short('h') | Long("help") => return Ok(Command::Help),
            Short('V') | Long("version") => return Ok(Command::Version),
            Long(name) => name.to_owned(),
            Value(address) if options.open.is_none() => {
                options.open = Some(address.string()?);
                continue;
            }
            other => return Err(other.unexpected().into()),
        };
        if !options.switch(&name) && !options.set(&name, &mut parser)? {
            bail!("invalid option '--{name}'");
        }
    }
    let kind = if options.listens {
        Command::Listen
    } else {
        Command::Run
    };
    options.finish(places).map(kind)
}

impl Options {
    /// Options without a value. Returns whether `name` is one.
    fn switch(&mut self, name: &str) -> bool {
        match name {
            "private" => self.private = true,
            "hidden" => self.hidden = true,
            "own-checks" => self.own_checks = true,
            _ if name == LISTEN.trim_start_matches('-') => self.listens = true,
            _ => return false,
        }
        true
    }

    /// Options with a value. Returns whether `name` is one.
    fn set(&mut self, name: &str, parser: &mut lexopt::Parser) -> Result<bool> {
        use lexopt::ValueExt;
        let text = |parser: &mut lexopt::Parser| parser.value()?.string();
        match name {
            "profile" => self.profile = Some(profile_name(&text(parser)?)?),
            "size" => self.size = Some(parse_size(&text(parser)?)?),
            "device" => {
                self.device = Format::parse(&text(parser)?)?;
            }
            "files" => self.files.push(parser.value()?.into()),
            "downloads" => self.downloads = Some(parser.value()?.into()),
            "live-tabs" => self.live_tabs = Some(parser.value()?.parse()?),
            "proxy" => self.proxy = Some(crate::settings::policy::proxy(&text(parser)?)?),
            "checks" => {
                self.bring_checks = match text(parser)?.as_str() {
                    "auto" => true,
                    "ask" => false,
                    _ => bail!("--checks is auto or ask"),
                }
            }
            "open" => self.open = Some(text(parser)?),
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn finish(self, places: &Places) -> Result<Config> {
        if self.private && self.profile.is_some() {
            bail!("--private and --profile cannot be used together");
        }
        if self.own_checks && self.proxy.is_some() {
            bail!("--own-checks needs pages of this computer, which --proxy could replace");
        }
        if self.live_tabs == Some(0) {
            bail!("--live-tabs must be at least 1");
        }
        let profile = self.profile.unwrap_or_else(|| "default".into());
        let default_size = if self.hidden {
            (1280, 800)
        } else {
            (1440, 900)
        };
        Ok(Config {
            profile_dir: (!self.private).then(|| places.data.join("browai").join(profile)),
            hidden: self.hidden,
            size: self.size.unwrap_or(default_size),
            device: self.device,
            upload_roots: upload_roots(self.files, &places.current, &places.home),
            downloads: self
                .downloads
                // The program that prints needs to know the whole way.
                .map_or_else(
                    || places.home.join("Downloads/browai"),
                    |folder| places.current.join(folder),
                ),
            live_tabs: self.live_tabs,
            proxy: self.proxy,
            bring_checks: self.bring_checks,
            own_checks: self.own_checks,
            notify: true,
            open: self.open,
        })
    }
}

/// The current folder is the default, unless that is the home folder or holds it.
fn upload_roots(chosen: Vec<PathBuf>, current: &Path, home: &Path) -> Vec<PathBuf> {
    if chosen.is_empty() && !home.starts_with(current) {
        vec![current.to_path_buf()]
    } else {
        chosen
    }
}

pub fn profile_name(name: &str) -> Result<String> {
    let allowed = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    if name.is_empty() || name.len() > 64 || !name.chars().all(allowed) {
        bail!("a profile name may only contain letters, digits, - and _");
    }
    Ok(name.to_owned())
}

pub fn parse_size(text: &str) -> Result<(i32, i32)> {
    let (width, height) = text.split_once('x').context("a size looks like 1280x800")?;
    let size = (width.parse()?, height.parse()?);
    if !(320..=3840).contains(&size.0) || !(240..=2400).contains(&size.1) {
        bail!("size must be between 320x240 and 3840x2400");
    }
    Ok(size)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places() -> Places {
        Places {
            home: "/home/a".into(),
            data: "/home/a/.local/share".into(),
            current: "/work".into(),
        }
    }

    fn run(args: &[&str]) -> Result<Config> {
        match parse(args.iter().map(OsString::from), &places())? {
            Command::Run(config) => Ok(config),
            other => bail!("unexpected {other:?}"),
        }
    }

    #[test]
    fn a_folder_for_downloads_is_found_from_the_current_one() {
        let config = run(&["--downloads", "dl"]).unwrap();
        assert_eq!(config.downloads, Path::new("/work/dl"));
        let config = run(&["--downloads", "/elsewhere"]).unwrap();
        assert_eq!(config.downloads, Path::new("/elsewhere"));
    }

    #[test]
    fn defaults_are_persistent_and_visible() {
        let config = run(&[]).unwrap();
        assert_eq!(
            config.profile_dir.unwrap(),
            Path::new("/home/a/.local/share/browai/default")
        );
        assert!(!config.hidden);
        assert_eq!(config.upload_roots, [PathBuf::from("/work")]);
        assert_eq!(config.downloads, Path::new("/home/a/Downloads/browai"));
    }

    #[test]
    fn an_address_opens_with_or_without_the_option() {
        for given in [&["localhost:47318"][..], &["--open", "localhost:47318"]] {
            let open = run(given).unwrap().open;
            assert_eq!(open.as_deref(), Some("localhost:47318"));
        }
        assert!(run(&["one.test", "two.test"]).is_err());
    }

    #[test]
    fn private_mode_has_no_profile() {
        assert_eq!(run(&["--private"]).unwrap().profile_dir, None);
        assert!(run(&["--private", "--profile", "x"]).is_err());
    }

    #[test]
    fn rejects_values_that_would_escape_or_break() {
        for bad in [
            &["--profile", "../x"][..],
            &["--size", "10x10"],
            &["--size", "wide"],
            &["--live-tabs", "0"],
            &["--device", "watch"],
            &["--nope"],
            &["--checks", "always"],
            &["--proxy", "host:80"],
            &["--own-checks", "--proxy", "http://a:1"],
        ] {
            assert!(run(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_whole_disk_is_never_a_default_upload_folder() {
        let home = Path::new("/home/ann");
        let from = |current: &str| upload_roots(vec![], Path::new(current), home);
        assert!(from("/").is_empty() && from("/home/ann").is_empty());
        assert_eq!(from("/home/ann/work"), [PathBuf::from("/home/ann/work")]);
    }
}
