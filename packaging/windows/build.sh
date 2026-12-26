#!/bin/bash
# Builds Browai for Windows on Linux: packaging/windows/build.sh [program|lint|tests|packages]
#
#   program   the folder target/windows/Browai. Needs cargo with the target
#             x86_64-pc-windows-gnu, mingw-w64-gcc, curl, bsdtar, python3 and
#             glib-compile-schemas. GTK for Windows comes from MSYS2, in the versions and
#             with the checksums of parts.txt.
#   lint      what clippy says about the parts for Windows; after `program`
#   tests     the tests as programs, in target/windows/tests; after `program`
#   packages  the zip and the installer from that folder. Needs zip and makensis (nsis).
#
# Without a word: the program and the packages.
set -euo pipefail
cd "$(dirname "$0")/../.."

target=x86_64-pc-windows-gnu
work=target/windows
parts=$work/parts
root=$work/root/ucrt64
folder=$work/Browai
source=https://repo.msys2.org/mingw/ucrt64
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

fetch() {
  mkdir -p "$parts"
  while read -r sum name; do
    [[ -f $parts/$name ]] && sha256sum --quiet -c <<< "$sum  $parts/$name" 2>/dev/null && continue
    echo "fetching $name"
    curl -fsSL --retry 5 --retry-all-errors -o "$parts/$name" "$source/$name"
    sha256sum --quiet -c <<< "$sum  $parts/$name"
  done < packaging/windows/parts.txt
}

unpack() {
  rm -rf "${work:?}/root"
  mkdir -p "$work/root"
  for part in "$parts"/*.zst; do
    bsdtar -xf "$part" -C "$work/root" --exclude '*/include/*' --exclude '*/share/doc/*' \
      --exclude '*/share/man/*' --exclude '*/share/gtk-doc/*' --exclude '*/lib/python*'
  done
}

cross() {
  PKG_CONFIG_ALLOW_CROSS=1 PKG_CONFIG_LIBDIR=$PWD/$root/lib/pkgconfig \
    PKG_CONFIG_SYSROOT_DIR=$PWD/$work/root cargo "$1" --locked --target "$target" "${@:2}"
}

build() {
  cross build --release --bins --features terminal
}

# Copies the libraries a program needs, and those that they need.
take_libraries() {
  x86_64-w64-mingw32-objdump -p "$1" | sed -n 's/.*DLL Name: //p' | while read -r name; do
    [[ -e $folder/$name || ! -e $root/bin/$name ]] && continue
    cp "$root/bin/$name" "$folder/"
    take_libraries "$folder/$name"
  done
}

collect() {
  local built=target/$target/release
  rm -rf "$folder"
  mkdir -p "$folder/share/glib-2.0"
  cp "$built/browai.exe" "$folder/Browai.exe"
  cp "$built/browai-terminal.exe" "$folder/browai.com"
  take_libraries "$folder/Browai.exe"
  # The line to the engine of Windows comes with its bindings.
  local bindings
  bindings=$(cargo metadata --format-version 1 --locked --filter-platform "$target" |
    grep -o '"manifest_path":"[^"]*/webview2-com-sys-[^"]*"' | head -1 | cut -d'"' -f4)
  cp "$(dirname "$bindings")/x64/WebView2Loader.dll" "$folder/"
  cp -R "$root/share/glib-2.0/schemas" "$folder/share/glib-2.0/"
  glib-compile-schemas "$folder/share/glib-2.0/schemas"
  find "$folder/share/glib-2.0/schemas" -name '*.xml' -delete
  add_licences
}

add_licences() {
  local texts=$folder/licenses
  mkdir -p "$texts"
  cp LICENSE "$texts/Browai.txt"
  cp packaging/windows/webview2.txt "$texts/WebView2.txt"
  packaging/notices.py "$target" > "$texts/Rust.txt"
  cp -R "$root/share/licenses/." "$texts/"
  sed 's/$/\r/' packaging/windows/libraries.txt > "$texts/Libraries.txt"
}

lint() {
  cross clippy --all-targets --features terminal -- -D warnings
}

tests() {
  local programs=$work/tests
  rm -rf "$programs"
  mkdir -p "$programs"
  cross test --no-run --message-format=json |
    python3 -c '
import json, sys
for line in sys.stdin:
    built = json.loads(line)
    if not (built.get("executable") and built["profile"]["test"]):
        continue
    kind, name = built["target"]["kind"][0], built["target"]["name"]
    # Tests of the programs would be called like the programs, and there are none.
    if kind != "bin":
        print("unit" if kind == "lib" else name, built["executable"])' |
    while read -r name file; do
      x86_64-w64-mingw32-strip -o "$programs/$name.exe" "$file"
    done
  ls -l "$programs"
}

packages() {
  local name=Browai-$version-windows-x64
  rm -f "$work/$name.zip"
  (cd "$work" && zip -qr9 "$name.zip" Browai)
  makensis -V2 -DVERSION="$version" -DFOLDER="$PWD/$folder" \
    -DOUTPUT="$PWD/$work/$name-setup.exe" -DICON="$PWD/brand/app-icon.ico" \
    packaging/windows/setup.nsi
  ls -l "$work/$name"*
}

program() {
  fetch
  unpack
  build
  collect
}

case ${1:-} in
  program | lint | tests | packages) "$1" ;;
  "")
    program
    packages
    ;;
  *)
    echo "unknown step: $1" >&2
    exit 2
    ;;
esac
