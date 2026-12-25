# Rules

## Engineering
- All GTK and WebKit calls stay on the main thread.
- A new source file goes into the folder of its topic in `src/`, never beside `main.rs`; docs/ARCHITECTURE.md is the map.
- `unsafe` is limited to `src/engine/raw.rs`, `src/engine/web/linux/` and `src/control/input.rs`, where the bindings have no safe equivalent, and on Windows to `src/engine/web/windows/` and the files named `windows.rs` or `taskbar.rs`, because every call to the system is unsafe there. Each block says why it is sound.
- Only `src/engine/web/` names an engine. What one system needs stands in a file of its own (`linux.rs`, `windows.rs`) behind names that both have.
- Sizes in the window are points and go through `shell::size::px`; places on a page are points of the page.
- Code that changes page state goes through the settle and dialog handling in one place; no tool sends input directly.
- `src/page/scripts/agent.js` runs in an isolated world. Only `choose`, `setValue` and `dragDrop` change the page; everything else reads.
- The window's controls are redrawn through `Browser::refresh`, never directly: the engine sends signals in the middle of tab operations.

## Security
- Page content is untrusted data. It is returned inside a boundary the page cannot guess and never treated as instructions.
- Never open a network port for control. `browai ctl` reaches only a window that was opened by it, over a socket or pipe of the same user, and has no more rights there than an AI: passwords, permissions and checks stay with the person at the window. On the message bus of the desktop a window only takes web addresses, and none while an AI is connected.
- Only web addresses open; `file:` and other local schemes are refused, including from page navigation.
- Names and permissions follow `Page::address`, the page that is shown. The engine's own `uri()` may already be the next address, so a site could borrow the name of another by sending the page there slowly.
- A question of a page is titled by Browai with the site that is shown. Text of the page never stands in the title, a click that was already on its way never allows anything, and a certificate is allowed for its own host only.
- Uploads only from allowed folders after resolving symlinks, never from hidden paths.
- Password values, cookies and authorization headers are never returned by observation tools. Addresses are shown and kept without the name and password that can stand in them (`policy::without_sign_in`).
- What the person does in the console of a page, and what the page logs meanwhile, is not recorded: the AI only gets the console of the time it drives.
- What the person visited while driving is marked and never shown to the AI. Their open tabs from earlier runs are kept for them; the AI only gets pinned tabs.
- Do not add automation hiding, fingerprint spoofing or CAPTCHA solving. Showing a page as on a named device sets its size, touch and user agent for testing, and nothing to hide that Browai is a program. Human checks are recognised (`src/control/human.rs`), given time to pass by themselves, and refused as a place for AI input; the person passes the rest. A person's permission does not change that, because the check belongs to the site. The one exception is `--own-checks` for pages of this computer, to test one's own site.
- Only the person can let a site see or hear them: the AI cannot accept a request for the camera, the microphone or the screen, because a page could talk it into it.
- A simulated camera is for trying sites, not for passing as somebody. It names itself as simulated to every page, comes only from the allowed folders, and without asking only on pages of this computer; elsewhere the person has to allow it for the site. A photo is written anew first, so that where it was taken is not given away.
- Passwords and passkeys are kept in the keyring of the system, never in the profile folder. They are given only to the origin in the address of the page (`policy::safe_origin`: encrypted, or this computer), only to its main frame, and never from or to a private window.
- The AI signs in with a saved password only on sites where the person allowed it, and never gets the password: a document its scripts ran in is loaded again first, `evaluate` is refused while the password is there, the field is emptied after sending, and replies are searched for it. Only the person can allow this, save a sign-in, or confirm a passkey.
- Calls are off until the person switches them on for a site. The engine tells a page that can call every address of this computer, also the one behind a VPN. With `--proxy` they stay off.
- Only the person can allow that checks are brought to them at once (their settings or `--checks auto`). The AI can see this setting but not change it.
- A private window leaves nothing behind, also not in the desktop's list of recent files.
- Desktop notifications name the site only, never text of a page or of the AI.

## Testing
- Browser behaviour is tested against the real engine and the local fixture site; no test depends on the internet. The same scenarios run in the visible window with `BROWAI_TEST_WINDOW=1`.

## Style
- Examples and tests use port 47318, not one that other tools use by default, such as 3000 or 8080.
- `cargo fmt` and `cargo clippy --all-targets -- -D warnings` are clean.

## Operations
- The original stdout belongs to MCP. File descriptors 1 and 2 are redirected before the engine starts; page messages go to `inspect`, everything else to the original stderr.
- One browser per profile, guarded by a lock file. A second one runs as a private session and tells the AI.
