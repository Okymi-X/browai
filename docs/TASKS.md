# Tasks

## T-001 Application core: options, policy, image handling
- Status: done
- Type: feat
- Branch: feat/T-001-app-core
- Depends: -
- Acceptance: rules for addresses, uploads and file names, and image fitting, marking and encoding, are covered by unit tests
- Verification: `cargo test` -> 13 passed; `cargo clippy --all-targets -- -D warnings` -> clean (2026-12-24)

## T-002 WebKit tabs and perception: marks, screenshots, reading, search
- Status: done
- Type: feat
- Branch: feat/T-002-perception
- Depends: T-001
- Acceptance: on the fixture site, marks cover shadow DOM and cross-origin frames, exclude covered elements, and refs stay stable between looks
- Verification: `cargo test` -> 14 unit tests passed, `tests/pages.rs` 4 scenarios passed against WebKitGTK 2.54.1; `cargo clippy --all-targets -- -D warnings` -> clean (2026-12-24)
- Allow: risky src/raw.rs - the bindings lack these WebKit calls; each block states its safety argument

## T-003 Input, prompts, downloads, browser window and handover
- Status: done
- Type: feat
- Branch: feat/T-003-control
- Depends: T-002
- Acceptance: fixture tests pass for click, typing, select, drag, dialog, popup, upload, download and refused actions during handover
- Verification: `cargo test` -> 15 unit tests and 12 page scenarios passed hidden, and the same 12 in the visible window under Xvfb; real X input was blocked while the AI drove and worked after takeover; clippy clean (2026-12-24)
- Allow: risky src/input.rs - GDK has no safe way to build events; each block states its safety argument

## T-004 MCP server, batch tool and command line
- Status: done
- Type: feat
- Branch: feat/T-004-mcp-server
- Depends: T-003
- Acceptance: an end-to-end test drives the built binary over stdio and receives text and image observations
- Verification: `cargo test` -> 18 unit tests, 3 end-to-end tests over stdio and 12 page scenarios passed; the release build completed searches, map zoom and drag, and WebGL capture on public sites; clippy clean (2026-12-24)

## T-005 Measure and reduce memory
- Status: done
- Type: perf
- Branch: perf/T-005-memory
- Depends: T-004
- Acceptance: total proportional memory recorded against Chrome on the same pages; idle tabs sleep and wake with their address and scroll position
- Verification: measured against Chromium, numbers in docs/ARCHITECTURE.md (Memory): less in four of five cases, more on YouTube; `tests/pages.rs` proves that idle tabs sleep, wake with address, history and scroll position, and that tabs with typed text stay awake; clippy clean (2026-12-24)

## T-006 Tabs that last: pins, spaces, split view, history, bookmarks
- Status: done
- Type: feat
- Branch: feat/T-006-tabs-and-library
- Depends: T-005
- Acceptance: page tests cover pinning, spaces, split view, reopening, opening links behind, and restoring a profile; the AI only sees its own history
- Verification: `cargo test` -> 20 unit, 3 end-to-end and 14 page scenarios passed, also in the visible window under Xvfb; clippy clean (2026-12-24)

## T-007 Desktop, tablet and phone formats with touch, and page zoom
- Status: done
- Type: feat
- Branch: feat/T-007-formats
- Depends: T-006
- Acceptance: on the fixture site a phone format changes size, identification and click input to touch, and clicks land on target at every zoom level
- Verification: `cargo test` -> 22 unit, 3 end-to-end and 16 page scenarios passed, also in the visible window under Xvfb: size, identification, tap, swipe, rotation and zoom; Wikipedia and YouTube showed their phone and tablet layouts; clippy clean (2026-12-24)

## T-008 Human checks: recognise, wait, hand over, continue
- Status: done
- Type: feat
- Branch: feat/T-008-human-checks
- Depends: T-007
- Acceptance: fixture checks that pass by themselves are waited for; others are reported, never clicked by the AI, and return control once passed
- Verification: `tests/pages.rs` human_checks_are_left_to_people passed hidden and in the visible window (automatic check waited for, clicks and keys refused, control returned after passing); reCAPTCHA and hCaptcha recognised on their public demo pages; clippy clean (2026-12-24)

## T-009 Window with sidebar, compact mode and address palette
- Status: done
- Type: feat
- Branch: feat/T-009-window
- Depends: T-008
- Acceptance: the page tests pass in the visible window; screenshots of light, dark, compact, split and phone states were inspected
- Verification: 18 page scenarios pass hidden and in the visible window (Xvfb), 23 unit and 3 end-to-end tests pass, clippy clean; screenshots of light, dark, compact, split, phone, find, full screen, AI driving and hidden handoff inspected

## T-010 Live vision: what changed, where, when and why
- Status: done
- Type: feat
- Branch: feat/T-010-live-vision
- Depends: T-009
- Acceptance: on the fixture site an action reports what it changed with place, time and cause; watching returns the moments as one image and stops at a change, when calm or at a text; nothing done by the person is reported
- Verification: 27 unit, 3 end-to-end and 20 page scenarios passed hidden and in a visible window; on YouTube Shorts video plays hidden, moments, play state, keys and scrolling were checked, also by an independent agent run
- Allow: risky src/raw.rs - the environment is set once at the start, before any thread exists; the block states its safety argument
- Allow: srp src/news.js - the counted function is the wrapper of the whole frame script module; the functions inside stay small

## T-011 Settings the AI can see, change and remember, also per site
- Status: done
- Type: feat
- Branch: feat/T-011-settings
- Depends: T-014
- Acceptance: page tests cover reading the settings, language, own style, blocking, site permissions, and a site's settings surviving a restart; the proxy can only be set on the command line
- Verification: 31 unit, 3 end-to-end and 22 page scenarios passed, covering the list of settings, languages, own style, blocked hosts, refused permissions, autoplay, a site's settings after a restart and the proxy; own style, ads list and playback with sound checked on YouTube
- Allow: risky src/raw.rs - the bindings lack the content filter calls; each unsafe block states why it is sound

## T-012 Human checks with a standing permission of the person
- Status: done
- Type: feat
- Branch: feat/T-012-standing-permission
- Depends: T-011
- Acceptance: with the person's permission a check opens the window by itself and the action continues once the person passed it; without it nothing changes; the AI operates checks only on this machine's own pages and only when started for that
- Verification: 32 unit, 3 end-to-end and 24 page scenarios passed; in a virtual window the check came to the person by itself and the AI went on after it was passed, or elsewhere when nobody came; the notification was seen on an isolated message bus and names the site only

## T-013 Installable package with launcher entry and icon
- Status: done
- Type: chore
- Branch: chore/T-013-package
- Depends: T-012
- Acceptance: makepkg builds a package whose binary, launcher entry and icon are valid
- Verification: makepkg built the package and ran 32 unit tests; its binary started and opened a page over MCP, the launcher entry passed desktop-file-validate, and the icon was looked at in seven sizes on light and dark

## T-014 A cursor of the AI's own, visible and under full control
- Status: done
- Type: feat
- Branch: feat/T-014-ai-cursor
- Depends: T-010
- Acceptance: while the AI drives, its cursor glides over the page in the window, frames its target, shows presses and says what it does, without the page or the captures seeing it; a mouse tool holds a button across calls and page tests cover it
- Verification: 28 unit, 3 end-to-end and 20 page scenarios passed hidden and in a visible window, including a button held across calls; cursor, frame, ring and tag inspected in screenshots on light and dark pages

## T-015 The Browai brand: logo, icons, cursor and colour rules
- Status: done
- Type: feat
- Branch: feat/T-015-brand
- Depends: T-013
- Acceptance: every icon comes from the one mark; the window, the AI's cursor and the marks in images follow the logo's colours by written rules; text pairs reach 4.5:1 in light and dark; checked in screenshots
- Verification: 32 unit, 3 end-to-end and 24 page scenarios passed hidden and in a window; the redrawn mark matches the supplied picture to about one pixel; window, cursor, empty tab, tab icon and marks looked at in light and dark; contrasts computed

## T-016 Hidden pages without the driver of the graphics card
- Status: done
- Type: fix
- Branch: fix/T-016-hidden-memory
- Depends: T-015
- Acceptance: hidden pages do not load the NVIDIA driver when another graphics unit exists, hidden video still plays, and the memory table is measured again
- Verification: all tests passed hidden; per page process 247 MB instead of 317 MB with the NVIDIA driver; a YouTube video played hidden and its picture was looked at; table measured again
- Allow: risky src/raw.rs - one variable setter replaces another; the block states why it is sound

## T-017 A well made bar for who is driving
- Status: done
- Type: feat
- Branch: feat/T-017-driving-bar
- Depends: T-016
- Acceptance: the bar tells what the AI is doing, what it did last, when it thinks or is idle, and lists its recent steps; the person can take over with one click or Escape and is told so when they use the page meanwhile; requests of the AI are readable in full; the page keeps its size when control changes, unless a request needs more lines; looked at in every state, light and dark
- Verification: 38 unit, 3 end-to-end and 25 page scenarios passed hidden and in a window; every state of the bar looked at in light and dark, in a narrow window, phone format and split view; clicks and Escape of a person played on a test display

## T-018 Window frame with its own controls
- Status: done
- Type: feat
- Branch: feat/T-018-window-frame
- Depends: T-017
- Acceptance: close, hide and enlarge sit at the top left of the sidebar as three quiet dots that show their sign when pointed at or focused; empty parts of the sidebar and the bar move the window, a double click enlarges it; the edges resize it where the desktop does not; round corners; hiding also works on Hyprland; the controls work while the AI drives
- Verification: 39 unit, 3 end-to-end and 25 page scenarios passed hidden and in a window; controls looked at at rest and pointed at, light and dark; close clicked; on the Hyprland desktop the floating frame looked at and hiding moved the window to the scratchpad while the AI went on; enlarge and dragging need a window manager and were not played

## T-019 Settings the person can open
- Status: done
- Type: feat
- Branch: feat/T-019-settings-panel
- Depends: T-018
- Acceptance: a button in the sidebar and Ctrl+comma open a panel with the options of this site and of all sites, appearance, privacy and what the AI may do; every control works at once and is remembered; it can be used with the keyboard alone; the AI cannot open or use it
- Verification: 40 unit, 3 end-to-end and 25 page scenarios passed hidden and in a window; every section looked at in light and dark; appearance, zoom, JavaScript, ads and forgetting the history changed with real clicks and found again after a restart; used with Tab, arrows, space and Escape

## T-020 Tools for people who build websites
- Status: done
- Type: feat
- Branch: feat/T-020-developer
- Depends: T-019
- Acceptance: the person can open the web inspector, see page size, load time, failed requests and script errors in a developer bar, choose a width, and reload without the cache; a check of the page finds errors, broken images, missing names, low contrast, small targets and sideways overflow on phone, tablet and desktop, for the person in the window and for the AI as a tool; what the person does stays hidden from the AI
- Verification: cargo test: 42 unit, 3 end-to-end and all page tests pass, hidden and with BROWAI_TEST_WINDOW=1; clippy without warnings; bar, list, page check, handles, copy button and inspector used with real mouse and keyboard input in light and dark at 760x560 to 1300x760, also in a split view and while the AI drives
- Allow: risky src/raw.rs - gtk-rs marks closing a window for good as unsafe; the block states why it is sound here
- Allow: srp src/audit.js - the counted function is the wrapper of the whole frame script module; the functions inside stay small

## T-021 Design pass over the whole window
- Status: done
- Type: fix
- Branch: fix/T-021-design-pass
- Depends: T-020
- Acceptance: every part of the window looked at in light and dark, narrow and wide, with keyboard only; spacing, sizes, words and states follow docs/DESIGN.md; differences fixed
- Verification: cargo test: 43 unit, 3 end-to-end and all page tests pass, hidden and with BROWAI_TEST_WINDOW=1; clippy without warnings; every part used with real mouse and keyboard input in light and dark from 420x360 to 1100x720: sidebar, menus, help texts, address palette, search, all settings, bars, step list, requests, inspector, page check, empty tab, split view, tablet and phone format

## T-022 The address names the page that is shown
- Status: done
- Type: fix
- Branch: fix/T-022-shown-address
- Depends: T-021
- Acceptance: while a page is on its way, the window, the AI and the rule for the person's own checks go by the page that is still shown; an address the person or the AI has given shows at once; the settings of a site are on before anything of it runs, also when a link or a redirect leads there; covered by tests
- Verification: page tests a_page_cannot_borrow_a_name and a_site_is_prepared_before_it_arrives fail without the change and pass with it; cargo test: 43 unit, 3 end-to-end and all page tests pass, hidden and with BROWAI_TEST_WINDOW=1; the same attack looked at in the window

## T-023 Questions of pages in the look of the window
- Status: done
- Type: feat
- Branch: feat/T-023-questions
- Depends: T-022
- Acceptance: dialogs, sign-in, untrusted certificates, permissions and a file the page waits for are asked over the page that asks, named by the browser, in the look of the window; the person can allow a permission, refuse it once or for the site; a space is named in the sidebar; everything works with the keyboard alone, narrow and wide, light and dark; the person's answers are never told to the AI
- Verification: cargo test, clippy with -D warnings, all page tests also in the visible window (cards pressed there: OK, a typed line, never on this site, stay, leave, not in the first half second), and by eye with real mouse and keyboard: every kind of question wide and narrow, light and dark, in a background, pinned and split tab, with the AI driving and after taking over, behind the palette and the settings; certificates against a local TLS server; space names in the docked and the slid-out sidebar

## T-024 Real devices for the phone and tablet formats
- Status: done
- Type: feat
- Branch: feat/T-024-devices
- Depends: T-023
- Acceptance: pages can be shown on phones, foldables and tablets that developers test with, by name, with sizes from measured or official sources only; foldables close and open, all devices turn; a page always has the true width and height of its device, shown smaller where the window has no room; the person chooses in a card of the window from the sidebar and the developer bar, by mouse and keyboard; the AI names a device; the desktop format stays as it is
- Verification: cargo test, clippy with -D warnings; page tests also in the visible window: seven devices report their true innerWidth and innerHeight, media queries match, Android and iPhone identification, clicks land on devices shown smaller; by eye with real mouse and keyboard: card from the sidebar and the bar, wide and narrow, light and dark, turning, unfolding, 1440 px in an 826 px window, the handle

## T-025 Source files in folders by topic
- Status: done
- Type: refactor
- Branch: refactor/T-025-source-folders
- Depends: T-024
- Acceptance: src/ holds folders by topic with a few files each instead of nearly every file; only moves, module paths and links change, no behaviour; docs/ARCHITECTURE.md maps the folders; all checks pass as before
- Verification: cargo test with all page tests and clippy with -D warnings as before the move; the diff of src/ holds only links, module lists and file paths; every path named in docs/ exists
- Allow: risky src/engine/raw.rs - moved unchanged; each unsafe block states its safety argument
- Allow: risky src/control/input.rs - moved unchanged; each unsafe block states its safety argument
- Allow: srp src/page/scripts/news.js - moved unchanged; the counted function is the wrapper of the module
- Allow: srp src/page/scripts/audit.js - moved unchanged; the counted function is the wrapper of the module

## T-026 The page check always includes the device in use
- Status: done
- Type: fix
- Branch: fix/T-026-device-width
- Depends: T-025
- Acceptance: with the Galaxy Z Fold7 unfolded (750 px) in a window with 826 px for the page, the check runs at 360, 750 and 826 px
- Verification: the code went to main before its branch was opened, the record through the gate; unit test of the chosen widths; cargo test, clippy with -D warnings; the finished program driven as the AI with the unfolded Fold7 checks at 360, 750 and 826 px

## T-027 Faults found on live sites
- Status: done
- Type: fix
- Branch: fix/T-027-live-sites
- Depends: T-026
- Acceptance: a full-page check of Cloudflare is recognised from the first moment and given its time to pass by itself; a check that covers the page counts as in front of it; every kind of reply names an open check; navigate says so when the page before took the place of the new one, after trying once more; slow servers get more time; the tools are tried on live sites and what fails there is fixed
- Allow: risky src/engine/raw.rs - the bindings do not wrap the list of engine features; the block states its safety argument
- Allow: srp src/page/scripts/news.js - one line changed; the counted function is the wrapper of the module
- Verification: cargo test (new: the page asked for arrives, busy pages, sign-ins in addresses, H.264 picture and navigator.storage, Cloudflare's header; the video test fails without the fix), clippy with -D warnings, all page tests in a visible window under Xvfb; live: 26 sites behind Cloudflare and similar services of which 25 open without help, a login, a form, a shop up to the checkout, drawing, an editor, maps, video, live video, downloads, uploads, tabs, settings and developer tools; hand-over on a real Turnstile page up to the person's part

## T-028 Typing without a field says so
- Status: done
- Type: fix
- Branch: fix/T-028-typing-without-field
- Depends: T-027
- Acceptance: type without a target, while nothing on the page has the focus, says that the text went to the page itself; with a focused field, also in a frame, the reply stays as it is
- Verification: page test (typing after the focus is taken away, and into fields as before), cargo test, clippy with -D warnings; live: a focused search field keeps the short reply

## T-029 Calls and newer media
- Status: done
- Type: feat
- Branch: feat/T-029-calls-and-media
- Depends: T-028
- Acceptance: with an engine that has it, and where the person switched calls on for the site, two ends connect with RTCPeerConnection and exchange pictures and data; with a proxy set, calls are off, because they would go around it; the camera, the microphone and the screen are allowed by the person only; AV1 video plays with its plugin; requestIdleCallback exists; older engines behave as before
- Verification: all page tests on WebKitGTK 2.54.1 (installed, built without calls) and three times on 2.54.6 (current Arch, in a container), where the call shows the picture of the other end; new tests: calls are off until the person allows them and the AI cannot, camera and screen refused to the AI, swipes scroll; AV1 played with gst-plugin-dav1d; clippy with -D warnings
- Allow: risky src/engine/raw.rs - the bindings do not wrap the engine's features; the two blocks state their safety argument

## T-030 What an ordinary browser has
- Status: done
- Type: feat
- Branch: feat/T-030-ordinary-browser
- Depends: T-029
- Acceptance: Browai can be the default browser and a link from another program opens in the window that is already there; spelling is checked while the person writes; closing the window asks when a page holds unsaved text; a swipe on a touch device scrolls the page
- Verification: cargo test (new: closing the window asks, names of dictionaries; swipes came with T-029), clippy with -D warnings; seen in a window on a virtual screen: a link handed over in 40 ms, `file:` refused, made default by the button, mistakes marked with suggestions, Stay and closing twice

## T-031 Saved sign-ins and passkeys
- Status: done
- Type: feat
- Branch: feat/T-031-keys
- Depends: T-030
- Acceptance: the person can save a sign-in in the keyring of the system, fill it and forget it; the AI can sign in with it when the person allows, without the password reaching it; passkeys can be made and used, for the right site only, and only the person confirms them; a private window saves nothing
- Verification: clippy clean, 55 unit tests, all page tests with a keyring in a file (saving, other host refused, private window keeps nothing, the AI signs in without seeing the password, passkey signatures checked by the page itself); cards, key button and settings looked at in a window
- Allow: risky tests/signing/mod.rs - the test sets three variables before any thread starts, so that the keyring of the person is never touched; the block states its safety argument

## T-032 Browai.exe for Windows
- Status: done
- Type: feat
- Branch: feat/T-032-browai-exe
- Depends: T-031
- Acceptance: a Windows program of its own, without WSL and without anything of Edge to be seen: the window, cards, cursor, settings and sign-ins of Browai over the web engine that is part of Windows; the AI drives it over stdio with the same tools; the page tests that apply pass on a Windows machine; built on Linux by one documented command; as large as the desktop wants it (125, 150 %) and in its light or dark, the taskbar stays in front; an installer for one person; Linux stays as it is
- Verification: on a Windows 11 computer at 150 % in dark mode and before that in a Windows machine at 100 %: all page tests in a visible window (57) and hidden (54), 3 over MCP and 2 of `browai ctl`; the installed package looked at there: size, taskbar, theme, cards, settings, devices, place of menus. On Linux `cargo test` with 73 unit tests and all page tests, and `cargo clippy --all-targets` for both systems. Not tried: Windows 10, several screens with different sizes, a passkey with a real finger or face; the program is not signed
- Allow: risky src/ai/pipes/windows.rs - the handles of standard input and output are only to be had from the system; each block states its safety argument
- Allow: risky src/browser/links/windows.rs - one call lets the window that is open come to the front; each block states its safety argument
- Allow: risky src/engine/memory/windows.rs - the memory of the processes is asked of the system; each block states its safety argument
- Allow: risky src/engine/web/windows/calls.rs - WebView2 is COM; every call goes through one macro there; each block states its safety argument
- Allow: risky src/engine/web/windows/inspector.rs - the window of the developer tools is moved into ours; each block states its safety argument
- Allow: risky src/engine/web/windows/keys.rs - the keyboard is handed between the window and the page; each block states its safety argument
- Allow: risky src/engine/web/windows/over.rs - windows of GTK are ordered and shaped above those of the engine; each block states its safety argument
- Allow: risky src/engine/web/windows/picture.rs - a picture of a page that is stopped by a question comes from the system; each block states its safety argument
- Allow: risky src/engine/web/windows/protocol.rs - strings of the engine are read and given back; each block states its safety argument
- Allow: risky src/engine/web/windows/scale.rs - one call asks how large the desktop wants everything; each block states its safety argument
- Allow: risky src/engine/web/windows/view.rs - GDK's window handle is not in the bindings, and windows of the system are made and moved; each block states its safety argument
- Allow: risky src/keys/keyring/windows.rs - the credential store of Windows gives pointers; each block states its safety argument
- Allow: risky src/shell/window/taskbar.rs - a mark on the window tells the taskbar to stay in front; each block states its safety argument
- Allow: risky src/engine/web/linux/*.rs - moved unchanged from src/engine/raw.rs into the half of Linux; each unsafe block states its safety argument
- Allow: risky tests/pages.rs - the test sets one variable for the engine before any thread starts; the block states its safety argument
- Allow: secret packaging/windows/browai.manifest - the public name of a part of Windows that every program with today's dialogs gives, no secret

## T-033 Browai for macOS
- Status: todo
- Type: feat
- Branch: feat/T-033-macos
- Depends: T-032
- Acceptance: Browai runs on macOS over the engine of the system (WKWebView), through the same single place that names the engine; the page tests that apply pass on a Mac
- Verification: pending. Left to contributors with a Mac, as the person decided. Start with a folder `macos` in `src/engine/web`, which gives the same names as `windows` there; the other places with a half for each system are found with `rg "cfg\(windows\)" src`

## T-034 Faults found in a day of use
- Status: done
- Type: fix
- Branch: feat/T-034-day-of-use
- Depends: T-032
- Acceptance: a page whose script never ends is noticed within seconds, said to the AI and the person, and opened anew without closing its tab; an address that cannot be opened is an error; a phone is one for scripts and style sheets as well (`ontouchstart`, `maxTouchPoints`, `pointer: coarse`); every kind of `save` works with a relative folder; each has a test that failed before
- Verification: the five groups of `tests/daily` failed before the change for the reasons reported; afterwards all page tests passed twice, in a real window on the desktop and hidden; `cargo test` 61 unit tests and 3 over stdio passed; clippy without warnings for Linux and Windows; `--downloads dl` saved a PDF, a JPEG and an MHTML. Not run on Windows yet, which is part of T-032
- Allow: risky src/engine/web/linux/touch.rs - the engine asks GDK whether there is a touch screen and has no setting for it; each block states its safety argument

## T-035 What a day of use asked for
- Status: done
- Type: feat
- Branch: feat/T-035-asked-for
- Depends: T-034
- Acceptance: things are used by their text without a look before; the whole page is captured; one call shows several devices next to each other; `browai ctl` drives a window that stays open from a terminal, without a network port; the desktop says when the AI needs the person; a picture or a film can take the place of the camera, on pages of this computer and on sites the person allows; the time for `evaluate` can be set
- Verification: `cargo test`: 69 unit tests, 2 of `browai ctl`, 3 over MCP, and all page tests, hidden and in a visible window on the desktop; `cargo clippy --all-targets` for Linux and Windows. By hand: names, whole page and screens side by side on Wikipedia and rust-lang.org; the notice with a stand-in for the notification service (shown, clicked, withdrawn at the end); on example.com the simulated camera only after the person's switch in the settings, and not on example.org. Not tried: these parts on Windows, which belongs to T-032

## T-036 A repository others can use
- Status: done
- Type: chore
- Branch: chore/T-036-github
- Depends: T-032
- Acceptance: on GitHub a newcomer sees within one screen what Browai is and how to install it; the licence, the rules for contributors and the way to report a fault in security are written down; every change is built and tested on Linux and Windows by itself; a tag alone makes a release with packages for Linux and Windows and their checksums
- Verification: GitHub Actions run of pull request 1, all jobs passed: lints; 73 unit tests, the terminal, MCP and page tests on Ubuntu 24.04 (WebKitGTK 2.52); .deb, archive, Arch package, installer and zip built, installed and tried; the same tests with the installed program on Windows Server 2025. By hand: the .deb on Debian 13 opens a page and sees it. The CI found four faults that are fixed: an address the engine refuses was told as opened, the first terminal command could come before the first page, and two tests that hurried. Not tried there: the camera question, as that Windows has no camera
- Allow: secret .github/workflows/security.yml - public digests that pin container images, not credentials

## T-037 A website that shows Browai
- Status: done
- Type: feat
- Branch: feat/T-037-site
- Depends: T-036
- Acceptance: https://browai.okymi.org shows within one screen what Browai is, gives one command to install it for each system, and lets a visitor try who drives; it works on a phone, by keyboard, in light and dark, and loads nothing from others; the server can be set up again from the repository
- Verification: looked at with Browai at 1440 and 390 points, in light and dark. Its page check at 360, 820 and 1440 finds no script error, failed request, overflow, missing name, low contrast or small target. As a visitor, on both widths: took over, chose another cabin, typed a name, gave back; the AI filled in the rest and kept what was chosen, then handed over, and Reserve answered. Caddyfile validated, shellcheck clean, headers read from the public address, the page arrives unchanged, the shop on the same server answers as before
- Allow: risky site/public/page.js - the markup is one of two icons written in the script itself

## T-038 After the first release
- Status: done
- Type: fix
- Branch: fix/T-038-after-release
- Depends: T-037
- Acceptance: the animation shows no pointer but the one of the AI; the README promises no more than the security policy; updates of dependencies come only where they can work; what the website says was tried has been tried
- Verification: frames of the new animation looked at; README gate clean. Release v0.1.0 made by its tag, all jobs passed. The public commands run on GitHub in new systems: Ubuntu 24.04, Debian 13, Arch Linux and Fedora install it as a normal person, open a page and see it; on Windows Server 2025 it installs and answers. On this computer the public command updated the package and left the default browser alone; the proof of origin of the Arch package verifies
