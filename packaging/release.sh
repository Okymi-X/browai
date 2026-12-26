#!/bin/bash
# Prepares a release: packaging/release.sh 0.2.0
#
# Writes the version into Cargo.toml and Cargo.lock, gives the open part of CHANGELOG.md its
# number and today's date, commits, and sets the tag. It pushes nothing. The tag, once pushed,
# makes GitHub build, test and publish the packages (.github/workflows/release.yml).
set -euo pipefail
cd "$(dirname "$0")/.."

fail() {
  echo "$1" >&2
  exit 1
}

version=${1:-}
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail "usage: packaging/release.sh <major.minor.patch>"
[[ $(git branch --show-current) == main ]] || fail "a release is made from main"
[[ -z $(git status --porcelain) ]] || fail "there are changes that are not committed"
git rev-parse -q --verify "refs/tags/v$version" > /dev/null && fail "v$version exists already"
grep -q '^- ' <<< "$(packaging/changes.sh Unreleased)" ||
  fail "CHANGELOG.md has nothing under Unreleased"

sed -i "0,/^version = \".*\"/s//version = \"$version\"/" Cargo.toml
cargo metadata --format-version 1 --offline > /dev/null
sed -i "s/^## Unreleased$/## Unreleased\n\n## $version - $(date +%F)/" CHANGELOG.md
git commit -qam "chore(release): $version"
git tag -a "v$version" -m "Browai $version"
echo "v$version is ready. To publish it: git push origin main v$version"
