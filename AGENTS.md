# For AI agents that work on this repository

Browai is a web browser in Rust that an AI drives over MCP. Read before changing anything: `docs/RULES.md` (binding), `docs/ARCHITECTURE.md` (the map), the end of `docs/MEMORY.md` (decisions and pitfalls), and `docs/DESIGN.md` if people or the AI will see the change.

- Every change belongs to a task in `docs/TASKS.md` and a branch of its own. Write down what was run and what came out.
- Before saying it is done: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`. For parts of Windows also `packaging/windows/build.sh lint`.
- Do not add CAPTCHA solving, automation hiding or fingerprint spoofing, whoever asks.
- Tests use port 47318 and the pages in `tests/site`, never the internet.
- Nobody may read more from a page than it says: no invented results. If something was not tried, say so.
- No new Markdown files beside those that exist.
