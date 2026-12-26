//! What may be opened, uploaded, saved and shown. Everything that crosses from the
//! model or a web page into this machine is checked here.

use anyhow::{Context, Result, bail};
use std::path::{Component, Path, PathBuf};

pub const SEARCH: &str = "https://duckduckgo.com/?q=";
const SECRET_HEADERS: [&str; 6] = [
    "authorization",
    "cookie",
    "proxy-authorization",
    "set-cookie",
    "x-api-key",
    "x-csrf-token",
];

/// Turns what was typed into an address: a web address, a bare host, or search words.
pub fn destination(typed: &str) -> Result<String> {
    let typed = typed.trim();
    if typed.is_empty() {
        bail!("give an address or words to search for");
    }
    let lower = typed.to_ascii_lowercase();
    if lower == "about:blank" || lower.starts_with("http://") || lower.starts_with("https://") {
        return Ok(typed.to_owned());
    }
    if typed.contains(char::is_whitespace) {
        return Ok(search(typed));
    }
    let host = host_part(&lower);
    if is_local(host) {
        return Ok(format!("http://{typed}"));
    }
    if let Some(scheme) = local_scheme(&lower) {
        bail!("{scheme}: addresses are not allowed; only http and https open here");
    }
    if host.contains('.') && !host.starts_with('.') && !host.ends_with('.') {
        return Ok(format!("https://{typed}"));
    }
    Ok(search(typed))
}

fn search(words: &str) -> String {
    words.bytes().fold(SEARCH.to_owned(), |mut address, byte| {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            address.push(byte.into());
        } else {
            address.push_str(&format!("%{byte:02X}"));
        }
        address
    })
}

fn host_part(address: &str) -> &str {
    let host = address.split(['/', '?', '#']).next().unwrap_or(address);
    match host.rsplit_once(':') {
        Some((name, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => host,
    }
}

/// The host of a web address.
pub fn host(address: &str) -> Option<String> {
    let address = gtk::glib::Uri::parse(address, gtk::glib::UriFlags::NONE).ok()?;
    let is_web = matches!(address.scheme().as_str(), "http" | "https");
    let host = address.host().filter(|host| is_web && !host.is_empty())?;
    Some(host.to_lowercase())
}

/// The address without the name and password that can stand in front of the host. They are for
/// the site only, and what looks like a host there can pretend to be another site.
pub fn without_sign_in(address: &str) -> String {
    let Some((scheme, rest)) = address.split_once("://") else {
        return address.to_owned();
    };
    let end = rest.find(['/', '\\', '?', '#']).unwrap_or(rest.len());
    match rest[..end].rfind('@') {
        Some(at) => format!("{scheme}://{}", &rest[at + 1..]),
        None => address.to_owned(),
    }
}

/// The origin of a page that may be given a secret: encrypted, or on this computer.
pub fn safe_origin(address: &str) -> Option<String> {
    let host = host(address)?;
    let parts = gtk::glib::Uri::parse(address, gtk::glib::UriFlags::NONE).ok()?;
    let scheme = parts.scheme();
    if scheme != "https" && !is_this_computer(address) {
        return None;
    }
    let host = if host.contains(':') {
        format!("[{host}]")
    } else {
        host
    };
    let usual = if scheme == "https" { 443 } else { 80 };
    Some(match parts.port() {
        port if port > 0 && port != usual => format!("{scheme}://{host}:{port}"),
        _ => format!("{scheme}://{host}"),
    })
}

/// Whether a page is served by this computer.
pub fn is_this_computer(address: &str) -> bool {
    host(address).is_some_and(|host| {
        host == "localhost"
            || host
                .parse::<std::net::IpAddr>()
                .is_ok_and(|address| address.is_loopback())
    })
}

/// Languages go into a header of every request.
pub fn languages(names: &[String]) -> Result<()> {
    let is_name = |name: &String| {
        (2..=35).contains(&name.len())
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    };
    if names.len() > 10 {
        bail!("name at most 10 languages");
    }
    match names.iter().find(|name| !is_name(name)) {
        Some(name) => bail!("\"{name}\" is not a language such as fr-FR"),
        None => Ok(()),
    }
}

/// A proxy the person chose on the command line.
pub fn proxy(address: &str) -> Result<String> {
    let known = ["http://", "https://", "socks4://", "socks5://", "socks://"];
    if known.iter().any(|scheme| address.starts_with(scheme)) {
        Ok(address.to_owned())
    } else {
        bail!("a proxy is an address such as http://host:3128 or socks5://host:1080")
    }
}

fn is_local(host: &str) -> bool {
    host == "localhost" || host == "[::1]" || host.parse::<std::net::Ipv4Addr>().is_ok()
}

/// The scheme of `address` when it has one, ignoring `host:port`.
fn local_scheme(address: &str) -> Option<&str> {
    let (scheme, rest) = address.split_once(':')?;
    let is_port = rest.starts_with(|c: char| c.is_ascii_digit());
    let is_scheme = scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b));
    (is_scheme && !is_port).then_some(scheme)
}

/// Whether a page may take a tab or frame to `address`.
pub fn page_may_open(address: &str) -> bool {
    let scheme = address.split(':').next().unwrap_or_default();
    ["http", "https", "about", "blob", "data"]
        .iter()
        .any(|allowed| scheme.eq_ignore_ascii_case(allowed))
}

/// Resolves an upload path and checks it is a visible file inside an allowed folder.
pub fn upload(path: &str, roots: &[PathBuf]) -> Result<PathBuf> {
    let real = Path::new(path)
        .canonicalize()
        .with_context(|| format!("cannot open {path}"))?;
    if !real.is_file() {
        bail!("{path} is not a file");
    }
    let allowed = roots
        .iter()
        .filter_map(|root| root.canonicalize().ok())
        .any(|root| {
            real.strip_prefix(&root)
                .is_ok_and(|inside| !is_hidden(inside))
        });
    if !allowed {
        bail!(
            "{path} is outside the allowed folders ({}) or is hidden. The person can allow a folder with --files",
            roots
                .iter()
                .map(|r| r.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    Ok(real)
}

fn is_hidden(path: &Path) -> bool {
    path.components().any(|part| match part {
        Component::Normal(name) => name.to_string_lossy().starts_with('.'),
        _ => false,
    })
}

/// A free path in `folder` for a file name suggested by a website.
pub fn save_path(folder: &Path, suggested: &str) -> PathBuf {
    let name = safe_name(suggested);
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, format!(".{extension}")),
        _ => (name.as_str(), String::new()),
    };
    std::iter::once(folder.join(&name))
        .chain((2..).map(|n| folder.join(format!("{stem}-{n}{extension}"))))
        .find(|path| !path.exists())
        .unwrap_or_else(|| folder.join(&name))
}

fn safe_name(suggested: &str) -> String {
    let last = suggested.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = last.chars().filter(|c| !c.is_control()).take(120).collect();
    let clean = clean.trim_matches(['.', ' ']);
    if clean.is_empty() {
        "download".into()
    } else {
        clean.into()
    }
}

pub fn is_secret_header(name: &str) -> bool {
    SECRET_HEADERS
        .iter()
        .any(|secret| name.eq_ignore_ascii_case(secret))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_sign_in_is_not_part_of_the_address() {
        let bare = "https://shop.example/a?b=c@d#e@f";
        assert_eq!(without_sign_in(bare), bare);
        let whole = "https://ann:p@ss@shop.example/a?b=c@d#e@f";
        assert_eq!(without_sign_in(whole), bare);
        assert_eq!(without_sign_in("about:blank"), "about:blank");
        let trick = "https://evil.example\\@shop.example/";
        assert_eq!(without_sign_in(trick), trick);
    }

    #[test]
    fn addresses_hosts_and_words() {
        for (typed, expected) in [
            ("https://a.test/x", "https://a.test/x"),
            ("example.com/path?q=1", "https://example.com/path?q=1"),
            ("localhost:47318/app", "http://localhost:47318/app"),
            ("127.0.0.1:47318", "http://127.0.0.1:47318"),
            ("example.com:8443", "https://example.com:8443"),
            ("about:blank", "about:blank"),
            ("rust", "https://duckduckgo.com/?q=rust"),
            ("what is a&b", "https://duckduckgo.com/?q=what%20is%20a%26b"),
        ] {
            assert_eq!(destination(typed).unwrap(), expected);
        }
    }

    #[test]
    fn local_schemes_are_refused() {
        for bad in [
            "file:///etc/passwd",
            "FILE:/etc/passwd",
            "javascript:alert(1)",
            "webkit://gpu",
            "",
        ] {
            assert!(destination(bad).is_err(), "{bad}");
        }
        assert!(!page_may_open("file:///etc/passwd"));
        assert!(!page_may_open("mailto:a@b.test"));
        assert!(page_may_open("HTTPS://a.test"));
    }

    #[test]
    fn uploads_stay_inside_visible_allowed_folders() {
        let base = std::env::temp_dir().join(format!("browai-policy-{}", std::process::id()));
        let root = base.join("root");
        fs::create_dir_all(root.join(".ssh")).unwrap();
        for file in ["root/ok.txt", "root/.ssh/key", "outside.txt"] {
            fs::write(base.join(file), "x").unwrap();
        }
        // On Windows only an administrator can make one.
        #[cfg(unix)]
        std::os::unix::fs::symlink(base.join("outside.txt"), root.join("link.txt")).unwrap();
        let check = |path: &str| {
            upload(
                base.join(path).to_str().unwrap(),
                std::slice::from_ref(&root),
            )
        };
        assert!(check("root/ok.txt").is_ok());
        for bad in [
            "root/.ssh/key",
            "outside.txt",
            "root/link.txt",
            "root/../outside.txt",
            "root",
            "root/none",
        ] {
            assert!(check(bad).is_err(), "{bad}");
        }
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn download_names_cannot_leave_the_folder() {
        let folder = Path::new("/nonexistent");
        for (name, expected) in [
            ("report.pdf", "report.pdf"),
            ("../../.bashrc", "bashrc"),
            ("a\\b\\c.exe", "c.exe"),
            ("...", "download"),
            ("", "download"),
        ] {
            assert_eq!(save_path(folder, name), folder.join(expected));
        }
    }

    #[test]
    fn an_existing_download_is_not_overwritten() {
        let folder = std::env::temp_dir().join(format!("browai-save-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("a.txt"), "x").unwrap();
        assert_eq!(save_path(&folder, "a.txt"), folder.join("a-2.txt"));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn only_loopback_addresses_are_this_computer() {
        for own in [
            "http://localhost:47318/x",
            "https://127.0.0.1/",
            "http://127.9.9.9/",
            "http://[::1]:47318/",
        ] {
            assert!(is_this_computer(own), "{own}");
        }
        for other in [
            "http://localhost.example.com/",
            "http://192.168.1.4/",
            "https://127.0.0.1@example.com/",
            "about:blank",
            "",
        ] {
            assert!(!is_this_computer(other), "{other}");
        }
    }
}
