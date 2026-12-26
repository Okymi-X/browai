# Architecture

## Overview
`browai` is a GTK application that embeds a web engine of the system: WebKitGTK on Linux, WebView2 on Windows. The GTK main thread owns every tab and runs AI actions one at a time as async tasks. A second thread serves MCP on stdio and passes actions over a channel. Nothing listens on the network.

## Components
Every folder in `src/` is one topic. Its `mod.rs` says what the folder is for and holds the main part of it; only `main.rs` (start) and `lib.rs` (list of the topics) stand beside the folders.

### `src/ai/`
The side of the AI: what it can ask for, the one path that runs it, what it gets back.
- `src/ai/activity.rs`: what the AI is doing and its last steps, in words for the person; `src/ai/session/telling.rs` has the words. `src/shell/driving/rail.rs` (the bar) and `src/shell/driving/request.rs` (a request of the AI) show them.
- `src/ai/actions.rs`, `src/ai/session/mod.rs`, `src/ai/observe.rs`: what the AI can ask for, the single path that checks and runs it, and what it gets back.
- `src/ai/session/aiming.rs`: from what the AI names (a number, words, a position) to the one thing meant. `src/ai/session/viewing.rs`: `look`.
- `src/ai/server.rs`: MCP tools.
- `src/ai/terminal/`: `browai ctl`. The window it opens runs the same tools as the MCP server and waits behind a door in the runtime folder of the user: a Unix socket in a folder only they can enter, whose caller is checked too, or a named pipe on Windows with a name that cannot be guessed. One command is one connection with one line of JSON each way. `src/ai/terminal/words.rs` turns words into fields by the schemas of the tools, so a new tool needs nothing there.

### `src/browser/`
Who is in control, and everything the tabs share.
- `src/browser/mod.rs`: who is in control, engine options, and what the tabs share. `src/browser/tabbing.rs`, `src/browser/tabs.rs`: opening, showing, grouping, splitting, sleeping and restoring tabs.
- `src/browser/library.rs`: history, bookmarks and saved tabs, as JSON files in the profile folder.
- `src/browser/downloads.rs`: files saved by websites.
- `src/browser/links.rs`: links of other programs, taken over the message bus of the desktop by the window that is open, and being the default browser. `src/browser/leaving.rs`: closing the window after every page was asked.
- `src/browser/signing.rs`: when a sign-in is kept, whom it is given to, and what the AI may do with it; passkeys from the request of the page to the answer of the person.

### `src/page/`
One live page: its frames, requests and questions. `scripts/` runs inside pages.
- `src/page/frames.rs`, `src/page/scripts/agent.js`: a perception script in an isolated world in every frame, and the private channel to it.
- `src/page/mod.rs`, `src/page/prompt.rs`, `src/page/network.rs`: one live page, what it asks, what it requests, when it has settled.
- `src/page/pulse.rs`: whether a page still answers. A page that is silent for 6 seconds, with no script of ours at work and no dialog open, asks the question `Stuck`; the question goes when the page answers.
- `src/page/scripts/news.js`, `src/sight/timeline.rs`: what changes in each frame, and the story of a page: actions, requests and changes with their likely cause.
- `src/page/scripts/signin.js`: finds and fills sign-in forms, in the isolated world. `src/page/scripts/passkey.js`: `navigator.credentials` for pages, which the engine does not have; it runs in the world of the page, so nothing it says is trusted.

### `src/sight/`
What the AI sees, now and over time.
- `src/sight/vision.rs`: image size limits, coordinate scaling, drawing marks, JPEG encoding.
- `src/sight/overview.rs`: the page from top to bottom in pieces, and the same page on several screens side by side. `src/devtools/resizing.rs` changes the size of a page for a moment and puts it back.
- `src/sight/perceive.rs`, `src/sight/refs.rs`: one view of the page from all frames, with stable element numbers.
- `src/sight/watch.rs`, `src/sight/motion.rs`: watching over time: which moments to keep and where the picture changed.

### `src/control/`
What the hands of the AI do on a page.
- `src/control/input.rs`: real GDK mouse, wheel, touch and keyboard events.
- `src/control/hand.rs`: the AI's mouse or finger: how it travels, presses, holds and lets go, built on `src/control/input.rs`. `src/shell/driving/cursor.rs` shows it to the person.
- `src/control/mod.rs`: pointing, clicking, dragging, scrolling, typing, choosing and waiting, built on both.
- `src/control/human.rs`: recognises human checks, waits for automatic ones, keeps the AI off the others. New services are added to `CHECKS` in `src/page/scripts/agent.js`.
- `src/control/human.rs`, `src/ai/session/handing.rs`, `src/browser/notify.rs`: recognising human checks, giving the browser to the person and back, and the notice on the desktop, of which there is at most one: it stays until the person comes, and a click on it brings the window to the front.

### `src/engine/`
The web engine, and nothing else names it.
- `src/engine/web/`: the one seam. `linux/` hands on WebKitGTK with what it lacks; `windows/` has the same names over WebView2, so that everything above it is written once.
- `src/engine/mod.rs`: what the engine is told before it starts (drivers, video, name lookups), profile folder and lock, site data, memory limits, sandbox.
- `src/engine/raw.rs`: the few calls to GTK and the system without safe bindings.
- `src/engine/web/windows/protocol.rs`, `channel.rs`, `start.rs`: the engine's own protocol, which reaches it inside the program and never over a port, and the private channel into each frame. `view.rs`, `loading.rs`, `input.rs`, `keys.rs`: the page as a widget. `asking.rs`, `menu.rs`, `failing.rs`, `finding.rs`, `inspector.rs`: what Edge would show itself and Browai shows in its place.
- `src/engine/web/windows/over.rs`: a page is a window of the engine and would cover everything GTK draws. Cards therefore cut their shape out of it, and the cursor of the AI is drawn on a sheet of glass above it. `picture.rs` keeps the last picture of a page that has to step back for a card over all of it.
- `src/engine/web/windows/scale.rs`: how much larger the desktop wants the window. GTK 3 only knows whole numbers, Windows also 125 and 150 %.
- `src/engine/web/linux/touch.rs`: tells the engine that there is a touch screen while a phone or tablet is shown. WebKitGTK asks GDK for it, so the program answers `gdk_seat_get_capabilities` itself; `build.rs` exports the name. Scripts learn of `ontouchstart` only when their process starts, so changing between a device with and one without touch takes a new process.

### `src/format/`
What pages are shown on.
- `src/format/devices.rs`: the phones, foldables and tablets with their sizes and identification; `src/format/mod.rs`: which one pages are shown on, how it is held, and how large that is in the window. `Shell::fit` alone sets the zoom of a page. `src/shell/cards/chooser.rs`: the card to choose.

### `src/keys/`
What is kept in the keyring of the system.
- `src/keys/vault.rs`: sign-ins and passkeys per profile. `src/keys/passkey.rs`: which site a key belongs to, making and signing (P-256). `src/keys/pin.rs`: the PIN that shows a site it is the person.

### `src/settings/`
What can be chosen and what is allowed.
- `src/settings/config.rs`: command line options and defaults.
- `src/settings/policy.rs`: what may be opened, uploaded, saved and shown (trust boundary).
- `src/settings/options.rs`: what is set for every site and per site, kept in `settings.json` of the profile. `src/browser/configuring.rs` applies it for the AI and `src/browser/preferring.rs` for the person, whose choices for the whole browser are remembered too; `src/engine/blocking.rs` compiles blocked hosts into rules of the engine. A page puts the settings of its site on when the answer arrives, after all redirects and before anything of it runs.

### `src/devtools/`
For people who build websites, and for the AI helping them.
- `src/devtools/audit.rs`, `src/page/scripts/audit.js`: the check of a page for its makers, at several widths, for the person and the AI. `src/browser/developing.rs`: what the developer bar asks for.
- `src/devtools/camera.rs`, `src/page/scripts/camera.js`: a picture or a film in the place of the camera. The file is given to the page inside the script, bound to its origin, by `FirstScript` of the engine (`src/engine/web/*/first.rs`), which runs before the scripts of the page. The real camera is never opened.
- `src/devtools/mod.rs`, `src/devtools/console.rs`, `src/engine/memory.rs`: scripts, console, network, saved pages and memory use.

### `src/shell/`
The window for the person.
- `src/shell/mod.rs`, `src/shell/shell.css`: the layout of the window, its look and colours. The parts only call `Browser`; they hold no browser state.
- `src/shell/size.rs`: sizes are written in points and become pixels here, `NNpx` of the style sheet too. `src/shell/theme/`: light or dark, from the choice of the person or the AI, else from the desktop (the settings portal on Linux, the colours of Windows), also while the program runs.
- `src/shell/window/`: the window itself, with `offstage.rs` for a hidden browser and `shortcuts.rs`. `src/shell/sidebar/`: the sidebar. `src/shell/driving/`: how the AI shows what it does. `src/shell/cards/`: what lies over the pages for a while, with `palette.rs` and `findbar.rs`. `src/shell/developer/`: the bar for people who build websites. `src/shell/widgets/`: what they share.
- `brand/`: the logo and `build.py`, which makes the icons. `src/shell/widgets/brand.rs` shows them in the window.
- `src/shell/developer/mod.rs` (the bar), `src/shell/window/grip.rs` (handles that change a size), `src/shell/developer/spot.rs` (the frame around a fault).
- `src/shell/developer/inspector.rs`: where the engine's web inspector appears. `src/shell/developer/inspector.css` changes its look: at the start the engine's own style sheet, our colours and this file are written to the session's runtime folder, and GLib hands that file to the inspector instead of the built-in one (`G_RESOURCE_OVERLAYS`). An inspector of another engine version still works; at worst it looks partly like the engine's.
- `src/shell/cards/settings.rs`: the settings of the person, made of the controls in `src/shell/widgets/fields.rs`.
- `src/shell/cards/question.rs`: what a page asks the person, as a card over that page. `src/page/prompt.rs` holds the questions in their order, and `src/browser/trusting.rs` the certificates that were refused, because the engine names each only once.
- `src/shell/sidebar/drawer.rs`: the sidebar beside the page, or sliding over it. `src/shell/sidebar/naming.rs`: the name of the space in it. `src/shell/window/focus.rs`: the keyboard's way through the window.
- `src/shell/window/frame.rs`: the frame and controls of the window; `src/shell/window/desktop.rs` hides it, on Hyprland with a command on that desktop's own socket, and lets it cover the screen; `taskbar.rs` tells Windows that it does so only then, because Windows takes the size alone for a sign and puts the taskbar behind the window.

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
- Linux: GTK 3, WebKitGTK 4.1 API (2.40 or later). GStreamer plugins for audio and video.
- Windows 10 or 11 with WebView2, which is part of Windows 11. GTK 3 comes with the program, in the versions and with the checksums of `packaging/windows/parts.txt`.
- Crates: `gtk`, `webkit2gtk`, `rmcp` (MCP), `tokio` (MCP thread only), `serde`, `serde_json`, `schemars`, `jpeg-encoder`, `base64`, `rustix` (safe descriptor handling), `lexopt`, `anyhow`.

## Deployment
`cargo build --release` produces one binary. The MCP client starts it (standard input is a pipe or socket); the window opens on the first tool call and the program ends with the client. Started from a terminal or a launcher it is an ordinary browser window without AI.

Packages, all from `packaging/`:
- Debian and Ubuntu: `debian/build.sh` makes the `.deb`, and an archive for other Linux systems. The package brings an AppArmor profile, without which Ubuntu 24.04 refuses the sandbox of the engine.
- Arch Linux: `PKGBUILD`, with `cd packaging && makepkg -si`.
- Windows: `windows/build.sh`, on Linux, makes `Browai.exe` as a zip and with an installer for one person that needs no administrator. `browai.com` beside it is the same program for terminals, because a window program of Windows has no output there. The programs are not signed.
- `files.sh` says once what a Linux package puts where, and `notices.py` collects the licences of everything inside. `try.sh` and `windows/try.ps1` try an installed package.

GitHub (`.github/workflows/`):
- `ci.yml` runs for every change: formatting, lints, tests on Linux, scripts, licences and known faults of dependencies, then `packages.yml`, which builds every package, installs it and runs the page tests with it, also on Windows. The job `CI` at the end is the one that `main` requires.
- `release.yml` runs for a tag `v*`: the same packages, their `SHA256SUMS`, a signed statement of where they come from, and the notes from `CHANGELOG.md`. `packaging/release.sh <version>` prepares the tag.
- `security.yml` looks every week at dependencies and workflows; `install.yml` runs the install scripts of the website as a person would.

Website (`site/`): plain files without a build step, at https://browai.okymi.org. `public/install.sh` and `public/install.ps1` take the newest release and check it against `SHA256SUMS`, whose names they use to choose the package: names of release files are therefore an interface. `site/deploy.sh` puts the folder on the server in a container of its own.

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
- WebView2 on Windows, although it is made from Chromium: it is the engine Windows brings and keeps up to date, WebKitGTK does not exist there, and one of our own would be ten times as large. Nothing of Edge is to be seen but its developer tools inside our frame.
- GTK 3 over GTK 4: only GTK 3 lets the application create real input events.
- Response bodies: the engine keeps them only for the page and its scripts, styles and images. `inspect` says so for the rest instead of requesting again, because a repeated request can have effects.
- Marks are drawn on the captured image, not in the page: the site cannot see or be disturbed by them.
