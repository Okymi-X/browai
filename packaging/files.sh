#!/bin/bash
# What every package for Linux puts where: packaging/files.sh <program> <folder, such as /usr>
set -euo pipefail
program=$(realpath "$1")
mkdir -p "$2"
place=$(realpath "$2")
cd "$(dirname "$0")/.."

install -Dm755 "$program" "$place/bin/browai"
install -Dm644 packaging/browai.desktop -t "$place/share/applications"
install -Dm644 brand/app-icon.svg "$place/share/icons/hicolor/scalable/apps/browai.svg"
install -d "$place/share/doc/browai"
packaging/notices.py "$(rustc -vV | sed -n 's/^host: //p')" > "$place/share/doc/browai/NOTICES.txt"
chmod 644 "$place/share/doc/browai/NOTICES.txt"
