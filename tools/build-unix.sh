#!/usr/bin/env bash
# Native builds by default. For Linux ARM64 cross builds see docs/linux-arm64.md.
set -euo pipefail
if [[ -n ${VD_WHISPER_ARCHIVE:-} && $VD_WHISPER_ARCHIVE != /* ]]; then
    export VD_WHISPER_ARCHIVE="$PWD/$VD_WHISPER_ARCHIVE"
fi
cd -P "$(dirname "$0")/.."
platform=$(uname -s)
arch=$(uname -m)
app_runner=()
if [[ -n ${VD_LINUX_ARM64_TOOLCHAIN:-} ]]; then
    [[ $platform == Linux && $VD_LINUX_ARM64_TOOLCHAIN == /* && -f $VD_LINUX_ARM64_TOOLCHAIN ]] || {
        echo 'VD_LINUX_ARM64_TOOLCHAIN must name an absolute CMake toolchain file on Linux.' >&2
        exit 2
    }
    if [[ -n ${VD_ARM64_RUNNER:-} ]]; then
        [[ $VD_ARM64_RUNNER == /* && -f $VD_ARM64_RUNNER && -x $VD_ARM64_RUNNER ]] || {
            echo 'VD_ARM64_RUNNER must name an executable wrapper by absolute path.' >&2
            exit 2
        }
        app_runner=("$VD_ARM64_RUNNER")
    fi
elif [[ -n ${VD_ARM64_RUNNER:-} ]]; then
    echo 'Set VD_LINUX_ARM64_TOOLCHAIN to run a Linux ARM64 cross build.' >&2
    exit 2
fi
case "$platform" in
    Linux)
        system=linux
        target_dir="${CARGO_TARGET_DIR:-$PWD/target}"
        if [[ -n ${VD_LINUX_ARM64_TOOLCHAIN:-} ]]; then
            arch=aarch64
            triple=aarch64-unknown-linux-gnu
            cargo build --locked --release --target "$triple" --target-dir "$target_dir" --bin videron-map
            exe="$target_dir/$triple/release/videron-map"
        else
            cargo build --locked --release --bin videron-map
            exe="$target_dir/release/videron-map"
        fi
        ;;
    Darwin)
        system=macos
        case "$arch" in
            arm64) host=aarch64-apple-darwin ;;
            x86_64) host=x86_64-apple-darwin ;;
            *) echo "Unsupported Mac architecture: $arch" >&2; exit 2 ;;
        esac
        [[ $(rustc -vV | awk '/^host: / {print $2}') == "$host" ]] || {
            echo "Use a native Rust toolchain for $host." >&2; exit 2
        }
        xcrun --sdk macosx --show-sdk-path >/dev/null
        xcrun --sdk macosx --find swiftc >/dev/null
        # Go 1.26 requires Monterey. Go 1.27 raises the floor to Ventura.
        # Use the toolchain selected for the actual c-archive module.
        go_version=$(cd tools/opaque && "${GO:-go}" env GOVERSION)
        case "$go_version" in go1.26.*) floor=12 ;; *) floor=13 ;; esac
        export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-$floor.0}"
        if [[ ! $MACOSX_DEPLOYMENT_TARGET =~ ^[0-9]+([.][0-9]+){0,2}$ ]] ||
            (( 10#${MACOSX_DEPLOYMENT_TARGET%%.*} < floor )); then
            echo "Choose MACOSX_DEPLOYMENT_TARGET >= $floor.0 for $go_version." >&2; exit 2
        fi
        # Explicit paths prevent a configured build.target/target-dir from
        # leaving an unrelated old target/release binary in the package.
        target_dir="${CARGO_TARGET_DIR:-$PWD/target}"
        cargo build --locked --release --target "$host" --target-dir "$target_dir" --bin videron-map
        exe="$target_dir/$host/release/videron-map"
        xcrun lipo "$exe" -verify_arch "$arch"
        ;;
    *) echo "Use tools/build-local.ps1 on Windows." >&2; exit 2 ;;
esac
stage=$(mktemp -d "${TMPDIR:-/tmp}/vd-release.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
destination="$PWD/output/$system-$arch"
mkdir -p "$destination"
install_font_licenses() {
    local family
    mkdir -p "$1"
    for family in inter excalifont; do
        install -m 644 "assets/$family/LICENSE.txt" "$1/$family-LICENSE.txt"
    done
}

if [[ $system == linux ]]; then
    install_font_licenses "$stage"
    install -m 755 "$exe" "$stage/Videron-Map"
    bash tools/build-voice-runtime.sh "$stage/Videron-Map"
    "${app_runner[@]}" "$stage/Videron-Map" --smoke
    tar -C "$stage" -czf "$stage/Videron-Map.tar.gz" \
        Videron-Map inter-LICENSE.txt excalifont-LICENSE.txt videron-voice/whisper-cli videron-voice/LICENSE
    mv -f "$stage/Videron-Map.tar.gz" "$destination/"
else
    app="$stage/Videron.app"
    mkdir -p "$app/Contents/MacOS"
    install_font_licenses "$app/Contents/Resources"
    install -m 644 assets/macos/Videron.icns "$app/Contents/Resources/Videron.icns"
    install -m 755 "$exe" "$app/Contents/MacOS/Videron"
    version=$(awk -F '"' '/^version = "/ { print $2; exit }' Cargo.toml)
    cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Videron</string>
  <key>CFBundleIconFile</key><string>Videron.icns</string>
  <key>CFBundleExecutable</key><string>Videron</string>
  <key>CFBundleIdentifier</key><string>app.videron.map</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSMicrophoneUsageDescription</key><string>Videron uses your microphone for dictation in quick notes.</string>
</dict>
</plist>
PLIST
    plutil -lint "$app/Contents/Info.plist"
    bash tools/build-voice-runtime.sh "$app/Contents/MacOS/Videron"
    codesign --force --sign - "$app"
    codesign --verify --deep --strict "$app"
    mkdir -p "$stage/home" "$stage/temp"
    HOME="$stage/home" TMPDIR="$stage/temp" bash tools/check-macos-launch.sh "$app/Contents/MacOS/Videron"
    ditto -c -k --keepParent "$app" "$stage/Videron.zip"
    mv -f "$stage/Videron.zip" "$destination/"
fi
echo "Build passed startup checks in $destination"
