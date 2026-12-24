# Architecture

## Overview
`browai` is a single-threaded async Rust process. It speaks MCP on stdio to the AI client and the Chrome DevTools Protocol (CDP) to a browser it starts itself, over an inherited pipe.

## Components
- `src/config.rs`: command line options and defaults.
- `src/policy.rs`: what may be opened, uploaded, saved and shown (trust boundary).
- `src/cdp.rs`: CDP client: request ids, timeouts, event stream; pipe or loopback WebSocket.
- `src/chrome.rs`: browser discovery, launch flags, profile lock check.
- `src/vision.rs`: image limits, drawing marks on screenshots, JPEG encoding.
- `src/agent.js`: perception script run in an isolated world in each frame.

## Data flow
1. MCP client calls a tool.
2. The action runs over CDP; the page settles (load finished and network quiet, with caps).
3. The perception script lists interactive elements per frame; frame offsets map them to the main viewport.
4. A screenshot is captured, marks are drawn on the pixels in Rust, and text plus image go back to the client.

## Interfaces
- MCP over stdio (tool contract in `docs/DESIGN.md`).
- CDP over file descriptors 3 and 4, or a loopback DevTools endpoint with `--attach`.
- Command line: `browai --help`.

## Dependencies
- Runtime: Chrome, Chromium, Brave or Edge.
- Crates: `rmcp` (MCP), `tokio`, `serde`, `serde_json`, `schemars`, `image` (PNG and JPEG only), `command-fds` (safe descriptor passing), `tokio-tungstenite` (attach mode), `lexopt`, `base64`, `anyhow`.

## Deployment
`cargo build --release` produces one binary. The MCP client starts it; the browser starts on the first tool call and closes with the client.

## Tradeoffs
- Hand-written CDP client over a generated one: only the methods in use, far smaller build and binary.
- Marks are drawn on the image, not in the page: the site cannot see or be disturbed by them.
- Site isolation stays on although it costs memory: the browser holds signed-in sessions.
