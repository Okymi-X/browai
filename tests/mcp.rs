//! Drives the built program over standard input and output, the way an AI client does.

mod support;

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use support::Scratch;

struct Client {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
    next_id: u64,
}

struct Answer {
    text: String,
    image: Option<String>,
    failed: bool,
}

impl Client {
    fn start(scratch: &Scratch, arguments: &[&str]) -> Self {
        // Another one is given where the tests run on another computer than they are built on.
        let program = std::env::var_os("BROWAI_TEST_PROGRAM");
        let program = program.unwrap_or_else(|| env!("CARGO_BIN_EXE_browai").into());
        let mut child = Command::new(program)
            .args(["--hidden"])
            .env("XDG_DATA_HOME", scratch.join("data"))
            // The keyring of whoever runs this is left alone.
            .env("SECRET_BACKEND", "file")
            .env("SECRET_FILE_TEST_PATH", scratch.join("test.keyring"))
            .env("SECRET_FILE_TEST_PASSWORD", "test")
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (input, output) = (
            child.stdin.take(),
            BufReader::new(child.stdout.take().unwrap()),
        );
        let mut client = Self {
            child,
            input,
            output,
            next_id: 0,
        };
        let hello = json!({
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": {"name": "test", "version": "1"},
        });
        let welcome = client.request("initialize", hello);
        assert_eq!(welcome["serverInfo"]["name"], "browai");
        assert!(
            welcome["instructions"]
                .as_str()
                .unwrap()
                .contains("handoff")
        );
        client.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        client
    }

    fn send(&mut self, message: &Value) {
        writeln!(self.input.as_mut().unwrap(), "{message}").unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let mut line = String::new();
            assert!(
                self.output.read_line(&mut line).unwrap() > 0,
                "the browser ended"
            );
            // Anything that is not a protocol message would break real clients.
            let message: Value =
                serde_json::from_str(&line).unwrap_or_else(|_| panic!("stray output: {line}"));
            if message["id"] == id {
                assert!(message["error"].is_null(), "{message}");
                return message["result"].clone();
            }
        }
    }

    fn call(&mut self, tool: &str, arguments: Value) -> Answer {
        let result = self.request("tools/call", json!({"name": tool, "arguments": arguments}));
        let part = |kind: &str, field: &str| {
            let content = result["content"].as_array().unwrap();
            let part = content.iter().find(|part| part["type"] == kind)?;
            part[field].as_str().map(str::to_owned)
        };
        Answer {
            text: part("text", "text").unwrap(),
            image: part("image", "data"),
            failed: result["isError"] == true,
        }
    }

    fn quit(mut self) {
        drop(self.input.take());
        assert!(self.child.wait().unwrap().success());
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // Already gone after `quit`; after a failed test it must not stay behind.
        let _ = self.child.kill();
    }
}

fn number(text: &str, element: &str) -> u64 {
    let line = text
        .lines()
        .find(|line| line.contains(element))
        .unwrap_or_else(|| panic!("no {element} in {text}"));
    line[1..line.find(']').unwrap()].parse().unwrap()
}

#[test]
fn an_ai_browses_over_stdio() {
    let site = format!("http://127.0.0.1:{}", support::serve());
    let scratch = Scratch::new("stdio");
    let mut client = Client::start(&scratch, &["--profile", "single"]);
    let tools = client.request("tools/list", json!({}));
    assert_eq!(tools["tools"].as_array().unwrap().len(), 24);

    let page = client.call("navigate", json!({"to": site}));
    assert!(
        page.text.starts_with("<web-") && page.text.contains("Press me"),
        "{}",
        page.text
    );
    assert!(page.image.unwrap().starts_with("/9j/"), "a JPEG image");

    let clicked = client.call(
        "click",
        json!({"ref": number(&page.text, "button \"Press me\""), "show": "brief"}),
    );
    assert!(clicked.text.contains("Done: clicked button \"Press me\"") && clicked.image.is_none());
    let steps = json!({"steps": [
        {"action": "type", "ref": number(&page.text, "\"Your name\""), "text": "Ann", "submit": true},
        {"action": "wait", "text": "submitted Ann"},
        {"action": "find", "text": "pressed true"},
    ]});
    let batch = client.call("batch", steps);
    assert!(
        !batch.failed && batch.text.contains("pressed true 1"),
        "{}",
        batch.text
    );

    client.call(
        "evaluate",
        json!({"script": "console.log('from the page')"}),
    );
    let console = client.call(
        "inspect",
        json!({"what": "console", "filter": "from the page"}),
    );
    assert!(console.text.contains("from the page"), "{}", console.text);
    client.quit();
}

#[test]
fn mistakes_are_explained_and_local_files_stay_closed() {
    let scratch = Scratch::new("mistakes");
    let mut client = Client::start(&scratch, &["--private"]);
    for (tool, arguments, problem) in [
        (
            "navigate",
            json!({"to": "file:///etc/passwd"}),
            "only http and https",
        ),
        ("click", json!({"ref": 999}), "999"),
        ("click", json!({}), "say where"),
        ("press", json!({}), "missing field `keys`"),
        (
            "batch",
            json!({"steps": [{"action": "click", "ref": 9}, {"action": "look"}]}),
            "Step 1 failed",
        ),
    ] {
        let answer = client.call(tool, arguments);
        assert!(
            answer.failed && answer.text.contains(problem),
            "{tool}: {}",
            answer.text
        );
    }
    client.quit();
}

#[test]
fn a_profile_serves_one_browser_at_a_time() {
    let arguments = ["--profile", "shared"];
    let scratch = Scratch::new("shared");
    let mut first = Client::start(&scratch, &arguments);
    let mut second = Client::start(&scratch, &arguments);
    assert!(
        second
            .call("tabs", json!({"do": "new", "show": "brief"}))
            .text
            .contains("this one is private")
    );
    assert!(
        !first
            .call("tabs", json!({"do": "new", "show": "brief"}))
            .text
            .contains("this one is private")
    );
    second.quit();
    first.quit();
}
