"""Instrument a disposable Windows build. The installed client and registry stay intact."""
import argparse
import csv
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from report import summarize

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
FIELDS = ("nodes,frame,hz,input,drawn,before_present,after_present,sent,status,"
          "observed_count,refresh,sync_refresh,sync_qpc,observed_qpc,error").split(",")


def replace(target, old, new):
    data = target.read_text(encoding="utf-8")
    if data.count(old) != 1:
        raise RuntimeError(f"instrumentation not applicable to {target.name}")
    target.write_text(data.replace(old, new), encoding="utf-8", newline="\n")


def prepare(stage):
    platform = next(line.split(": ")[1] for line in subprocess.check_output(
        ["rustc", "-vV"], text=True).splitlines() if line.startswith("host: "))
    meta = json.loads(subprocess.check_output([
        "cargo", "metadata", "--locked", "--offline", "--format-version", "1",
        "--filter-platform", platform], cwd=ROOT))
    package, = (p for p in meta["packages"] if p["name"] == "gpui_renderer_d3d11"
                and p["version"] == "0.3.0")
    src = Path(package["manifest_path"]).parent
    renderer = stage / "renderer"
    shutil.copytree(src, renderer, copy_function=shutil.copyfile)
    for name in ("Cargo.toml", "Cargo.lock", "build.rs"):
        shutil.copyfile(ROOT / name, stage / name)
    for name in ("src", "fixtures", "assets", "examples", "tools/opaque"):
        shutil.copytree(ROOT / name, stage / name, copy_function=shutil.copyfile)
    replace(stage / "Cargo.toml", '[[bin]]\nname = "videron-map"',
            '[[bin]]\nname = "videron-display-probe"')
    with (stage / "Cargo.toml").open("a", encoding="utf-8") as dst:
        dst.write('\n[dependencies.gpui_renderer_d3d11]\nversion = "=0.3.0"\n'
                  '[patch.crates-io]\ngpui_renderer_d3d11 = { path = "renderer" }\n')
    shutil.copyfile(HERE / "swap.rs", renderer / "src/display_probe.rs")
    with (renderer / "src/gpui_renderer_d3d11.rs").open("a", encoding="utf-8") as dst:
        dst.write("\npub mod display_probe;\n")
    dx = renderer / "src/directx_renderer.rs"
    replace(dx, "fn present(&mut self) -> Result<()> {",
            "fn present(&mut self) -> Result<()> {\n        let t = crate::display_probe::now();")
    replace(dx, 'result.ok().context("Presenting swap chain failed")',
            'crate::display_probe::sent(&self.resources.as_ref().unwrap().swap_chain, t, result.0);\n'
            '        result.ok().context("Presenting swap chain failed")')
    # The binary should never enter the normal profile on accidental invocation.
    replace(stage / "src/main.rs", "fn main() {",
            'fn main() {\n    assert!(std::env::args().skip(1).eq(["--measure"]));')
    replace(stage / "src/main.rs", "checks::measure(handle, cx).await;",
            "checks::display_probe(handle, cx).await;")
    with (stage / "src/checks.rs").open("a", encoding="utf-8") as dst:
        dst.write("\n" + (HERE / "scene.rs").read_text(encoding="utf-8"))
    return Path(meta["target_directory"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--show-probe", action="store_true",
                        help="Show the unprivileged synthetic map briefly without activating it")
    parser.add_argument("--runs", type=int, choices=range(1, 6), default=1)
    args = parser.parse_args()
    if sys.platform != "win32":
        parser.error("requires Windows and the native DXGI renderer")
    cache = ROOT / ".local" / "display-probe"
    cache.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=cache) as tmp:
        stage = Path(tmp)
        target = prepare(stage)
        result = subprocess.run([
            "cargo", "build", "--release", "--offline", "--bin", "videron-display-probe",
            "--target-dir", str(target)], cwd=stage, stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace")
        (cache / "build.log").write_text(result.stdout, encoding="utf-8")
        result.check_returncode()
        if not args.show_probe:
            return
        binary = target / "release" / "videron-display-probe.exe"
        print("Instrumented SHA-256", hashlib.sha256(binary.read_bytes()).hexdigest())
        traces = []
        for index in range(1, args.runs + 1):
            proc = subprocess.run([binary, "--measure"],
                                  cwd=stage, capture_output=True, timeout=40,
                                  creationflags=subprocess.CREATE_NO_WINDOW)
            (cache / f"stderr{index}.log").write_bytes(proc.stderr)
            proc.check_returncode()
            lines = [line.split(",")[1:] for line in proc.stdout.decode().splitlines()
                     if line.startswith("display,")]
            if not lines or any(len(row) != len(FIELDS) for row in lines):
                raise RuntimeError("no complete frames recorded")
            trace = cache / f"run{index}.csv"
            traces.append(trace)
            with trace.open("w", newline="", encoding="utf-8") as dst:
                csv.writer(dst).writerows([FIELDS, *lines])
            print(len(lines), "observations at", trace)
        summarize(traces, cache / "confirmed.csv")


if __name__ == "__main__":
    main()
