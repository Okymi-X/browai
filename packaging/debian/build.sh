#!/bin/bash
# Makes the packages for Debian and Ubuntu and an archive for other systems, in target/debian.
# Needs cargo, the development packages named in CONTRIBUTING.md, dpkg-dev and python3.
set -euo pipefail
cd "$(dirname "$0")/../.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
architecture=$(dpkg --print-architecture)
work=target/debian
root=$work/root

cargo build --release --locked
rm -rf "$work"
packaging/files.sh target/release/browai "$root/usr"

archive=browai-$version-linux-$(uname -m)
mkdir -p "$work/$archive"
cp -R "$root/usr/." LICENSE "$work/$archive/"
tar -C "$work" --owner=0 --group=0 -czf "$work/$archive.tar.gz" "$archive"

install -Dm644 packaging/debian/browai.apparmor "$root/etc/apparmor.d/browai"
install -Dm644 LICENSE "$root/usr/share/doc/browai/copyright"

# The libraries it needs, in the versions this system has. The tool wants a source package.
mkdir -p "$work/source/debian"
printf 'Source: browai\n\nPackage: browai\nArchitecture: any\n' > "$work/source/debian/control"
libraries=$(cd "$work/source" && dpkg-shlibdeps -O "../root/usr/bin/browai" | sed 's/^shlibs:Depends=//')

mkdir -p "$root/DEBIAN"
cat > "$root/DEBIAN/control" <<END
Package: browai
Version: $version
Architecture: $architecture
Maintainer: Okymi-X <192468305+Okymi-X@users.noreply.github.com>
Homepage: https://browai.okymi.org
Section: web
Priority: optional
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: $libraries, bubblewrap, xdg-dbus-proxy
Recommends: gstreamer1.0-plugins-good, gstreamer1.0-plugins-bad, gstreamer1.0-libav
Suggests: hunspell, gnome-keyring, geoclue-2.0, xdg-desktop-portal
Description: Web browser that an AI drives and you can take over
 Browai is a browser with its own window and profile. An AI connects to it over
 the Model Context Protocol, sees the pages and uses them with mouse and
 keyboard. You watch, and take over whenever you like.
END
echo /etc/apparmor.d/browai > "$root/DEBIAN/conffiles"
install -m755 packaging/debian/postinst packaging/debian/prerm "$root/DEBIAN/"
dpkg-deb --root-owner-group --build "$root" "$work/browai_${version}_$architecture.deb"
