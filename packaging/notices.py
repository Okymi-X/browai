#!/usr/bin/env python3
"""Prints the licence texts of everything the program is built from: notices.py <target>"""

import json
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
NAMES = ("licen", "copying", "copyright", "notice", "unlicense")


def used(target):
    """The packages that end up in the program, without those that only help to build or test."""
    command = ["cargo", "metadata", "--format-version=1", "--locked", "--filter-platform", target]
    found = json.loads(subprocess.run(command, cwd=HERE, check=True, capture_output=True).stdout)
    nodes = {node["id"]: node for node in found["resolve"]["nodes"]}
    wanted, waiting = set(), [found["resolve"]["root"]]
    while waiting:
        name = waiting.pop()
        if name in wanted:
            continue
        wanted.add(name)
        for part in nodes[name]["deps"]:
            if any(kind["kind"] is None for kind in part["dep_kinds"]):
                waiting.append(part["pkg"])
    wanted.discard(found["resolve"]["root"])
    return sorted((p for p in found["packages"] if p["id"] in wanted), key=lambda p: p["name"])


def texts(package):
    folder = Path(package["manifest_path"]).parent
    files = (file for file in sorted(folder.iterdir()) if file.is_file())
    return [
        file.read_text(errors="replace").strip()
        for file in files
        if file.name.lower().startswith(NAMES)
    ]


def main():
    packages = used(sys.argv[1])
    owners = defaultdict(list)
    print("Browai is built from these parts. Their licence texts follow.\n")
    for package in packages:
        name = f"{package['name']} {package['version']}"
        print(f"{name}  {package['license'] or 'see its text'}  {package['repository'] or ''}")
        for text in texts(package):
            owners[text].append(name)
    for text, names in owners.items():
        print(f"\n{'=' * 78}\n{', '.join(names)}\n{'=' * 78}\n\n{text}")


main()
