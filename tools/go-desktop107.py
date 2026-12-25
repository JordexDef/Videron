"""Build a guarded Windows desktop probe in .local from the sibling Wails working tree."""

import os
from pathlib import Path
import shutil
import subprocess
import tempfile


TOOLS = Path(__file__).resolve().parent
PROJECT = TOOLS.parent
SOURCE = PROJECT.parent / "Videron"
OUTPUT = PROJECT / ".local" / "step107"


def patch(path, before, after):
    content = path.read_text(encoding="utf-8")
    if content.count(before) != 1:
        raise ValueError(f"{path}: review instrumentation for {before!r}")
    path.write_text(content.replace(before, after), encoding="utf-8")


def main():
    if os.name != "nt":
        raise SystemExit("Windows and WebView2 required")
    OUTPUT.mkdir(parents=True, exist_ok=True)
    exe = OUTPUT / "go107.exe"
    with tempfile.TemporaryDirectory(dir=OUTPUT, prefix="wails-") as build_dir:
        app = Path(build_dir)
        for folder in ("frontend", "internal"):
            shutil.copytree(SOURCE / folder, app / folder, ignore=shutil.ignore_patterns("node_modules"))
        for file in ("go.mod", "go.sum", "main.go", "app.go"):
            shutil.copyfile(SOURCE / file, app / file)
        shutil.copyfile(TOOLS / "go-desktop107.go.in", app / "probe.go")
        patch(app / "main.go", "func main() {", "func main() {\n\tprepareProbe()")
        patch(app / "main.go", "desktop.RememberWindow(config)\n\tdesktop.EnableMicrophone()", """
    config.SingleInstanceLock = nil
    config.OnBeforeClose = nil
    config.Windows.WindowClassName = "VideronDesktopProbe107"
    config.Windows.WebviewUserDataPath = probeWebViewDir()
    config.StartHidden = true
    config.Frameless = true
    config.Width, config.Height = 1220, 840""")
        script = app / "frontend" / "app.js"
        js = (TOOLS / "go-desktop107.js").read_text(encoding="utf-8")
        patch(script, "init().catch(error=>{", js + """
init().then(desktopProbe).catch(error=>{
  window.go.main.App.BenchFailure(String(error.stack || error));""")
        subprocess.run(["go", "build", "-trimpath", "-mod=readonly",
                        "-tags", "desktop,production", "-ldflags", "-s -w -H windowsgui",
                        "-o", str(exe), "."], check=True, cwd=app,
                       env={**os.environ, "GOPROXY": "off", "GOTOOLCHAIN": "auto",
                            "GOWORK": "off"})
    print(exe)


if __name__ == "__main__":
    main()
