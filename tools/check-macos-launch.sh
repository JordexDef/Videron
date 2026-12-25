#!/usr/bin/env bash
# Keep local smoke tests strict. Only a VM reporting zero Metal devices may
# use the non-Metal launch path in Actions. A GPUI failure always fails CI.
set -euo pipefail
binary=${1:?Pass the native Videron executable}
if [[ ${GITHUB_ACTIONS:-} != true ]]; then
    exec "$binary" --smoke
fi

metal=$(xcrun swift -e 'import Metal
print(!MTLCopyAllDevices().isEmpty || MTLCreateSystemDefaultDevice() != nil ? "available" : "none")')
case "$metal" in
    available) exec "$binary" --smoke ;;
    none) echo '::notice::No Metal device on this runner. Testing the native WebKit window only.' ;;
    *) echo "Unexpected Metal probe output: $metal" >&2; exit 1 ;;
esac
# Start the actual executable in its WebKit mode. The event comes from JS
# once AppKit has created the window and WebKit has loaded the local page.
python3 - "$binary" <<'PY'
import json
import select
import subprocess
import sys

with subprocess.Popen([sys.argv[1], "--videron-extension-host"],
                      stdin=subprocess.PIPE, stdout=subprocess.PIPE) as app:
    try:
        if not select.select([app.stdout], [], [], 45)[0]:
            raise TimeoutError("WebKit startup timed out")
        if json.loads(app.stdout.readline())["type"] != "videron:host-ready":
            raise RuntimeError("Unexpected WebKit response")
        print("Native WebKit window ready")
        app.stdin.close()
        # The host intentionally exits with 1 when the parent goes away.
        if app.wait(timeout=10) != 1:
            raise RuntimeError("Unexpected WebKit shutdown status")
    finally:
        if app.poll() is None:
            app.kill()
PY
