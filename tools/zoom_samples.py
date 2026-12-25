"""Export all 60 measured frames of each displaced-map zoom sweep.

Run with VD_ZOOM_SWEEP=1 during measurement. After three measure-cycle runs:
    python tools/zoom_samples.py --step 10.14 --csv output/performance-10.14-zoom.csv
For standalone --measure captures, pass --logs a.log b.log instead of --step.
Raster and submit are included in paint_links. The budget flag uses unrounded
wall time from the executable, so two equal displayed times can differ.
"""
import argparse
import csv
import re
from pathlib import Path

from summarize_cycle import read_log, runs

PHASES = ("total", "prepare_links", "prepare_nodes", "paint_links", "paint_nodes", "raster", "submit")
SAMPLE = re.compile(
    r"zoom sample (\d+) over_budget=([01])"
    + "".join(rf" {phase}=(\d+\.\d+)" for phase in PHASES)
    + " ms"
)


def samples(path):
    run = path.parent.name if path.name == "frames.log" else path.stem
    log = read_log(path)
    rows = []
    for line in log.splitlines():
        if not line.startswith("zoom sample "):
            continue
        match = SAMPLE.fullmatch(line)
        if not match or int(match[1]) != len(rows) + 1:
            raise ValueError(f"Malformed or out-of-order zoom sample in {path}: {line}")
        rows.append((run, *match.groups()))
    if len(rows) != 60:
        raise ValueError(f"Expected 60 zoom samples in {path}, got {len(rows)}. Check VD_ZOOM_SWEEP and build.")
    counts = re.findall(r"^zoom frames over 60 Hz budget (\d+)/60\r?$", log, re.MULTILINE)
    over = sum(int(row[2]) for row in rows)
    if counts != [str(over)]:
        raise ValueError(f"Zoom budget count disagrees with samples in {path}")
    print(f"{run}  {over}/60 over budget")
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--step", help="use the same three runs as summarize_cycle.py")
    source.add_argument("--logs", nargs="+", type=Path, help="individual frame logs")
    parser.add_argument("--csv", type=Path, required=True)
    args = parser.parse_args()
    try:
        paths = args.logs or [p / "frames.log" for p in runs(args.step)[0]]
        rows = [row for path in paths for row in samples(path)]
        if len({row[0] for row in rows}) != len(paths):
            raise ValueError("Run names must be distinct")
        with args.csv.open("w", encoding="utf-8-sig", newline="") as out:
            writer = csv.writer(out)
            writer.writerow(["run", "sample", "over_budget", *[p + "_ms" for p in PHASES]])
            writer.writerows(rows)
    except (ValueError, OSError) as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    main()
