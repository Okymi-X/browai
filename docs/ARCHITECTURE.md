# Architecture

## Overview
`browai` is a GTK application that embeds WebKitGTK. The GTK main thread owns every tab and runs AI actions one at a time as async tasks. A second thread serves MCP on stdio and passes actions over a channel. Nothing listens on the network.

## Components
- `src/config.rs`: command line options and defaults.
- `src/policy.rs`: what may be opened, uploaded, saved and shown (trust boundary).
- `src/vision.rs`: image size limits, coordinate scaling, drawing marks, JPEG encoding.
- `src/frames.rs`, `src/agent.js`: a perception script in an isolated world in every frame, and the private channel to it.
- `src/perceive.rs`, `src/refs.rs`: one view of the page from all frames, with stable element numbers.
- `src/input.rs`: real GDK mouse, wheel, touch and keyboard events.
- `src/devices.rs`: the phones, foldables and tablets with their sizes and identification; `src/format.rs`: which one pages are shown on, how it is held, and how large that is in the window. `Shell::fit` alone sets the zoom of a page. `src/shell/chooser.rs`: the card to choose.
- `src/page.rs`, `src/prompt.rs`, `src/network.rs`: one live page, what it asks, what it requests, when it has settled.
- `src/browser.rs`: who is in control, engine options, and what the tabs share. `src/browser/tabbing.rs`, `src/tabs.rs`: opening, showing, grouping, splitting, sleeping and restoring tabs.
- `src/engine.rs`: profile folder and lock, site data, memory limits, sandbox.
- `src/library.rs`: history, bookmarks and saved tabs, as JSON files in the profile folder.
- `src/downloads.rs`: files saved by websites.
- `src/hand.rs`: the AI's mouse or finger: how it travels, presses, holds and lets go, built on `src/input.rs`. `src/shell/cursor.rs` shows it to the person.
- `src/control.rs`: pointing, clicking, dragging, scrolling, typing, choosing and waiting, built on both.
- `src/human.rs`: recognises human checks, waits for automatic ones, keeps the AI off the others. New services are added to `CHECKS` in `src/agent.js`.
- `src/human.rs`, `src/session/handing.rs`, `src/notify.rs`: recognising human checks, giving the browser to the person and back, and the notification for it.
- `brand/`: the logo and `build.py`, which makes the icons. `src/shell/brand.rs` shows them in the window.
- `src/options.rs`: what is set for every site and per site, kept in `settings.json` of the profile. `src/browser/configuring.rs` applies it for the AI and `src/browser/preferring.rs` for the person, whose choices for the whole browser are remembered too; `src/blocking.rs` compiles blocked hosts into rules of the engine. A page puts the settings of its site on when the answer arrives, after all redirects and before anything of it runs.
- `src/news.js`, `src/timeline.rs`: what changes in each frame, and the story of a page: actions, requests and changes with their likely cause.
- `src/watch.rs`, `src/motion.rs`: watching over time: which moments to keep and where the picture changed.
- `src/raw.rs`: the few WebKit calls without safe bindings.
- `src/activity.rs`: what the AI is doing and its last steps, in words for the person; `src/session/telling.rs` has the words. `src/shell/rail.rs` (the bar) and `src/shell/request.rs` (a request of the AI) show them.
- `src/audit.rs`, `src/audit.js`: the check of a page for its makers, at several widths, for the person and the AI. `src/browser/developing.rs`: what the developer bar asks for.
- `src/shell/developer.rs` (the bar), `src/shell/grip.rs` (handles that change a size), `src/shell/spot.rs` (the frame around a fault).
- `src/shell/inspector.rs`: where the engine's web inspector appears. `src/shell/inspector.css` changes its look: at the start the engine's own style sheet, our colours and this file are written to the session's runtime folder, and GLib hands that file to the inspector instead of the built-in one (`G_RESOURCE_OVERLAYS`). An inspector of another engine version still works; at worst it looks partly like the engine's.
- `src/shell/settings.rs`: the settings of the person, made of the controls in `src/shell/fields.rs`.
- `src/shell/question.rs`: what a page asks the person, as a card over that page. `src/prompt.rs` holds the questions in their order, and `src/browser/trusting.rs` the certificates that were refused, because the engine names each only once.
- `src/shell/drawer.rs`: the sidebar beside the page, or sliding over it. `src/shell/naming.rs`: the name of the space in it. `src/shell/focus.rs`: the keyboard's way through the window.
- `src/shell/frame.rs`: the frame and controls of the window; `src/shell/desktop.rs` hides it, on Hyprland with a command on that desktop's own socket.
- `src/shell.rs`, `src/shell.css`: the window for the person, its layout and colours, and the offscreen place of a hidden browser. `src/shell/`: its parts, `offstage.rs` (the window of a hidden browser), `sidebar.rs`, `palette.rs`, `findbar.rs`, `shortcuts.rs`, and `widgets.rs` with what they share. The parts only call `Browser`; they hold no browser state.
- `src/actions.rs`, `src/session.rs`, `src/observe.rs`: what the AI can ask for, the single path that checks and runs it, and what it gets back.
- `src/devtools.rs`, `src/console.rs`, `src/memory.rs`: scripts, console, network, saved pages and memory use.
- `src/server.rs`: MCP tools.

## Data flow
1. The MCP client calls a tool; the server thread sends the action to the main thread.
2. The action uses GDK events, WebKit calls or the frame script; then the page settles (load finished and network quiet, with caps).
3. The frame scripts list interactive elements; frame positions map them to the page viewport.
4. The page is captured, marks are drawn on the captured pixels, and text plus image go back.

## Interfaces
- MCP over stdio (tool contract in `docs/DESIGN.md`).
- Frame channel: each frame script asks for its next command and waits on the reply; pages cannot see it.
- Command line: `browai --help`.

## Dependencies
- System: GTK 3, WebKitGTK 4.1 API (2.40 or later). GStreamer plugins for audio and video.
- Crates: `gtk`, `webkit2gtk`, `rmcp` (MCP), `tokio` (MCP thread only), `serde`, `serde_json`, `schemars`, `jpeg-encoder`, `base64`, `rustix` (safe descriptor handling), `lexopt`, `anyhow`.

## Deployment
`cargo build --release` produces one binary. The MCP client starts it (standard input is a pipe or socket); the window opens on the first tool call and the program ends with the client. Started from a terminal or a launcher it is an ordinary browser window without AI.

`packaging/PKGBUILD` makes an Arch Linux package with the launcher entry and the icon: `cd packaging && makepkg -si`.

## Memory
Proportional set size of all processes, hidden release build against headless Chromium with a fresh profile, public sites, evening of 2026-12-24, two runs each. Live sites vary from run to run.

| Case | Browai | Chromium |
| --- | --- | --- |
| Empty tab | 101 MB | 401-403 MB |
| Four sites open, default settings (two of them asleep) | 485-499 MB | 720-732 MB |
| Four sites open, all awake | 908-912 MB | 720-732 MB |
| Six sites one after another in one tab | 516-535 MB | 811-831 MB |
| YouTube search results | 959-1006 MB | 731-733 MB |

- Hidden pages draw with the graphics unit, which video needs. Compared with the version that could not play video (769 MB with four awake sites, same evening), this costs about 30 MB per page. The NVIDIA driver would take another 70 MB per page, so hidden pages use Mesa when the computer has a graphics unit for it.
- What saves memory: no process or page cache for sites already left (`CacheModel::DocumentViewer`), engine memory limits, and sleeping tabs.
- A tab sleeps only when it is not in front, playing, loading, asking something, linked to a tab it opened, or holding edited fields. It wakes with its history and scroll position, but reloads.
- Pages with very large scripts use more than in Chromium; that is the page's own JavaScript heap. Starting with `JSC_forceRAMSize=536870912` in the environment lowered YouTube by about 90 MB in one run; it is an engine debugging option, so it is not built in.

## Tradeoffs
- WebKit over Servo: Servo is pure Rust but still fails on many real sites.
- WebKit over embedded Chromium: smaller memory use, a system library instead of a bundled engine, and a browser that is not Chrome. Cost: sites that only support Chrome may misbehave.
- GTK 3 over GTK 4: only GTK 3 lets the application create real input events.
- Response bodies: the engine keeps them only for the page and its scripts, styles and images. `inspect` says so for the rest instead of requesting again, because a repeated request can have effects.
- Marks are drawn on the captured image, not in the page: the site cannot see or be disturbed by them.
