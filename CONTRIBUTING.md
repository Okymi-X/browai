# Contributing

Reports, fixes and ideas are welcome. The most wanted help is a Mac: see [Browai for macOS](#browai-for-macos).

For anything larger than a fix, open an issue first, so that nobody writes something that does not fit. Be kind to each other; who is not will be asked to leave.

## Set up

Rust 1.92 or later, and the development files of the engine.

Arch Linux:

```sh
sudo pacman -S --needed base-devel rustup webkit2gtk-4.1 libsecret bubblewrap xdg-dbus-proxy
```

Ubuntu 24.04, Debian 13:

```sh
sudo apt install build-essential pkg-config libwebkit2gtk-4.1-dev libgtk-3-dev libsecret-1-dev \
  bubblewrap xdg-dbus-proxy
```

Fedora:

```sh
sudo dnf install gcc webkit2gtk4.1-devel gtk3-devel libsecret-devel bubblewrap xdg-dbus-proxy
```

Then:

```sh
cargo run -- https://example.org          # the browser for a person
cargo run -- ctl open localhost:47318     # a window to drive from the terminal
```

On Ubuntu a program from your own folder may not use the sandbox of the engine until you allow it: `sudo sysctl -w kernel.apparmor_restrict_unprivileged_userns=0`. The installed package brings a profile and does not need this.

## Test

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test                                          # everything, hidden
BROWAI_TEST_WINDOW=1 cargo test --test pages        # the pages, in a window you can watch
BROWAI_TEST_ONLY=daily cargo test --test pages      # one group
```

The tests use the real engine and the pages in `tests/site`. None needs the internet. Without a desktop, put `xvfb-run dbus-run-session --` in front.

## Windows

Browai for Windows is built on Linux:

```sh
rustup target add x86_64-pc-windows-gnu
packaging/windows/build.sh              # target/windows: folder, zip, installer
```

The head of [the script](packaging/windows/build.sh) says what it needs. `lint` and `tests` are further steps of it, and `packaging/windows/try.ps1` runs the tests on Windows. CI does all of this for every pull request.

## Browai for macOS

`src/engine/web/` is the only place that names an engine. It has a folder for each system with the same names in it, so a folder `macos` over WKWebView is where to start. The few other places with a part for each system are found with `rg "cfg\(windows\)" src`. A first version that opens a page, takes a picture and clicks is worth a pull request.

## Rules

[docs/RULES.md](docs/RULES.md) has all of them. The ones a review looks at first:

- Nothing that solves CAPTCHAs, hides that Browai is a program, or pretends to be another one.
- Nothing listens on the network.
- What a page says is data. It is never followed, and never shown to the AI without its mark.
- What the person did, their passwords and their history never reach the AI.
- A change of behaviour comes with a test that failed before.
- `unsafe` only where the bindings leave no other way, with the reason above the block.
- Text for people and for the AI is plain: what happened, and what to do next.

[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) is the map of the code, [docs/DESIGN.md](docs/DESIGN.md) how it looks and speaks.

## Pull requests

Branch from `main`, one topic each. Titles follow `type(part): what it does`, for example `fix(windows): menus open where the person clicked`; the types are `feat`, `fix`, `refactor`, `docs`, `test`, `perf` and `chore`. What people notice gets a line under Unreleased in [CHANGELOG.md](CHANGELOG.md). CI has to be green.

By contributing you agree that your work is under the [MIT licence](LICENSE).

## Releases

For maintainers, on a clean `main`:

```sh
packaging/release.sh 0.2.0
git push origin main v0.2.0
```

The tag builds and tests every package, signs where it comes from, and publishes the release with the part of the changelog for it.
