"""Verify swap-chain identity, DXGI refresh counters and QPC order before reporting a frame."""
import csv
import math
import statistics
import sys
from pathlib import Path


def check(row, previous):
    if row["error"] or row["status"]:
        return "present-or-statistics-error"
    if not row["sent"] or row["sent"] != row["observed_count"]:
        return "missing-or-replaced"
    if not row["refresh"] or row["refresh"] != row["sync_refresh"]:
        return "different-sync-refresh"
    if previous and (row["sent"] <= previous["sent"] or row["refresh"] <= previous["refresh"]):
        return "repeated-frame"
    if not (row["hz"] > 0 and 0 < row["input"] <= row["drawn"] <= row["before_present"]
            <= row["after_present"] <= row["observed_qpc"]):
        return "invalid-cpu-time"
    if not row["before_present"] <= row["sync_qpc"] <= row["observed_qpc"]:
        return "unrelated-refresh"
    return "warmup" if row["frame"] < 4 else "confirmed"


def summarize(paths, dest):
    results = []
    for run, path in enumerate(paths, 1):
        previous = None
        with path.open(encoding="utf-8", newline="") as src:
            records = [{k: int(v) for k, v in row.items()} for row in csv.DictReader(src)]
        if [(r["nodes"], r["frame"]) for r in records] != [
                (n, i) for n in (27, 10000) for i in range(34)]:
            raise ValueError(f"{path}: incomplete sample, no presentation timing claimed")
        for r in records:
            reason = check(r, previous)
            row = dict(run=run, **r, verdict=reason)
            for phase in ("drawn", "before_present", "after_present", "sync_qpc"):
                row[phase + "_ms"] = (round(1000 * (r[phase] - r["input"]) / r["hz"], 5)
                                     if reason == "confirmed" else "")
            results.append(row)
            if reason in ("confirmed", "warmup"):
                previous = r
    with dest.open("w", encoding="utf-8", newline="") as out:
        writer = csv.DictWriter(out, fieldnames=results[0])
        writer.writeheader()
        writer.writerows(results)
    for count in (27, 10000):
        eligible = [r for r in results if r["nodes"] == count and r["frame"] >= 4]
        confirmed = [r for r in eligible if r["verdict"] == "confirmed"]
        print(f"{count} notes, {len(confirmed)}/{len(eligible)} confirmed")
        if not confirmed:
            raise ValueError("No matching display refresh for this scene")
        for field in ("drawn_ms", "before_present_ms", "after_present_ms", "sync_qpc_ms"):
            series = sorted(r[field] for r in confirmed)
            p95 = series[math.ceil(0.95 * len(series)) - 1]
            print(f"{field} median {statistics.median(series):.3f}, p95 {p95:.3f}, max {series[-1]:.3f}")


if __name__ == "__main__":
    if len(sys.argv) < 3:
        raise SystemExit("report.py DESTINATION.csv RUN1.csv [RUN2.csv ...]")
    summarize([Path(p) for p in sys.argv[2:]], Path(sys.argv[1]))
