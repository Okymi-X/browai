#!/bin/bash
# Tries an installed Browai on a page of this computer: packaging/try.sh [program]
# Needs python3, Xvfb and dbus. It leaves nothing behind.
set -euo pipefail
program=$(command -v "${1:-browai}")
site=$(realpath "$(dirname "$0")/../tests/site")

if [[ ${2:-} != inside ]]; then
  exec xvfb-run -a -s "-screen 0 1600x1000x24" dbus-run-session -- "$0" "$program" inside
fi

XDG_RUNTIME_DIR=$(mktemp -d)
export XDG_RUNTIME_DIR
chmod 700 "$XDG_RUNTIME_DIR"
python3 -m http.server 47318 --bind 127.0.0.1 --directory "$site" > /dev/null 2>&1 &
server=$!
finish() {
  "$program" ctl --private close > /dev/null 2>&1 || true
  kill "$server"
  rm -rf "$XDG_RUNTIME_DIR"
}
trap finish EXIT

"$program" --version
"$program" ctl --private open http://localhost:47318/names.html
seen=$("$program" ctl --private look)
echo "$seen"
grep -q "names.html" <<< "$seen"
grep -qE '^\[[0-9]+\] ' <<< "$seen"
echo "It opens pages and sees what is on them."
