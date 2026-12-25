"""Exercise the Linux release archive with real Ctrl+N on a private Xvfb.

python3 tools/check_linux_launch.py output/linux-x86_64/Videron-Map.tar.gz
Requires xvfb-run, xauth, dbus-run-session, libX11 and libXtst.
For a cross-built archive use --runner /absolute/path/to/exec-wrapper. The
wrapper must exec the emulator in place to preserve the X11 client PID.
"""
import argparse
import ctypes as c
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import time

PROFILE = Path(".config/Videron-Rust")
LIBRARY = PROFILE / "library.json"


def check_package(archive, emulator=None):
    with tempfile.TemporaryDirectory(prefix="vd-linux-launch-", dir="/tmp") as name:
        root = Path(name)
        home = root / "home"
        home.mkdir(mode=0o700)
        # Extract regular files at known paths only. A missing executable bit
        # in the shipped archive must fail here, before we launch anything.
        with tarfile.open(archive, "r:gz") as package:
            for path in ("Videron-Map", "videron-voice/whisper-cli", "videron-voice/LICENSE"):
                member = package.getmember(path)
                if not member.isfile() or not member.size:
                    raise RuntimeError(f"Missing packaged file: {path}")
                if not path.endswith("LICENSE") and not member.mode & 0o100:
                    raise RuntimeError(f"Not executable in archive: {path}")
                target = root / path
                target.parent.mkdir(exist_ok=True)
                with package.extractfile(member) as src, target.open("xb") as dst:
                    shutil.copyfileobj(src, dst)
                target.chmod(member.mode & 0o755)
        script = root / "launch.py"
        shutil.copyfile(__file__, script)
        script.chmod(0o644)
        runner = []
        if os.geteuid() == 0:
            import pwd
            user = pwd.getpwnam("nobody")
            root.chmod(0o711)
            os.chown(home, user.pw_uid, user.pw_gid)
            runner = ["setpriv", f"--reuid={user.pw_uid}", f"--regid={user.pw_gid}", "--clear-groups"]
        # Never pass the caller's display, Wayland socket, bus, XDG profile,
        # keyring or Videron settings to the desktop client.
        env = dict(PATH="/usr/bin:/bin", LANG="C.UTF-8", HOME=str(home), TMPDIR=str(home),
                   XDG_RUNTIME_DIR=str(home), XDG_CONFIG_HOME=str(home / ".config"))
        if emulator is not None:
            if not emulator.is_absolute() or not emulator.is_file() or not os.access(emulator, os.X_OK):
                raise ValueError("--runner requires an absolute path to an executable")
            env["VD_CHECK_EMULATOR"] = str(emulator)
        subprocess.run([*runner, "xvfb-run", "-a", "-s", "-screen 0 1600x1000x24 -noreset",
                        "dbus-run-session", "--", "python3", "-I", script, "--session"],
                       env=env, cwd=home, stdin=subprocess.DEVNULL, check=True)


def require_private_session():
    home = Path.cwd()
    display = os.environ.get("DISPLAY", "")
    auth = Path(os.environ.get("XAUTHORITY", "/")).resolve()
    if (os.geteuid() == 0 or home != Path.home() or home.name != "home"
            or home.parent.parent != Path("/tmp") or not home.parent.name.startswith("vd-linux-launch-")
            or os.environ.get("XDG_RUNTIME_DIR") != str(home)
            or os.environ.get("XDG_CONFIG_HOME") != str(home / ".config")
            or PROFILE.exists() or auth.parent.parent != home
            or not re.fullmatch(r":[0-9]+", display) or "WAYLAND_DISPLAY" in os.environ):
        raise RuntimeError("Expected a fresh, isolated HOME and Xvfb display")
    pid = int(Path(f"/tmp/.X{display[1:]}-lock").read_text())
    args = Path(f"/proc/{pid}/cmdline").read_bytes().split(b"\0")
    if (Path(os.fsdecode(args[0])).name != "Xvfb" or args[1] != display.encode()
            or b"-auth" not in args or args[args.index(b"-auth") + 1] != bytes(auth)):
        raise RuntimeError("Display does not belong to this test's Xvfb")


class Attributes(c.Structure):
    # XWindowAttributes through map_state. Reserve space for trailing fields.
    _fields_ = [
        ("geometry", c.c_int * 6), ("visual", c.c_void_p), ("root", c.c_ulong),
        ("options", c.c_int * 4), ("planes_pixel", c.c_ulong * 2), ("save_under", c.c_int),
        ("colormap", c.c_ulong), ("installed", c.c_int), ("map_state", c.c_int),
        ("tail", c.c_char * 128),
    ]


class ClientMessage(c.Structure):
    _fields_ = [
        ("type", c.c_int), ("serial", c.c_ulong), ("send_event", c.c_int),
        ("display", c.c_void_p), ("window", c.c_ulong), ("message_type", c.c_ulong),
        ("format", c.c_int), ("data", c.c_long * 5),
    ]


class Event(c.Union):
    _fields_ = [("message", ClientMessage), ("pad", c.c_long * 24)]


class Display:
    def __init__(self):
        self.x = x = c.CDLL("libX11.so.6")
        self.test = c.CDLL("libXtst.so.6")
        x.XOpenDisplay.restype = c.c_void_p
        x.XDefaultRootWindow.restype = x.XInternAtom.restype = c.c_ulong
        x.XKeysymToKeycode.restype = c.c_ubyte
        self.d = c.c_void_p(x.XOpenDisplay(None))
        if not self.d:
            raise RuntimeError("Cannot connect to Xvfb")
        self.root = c.c_ulong(x.XDefaultRootWindow(self.d))

    def owned(self, window, pid):
        actual, fmt, count, rest = c.c_ulong(), c.c_int(), c.c_ulong(), c.c_ulong()
        data = c.POINTER(c.c_ulong)()
        try:
            # Xlib exposes format-32 property values as native longs.
            atom = c.c_ulong(self.x.XInternAtom(self.d, b"_NET_WM_PID", 0))
            status = self.x.XGetWindowProperty(
                self.d, window, atom, c.c_long(0), c.c_long(1), 0, c.c_ulong(6),  # XA_CARDINAL
                c.byref(actual), c.byref(fmt), c.byref(count), c.byref(rest), c.byref(data))
            return (status == 0 and actual.value == 6 and fmt.value == 32
                    and count.value == 1 and rest.value == 0 and data[0] == pid)
        finally:
            if data:
                self.x.XFree(data)

    def mapped(self, pid):
        ids = c.POINTER(c.c_ulong)()
        n = c.c_uint()
        try:
            if not self.x.XQueryTree(self.d, self.root, c.byref(c.c_ulong()), c.byref(c.c_ulong()),
                                     c.byref(ids), c.byref(n)):
                raise RuntimeError("Cannot list Xvfb windows")
            for i in range(n.value):
                w = c.c_ulong(ids[i])
                a = Attributes()
                if self.x.XGetWindowAttributes(self.d, w, c.byref(a)) and a.map_state == 2:
                    if not self.owned(w, pid):
                        raise RuntimeError("Unexpected mapped window on private Xvfb")
                    return w
        finally:
            if ids:
                self.x.XFree(ids)

    def new_note(self, w):
        x, d = self.x, self.d
        x.XSetInputFocus(d, w, 2, 0)
        focus = c.c_ulong()
        x.XGetInputFocus(d, c.byref(focus), c.byref(c.c_int()))
        if focus.value != w.value:
            raise RuntimeError("Client did not receive X11 focus")
        ctrl, n = 0xffe3, ord("n")  # XK_Control_L, XK_n
        for symbol, down in [(ctrl, 1), (n, 1), (n, 0), (ctrl, 0)]:
            code = x.XKeysymToKeycode(d, c.c_ulong(symbol))
            if not code or not self.test.XTestFakeKeyEvent(d, code, down, c.c_ulong(15)):
                raise RuntimeError("XTest could not deliver Ctrl+N")
        x.XSync(d, 0)

    def close(self, w):
        # Xvfb runs without a window manager. Use its normal close protocol.
        event = Event(message=ClientMessage(type=33, display=self.d, window=w, format=32))
        event.message.message_type = self.x.XInternAtom(self.d, b"WM_PROTOCOLS", 0)
        event.message.data[0] = self.x.XInternAtom(self.d, b"WM_DELETE_WINDOW", 0)
        if not self.x.XSendEvent(self.d, w, 0, c.c_long(0), c.byref(event)):
            raise RuntimeError("Could not request window close")
        self.x.XSync(self.d, 0)


def notes():
    library = json.loads(LIBRARY.read_bytes())
    if library["active"] != "personal" or library["version"] != 3:
        raise RuntimeError("Unexpected startup library")
    return library["spaces"]["personal"]["notes"]


def wait_for(client, check, phase):
    deadline = time.monotonic() + (120 if os.environ.get("VD_CHECK_EMULATOR") else 20)
    while time.monotonic() < deadline:
        if client.poll() is not None:
            raise RuntimeError(f"Client exited early ({client.returncode}) during {phase}")
        result = check()
        if result:
            return result
        time.sleep(.05)
    raise TimeoutError(phase)


def launch(display, create):
    emulator = os.environ.get("VD_CHECK_EMULATOR")
    command = packaged_command("Videron-Map")
    with subprocess.Popen(command) as client:
        try:
            window = wait_for(client, lambda: LIBRARY.is_file() and display.mapped(client.pid),
                              "waiting for the mapped client and library")
            # Startup loads the personal workspace asynchronously after publishing it.
            time.sleep(3 if emulator else .75)
            if not display.owned(window, client.pid):
                raise RuntimeError("Client no longer owns its window")
            before = notes()
            if create:
                if before:
                    raise RuntimeError("The new personal library must be empty")
                display.new_note(window)
                before = wait_for(client, notes, "waiting for a note after Ctrl+N")
            if len(before) != 1 or not before[0].get("id") or not isinstance(before[0].get("body"), list):
                raise RuntimeError("Expected exactly one personal text note")
            display.close(window)
            if client.wait(timeout=90 if emulator else 15):
                raise RuntimeError(f"Window close returned {client.returncode}")
        finally:
            if client.poll() is None:
                client.kill()
    placement = json.loads((PROFILE / "window.json").read_bytes())
    if placement["width"] <= 0 or placement["height"] <= 0:
        raise RuntimeError("Missing window placement on approved close")
    saved = notes()
    if len(saved) != 1 or saved[0].get("id") != before[0]["id"]:
        raise RuntimeError("The created note did not survive close")
    return saved[0]


def packaged_command(binary):
    emulator = os.environ.get("VD_CHECK_EMULATOR")
    executable = Path.cwd().parent / binary
    return [Path(emulator), executable] if emulator else [executable]


def run_session():
    require_private_session()
    # Check the shipped executable, including its dynamic libraries. A valid
    # ELF header alone would miss a host-only dependency in the helper.
    voice = subprocess.run([*packaged_command("videron-voice/whisper-cli"), "--help"],
                           stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                           stdin=subprocess.DEVNULL, check=True, timeout=60)
    if b"--model" not in voice.stdout:
        raise RuntimeError("The packaged Whisper helper did not list its model option")
    display = Display()
    try:
        original = launch(display, create=True)
        if launch(display, create=False) != original:
            raise RuntimeError("Saved note changed on restart")
    finally:
        display.x.XCloseDisplay(display.d)
    print("Linux release passed: whisper-cli, Xvfb, Ctrl+N, clean close and restart with one saved personal note")


if __name__ == "__main__":
    if sys.platform != "linux":
        raise SystemExit("Run this check on Linux")
    if sys.argv[1:] == ["--session"]:
        run_session()
    else:
        parser = argparse.ArgumentParser(description=__doc__)
        parser.add_argument("archive", type=Path)
        parser.add_argument("--runner", type=Path)
        args = parser.parse_args()
        check_package(args.archive, args.runner)
