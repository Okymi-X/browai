# Memory

## Current state
- Core rules and image handling are done (T-001). Next action: T-002, tabs and perception.

## Decisions
- 2026-12-24 T-001: a separate browser application in Rust, not a driver for Chrome, because the user asked for exactly that.
- 2026-12-24 T-001: WebKitGTK as the engine after a spike confirmed trusted input events, a private channel into cross-origin frames and capture without a visible window.
- 2026-12-24 T-001: GTK 3 bindings over GTK 4, because GTK 4 has no way to create input events.

## Pitfalls
- Page scaled and clicks land off target -> WebKitGTK scales pages by the desktop font dpi -> set `gtk-xft-dpi` to 96 dpi inside the application.
- Crash "not able to create a GL context" in a hidden window -> offscreen GTK windows have no OpenGL -> disable hardware acceleration there.

## Commands
- Build: `cargo build --release`
- Test: `cargo test`
- Lint: `cargo clippy --all-targets -- -D warnings`
