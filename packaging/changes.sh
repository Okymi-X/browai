#!/bin/bash
# Prints what CHANGELOG.md says about one version: packaging/changes.sh 0.1.0
set -euo pipefail
cd "$(dirname "$0")/.."
awk -v wanted="$1" '/^## / { found = ($2 == wanted); next } found' CHANGELOG.md | sed '/./,$!d'
