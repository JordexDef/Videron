"""Alternate two Windows Rust release builds, preserving complete zoom peak frames.

Old directory needs v106.exe, terminal106.exe and reading106.exe copied before
the rebuild. Use a fresh log directory. All input is synthetic.
"""
import csv
import os
import re
import subprocess
from pathlib import Path
from argparse import ArgumentParser
from statistics import median


def measure(binary, log, *args):
    print(binary, log, flush=True)
    env = dict(os.environ, VD_ZOOM_SWEEP="1")
    if not log.exists():
        output = subprocess.check_output([binary, *args], env=env, timeout=180,
                                         creationflags=subprocess.CREATE_NO_WINDOW)
        log.write_bytes(output)
    return log.read_text(encoding="utf-8")


def compare(old, logs, output):
    current = Path("target/release")
    apps = {"before": old / "v106.exe", "after": current / "videron-map.exe"}
    results, peaks = [], []
    for i in range(1, 4):
        for label in apps:
            lines = measure(apps[label], logs / f"{label}{i}.txt", "--measure")
            scene = lines.split("10000 nodes 19800 edges, displaced=true,")[-1]
            budget = re.findall(r"^zoom frames over 60 Hz budget (\d+)/60$", scene, re.M)
            stats = re.findall(r"^continuous zoom(.*?) ms p50 (\S+) p95 (\S+) max (\S+)$", scene, re.M)
            if len(budget) != 1 or len(stats) != 7:
                raise ValueError(f"Bad sweep {label} {i}")
            for name, p50, p95, top in stats:
                results.append((label, i, name.strip() or "frame", p50, p95, top, "" if name else budget[0]))
            for peak, parts in re.findall(r"^zoom peak (\S+) (.*) ms$", scene, re.M):
                fields = dict(p.split("=") for p in parts.split())
                peaks.append((label, i, peak, *(fields[k] for k in (
                    "sample", "total", "prepare_links", "prepare_nodes", "paint_links", "paint_nodes",
                    "raster", "submit"))))
    for name in ("reading", "terminal"):
        builds = {"before": old / (name+"106.exe"), "after": current / "examples" / ("measure_"+name+".exe")}
        for i in range(1, 6):
            for label, exe in builds.items():
                sample = measure(exe, logs / f"{name}-{label}{i}.txt")
                data = re.findall(r"^(.*?)\s+(?:ms p50|median) (\S+)(?: ms)?\s+p95 (\S+)(?: ms)?\s+max (\S+)", sample, re.M)
                if len(data) != (3 if name == "reading" else 6):
                    raise ValueError(f"Bad text sample {name} {label} {i}")
                results.extend((label, i, key, p50, p95, top, "") for key, p50, p95, top in data)
    for suffix, header, rows in [
        ("", "build,run,metric,p50_ms,p95_ms,max_ms,over_60hz", results),
        ("-peaks", "build,run,peak,sample,total_ms,prepare_links_ms,prepare_nodes_ms,paint_links_ms,paint_nodes_ms,raster_ms,submit_ms", peaks)
    ]:
        with output.with_name(output.name+suffix+".csv").open("w", encoding="utf-8-sig", newline="") as stream:
            csv.writer(stream).writerows([header.split(","), *rows])
    print("Median of run medians / worst p95 / max / over-budget frames")
    for key in dict.fromkeys(r[2] for r in results):
        print(key, end=" ")
        for label in apps:
            selected = [r for r in results if r[0] == label and r[2] == key]
            print(label, round(median(float(r[3]) for r in selected), 5),
                  max(float(r[4]) for r in selected), max(float(r[5]) for r in selected),
                  sum(int(r[6] or 0) for r in selected), end=" ")
        print()


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("old", type=Path)
    parser.add_argument("logs", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--resume", action="store_true", help="reuse existing samples from the same binaries")
    args = parser.parse_args()
    args.logs.mkdir(parents=True, exist_ok=True)
    if not args.resume and any(args.logs.iterdir()):
        parser.error("Choose an empty log directory or explicitly pass --resume.")
    compare(args.old, args.logs, args.output)
