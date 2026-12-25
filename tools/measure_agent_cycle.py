"""Measure note-agent interaction on disposable data, after the release build."""
import argparse
import csv
import io
import os
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "output"
TARGET = ROOT / os.environ.get("CARGO_TARGET_DIR", "target") / "release" / "examples"
EXE = ".exe" if os.name == "nt" else ""
CARGO = ["cargo", "test", "--release", "--locked", "--offline", "--bin", "videron-map"]
EXAMPLES = {"acp": "measure_acp", "mcp": "measure_agent_tasks"}


def invoke(args):
    opts = {"creationflags": subprocess.CREATE_NO_WINDOW} if os.name == "nt" else {}
    p = subprocess.run(args, cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                       timeout=600, encoding="utf-8", errors="replace", **opts)
    if p.returncode:
        raise RuntimeError(f"{args[0]} failed\n{p.stdout}\n{p.stderr}")
    return p.stdout, p.stderr


def measure(step):
    invoke(["cargo", "build", "--release", "--locked", "--offline",
            *[s for name in EXAMPLES.values() for s in ("--example", name)]])
    invoke(CARGO + ["--no-run"])
    results = {name: [] for name in [*EXAMPLES, "map-tasks", "panel"]}
    for run in range(1, 4):
        for key, name in EXAMPLES.items():
            output, _ = invoke([TARGET / (name + EXE)])
            records = list(csv.DictReader(io.StringIO(output)))
            if not records or not all("operation" in row and row["samples"] == "21" for row in records):
                raise ValueError(f"Incomplete output from {name}")
            results[key].extend({"run": run, **row} for row in records)
        output, timings = invoke(CARGO + ["--", "measure_map_task_projection", "measure_idea_panel",
                                         "--ignored", "--nocapture", "--test-threads=1"])
        if "2 passed" not in output:
            raise ValueError(f"Expected two timing tests\n{output}")
        for key, header, prefix, count in [
            ("map-tasks", "notes,ideas,children,operation", "10000,", 18),
            ("panel", "kind,children,operation", "panel,", 4),
        ]:
            rows = [line for line in timings.splitlines() if line.startswith(prefix)]
            if len(rows) != count:
                raise ValueError(f"Incomplete {key} timing series\n{timings}")
            fields = (header + ",batch,samples,median_ms,p95_ms,max_ms").split(",")
            results[key].extend({"run": run, **row} for row in csv.DictReader(rows, fieldnames=fields))
        print(f"Agent benchmarks completed {run}/3", flush=True)

    OUT.mkdir(exist_ok=True)
    for key, data in results.items():
        dest = OUT / f"performance-{step}-{key}.csv"
        with dest.open("w", encoding="utf-8-sig", newline="") as stream:
            writer = csv.DictWriter(stream, fieldnames=list(data[0]))
            writer.writeheader()
            writer.writerows(data)
        print(dest)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--step", default="9.6")
    args = parser.parse_args()
    if not all(s.isdigit() for s in args.step.split(".")):
        parser.error("Use a numeric step such as 9.6.")
    measure(args.step)
