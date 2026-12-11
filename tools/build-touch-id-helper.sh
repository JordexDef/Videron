#!/usr/bin/env bash
set -euo pipefail

binary=${1:?Pass the path to the built Videron executable}
script_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
working=$(mktemp -d "${TMPDIR:-/tmp}/videron-touch-id.XXXXXXXX")
trap 'rm -rf -- "$working"' EXIT

contents=$(dirname "$(dirname "$binary")")
destination="$contents/Helpers/videron-touch-id"
sdk=$(xcrun --sdk macosx --show-sdk-path)
mkdir -p "$(dirname "$destination")"
read -r -a arches <<< "$(lipo -archs "$binary")"
slices=()
for arch in "${arches[@]}"; do
  xcrun --sdk macosx swiftc -O -sdk "$sdk" -target "$arch-apple-macos11.0" \
    "$script_dir/touch-id.swift" -o "$working/$arch"
  slices+=("$working/$arch")
done
if [ "${#slices[@]}" -gt 1 ]; then
  lipo -create "${slices[@]}" -output "$working/videron-touch-id"
else
  cp "${slices[0]}" "$working/videron-touch-id"
fi
install -m755 "$working/videron-touch-id" "$destination"
codesign --force --sign - "$destination"
