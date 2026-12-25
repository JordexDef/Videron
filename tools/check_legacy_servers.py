"""Exercise real archived Go servers with the current Rust client on loopback."""
import argparse
import hashlib
import os
from pathlib import Path
import secrets
import socket
import subprocess
import tempfile
import time
import zipfile

ROOT = Path(__file__).resolve().parents[1]
ARCHIVES = {
    45: "3007f101b7457b2dce05e27a2d66dfc93afcaa8e22557025a45d5e1943854029",
    46: "ffe55ab0f43ee213cb5e5670ff6af128c204dbd02512498edf60ad82efe73076",
    47: "e93e92bf15adf28c85a11aac14d6adf686ff2a5730618f11ff3ddba9f701b5dd",
}
HIDDEN = getattr(subprocess, "CREATE_NO_WINDOW", 0)


def build(directory, version, archives):
    archive = archives / f"Videron-0.{version}-source.zip"
    if hashlib.sha256(archive.read_bytes()).hexdigest() != ARCHIVES[version]:
        raise ValueError(f"Unrecognized source archive {archive}")
    with zipfile.ZipFile(archive) as source:
        for entry in source.infolist():
            if entry.filename.startswith(f"Videron-0.{version}/"):
                source.extract(entry, directory)
    exe = directory / f"sync-{version}.exe"
    subprocess.run(["go", "build", "-mod=readonly", "-o", str(exe), "./cmd/videron-sync"],
                   cwd=directory / f"Videron-0.{version}", check=True, creationflags=HIDDEN,
                   env={**os.environ, "GOWORK": "off", "GOPROXY": "off"})
    return exe


def check(directory, version, exe, client, password):
    state = directory / "state"
    args = [str(exe), "-data", str(state)]
    env = {k: v for k, v in os.environ.items() if not k.startswith("VIDERON_")}
    if version == 45:
        subprocess.run(args + ["-set-password"], input=password.encode(), env=env,
                       cwd=directory, check=True, creationflags=HIDDEN)
    with socket.socket() as reserve:
        reserve.bind(("127.0.0.1", 0))
        endpoint = "127.0.0.1:" + str(reserve.getsockname()[1])
    log = directory / f"server-{version}.log"
    with log.open("wb") as stream:
        process = subprocess.Popen(args + ["-listen", endpoint], cwd=directory, env=env,
                                   stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                   stderr=stream, creationflags=HIDDEN)
        try:
            until = time.monotonic() + 15
            while f"listening on {endpoint}" not in log.read_text(errors="replace"):
                if process.poll() is not None or time.monotonic() > until:
                    raise RuntimeError(log.read_text(errors="replace"))
                time.sleep(0.05)
            print(f"Testing Videron Sync 0.{version}", flush=True)
            env.update(VD_LEGACY_VERSION=str(version), VD_LEGACY_URL="https://" + endpoint,
                       VD_LEGACY_PASSWORD=password)
            checked = subprocess.run(
                [str(client), "--ignored", "--exact", "legacy_project_upgrade"],
                cwd=ROOT, env=env, timeout=100, capture_output=True, creationflags=HIDDEN,
            )
            if checked.returncode or b"1 passed" not in checked.stdout:
                raise RuntimeError((checked.stdout + checked.stderr).decode(errors="replace"))
            print("  legacy_project_upgrade passed", flush=True)
        finally:
            if process.poll() is None:
                process.terminate()
            process.wait(timeout=10)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archives", type=Path, default=ROOT.parent / "Videron/output/source-archives")
    parser.add_argument("--client", type=Path, required=True, help="server_legacy test executable")
    options = parser.parse_args()
    base = ROOT / ".local"
    base.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=base, prefix="legacy-check-") as work:
        secret = secrets.token_hex(24)
        for release in ARCHIVES:
            binary = build(Path(work), release, options.archives)
            check(Path(work), release, binary, options.client.resolve(), secret)
