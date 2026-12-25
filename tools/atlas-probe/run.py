"""Probe D3D11 atlas calls for a hidden, 10,000-note Videron map on Windows.

Run 'build' first, then 'measure --runs 10' when the machine is idle.
Times measure CPU-side calls. No Present or GPU completion fence is issued.
create_ms and view_ms are subsets of allocate_ms. thread_cycles covers submit.
"""
import argparse
import csv
import hashlib
import json
import os
from pathlib import Path
import shutil
import statistics
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
CACHE = ROOT / ".local" / "pass62"
NAME = "videron-atlas-probe"
EXE = ROOT / "target" / "release" / (NAME + ".exe")
FIELDS = ("pass,frame,total_ms,raster_ms,submit_ms,lock_ms,allocate_ms,create_ms,view_ms,"
          "upload_ms,thread_cycles,uploads,dedicated,bytes").split(",")


def patch(path, before, after):
    source = path.read_text(encoding="utf-8")
    if source.count(before) != 1:
        raise RuntimeError(f"Unexpected {path.name} near {before!r}")
    path.write_text(source.replace(before, after), encoding="utf-8", newline="\n")


def prepare(stage):
    host = next(line.split(": ")[1] for line in subprocess.check_output(
        ["rustc", "-vV"], text=True).splitlines() if line.startswith("host: "))
    meta = json.loads(subprocess.check_output([
        "cargo", "metadata", "--locked", "--offline", "--format-version", "1",
        "--filter-platform", host], cwd=ROOT))
    package, = (p for p in meta["packages"] if p["name"] == "gpui_renderer_d3d11"
                and p["version"] == "0.3.0")
    for name in ("Cargo.toml", "Cargo.lock", "build.rs"):
        shutil.copyfile(ROOT / name, stage / name)
    for name in ("src", "fixtures", "assets", "examples", "tools/opaque"):
        shutil.copytree(ROOT / name, stage / name, copy_function=shutil.copyfile)
    renderer = stage / "renderer"
    shutil.copytree(Path(package["manifest_path"]).parent, renderer, copy_function=shutil.copyfile)
    patch(stage / "Cargo.toml", '[[bin]]\nname = "videron-map"', f'[[bin]]\nname = "{NAME}"')
    with (stage / "Cargo.toml").open("a", encoding="utf-8") as dst:
        dst.write('\n[dependencies.gpui_renderer_d3d11]\nversion = "=0.3.0"\n'
                  '[patch.crates-io]\ngpui_renderer_d3d11 = { path = "renderer" }\n')

    # The temporary client has one mode and cannot open the normal profile.
    src = stage / "src"
    patch(src / "main.rs", "fn main() {",
          'fn main() {\n    assert!(std::env::args().skip(1).eq(["--measure"]));')
    patch(src / "main.rs", "checks::measure(handle, cx).await;", "checks::atlas_probe(handle, cx);")
    with (src / "checks.rs").open("a", encoding="utf-8") as dst:
        dst.write("\n" + (HERE / "scene.rs").read_text(encoding="utf-8"))
    paint = "window\n            .paint_image(rect, rect, Default::default(), image.clone(), 0, false)"
    patch(src / "lines.rs", paint, f"gpui_renderer_d3d11::atlas_probe::submit(|| {paint})")

    dx = renderer / "src" / "directx_atlas.rs"
    shutil.copyfile(HERE / "atlas.rs", dx.with_name("atlas_probe.rs"))
    with dx.with_name("gpui_renderer_d3d11.rs").open("a", encoding="utf-8") as dst:
        dst.write("\npub mod atlas_probe;\n")
    # The outer allocation measurement includes both D3D object creations.
    for field, call in [
        ("locks", "self.state.lock().get_or_insert_with(key, build)"),
        ("locks", "self.state.lock().texture_bytes(texture_id)"),
        ("allocate", "self\n            .allocate(size, kind, is_image)"),
        ("create", "self.device\n                .CreateTexture2D(&texture_desc, None, Some(&mut texture))"),
        ("view", "self.device\n                .CreateShaderResourceView(&texture, None, Some(&mut view))"),
    ]:
        expr = "self.state.lock()" if field == "locks" else call
        timed = f"crate::atlas_probe::timed(|| {expr}, |s, dt| s.{field} += dt)"
        patch(dx, call, call.replace(expr, timed))
    upload = "texture.upload(&self.device_context, tile.bounds, bytes)"
    patch(dx, upload, f"""crate::atlas_probe::timed(|| {upload}, |s, dt| {{
            s.upload += dt;
            s.uploads += 1;
            s.dedicated += texture.dedicated as usize;
            s.bytes += bytes.len();
        }})""")


def build():
    with tempfile.TemporaryDirectory(dir=CACHE) as tmp:
        stage = Path(tmp)
        prepare(stage)
        subprocess.run(["cargo", "build", "--release", "--offline", "--bin", NAME,
                        "--target-dir", ROOT / "target"], cwd=stage, check=True)
    print(EXE)


def measure(runs):
    fingerprint = hashlib.sha256(EXE.read_bytes()).hexdigest()
    result = subprocess.run([EXE, "--measure"], env=dict(os.environ, VD_ATLAS_RUNS=str(runs)),
                            cwd=CACHE, capture_output=True, timeout=120,
                            creationflags=subprocess.CREATE_NO_WINDOW)
    (CACHE / "atlas-stderr.log").write_bytes(result.stderr)
    result.check_returncode()
    rows = [line.split(",")[1:] for line in result.stdout.decode().splitlines()
            if line.startswith("atlas,")]
    if len(rows) != runs * 60 or any(len(row) != len(FIELDS) or
            (int(row[0]), int(row[1])) != (i // 60 + 1, i % 60 + 1)
            for i, row in enumerate(rows)):
        raise RuntimeError("Incomplete zoom trace")
    with (CACHE / "atlas.csv").open("w", newline="", encoding="utf-8") as dst:
        csv.writer(dst).writerows([FIELDS, *rows])
    print(CACHE / "atlas.csv", len(rows), "frames", fingerprint)
    for i, name in enumerate(FIELDS[2:11], start=2):
        samples = sorted(float(row[i]) for row in rows)
        print(f"{name:15} p50 {statistics.median(samples):.6f}  "
              f"p95 {samples[len(rows) * 95 // 100 - 1]:.6f}  max {samples[-1]:.6f}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["build", "measure"])
    parser.add_argument("--runs", type=int, choices=range(1, 31), default=10)
    args = parser.parse_args()
    if sys.platform != "win32":
        parser.error("requires Windows and D3D11")
    CACHE.mkdir(parents=True, exist_ok=True)
    if args.command == "build":
        build()
    else:
        measure(args.runs)
