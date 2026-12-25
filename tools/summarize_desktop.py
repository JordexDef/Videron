"""Validate and summarize a complete measure-desktop.ps1 run. Python 3.10+."""
import csv
import json
import math
import sys
from pathlib import Path
from statistics import median


def write_csv(path, rows):
    with path.open("w", encoding="utf-8-sig", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0].keys())
        writer.writeheader()
        writer.writerows(rows)


def read(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def summarize(root, out):
    with (root / "metrics.csv").open(encoding="utf-8-sig") as file:
        rows = list(csv.DictReader(file))
    frames = []
    viewport = None
    if not rows or len(rows) % 6:
        raise ValueError("Incomplete process measurements")
    pairs = {(app, str(i)) for app in ("go", "rust") for i in range(1, len(rows) // 6 + 1)}
    for phase in ("idle", "active", "startupTail"):
        if pairs != {(r["App"], r["Repeat"]) for r in rows if r["Phase"] == phase}:
            raise ValueError(f"Incomplete phase {phase}")
    for row in rows:
        app, run = row["App"], row["Repeat"]
        path = root / f"{int(run):02}-{app}"
        stats = read(path / "metrics.json")
        idle = row["Phase"] == "idle"
        row["GpuEngineMs"] = stats.get("IdleGpuEngineMs") if idle else None
        row["ProfileChanges"] = len(stats["IdleProfileChanges"]) if idle else None
        if not idle:
            continue
        ready, result = read(path / "ready.json"), read(path / "result.json")
        configuration = tuple(ready[k] for k in (
            "nodes", "edges", "width", "height", "map_width", "map_height", "dpr", "theme", "zoom"))
        if configuration[:2] != (10000, 19800) or configuration != (viewport or configuration):
            raise ValueError(f"Different projects or viewports in {path}")
        viewport = configuration
        if result["moved"] != 100 or abs(result["zoom_end"] - .055 * math.exp(.00165 * 2.4 * 70)) > 1e-6:
            raise ValueError(f"Incomplete action in {path}")
        record = {"app":app, "run":run, "idle_renders":result.get("idle_frames"),
                  "zoom_preview_frames":result.get("preview_frames"), "moved":result["moved"]}
        for action in ("zoom", "drag"):
            samples = sorted(result[f"{action}_ms"])
            if len(samples) != 60 or not all(math.isfinite(x) and x >= 0 for x in samples):
                raise ValueError(f"Invalid frame sample in {path}")
            record[f"{action}_median_ms"] = round(median(samples), 4)
            record[f"{action}_p95_ms"] = round(samples[56], 4)
            record[f"{action}_max_ms"] = round(samples[-1], 4)
            record[f"{action}_over_budget"] = sum(x > 1000 / 60 for x in samples)
        record["drop_ms"] = round(result["drop_ms"], 4)
        frames.append(record)
    print("Scene", viewport)
    for app in ("rust", "go"):
        for phase in ("startupTail", "idle", "active"):
            selected = [r for r in rows if r["App"] == app and r["Phase"] == phase]
            print(app, phase, {k:round(median(float(r[k]) for r in selected), 4)
                               for k in list(rows[0])[4:] if all(r[k] is not None for r in selected)})
        actions = [r for r in frames if r["app"] == app]
        print(app, "actions", {k:round(median(r[k] for r in actions), 4)
                              for k in list(frames[0])[2:] if actions[0][k] is not None})
    write_csv(out.with_name(out.name + ".csv"), rows)
    write_csv(out.with_name(out.name + "-frames.csv"), frames)


if __name__ == "__main__":
    summarize(Path(sys.argv[1]), Path(sys.argv[2]))
