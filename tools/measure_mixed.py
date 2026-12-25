"""Compare Windows GPUI release builds on the same plain and decorated maps."""
import csv
import json
import os
import subprocess
import tempfile
from argparse import ArgumentParser
from pathlib import Path
from statistics import median

from desktop_fixture import library


def observe(exe, data, mixed, light, images=None):
    args = [exe.resolve(), "--desktop-bench"]
    if mixed:
        args.append("--mixed-map")
    if light:
        args.append("--light-map")
    with tempfile.TemporaryDirectory(prefix="vd-desktop-") as tmp:
        root = Path(tmp).resolve()
        env = dict(os.environ, VIDERON_BENCH_DIR=str(root), USERPROFILE=str(root), HOME=str(root),
                   HOMEDRIVE=root.drive, HOMEPATH=str(root)[len(root.drive):])
        for name in ("APPDATA", "LOCALAPPDATA", "TEMP", "WEBVIEW2_USER_DATA_FOLDER"):
            (root/name).mkdir()
            env[name] = str(root/name)
        env["TMP"] = env["TEMP"]
        (root/"library.json").write_bytes(data)
        for flag in ("run", "stop"):
            (root/(flag+".flag")).touch()
        if images:
            env["VIDERON_MIXED_IMAGES"] = "1"
        subprocess.run(args, cwd=root, env=env, check=True, timeout=100, creationflags=subprocess.CREATE_NO_WINDOW)
        if images:
            images.mkdir(parents=True, exist_ok=True)
            for view in ("overview", "detail", "archive"):
                (images/(view+".png")).write_bytes((root/(view+".png")).read_bytes())
        ready, result = [json.loads((root/(file+".json")).read_bytes()) for file in ("ready", "result")]
        if (ready["theme"], ready["mixed"], result["moved"]) != ("light" if light else "dark", mixed, 100):
            raise ValueError(ready)
        return dict(ready=ready, **result)


def row(sample):
    stages = dict(sample["stages"])
    if len(stages) != len(sample["stages"]) or set(stages) != {
        "gesture", "snapshot", "plan", "validate_layout", "validate_transfer", "apply",
        "links", "history", "navigate", "tabs", "tree", "finish_event", "frame",
    }:
        raise ValueError(sample["stages"])
    if abs(sum(stages.values())-sample["drop_ms"]) > 0.00001:
        raise ValueError("Checkpoints must partition a single drop.")
    result = dict(press=sample["press_ms"], drop=sample["drop_ms"], **stages, capture=sample["capture_ms"])
    for kind in ("zoom", "detail", "drag"):
        frames = sorted(sample[kind+"_ms"])
        if not frames:
            if kind != "detail" or sample["ready"]["mixed"]:
                raise ValueError(kind)
            continue
        if len(frames) != 60:
            raise ValueError(len(frames))
        result.update({kind+"_p50": median(frames), kind+"_p95": frames[56], kind+"_max": frames[-1],
                       kind+"_slow": sum(t > 1000/60 for t in frames)})
    return {k: round(v, 5) for k, v in result.items()}


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    parser.add_argument("logs", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--repeat", type=int, default=3)
    args = parser.parse_args()
    if args.repeat < 1:
        parser.error("--repeat must be positive")
    if args.output.exists() or args.logs.exists():
        parser.error("Choose an unused log directory and output file.")
    args.logs.mkdir(parents=True, exist_ok=False)
    builds = [("before", args.before), ("after", args.after)]
    rows = []
    config = None
    for mixed, light in [(True, False), (True, True), (False, False)]:
        scene = "mixed" if mixed else "plain"
        theme = "light" if light else "dark"
        data = json.dumps(library(mixed), separators=(",", ":")).encode()
        for i in range(args.repeat):
            for label, exe in builds[::1 if i % 2 == 0 else -1]:
                key = f"{scene}-{theme}-{i+1}-{label}"
                print(key, flush=True)
                sample = observe(exe, data, mixed, light)
                info = sample["ready"]
                current = {k: v for k,v in info.items() if k not in ("mixed", "theme")}
                if config and config != current:
                    raise ValueError(current)
                config = current
                (args.logs/(key+".json")).write_text(json.dumps(sample, indent=2), encoding="utf-8")
                metrics = row(sample)
                rows.append(dict(scene=scene, theme=theme, run=i+1, build=label, **metrics))
                print(metrics["drop"], metrics["zoom_p50"], metrics["drag_p50"], flush=True)
    with args.output.open("x", encoding="utf-8-sig", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0].keys())
        writer.writeheader()
        writer.writerows(rows)


if __name__ == "__main__":
    main()
