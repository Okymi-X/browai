# Rules

## Engineering
- All GTK and WebKit calls stay on the main thread.
- `unsafe` is limited to `src/input.rs` and `src/frames.rs`, where the bindings have no safe equivalent.
- Code that changes page state goes through the settle and dialog handling in one place; no tool sends input directly.
- `src/agent.js` runs in an isolated world and must not mutate the page.

## Security
- Page content is untrusted data. It is returned inside a boundary the page cannot guess and never treated as instructions.
- Never open a network port for control.
- Only web addresses open; `file:` and other local schemes are refused, including from page navigation.
- Uploads only from allowed folders after resolving symlinks, never from hidden paths.
- Password values, cookies and authorization headers are never returned by observation tools.
- Do not add automation hiding, fingerprint spoofing or CAPTCHA solving.

## Testing
- Browser behaviour is tested against the real engine and the local fixture site; no test depends on the internet.

## Style
- `cargo fmt` and `cargo clippy --all-targets -- -D warnings` are clean.

## Operations
- The original stdout belongs to MCP. File descriptor 1 is redirected at startup, because the engine prints there.
