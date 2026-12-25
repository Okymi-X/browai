#!/bin/bash
# Builds Browai for Windows on Linux: packaging/windows/build.sh
#
# Needs cargo with the target x86_64-pc-windows-gnu, mingw-w64-gcc, curl, bsdtar, zip and
# glib-compile-schemas. With makensis (nsis) it makes an installer too. GTK for Windows comes
# from MSYS2, in the versions and with the checksums of parts.txt.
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
  rm -rf "$work/root"
  mkdir -p "$work/root"
  for part in "$parts"/*.zst; do
    bsdtar -xf "$part" -C "$work/root" --exclude '*/include/*' --exclude '*/share/doc/*' \
      --exclude '*/share/man/*' --exclude '*/share/gtk-doc/*' --exclude '*/lib/python*'
  done
}

build() {
  export PKG_CONFIG_ALLOW_CROSS=1
  export PKG_CONFIG_LIBDIR=$PWD/$root/lib/pkgconfig PKG_CONFIG_SYSROOT_DIR=$PWD/$work/root
  cargo build --release --locked --target "$target" --bins --features terminal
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
  cp -r "$root/share/glib-2.0/schemas" "$folder/share/glib-2.0/"
  glib-compile-schemas "$folder/share/glib-2.0/schemas"
  find "$folder/share/glib-2.0/schemas" -name '*.xml' -delete
}

wrap() {
  local name=Browai-$version-windows-x64
  rm -f "$work/$name.zip"
  (cd "$work" && zip -qr9 "$name.zip" Browai)
  echo "$work/$name.zip"
  if command -v makensis > /dev/null; then
    makensis -V2 -DVERSION="$version" -DFOLDER="$PWD/$folder" \
      -DOUTPUT="$PWD/$work/$name-setup.exe" -DICON="$PWD/brand/app-icon.ico" \
      packaging/windows/setup.nsi
    echo "$work/$name-setup.exe"
  fi
}

fetch
unpack
build
collect
wrap
