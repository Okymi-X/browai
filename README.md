<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="brand/logo-dark.svg">
    <img src="brand/logo.svg" width="190" alt="Browai, browser">
  </picture>
</p>

<p align="center"><b>Your AI drives. You take over.</b></p>

<p align="center">
A web browser with its own window that Claude, or any other MCP client, sees and uses like a person:<br>
with eyes on the page, a mouse and a keyboard. You watch, and step in whenever you like.
</p>

<p align="center">
  <a href="https://github.com/Okymi-X/browai/actions/workflows/ci.yml"><img src="https://github.com/Okymi-X/browai/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="https://github.com/Okymi-X/browai/releases/latest"><img src="https://img.shields.io/github/v/release/Okymi-X/browai?color=5b2df5" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/licence-MIT-5b2df5" alt="Licence: MIT"></a>
  <br>
  <a href="https://browai.okymi.org">Website</a> · <a href="#connect-your-ai">Connect your AI</a> · <a href="#what-stays-yours">What stays yours</a> · <a href="CONTRIBUTING.md">Contribute</a>
</p>

![The AI chooses a cabin, fills in a name and a date, and then asks the person to reserve](site/public/media/driving.gif)

## Install

Linux:

```sh
curl -fsSL https://browai.okymi.org/install.sh | sh
```

Windows 11, in PowerShell:

```powershell
irm https://browai.okymi.org/install.ps1 | iex
```

Both take the newest release from this repository and check its checksum first. You can read them before you run them: [install.sh](site/public/install.sh), [install.ps1](site/public/install.ps1). The packages themselves are under [Releases](https://github.com/Okymi-X/browai/releases/latest).

## Connect your AI

Claude Code on Linux:

```sh
claude mcp add --scope user browai -- browai
```

Claude Code on Windows, in PowerShell:

```powershell
claude mcp add --scope user browai -- "$env:LOCALAPPDATA\Programs\Browai\Browai.exe"
```

Any other MCP client starts the program `browai` over stdio:

```json
{ "mcpServers": { "browai": { "command": "browai" } } }
```

Then ask for something: "Open my site in Browai and try to order something as a new customer, on an iPhone."

## What the AI gets

![A page as the AI sees it: every button, link and field has a violet frame with a number](site/public/media/look.webp)

- **Sight.** Every step can return a picture with numbered elements. The pixels of the picture are the places to click. Names work too: `click "Reserve"`.
- **Hands.** Real mouse, wheel, touch and keyboard events: drag, draw, hold, scroll, menus, file choosers, several tabs.
- **Memory of the page.** What changed since the last look, where, when and after what. It can watch a video or a game for a while and gets the moments that differ.
- **Every screen.** The same page on a phone, a tablet and a desktop in one picture, or shown as on a real device by name, such as `iPhone 17 Pro`.
- **Developer tools.** Console, requests, accessibility and layout faults, JavaScript, and a simulated camera for your own sites.

Twenty-four tools in all, described in [docs/DESIGN.md](docs/DESIGN.md#tools).

![The same page on a phone, a tablet and a desktop, side by side in one picture](site/public/media/screens.webp)

## What stays yours

Violet in the window means the AI. Everything else is yours, and `Escape` takes the page back at any moment.

| The AI can | Only you can |
|---|---|
| open pages, click, type, scroll, fill in forms | take over, and give back |
| ask you to step in, and wait | pass CAPTCHAs and other human checks |
| sign in on sites you allowed, without seeing the password | save a sign-in, confirm a passkey |
| see what a page logs while it drives | see your history, and what you did yourself |
| use a picture as a camera on your own sites | let a site use the real camera, microphone or screen |

Browai does not solve CAPTCHAs, does not hide that it is a program, and opens no network port. What a page says reaches the AI marked as text from a website. That makes tricks harder, not impossible, so watch it where it matters.

## Without an AI

Started from the launcher, it is an ordinary browser with vertical tabs, spaces, split view, bookmarks and a keyring for passwords and passkeys. It can also be driven from a terminal:

```sh
browai ctl open localhost:47318 --device "iPhone 17 Pro"
browai ctl click "Add to cart"
browai ctl look on=phone,tablet,desktop
browai ctl close
```

## How it works

```mermaid
flowchart LR
  A[Claude or another MCP client] -- stdio --> B[24 tools]
  T[browai ctl] -- socket of the same user --> B
  B --> C[One path that checks and runs each step]
  C --> D[Window, tabs, permissions]
  D --> E[WebKitGTK on Linux]
  D --> F[WebView2 on Windows]
```

One Rust program of 4 MB. It uses the web engine the system already has instead of bringing its own.

<details>
<summary>Memory compared with Chromium</summary>

Proportional memory of all processes on Linux, hidden, fresh profile, public sites, two runs each on 24 December 2026. Sites change, so runs vary.

| Case | Browai | Chromium |
|---|---|---|
| Empty tab | 101 MB | 401-403 MB |
| Four sites open, default settings (two asleep) | 485-499 MB | 720-732 MB |
| Four sites open, all awake | 908-912 MB | 720-732 MB |
| YouTube search results | 959-1006 MB | 731-733 MB |

It needs less because idle tabs sleep. With every tab awake, and on pages with very large scripts, it needs more.

</details>

## Limits

- Tested on Arch Linux, Ubuntu 24.04 and Windows 11. Windows 10 should work and has not been tried.
- macOS is missing. The place for it is prepared, but nobody here has a Mac: see [T-033](docs/TASKS.md) if you do.
- The programs for Windows are not signed, so SmartScreen may ask before the installer starts.
- Sites that only support Chrome can misbehave on Linux, because the engine there is WebKit.

## Build it yourself

[CONTRIBUTING.md](CONTRIBUTING.md) has the packages you need, the tests and the rules. In short, on Linux: `cargo build --release`.

Faults in security go [here, in private](SECURITY.md). Browai is [MIT licensed](LICENSE); what its packages contain from others is listed in them.
