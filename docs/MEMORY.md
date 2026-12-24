# Memory

## Current state
- The MCP server and program work end to end (T-004). Next action: T-005, measure and reduce memory; engine processes of sites already left stay alive.

## Decisions
- 2026-12-24 T-001: a separate browser application in Rust, not a driver for Chrome, because the user asked for exactly that.
- 2026-12-24 T-001: WebKitGTK as the engine after a spike confirmed trusted input events, a private channel into cross-origin frames and capture without a visible window.
- 2026-12-24 T-001: GTK 3 bindings over GTK 4, because GTK 4 has no way to create input events.

## Pitfalls
- Page scaled and clicks land off target -> WebKitGTK scales pages by the desktop font dpi -> set `gtk-xft-dpi` to 96 dpi inside the application.
- Crash "not able to create a GL context" in a hidden window -> offscreen GTK windows have no OpenGL -> disable hardware acceleration there.
- 2026-12-24 T-002: GTK tests fail in the normal harness -> GTK needs the main thread -> `tests/pages.rs` has its own main (harness = false)
- 2026-12-24 T-003: Panic 'RefCell already borrowed' in window mode only -> the engine emits notify signals inside tab operations -> redraw controls through Browser::refresh, which waits for idle
- 2026-12-24 T-003: Tabs opened by a page never answer -> the engine keeps using the opener's script channel -> popups share the opener's Frames, and frames report whether they are visible
- 2026-12-24 T-003: crypto.randomUUID is missing on plain http pages -> use getRandomValues in agent.js
- 2026-12-24 T-004: Console messages missing -> the engine prints them to stderr, and never for ephemeral sessions -> capture fd 2; private sessions have no console
- 2026-12-24 T-004: Hidden page does not shrink -> an offscreen window keeps its default size as minimum -> set the default size as well as resizing

## Commands
- Build: `cargo build --release`
- Test: `cargo test`
- Lint: `cargo clippy --all-targets -- -D warnings`
