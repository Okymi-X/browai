#!/bin/sh
# Installs Browai, or brings it up to date:
#   curl -fsSL https://browai.okymi.org/install.sh | sh
#
# It takes the newest release from GitHub, checks its checksum, and installs it with the
# package manager of this system: apt on Debian and Ubuntu, pacman on Arch Linux. These ask
# for your password through sudo. On other systems it unpacks the program into ~/.local and
# asks for nothing. It changes no settings, and not your default browser either.
#
# BROWAI_VERSION=0.1.0 takes that version instead of the newest.
set -eu

releases=https://github.com/Okymi-X/browai/releases

say() { printf '%s\n' "$*"; }
fail() {
  say "Browai was not installed: $*" >&2
  exit 1
}
has() { command -v "$1" > /dev/null 2>&1; }

as_root() {
  if [ "$(id -u)" = 0 ]; then
    "$@"
  elif has sudo; then
    sudo "$@"
  else
    fail "this needs sudo, or start it as root"
  fi
}

# The checksums name every file of a release, so they also say which one to take.
file_like() {
  sed -n "s/^[0-9a-f]\{64\}  \($1\)\$/\1/p" "$work/SHA256SUMS" | head -n 1
}

take() {
  file=$(file_like "$1")
  [ -n "$file" ] || fail "this release has no package for your system. All of them: $releases"
  say "Downloading $file"
  curl -fL --progress-bar -o "$work/$file" "$source/$file" || fail "the download stopped"
  (cd "$work" && grep "  $file\$" SHA256SUMS | sha256sum -c - > /dev/null) ||
    fail "the checksum of $file is wrong. Nothing was changed"
}

# Debian 13 and Ubuntu 24.04 are the first with everything the package needs.
is_recent_debian() {
  has apt-get && has dpkg &&
    dpkg --compare-versions "$(dpkg-query -W -f '${Version}' libc6 2> /dev/null || echo 0)" ge 2.39
}

with_apt() {
  take 'browai_[0-9.]*_amd64\.deb'
  chmod 755 "$work" # apt reads it as a user of its own
  as_root apt-get update -q
  as_root apt-get install -y "$work/$file"
}

with_pacman() {
  take 'browai-[0-9.]*-[0-9]*-x86_64\.pkg\.tar\.zst'
  as_root pacman -U --noconfirm "$work/$file"
}

engine_package() {
  if has dnf; then
    say "sudo dnf install webkit2gtk4.1 libsecret bubblewrap xdg-dbus-proxy"
  elif has zypper; then
    say "sudo zypper install libwebkit2gtk-4_1-0 libsecret-1-0 bubblewrap xdg-dbus-proxy"
  else
    say "the packages of your system for WebKitGTK 4.1, GTK 3, libsecret, bubblewrap and xdg-dbus-proxy"
  fi
}

into_home() {
  take 'browai-[0-9.]*-linux-x86_64\.tar\.gz'
  tar -xzf "$work/$file" -C "$work"
  folder=$work/${file%.tar.gz}
  missing=$(ldd "$folder/bin/browai" 2>&1 | grep -E 'not found' || true)
  if [ -n "$missing" ]; then
    say "$missing" >&2
    say "Your system lacks something Browai needs. Install it, then try again:" >&2
    engine_package >&2
    fail "libraries are missing or too old"
  fi
  mkdir -p "$HOME/.local/bin" "$HOME/.local/share"
  cp "$folder/bin/browai" "$HOME/.local/bin/browai.new"
  mv "$HOME/.local/bin/browai.new" "$HOME/.local/bin/browai"
  cp -R "$folder/share/." "$HOME/.local/share/"
  case ":$PATH:" in
    *":$HOME/.local/bin:"*) ;;
    *) say "Note: $HOME/.local/bin is not in your PATH yet." ;;
  esac
  program=$HOME/.local/bin/browai
}

main() {
  [ "$(uname -s)" = Linux ] || fail "this is for Linux. For Windows see https://browai.okymi.org/#install"
  [ "$(uname -m)" = x86_64 ] || fail "there are packages for x86_64 only. You can build it yourself: https://github.com/Okymi-X/browai"
  for tool in curl sha256sum sed; do
    has "$tool" || fail "it needs $tool"
  done

  if [ -n "${BROWAI_VERSION:-}" ]; then
    source=$releases/download/v$BROWAI_VERSION
  else
    source=$releases/latest/download
  fi
  work=$(mktemp -d)
  trap 'rm -rf "$work"' EXIT
  trap 'exit 1' INT TERM
  curl -fsSL -o "$work/SHA256SUMS" "$source/SHA256SUMS" || fail "GitHub does not answer, or there is no such version"

  program=browai
  if has pacman; then
    with_pacman
  elif is_recent_debian; then
    with_apt
  else
    into_home
  fi

  say ""
  say "$("$program" --version) is installed. Start it from your launcher, or connect your AI:"
  say ""
  say "  claude mcp add --scope user browai -- $program"
  say ""
}

# At the end, so that half a download does nothing.
main "$@"
