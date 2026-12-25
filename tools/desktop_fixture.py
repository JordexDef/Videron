"""Shared synthetic Videron library for both desktop clients."""
import argparse
import json
import math
from pathlib import Path


def decorate(space):
    """Keep note positions and edges identical to the plain desktop fixture."""
    notes = space["notes"]
    shapes = ("circle", "square", "diamond", "triangle", "pentagon", "hexagon")
    icons = ("lucide/atom", "phosphor/heart", "lucide/flag", "phosphor/robot",
             "lucide/rocket", "phosphor/book-open-text", "lucide/leaf")
    colors = ("#a7b9cf", "#a489cd", "#da998f", "#83bb98", "#e4b574")
    for i, note in enumerate(notes):
        y, x = divmod(i, 100)
        appearance = dict(shape=shapes[i % len(shapes)], radius=31 + (x + y) % 4,
                          color=colors[(x + 2*y) % len(colors)], icon=icons[i % len(icons)],
                          leftIcon=icons[(i + 1) % len(icons)], rightIcon=icons[(i + 2) % len(icons)])
        badge = ("small", None, "large")[(x + 2*y) % 3]
        if badge:
            appearance["badgeSize"] = badge
        note["appearance"] = appearance

    # Leave five rows free on each side so the centre group is exactly the
    # original 45..54 × 45..54 batch. Keep the centre note clear for hit tests.
    ink = space["mapInk"] = []
    for index in range(81):
        row, col = divmod(index, 9)
        top, left = 5 + 10*row, 5 + 10*col
        group = f"10800000-0000-4000-8000-{index:012d}"
        for y in range(top, top + 10):
            for x in range(left, left + 10):
                notes[100*y + x]["mapGroupId"] = group
        x, y = 100*left - 48, 100*top - 48
        stroke = colors[index % len(colors)]
        ink.extend([
            dict(id=f"frame-{index}", type="rect", mapGroupId=group,
                 x=x, y=y, w=996, h=996, stroke=stroke, lineWidth=3, glow=index % 4 == 0),
            dict(id=f"label-{index}", type="text", mapGroupId=group,
                 x=x + 485, y=y + 2, w=26, h=22, text=f"{chr(65 + col)}{row + 1}", fontSize=18),
            dict(id=f"pen-{index}", type="pen", mapGroupId=group,
                 x=x + 462, y=y + 975, w=72, h=12, stroke=stroke, lineWidth=3,
                 points=[[0, 0.6], [0.2, 0], [0.45, 0.9], [0.7, 0.2], [0.85, 1], [1, 0.4]]),
        ])


def library(mixed=False):
    notes = []
    for i in range(10_000):
        y, x = divmod(i, 100)
        links = ([f"n{i + 1}"] if x < 99 else []) + ([f"n{i + 100}"] if y < 99 else [])
        notes.append(dict(id=f"n{i}", title=f"Note {i + 1}",
                          x=round(100*x + 15*math.cos(1.72*i), 3),
                          y=round(100*y + 15*math.sin(1.72*i), 3),
                          pinned=True, links=links, tags=[], bodyVersion=1,
                          plain="Test", body=[dict(type="paragraph", runs=[dict(text="Test")])]))
    areas = [dict(id="inbox", name="Inbox", color="#a7b9cf", anchor=dict(x=-170, y=0)),
             dict(id="archive", name="Archive", color="#a7b9cf", parentId="inbox", anchor=dict(x=-170, y=100))]
    space = dict(name="Benchmark", areas=areas, notes=notes)
    if mixed:
        decorate(space)
    return dict(version=3, active="personal", demoHidden=True, plugins=[], theme="dark",
                view=dict(links=True, grid=True, manualLayout=False),
                spaces=dict(personal=space))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("path", type=Path)
    parser.add_argument("--mixed", action="store_true", help="Add note icons, badges and grouped artwork")
    args = parser.parse_args()
    path = args.path
    path.parent.mkdir(parents=True, exist_ok=True)
    data = json.dumps(library(mixed=args.mixed), separators=(",", ":")).encode("utf-8")
    if path.exists():
        if path.stat().st_size != len(data) or path.read_bytes() != data:
            raise SystemExit("Choose an unused path. The destination contains different data.")
    else:
        with path.open("xb") as stream:
            stream.write(data)
