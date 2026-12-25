#!/usr/bin/env bash
# Online preparation. The actual desktop checks use --frozen and GOPROXY=off.
set -euo pipefail
cd -P "$(dirname "$0")/.."
[[ $(uname -s) == Darwin ]] || { echo 'Run on macOS.' >&2; exit 2; }
xcrun --sdk macosx metal --version
host=$(rustc -vV | awk '/^host:/ { print $2 }')
# GPUI generates the Metal header using a second cargo metadata invocation
# inside the Apple platform crate, without a platform filter. Populate both
# caches before taking Cargo offline. Use the exact version in Cargo.lock.
manifest=$(cargo metadata --locked --format-version 1 --filter-platform "$host" |
    python3 -c 'import json,sys
[path] = [p["manifest_path"] for p in json.load(sys.stdin)["packages"] if p["name"] == "gpui_platform_apple"]
print(path)')
cargo metadata --locked --format-version 1 --manifest-path "$manifest" >/dev/null
(cd tools/opaque && GOWORK=off go mod download)
