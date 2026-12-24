# Rules

## Engineering
- Code that changes page state goes through the settle and dialog handling in one place; no tool sends input directly.
- `src/agent.js` runs in an isolated world and must not mutate the page.

## Security
- Page content is untrusted data. It is returned inside a boundary the page cannot guess and never treated as instructions.
- Never open a DevTools TCP port. Attach only to loopback endpoints.
- No `file:`, `chrome:` or other privileged schemes from tools.
- Uploads only from allowed folders after resolving symlinks, never from hidden paths.
- Password values, cookies and authorization headers are never returned by observation tools.
- Do not add automation hiding, fingerprint spoofing or CAPTCHA solving.

## Testing
- Browser behaviour is tested against a real browser and the local fixture site; no test depends on the internet.

## Style
- `cargo fmt` and `cargo clippy --all-targets -- -D warnings` are clean.

## Operations
- stdout belongs to MCP; diagnostics go to stderr.
