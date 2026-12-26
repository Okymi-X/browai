#!/usr/bin/env python3
"""Makes every icon and logo from mark.svg and wordmark.svg. Needs rsvg-convert and magick."""

import re
import subprocess
import tempfile
from pathlib import Path

HERE = Path(__file__).parent
INK, VIOLET, SLATE = "#191a23", "#5b2df5", "#707883"
# On dark ground.
PAPER, LIGHT_VIOLET, LIGHT_SLATE = "#ffffff", "#8f73ff", "#a9aebb"


def shapes(name):
    lines = (HERE / name).read_text().splitlines()
    return "\n".join(line for line in lines if re.match(r"\s*<(path|circle|rect)", line))


def group(content, x, y, scale, extra=""):
    return f'  <g transform="translate({x} {y}) scale({scale})"{extra}>\n{content}\n  </g>'


def picture(width, height, content, style=""):
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}">\n'
        f"  <title>Browai</title>\n{style}{content}\n</svg>\n"
    )


def on_dark(content):
    """The body and the letters turn white, and the face turns to ink."""
    swaps = {INK: PAPER, "#fff": INK, VIOLET: LIGHT_VIOLET, SLATE: LIGHT_SLATE}
    return re.sub("|".join(swaps), lambda found: swaps[found[0]], content)


def render(source, target, height):
    subprocess.run(["rsvg-convert", "-h", str(height), str(source), "-o", str(target)], check=True)


def collect(sources, target):
    """One file with a picture for each size."""
    with tempfile.TemporaryDirectory() as folder:
        files = []
        for size, source in sources.items():
            files.append(Path(folder) / f"{size}.png")
            render(HERE / source, files[-1], size)
        subprocess.run(["magick", *map(str, files), str(target)], check=True)


def main():
    mark, words = shapes("mark.svg"), shapes("wordmark.svg")
    logo = group(mark, 217.500, 0, 1) + "\n" + group(words, 0, 561, 1)
    (HERE / "logo.svg").write_text(picture(845, 796, logo))
    (HERE / "logo-dark.svg").write_text(picture(845, 796, on_dark(logo)))
    for name in ("logo", "logo-dark"):
        render(HERE / f"{name}.svg", HERE / f"{name}.png", 360)

    tile = '  <rect x="17" y="17" width="478" height="478" rx="108" fill="#fff" stroke="#d9dbe3" stroke-width="2"/>'
    (HERE / "app-icon.svg").write_text(picture(512, 512, tile + "\n" + group(mark, 117, 74, 0.7)))

    # Small sizes lose the smile, and eyes and antenna grow.
    small = "\n".join(line for line in mark.splitlines() if "stroke-linecap" not in line)
    small = small.replace('d="M161 72h28v70h-28z"', 'd="M155 60h40v90h-40z"')
    small = small.replace('cy="37" r="37"', 'cy="42" r="52"')
    small = re.sub(r'x="84" y="228" width="39" height="63"', 'x="82" y="220" width="50" height="92"', small)
    small = re.sub(r'x="208" y="228" width="39" height="63"', 'x="196" y="220" width="50" height="92"', small)
    small = small.replace('rx="19.5"', 'rx="25"')
    edge = re.sub('fill="[^"]+"', "", "\n".join(small.splitlines()[:3]))
    edge = group(edge, 95, 50, 1, ' fill="#fff" stroke="#fff" stroke-width="44" stroke-linejoin="round"')
    outlined = edge + "\n" + group(small, 95, 50, 1)
    (HERE / "favicon.svg").write_text(picture(600, 600, outlined))
    render(HERE / "favicon.svg", HERE / "favicon.png", 64)
    collect({16: "favicon.svg", 32: "favicon.svg", 48: "favicon.svg"}, HERE / "favicon.ico")
    # For the program on Windows. The tile needs room, so small sizes are the ones of a tab.
    collect(
        {16: "favicon.svg", 20: "favicon.svg", 24: "favicon.svg", 32: "favicon.svg", 48: "app-icon.svg",
         64: "app-icon.svg", 256: "app-icon.svg"},
        HERE / "app-icon.ico",
    )

    # The cursor of the AI is alive, so its parts are apart, side by side in one picture:
    # white edges of antenna and body, antenna, body with face, eyes, mouth.
    stem, body, ball, face, *eyes, mouth = mark.splitlines()
    edges = [re.sub('fill="[^"]+"', "", part) for part in (stem + ball, body)]
    white = ' fill="#fff" stroke="#fff" stroke-width="44" stroke-linejoin="round"'
    parts = [(edge, white) for edge in edges]
    parts += [(part, "") for part in (stem + ball, body + face, "".join(eyes), mouth)]
    places = [group(part, 24 + 472.5 * place, 24, 1, extra) for place, (part, extra) in enumerate(parts)]
    with tempfile.TemporaryDirectory() as folder:
        source = Path(folder) / "cursor.svg"
        source.write_text(picture(472.5 * len(parts), 567, "\n".join(places)))
        render(source, HERE / "cursor.png", 144)


if __name__ == "__main__":
    main()
