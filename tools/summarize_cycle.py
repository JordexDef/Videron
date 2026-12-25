"""Summarize three runs of measure-cycle.ps1 without hiding tail latency."""
import argparse
import csv
import re
from pathlib import Path
from statistics import median

ROOT = Path(__file__).resolve().parents[1] / ".local" / "measure-cycle"
TIMING = re.compile(
    r"(.+?)\s+(?:ms p50|median) ([\d.]+)\s+(?:ms\s+)?p95 ([\d.]+)\s+(?:ms\s+)?max ([\d.]+)"
)
SAVE = re.compile(r"(.+?)\s+([\d.]+) ms  \(n=\d+\)")
DATA_FILES = ("measure_data_buffer", "measure_data_store", "measure_data_ops")
FILES = ("frames", "measure_save", "measure_reading", "measure_routes", "measure_metrics", "measure_search", "measure_quick", "measure_delimited", "measure_terminal", "shared_perf") + DATA_FILES
FIRST_RUN = {"measure_metrics": (3, 6), "measure_search": (4, 1), "measure_quick": (5, 1)}
FIRST_RUN.update(dict.fromkeys(DATA_FILES, (6, 1)))
FIRST_RUN["measure_delimited"] = (6, 2)
FIRST_RUN["measure_terminal"] = (6, 3)
FIRST_RUN["shared_perf"] = (7, 2)
DATA_TIMING = re.compile(
    r"(.+?)\s+p50\s+([\d.]+) (us|ms)(?:\s+p95\s+([\d.]+) \3\s+max\s+([\d.]+) \3)?$"
)


def read_log(path):
    # Windows PowerShell Tee-Object uses UTF-16LE, PowerShell 7 uses UTF-8.
    raw = path.read_bytes()
    return raw.decode("utf-16" if raw.startswith(b"\xff\xfe") else "utf-8-sig")


def times(directory):
    values = {}
    step = tuple(map(int, directory.name.split("-", 1)[0].split(".")))
    for name in FILES:
        path = directory / (name + ".log")
        if step < FIRST_RUN.get(name, (0, 0)) and not path.exists():
            continue
        section = name.removeprefix("measure_")
        before = len(values)
        for line in read_log(path).splitlines():
            if line.startswith("idle begin "):
                section = "scene " + line.split()[-1]
            elif "median per call" in line:
                section = "save " + line.split()[0]
            elif "dependent formulas" in line:
                section = "table " + line.split(" dense")[0]
            elif name == "measure_quick" and " entries + 1," in line:
                section = "quick " + line.split()[0]
            elif "stops," in line:
                section = "route " + line.split()[0]
            elif name == "measure_delimited" and line.startswith(("CSV records=", "TSV records=")):
                section = line[:3] + " 1000000"
            elif name == "shared_perf" and (m := re.fullmatch(r"shared (\d+) notes", line)):
                section = "shared " + m[1]
            elif name in ("measure_delimited", "shared_perf") and (m := re.match(r"\s*(.+?)\s+median_ms=([\d.]+) max_ms=([\d.]+)", line)):
                key = section + " / " + m[1]
                if key in values:
                    raise ValueError(f"{path} repeats {key}")
                values[key] = (float(m[2]), None, float(m[3]))
            elif name == "measure_data_buffer" and (m := re.match(r"(\d+) lines, \d+ bytes, index ([\d.]+) ms", line)):
                section = "data " + m[1]
                values[section + " / index"] = (float(m[2]),)
            elif name in DATA_FILES and (m := DATA_TIMING.match(line.strip())):
                factor = 0.001 if m[3] == "us" else 1.0
                values[section + " / " + m[1]] = tuple(float(x) * factor for x in (m[2], m[4], m[5]) if x)
            elif name == "measure_data_ops" and (m := re.search(r"^(\S+).* median_ms=([\d.]+) max_ms=([\d.]+)", line)):
                values[section + " / " + m[1]] = (float(m[2]), None, float(m[3]))
            elif name == "measure_data_store" and (m := re.match(r"checkpoint ([\d.]+) ms", line)):
                values[section + " / checkpoint"] = (float(m[1]),)
            elif m := TIMING.match(line) or SAVE.fullmatch(line):
                key = section + " / " + m[1]
                if name == "frames" and m[1].startswith("transition "):
                    key = "transition / " + m[1].removeprefix("transition ")
                if name == "frames" and m[1].startswith("search map "):
                    key = "search map / " + m[1].removeprefix("search map ")
                if name == "frames" and m[1].startswith(("voice ", "settings ", "collection ", "tasks ")):
                    phase, _, operation = m[1].partition(" ")
                    key = phase + " / " + operation
                if key in values:
                    raise ValueError(f"{path} repeats {key}")
                values[key] = tuple(map(float, m.groups()[1:]))
        if len(values) == before:
            raise ValueError(f"No measurements in {path}")
    return values


def runs(step):
    if not re.fullmatch(r"\d+\.\d+", step):
        raise ValueError("Use a step number such as 3.6")
    paths = sorted(ROOT.glob(step + "-*"))[-3:]
    if len(paths) < 3:
        raise ValueError(f"Need three runs for {step}")
    hashes = {read_log(p / "binary.sha256").strip() for p in paths}
    if len(hashes) != 1 or not re.fullmatch("[a-fA-F0-9]{64}", next(iter(hashes))):
        raise ValueError(f"Runs for {step} must use one build")
    results = [times(p) for p in paths]
    if any(r.keys() != results[0].keys() for r in results[1:]):
        raise ValueError(f"Inconsistent scenarios for {step}")
    print(" ".join(p.name for p in paths))
    return paths, {k: [r[k] for r in results] for k in results[0]}


def idle(paths, dest=None):
    rows, renders = [], []
    voice_idle, voice_active, voice_stable = [], [], []
    display_rows = []
    for path in paths:
        csv_path = path / "idle.csv"
        frames = read_log(path / "frames.log")
        counts = list(map(int, re.findall(r"extra renders in 2s = (\d+)", frames)))
        renders.extend(counts)
        display = re.findall(r"^display (\d+)% (animated|reduced) idle frames in 2s (\d+)\r?$", frames, re.MULTILINE)
        if display:
            if [(z, m) for z, m, _ in display] != [(z, m) for z in ("100","120") for m in ("animated","reduced")]:
                raise ValueError(f"Incomplete display idle samples in {path}")
            display_rows.extend((path.name, int(z), m, int(n)) for z,m,n in display)
        if csv_path.exists():
            samples = list(csv.DictReader(read_log(csv_path).splitlines()))
            if dest and (len(counts) != 3 or [r["Scene"] for r in samples] != ["0", "1", "2"]):
                raise ValueError(f"Incomplete or unordered idle scenes in {path}")
            for i, sample in enumerate(samples):
                fields = {k: v.replace(",", ".") for k, v in sample.items()}
                rows.append(dict(run=path.name, **fields, extra_renders=counts[i] if i < len(counts) else ""))
        voice_idle.extend(map(int, re.findall(r"voice idle frames in 2s (\d+)", frames)))
        voice_active.extend(map(int, re.findall(r"voice root renders for 70 changes (\d+)", frames)))
        voice_stable.extend(map(int, re.findall(r"voice root renders for 10 changes within one segment (\d+)", frames)))
    if display_rows:
        if len(display_rows) != 4 * len(paths):
            raise ValueError("Missing display idle samples")
        print(f"Display idle windows {len(display_rows)}, extra renders {sum(r[-1] for r in display_rows)}")
        if dest:
            with dest.with_name(dest.stem + "-display.csv").open("w", encoding="utf-8-sig", newline="") as out:
                writer = csv.writer(out)
                writer.writerow(("run", "zoom_percent", "motion", "extra_renders_2s"))
                writer.writerows(display_rows)
    if voice_stable:
        if len(voice_stable) != len(paths):
            raise ValueError("Incomplete steady microphone measurements")
        print(f"Voice settings root renders, 10 changes within one segment {voice_stable}")
    if voice_idle or voice_active:
        if len(voice_idle) != len(paths) or len(voice_active) != len(paths):
            raise ValueError("Incomplete microphone render measurements")
        print(f"Voice settings root renders, idle 2s {voice_idle}, 70 level changes {voice_active}")
    print(f"Idle windows {len(renders)}/9, extra renders {sum(renders)}, samples {len(rows)}/9")
    if len(rows) != 9 or len(renders) != 9:
        print("Incomplete idle data. Missing samples are unknown.")
    elif dest:
        with dest.open("w", encoding="utf-8-sig", newline="") as out:
            writer = csv.DictWriter(out, fieldnames=rows[0].keys())
            writer.writeheader()
            writer.writerows(rows)
    if rows:
        for key in ("ElapsedMs", "CpuMs", "WorkingSetMiB", "ReadBytes", "WrittenBytes"):
            values = [float(r[key].replace(",", ".")) for r in rows]
            print(key, min(values), max(values))


def export_csv(path, previous, current):
    """Keep the per-run medians. Empty fields denote unavailable comparisons."""
    with path.open("w", encoding="utf-8-sig", newline="") as out:
        writer = csv.writer(out)
        writer.writerow(["scenario", "base_ms", "run1_ms", "run2_ms", "run3_ms",
                         "median_ms", "slowest_p95_ms", "max_ms", "delta_percent"])
        for key, samples in current.items():
            runs_ms = [sample[0] for sample in samples]
            mid = median(runs_ms)
            old = median(row[0] for row in previous[key]) if key in previous else None
            delta = round(100 * (mid / old - 1), 2) if old else None
            tails = [max((s[i] for s in samples if len(s) > i and s[i] is not None),
                         default=None) for i in (1, 2)]
            writer.writerow([key, old, *runs_ms, mid, *tails, delta])


def zoom_peaks(paths, csv_path):
    """Report the displaced-map tail as complete frames, keeping phase times aligned."""
    rows = []
    for path in paths:
        frames = read_log(path / "frames.log")
        peaks = re.findall(r"^zoom peak (frame|links|prepare_nodes|paint_nodes) (.*) ms\r?$", frames, re.MULTILINE)
        budget = re.findall(r"^zoom frames over 60 Hz budget (\d+)/(\d+)\r?$", frames, re.MULTILINE)
        if not (peaks or budget):
            continue  # Older builds or VD_ZOOM_SWEEP unset.
        if len(budget) != 1 or [metric for metric, _ in peaks] not in (["frame", "links"], ["frame", "links", "prepare_nodes", "paint_nodes"]):
            raise ValueError(f"Incomplete zoom peaks in {path}")
        over, total = map(int, budget[0])
        if not 0 <= over <= total or total != 60:
            raise ValueError(f"Invalid frame count in {path}")
        for metric, line in peaks:
            timing = dict(field.split("=", 1) for field in line.split())
            phases = ("total", "prepare_links", "prepare_nodes", "paint_links", "paint_nodes", "raster", "submit")
            row = [path.name, metric, over, total, int(timing["sample"])]
            rows.append(row + [float(timing[key]) for key in phases])
    if not rows:
        return
    if sum(r[1] == "frame" for r in rows) != len(paths):
        raise ValueError("Mixed zoom measurements across runs")
    print("Displaced zoom, frames over 16.67 ms", [r[2] for r in rows if r[1] == "frame"])
    if csv_path:
        dest = csv_path.with_name(csv_path.stem + "-peaks.csv")
        with dest.open("w", encoding="utf-8-sig", newline="") as out:
            writer = csv.writer(out)
            writer.writerow(["run", "peak", "over_budget", "samples", "sample"] + [p + "_ms" for p in phases])
            writer.writerows(rows)


def report(step, base, csv_path=None):
    previous = runs(base)[1] if base else {}
    paths, current = runs(step)
    print("Milliseconds".ljust(55), "min p50   max p50   max p95   maximum  p50 vs base")
    for key, samples in current.items():
        p50, *tail = zip(*samples)
        delta = ""
        if key in previous:
            old = median(row[0] for row in previous[key])
            if old:
                delta = f"{median(p50) / old - 1:+.1%}"
        cells = [min(p50), max(p50)] + [max((v for v in x if v is not None), default=None) for x in tail]
        print(key.ljust(54), " ".join(f"{v:9.5f}" if v is not None else " " * 9 for v in cells).ljust(39), delta)
    idle(paths, csv_path.with_name(csv_path.stem.removesuffix("-general") + "-idle.csv") if csv_path else None)
    zoom_peaks(paths, csv_path)
    if csv_path:
        export_csv(csv_path, previous, current)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("step")
    parser.add_argument("--base")
    parser.add_argument("--csv", type=Path, help="Save per-run medians and tail timings in milliseconds")
    args = parser.parse_args()
    try:
        report(args.step, args.base, args.csv)
    except (ValueError, OSError) as exc:
        parser.error(str(exc))
