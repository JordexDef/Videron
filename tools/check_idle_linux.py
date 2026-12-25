"""Measure a disposable, offline GPUI map on its own Xvfb display.

Run inside a fresh xvfb-run session. No desktop or note data is loaded.
The only native binary accepted is a screenshots build of the test client.
"""
import ctypes as c
import os
from pathlib import Path
import subprocess
import sys
import time


def mapped(hide=False):
    """Confirm real X11 map state without relying on GPUI's visibility hint."""
    x = c.CDLL("libX11.so.6")
    x.XOpenDisplay.restype = c.c_void_p
    d = c.c_void_p(x.XOpenDisplay(None))
    if not d:
        raise RuntimeError("Run under Xvfb")
    x.XDefaultRootWindow.restype = c.c_ulong
    root = c.c_ulong(x.XDefaultRootWindow(d))
    ids = c.POINTER(c.c_ulong)()
    n = c.c_uint()
    try:
        assert x.XQueryTree(d, root, c.byref(c.c_ulong()), c.byref(c.c_ulong()),
                            c.byref(ids), c.byref(n))
        # Read the prefix of XWindowAttributes and reserve room for its tail.
        class Attributes(c.Structure):
            _fields_ = [
                ("position", c.c_int * 2), ("width", c.c_int), ("height", c.c_int),
                ("border_depth", c.c_int * 2), ("visual", c.c_void_p),
                ("root", c.c_ulong), ("options", c.c_int * 4),
                ("planes_pixel", c.c_ulong * 2), ("save_under", c.c_int),
                ("colormap", c.c_ulong), ("installed", c.c_int),
                ("map_state", c.c_int), ("tail", c.c_char * 128),
            ]
        for i in range(n.value):
            attr = Attributes()
            if x.XGetWindowAttributes(d, c.c_ulong(ids[i]), c.byref(attr)):
                if attr.width > 600 and attr.height > 300 and attr.map_state == 2:
                    if hide:
                        # X11 can map a GPUI window even with show=false. Only
                        # change visibility on this test's private Xvfb server.
                        x.XUnmapWindow(d, c.c_ulong(ids[i]))
                        x.XSync(d, 0)
                    return True
        return False
    finally:
        if ids:
            x.XFree(ids)
        x.XCloseDisplay(d)


def sample(root):
    stat = (root / "stat").read_text().rsplit(")", 1)[1].split()
    io = dict(line.split(": ") for line in (root / "io").read_text().splitlines())
    return ((int(stat[11]) + int(stat[12])) / os.sysconf("SC_CLK_TCK"),
            int(io["read_bytes"]), int(io["write_bytes"]))


def internet_sockets(root):
    handles = set()
    for fd in (root / "fd").iterdir():
        try:
            target = os.readlink(fd)
        except FileNotFoundError:
            continue
        if target.startswith("socket:["):
            handles.add(target[8:-1])
    for name in ("tcp", "tcp6", "udp", "udp6"):
        table = root / "net" / name
        if table.exists() and any(row.split()[9] in handles for row in table.read_text().splitlines()[1:]):
            return True
    return False


def measure(binary, visible):
    env = dict(os.environ, VD_TEST_IDLE="sample")
    env.pop("VD_TEST_XCLIP", None)
    if visible:
        env["VD_TEST_XCLIP"] = "isolated"
    with subprocess.Popen([binary, "--measure"], env=env, stdout=subprocess.PIPE, text=True) as proc:
        if not visible:
            deadline = time.monotonic() + 1.8
            while not mapped(hide=True) and time.monotonic() < deadline:
                if proc.poll() is not None:
                    break
                time.sleep(.025)
        while True:
            line = proc.stdout.readline()
            if not line:
                raise RuntimeError("Missing idle marker")
            if line.startswith("idle ready "):
                break
        root = Path(f"/proc/{proc.pid}")
        was_mapped = mapped()
        start = sample(root)
        began = time.monotonic()
        network = False
        for _ in range(24):
            network |= internet_sockets(root)
            time.sleep(.5)
        cpu, read, written = (b-a for a, b in zip(start, sample(root)))
        seconds = time.monotonic() - began
        out = proc.communicate(timeout=10)[0]
        print(f"visible={was_mapped} {line.strip()} {out.strip()} elapsed={seconds:.2f}s "
              f"CPU={cpu*1000:.0f}ms read={read}B written={written}B network={network}", flush=True)
        assert not proc.returncode and "idle 14s extra renders" in out
        assert was_mapped == visible and not network


if __name__ == "__main__":
    if os.environ.get("VD_IDLE_PRIVATE_XVFB") != "1" or mapped():
        raise RuntimeError("Expected an empty private Xvfb display")
    for show in (False, True):
        measure(sys.argv[1], show)
