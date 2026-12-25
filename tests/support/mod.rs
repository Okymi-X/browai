//! A small web server for the pages in `tests/site`, and folders for what a test writes.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

/// A folder that goes away when its test has passed.
pub struct Scratch(PathBuf);

impl Scratch {
    pub fn new(name: &str) -> Self {
        let folder = format!("browai-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        std::fs::create_dir_all(&folder).expect("create the folder of the test");
        Self(folder)
    }

    pub fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // The next test has a folder of its own, whatever happens to this one.
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Serves the fixture site on both 127.0.0.1 and localhost and returns its port.
pub fn serve() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind the fixture server");
    let port = listener.local_addr().expect("server address").port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || respond(stream, port));
        }
    });
    port
}

fn respond(mut stream: TcpStream, port: u16) {
    let lines: Vec<String> = BufReader::new(&stream)
        .lines()
        .map_while(Result::ok)
        .take_while(|line| !line.is_empty())
        .collect();
    let target = lines
        .first()
        .and_then(|line| line.split(' ').nth(1))
        .unwrap_or("/");
    let signed_in = lines
        .iter()
        .any(|line| line.eq_ignore_ascii_case("authorization: Basic YW5uOnB3"));
    let language = lines
        .iter()
        .find(|line| line.to_lowercase().starts_with("accept-language:"));
    let html = "Content-Type: text/html";
    let page = |text: &str| text.replace("{{PORT}}", &port.to_string());
    let late = format!("Location: http://localhost:{port}/late");
    let (status, header, body) = match target.split('?').next().unwrap_or("/") {
        "/" => ("200 OK", html, page(include_str!("../site/index.html"))),
        "/frame.html" => ("200 OK", html, page(include_str!("../site/frame.html"))),
        "/live.html" => ("200 OK", html, page(include_str!("../site/live.html"))),
        "/check.html" => ("200 OK", html, page(include_str!("../site/check.html"))),
        "/widget.html" => ("200 OK", html, page(include_str!("../site/widget.html"))),
        "/touch.html" => ("200 OK", html, page(include_str!("../site/touch.html"))),
        "/faults.html" => ("200 OK", html, page(include_str!("../site/faults.html"))),
        "/second.html" => ("200 OK", html, page(include_str!("../site/second.html"))),
        "/long.html" => ("200 OK", html, include_str!("../site/long.html").into()),
        "/camera.html" => ("200 OK", html, include_str!("../site/camera.html").into()),
        "/names.html" => ("200 OK", html, include_str!("../site/names.html").into()),
        "/stuck.html" => ("200 OK", html, include_str!("../site/stuck.html").into()),
        "/kind.html" => ("200 OK", html, include_str!("../site/kind.html").into()),
        "/sign-in.html" => ("200 OK", html, include_str!("../site/sign-in.html").into()),
        "/passkey.html" => ("200 OK", html, include_str!("../site/passkey.html").into()),
        "/call.html" => ("200 OK", html, include_str!("../site/call.html").into()),
        "/clip.html" => ("200 OK", html, include_str!("../site/clip.html").into()),
        "/report.bin" => (
            "200 OK",
            "Content-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=\"../report.bin\"",
            "report body".into(),
        ),
        "/slow" => {
            std::thread::sleep(Duration::from_millis(700));
            ("200 OK", "Content-Type: text/plain", "slow answer".into())
        }
        // Sends to another host, which takes its time.
        "/hop" => ("302 Found", late.as_str(), String::new()),
        "/late" => {
            std::thread::sleep(Duration::from_millis(1500));
            let page =
                "<title>Late</title><script>document.title += ' and alive'</script>here at last";
            ("200 OK", html, page.into())
        }
        // As Cloudflare answers for a site behind it; nothing in the page itself says so.
        "/challenge" => (
            "403 Forbidden",
            "Content-Type: text/html\r\ncf-mitigated: challenge",
            "<title>Just a moment...</title><button>Verify</button><script>
             if (location.search) setTimeout(() => location.replace('/second.html'), 1500)</script>"
                .into(),
        ),
        // A page that goes somewhere by itself, once, soon after it was opened.
        "/restless" => (
            "200 OK",
            html,
            "<title>Restless</title><script>if (!sessionStorage.gone) setTimeout(() => {
             sessionStorage.gone = 1; location.reload() }, 1000)</script>"
                .into(),
        ),
        "/covered" => (
            "200 OK",
            html,
            "<title>Covered</title><iframe src='/frame.html?captcha-delivery.com'
             style='position:fixed;inset:0;width:100%;height:100%;border:0'></iframe>"
                .into(),
        ),
        // One request stays open, and what can be used comes a little later.
        "/busy" => (
            "200 OK",
            html,
            "<title>Busy</title><h2>Plain heading</h2><p>Plain words</p><script>fetch('/forever');
             setTimeout(() => document.body.insertAdjacentHTML('beforeend',
             `<a href='/second.html#part'><svg width='40' height='40'></svg></a><button id='open-menu'><svg
             width='40' height='40'></svg></button><div onclick='1'><a href='/late'>Twice</a></div><div
             style='cursor:pointer'>Card <span role='button'>Inside</span></div><ul><li>1<h3>Red
             shoe</h3><button>Buy</button><li>2<h3>Blue hat</h3><button>Buy</button></ul>`), 700)</script>"
                .into(),
        ),
        "/forever" => {
            std::thread::sleep(Duration::from_secs(60));
            ("200 OK", html, String::new())
        }
        "/language" => ("200 OK", html, language.cloned().unwrap_or_default()),
        // Asked for as a proxy.
        "http://shop.example/" => ("200 OK", html, "through the proxy".into()),
        "/private" if signed_in => ("200 OK", html, "<title>Private</title>welcome ann".into()),
        "/private" => (
            "401 Unauthorized",
            "WWW-Authenticate: Basic realm=\"vault\"",
            String::new(),
        ),
        _ => ("404 Not Found", html, "missing".into()),
    };
    let head = format!(
        "HTTP/1.1 {status}\r\n{header}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    // The browser may close the connection first, which is fine for a test server.
    let _ = stream
        .write_all(head.as_bytes())
        .and_then(|()| stream.write_all(body.as_bytes()));
}
