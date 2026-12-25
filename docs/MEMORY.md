# Memory

## Current state
- main has T-001..T-031. T-032 (Browai.exe): engine named in one place (src/engine/web), protocol and private channel for WebView2 written and tried in Windows 11. Next: src/engine/web/windows with view, loading, prompts, downloads, capture, settings under the names of webkit2gtk; then input, keyring, cards above the page, packing. T-033 is macOS.

## Decisions
- 2026-12-24 T-001: a separate browser application in Rust, not a driver for Chrome, because the user asked for exactly that.
- 2026-12-24 T-001: WebKitGTK as the engine after a spike confirmed trusted input events, a private channel into cross-origin frames and capture without a visible window.
- 2026-12-24 T-001: GTK 3 bindings over GTK 4, because GTK 4 has no way to create input events.
- 2026-12-24 T-005: Two live tabs by default and engine memory limits, because sleeping tabs save the most; tabs with edited fields never sleep
- 2026-12-24 T-009: The window borrows ideas from Zen Browser (vertical tabs, framed page, spaces, compact mode, floating address palette) but no code or artwork, because Zen is MPL and its look is its own
- 2026-12-24 T-009: A hidden browser moves its pages into the window only for handoff and back afterwards, so checks and sign-ins work without starting again
- 2026-12-24 T-010: Causes of changes are concluded from timing and worded as 'after', because WebKit offers no real cause
- 2026-12-24 T-014: The AI's cursor is a widget over the pages, not part of the page or the capture, so sites cannot see it and it cannot cover what the AI sees
- 2026-12-24 T-011: The AI cannot set a proxy, only the command line can, because where traffic goes is the person's decision
- 2026-12-24 T-012: Standing permission brings human checks to the person at once but never lets the AI pass them, because the check belongs to the site; --own-checks covers pages of this computer only
- 2026-12-24 T-015: Violet from the logo means the AI everywhere (surface, cursor, marks) and nothing else, replacing the earlier yellow
- 2026-12-24 T-017: The window stays quiet while the AI drives: a violet ring marks the page it uses and a two-line bar tells the step; motion only while a step runs
- 2026-12-24 T-018: Window controls are three grey dots at the top left, own design between Zen and Apple; hide uses the scratchpad on Hyprland because it has no minimized windows
- 2026-12-24 T-019: The person's choices for the whole browser are remembered in settings.json, those of the AI last until the browser closes unless it says 'always'
- 2026-12-24 T-020: The inspector opens between the page and the developer bar, because a window of its own covers the bar or halves the page on a tiling desktop; the person can move it out
- 2026-12-24 T-020: The inspector is styled through GLib's resource overlay with the engine's own style sheet plus ours, not by a copy of the inspector
- 2026-12-25 T-021: Below 680 px the sidebar slides away by itself, with a visible handle; everything fits from 420 x 360 px on; an empty tab follows light and dark because it belongs to the window
- 2026-12-25 T-023: What a page asks is a card of the window over that page, not a dialog of the engine, so the browser names the site itself and it works the same by keyboard, narrow and dark
- 2026-12-25 T-024: A device larger than the window is shown smaller through the page zoom (width / true width), so innerWidth and media queries are always those of the device and all position code, which already divides by the zoom, stays right
- 2026-12-25 T-025: src/ has one folder per topic with mod.rs as its main part; shell/ is divided the same way. Own parts are linked as devices::, others as crate::format::devices::
- 2026-12-25 T-027: navigator.storage is switched on through the engine's feature list; its file system API stays off, as it fails in WebKitGTK 2.54 and sites fall back to IndexedDB
- 2026-12-25 T-029: WebRTC is off by default and per site: WebKitGTK gives pages every host address (LAN, VPN, IPv6) without mDNS. Engine support is read from the feature list (PeerConnection).
- 2026-12-25 T-030: Links of other programs go over D-Bus (org.freedesktop.Application on browai.profile-NAME); a window with an AI connected refuses them, so the AI never sees what the person opens.
- 2026-12-25 T-031: Passwords and passkeys live in the keyring of the system, bound to the exact origin; the AI signs in only where the person allowed it and never sees the password
- 2026-12-25 T-032: Windows gets a program of its own: GTK window as on Linux, WebView2 (part of Windows) under the names of the engine in src/engine/web; WSL was dropped because the user wants an .exe
- 2026-12-25 T-032: Tried in Windows 11: GTK 3.24 cross-compiled on Linux with the MSYS2 ucrt64 libraries, WebView2 in a native child window, cards above it as native child windows or see-through popups, scripts in an isolated world and trusted input through the inspector protocol inside the program
- 2026-12-25 T-034: A silent page is asked, not killed: 6 s without an answer raise the question Stuck for the person and the AI, 20 s after keep waiting. Silence does not count while a script of ours works, a dialog is open or the inspector is used

## Pitfalls
- Page scaled and clicks land off target -> WebKitGTK scales pages by the desktop font dpi -> set `gtk-xft-dpi` to 96 dpi inside the application.
- Crash "not able to create a GL context" in a hidden window -> offscreen GTK windows have no OpenGL -> `engine::prepare` makes page processes share pictures in memory; switching acceleration off instead crashes pages with video.
- 2026-12-24 T-002: GTK tests fail in the normal harness -> GTK needs the main thread -> `tests/pages.rs` has its own main (harness = false)
- 2026-12-24 T-003: Panic 'RefCell already borrowed' in window mode only -> the engine emits notify signals inside tab operations -> redraw controls through Browser::refresh, which waits for idle
- 2026-12-24 T-003: Tabs opened by a page never answer -> the engine keeps using the opener's script channel -> popups share the opener's Frames, and frames report whether they are visible
- 2026-12-24 T-003: crypto.randomUUID is missing on plain http pages -> use getRandomValues in agent.js
- 2026-12-24 T-004: Console messages missing -> the engine prints them to stderr, and never for ephemeral sessions -> capture fd 2; private sessions have no console
- 2026-12-24 T-004: Hidden page does not shrink -> an offscreen window keeps its default size as minimum -> set the default size as well as resizing
- 2026-12-24 T-006: An empty tab cannot be captured -> the engine has nothing to draw before the first load -> observe says the tab is empty
- 2026-12-24 T-009: A page process aborted once inside WebKit during dark mode, split view and format changes; five repeats did not -> cause unknown -> crashed pages are loaded again once and reported
- 2026-12-24 T-009: Window opens wider than the screen after a hidden handoff -> the offscreen size request was still set -> fit the pages before showing the window
- 2026-12-24 T-010: Video and sound never start in a hidden browser -> the engine treats pages in GtkOffscreenWindow as not in a window -> src/shell/window/offstage.rs is a normal GtkWindow with an offscreen surface; two GDK monitor warnings per page are harmless
- 2026-12-24 T-010: The first key after opening a page is ignored -> document.hasFocus() is still false -> control::take_keyboard waits 60 ms after giving the page the focus
- 2026-12-24 T-011: A blocked host does not open when visited from a page that blocks it -> the rules of the old page are checked before the new address is known -> the last rule exempts top-level documents
- 2026-12-24 T-016: Hidden pages take 70 MB more each on computers with NVIDIA -> page processes load that driver through EGL -> engine::prepare selects Mesa when another graphics unit exists
- 2026-12-24 T-017: A label that starts to wrap later does not make its box higher -> GTK keeps the old request mode -> set line wrap once at creation
- 2026-12-24 T-017: Clicks of the person never reach the page's event guard while the AI drives -> the cursor layer covers the page -> handle them on Cursor::widget
- 2026-12-24 T-018: Sidebar gets the colours of the desktop theme -> Adwaita styles the class .sidebar -> set background and border explicitly in shell.css
- 2026-12-24 T-019: Clicks inside a GtkEventBox without a visible window fall through to the widget behind it -> its input window is beside the children, not around them -> keep the visible window for sheets
- 2026-12-24 T-020: A page is wider than the window lets it be, or a handle stops too early -> a WebKit view asks for the size of its content -> put it as overlay over an empty child that gets the size
- 2026-12-24 T-020: The inspector never appears after webkit_web_inspector_get_web_view was called early -> the binding takes over the floating view and destroys it -> ask for it only inside the attach signal
- 2026-12-24 T-020: The whole window loses its look -> GTK leaves out a style sheet with one mistake, such as :enabled -> the page tests load shell.css in light and dark
- 2026-12-24 T-020: The AI could read what the person typed in the console -> messages were kept while the person drove -> only the time the AI drives is recorded
- 2026-12-25 T-021: GTK3 hides the placeholder of a focused field: widgets::hinted lays its own words over it
- 2026-12-25 T-021: A desktop that tiles windows cuts off content with a larger minimum size: the window's content lies as layers in an overlay without a main child, only its size request (LEAST) counts
- 2026-12-25 T-021: GTK3 looks for help texts from the lowest layer of a gtk::Overlay up: buttons that lie over something need widgets::floating (an own EventBox), and an overlay must not have an empty main child
- 2026-12-25 T-021: Keyboard focus can enter a gtk::Revealer only after child-revealed; set_focus_visible draws nothing by itself, the focused widget has to be redrawn
- 2026-12-25 T-022: WebKit's uri() of a view is the next address as soon as a redirect names it, while the old page still runs: use Page::address (from the history) for every rule and name, Page::place for lists
- 2026-12-25 T-022: For a link to another site the engine names the new address only when the page is shown, too late for its settings: they go on at the response decision of the main frame
- 2026-12-25 T-023: An untrusted certificate is reported only once per host -> later loads fail as 'Operation was cancelled' -> src/browser/trusting.rs keeps it and asks again
- 2026-12-25 T-023: After 'Stay' the engine says for ever that the page is loading -> use Page::is_loading, never view.is_loading
- 2026-12-25 T-023: A wrapped label in a ScrolledWindow is measured at its narrowest width and leaves a tall empty space -> measure with preferred_height_for_width at the real width (Question::fit)
- 2026-12-25 T-023: Grey rim at round corners of outlined parts -> the background shorthand resets background-clip -> keep the padding-box rule last in shell.css
- 2026-12-25 T-023: GTK lists printed files among the desktop's recent files -> a private window removes its own entries; never set gtk-recent-files-enabled to false, that empties the person's whole list
- 2026-12-25 T-024: innerWidth cuts off fractions -> a zoom of exactly shown/width can give 1 px less -> PageSize::placed divides by width + 0.01, but keeps a whole zoom such as 1 untouched, or thin borders get thinner
- 2026-12-25 T-024: RecentInfo::application_info on another program's entry prints the file's name as a warning -> ask has_application first
- 2026-12-25 T-024: Help label of a clicked sidebar button lies over the next one, and entering it counts as leaving the slid-out sidebar -> no_help_after_click
- 2026-12-25 T-027: H.264 videos play without a picture on Mesa -> WebKitGTK 2.54's DMABuf video sink -> engine::prepare sets WEBKIT_GST_DMABUF_SINK_DISABLED; a visible window under Xvfb shows green videos unless WEBKIT_GST_DISABLE_GL_SINK=1
- 2026-12-25 T-027: Loads stop after 10 s with 'Operation was cancelled' -> lost DNS or connection packets, the system asks again only after 5 s -> RES_OPTIONS timeout:1 in engine::prepare, and Session::navigate tries once more
- 2026-12-25 T-027: The load that fails can belong to the page before, which was reloading itself -> Page::awaited holds the address the engine set out for, compared without sign-in
- 2026-12-25 T-029: A synthetic touch event must not set emulating_pointer: the engine takes swipes for mouse drags, does not scroll, and WebKitGTK 2.54.6 drops the first tap's click.
- 2026-12-25 T-030: Enchant finds no dictionaries without the hunspell package, and WebKit wants names with a country (fr_FR): dictionaries() in preferring.rs completes short ones.
- 2026-12-25 T-031: Page tests with sound, video or fast clicks fail on main as well when every core is busy (a virtual machine is enough); repeat them on a calm computer before looking for a cause
- 2026-12-25 T-032: WebView2 140: Target.setAutoAttach with waitForDebuggerOnStart leaves frames of other sites blank for good, as commands to them get no answer; attach without waiting and use runImmediately
- 2026-12-25 T-034: After a crash the shared frame channel kept the documents of the dead process, which then counted as silent -> Frames::forget in recover()
- 2026-12-25 T-034: WebKitGTK decides ontouchstart when a page process starts -> switching between desktop and a device needs a new process, only after the page agreed to be left

## Commands
- Build: `cargo build --release`
- Test: `cargo test`
- Lint: `cargo clippy --all-targets -- -D warnings`
- Icons: edit brand/mark.svg, then python3 brand/build.py
- Page tests in a window: DISPLAY=:77 GDK_BACKEND=x11 WAYLAND_DISPLAY= WEBKIT_GST_DISABLE_GL_SINK=1 BROWAI_TEST_WINDOW=1 cargo test --test pages (with Xvfb :77 running)
- Newest engine in a container: podman image from archlinux:latest with webkit2gtk-4.1, run --privileged with Xvfb and dbus-run-session, cargo test --test pages.
- BROWAI_TEST_WINDOW=1 BROWAI_TEST_ONLY=daily cargo test --test pages runs only the faults of a day of use, in a window
