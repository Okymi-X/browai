# Memory

## Current state
Planning finished. Next action: T-001.

## Decisions
- 2026-12-24 T-001: Rust with a hand-written CDP client over Node and Playwright, because low memory is a product requirement and the user asked for Rust.
- 2026-12-24 T-001: private pipe over a DevTools port, because any local process could drive a port.

## Pitfalls
- None recorded yet.

## Commands
- Build: `cargo build --release`
- Test: `cargo test`
- Lint: `cargo clippy --all-targets -- -D warnings`
