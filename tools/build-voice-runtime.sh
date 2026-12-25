#!/usr/bin/env bash
# Based on the Go client's tools/build-voice-runtime.sh. This only installs
# Whisper into the staging tree. build-unix.sh signs the complete macOS app.
set -euo pipefail

binary=${1:?Pass the path to the staged Videron executable}
[[ -f $binary && -x $binary ]] || { echo "Missing staged app: $binary" >&2; exit 2; }

# Cross builds use an explicit CMake toolchain. Check both outputs before
# running the helper, since a host executable would also pass --help.
require_linux_arm64() {
    local header
    header=$(LC_ALL=C readelf -h -- "$1")
    if [[ ! $header =~ Class:[[:space:]]+ELF64 ||
          ! $header =~ Data:.*little\ endian ||
          ! $header =~ Machine:[[:space:]]+AArch64 ]]; then
        echo "Expected a little-endian Linux ARM64 executable: $1" >&2
        exit 1
    fi
}

if [[ -n ${VD_LINUX_ARM64_TOOLCHAIN:-} ]]; then
    [[ $(uname -s) == Linux && $VD_LINUX_ARM64_TOOLCHAIN == /* && -f $VD_LINUX_ARM64_TOOLCHAIN ]] || {
        echo 'VD_LINUX_ARM64_TOOLCHAIN requires Linux and an absolute CMake toolchain path.' >&2
        exit 2
    }
    if [[ -n ${VD_ARM64_RUNNER:-} ]]; then
        [[ $VD_ARM64_RUNNER == /* && -f $VD_ARM64_RUNNER && -x $VD_ARM64_RUNNER ]] || {
            echo 'Use an absolute executable path for VD_ARM64_RUNNER.' >&2
            exit 2
        }
    fi
    require_linux_arm64 "$binary"
fi

version=1.9.2
sha256=a6abd064fcca8b85e794d205abf328c522e9451db43a3eadc178b883b7d0e9cd
working=$(mktemp -d "${TMPDIR:-/tmp}/videron-voice.XXXXXXXX")
trap 'rm -rf -- "$working"' EXIT

# Always verify a private copy, including when using the local source cache.
archive="$working/whisper.tar.gz"
if [[ -n ${VD_WHISPER_ARCHIVE:-} ]]; then
    [[ -f $VD_WHISPER_ARCHIVE ]] || { echo "Missing VD_WHISPER_ARCHIVE: $VD_WHISPER_ARCHIVE" >&2; exit 2; }
    cat < "$VD_WHISPER_ARCHIVE" > "$archive"
else
    curl --fail --location --proto '=https' --proto-redir '=https' --retry 2 \
        --silent --show-error "https://codeload.github.com/ggml-org/whisper.cpp/tar.gz/refs/tags/v$version" \
        --output "$archive"
fi
if command -v sha256sum >/dev/null 2>&1; then
    digest=$(sha256sum < "$archive")
else
    digest=$(shasum -a 256 < "$archive")
fi
[[ ${digest%% *} == "$sha256" ]] || { echo "SHA-256 mismatch for whisper.cpp v$version" >&2; exit 1; }
tar -xzf "$archive" -C "$working"
source_dir="$working/whisper.cpp-$version"
[[ -s $source_dir/LICENSE ]] || { echo 'Missing Whisper license' >&2; exit 1; }

build_cli() {
    local directory=$1
    shift
    cmake -S "$source_dir" -B "$directory" \
        -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF -DGGML_NATIVE=OFF \
        -DGGML_OPENMP=OFF -DGGML_METAL=OFF -DGGML_CCACHE=OFF -DWHISPER_COREML=OFF \
        -DWHISPER_BUILD_TESTS=OFF -DWHISPER_BUILD_SERVER=OFF -DWHISPER_BUILD_EXAMPLES=ON "$@"
    cmake --build "$directory" --target whisper-cli --parallel 4
}

case "$(uname -s)" in
    Darwin)
        contents=$(dirname "$(dirname "$binary")")
        destination="$contents/Helpers"
        mkdir -p "$destination" "$contents/Resources"
        architectures=$(xcrun lipo -archs "$binary")
        read -r -a arches <<< "$architectures"
        slices=()
        for arch in "${arches[@]}"; do
            build_cli "$working/$arch" -DCMAKE_OSX_ARCHITECTURES="$arch" \
                -DCMAKE_OSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-12.0}"
            slices+=("$working/$arch/bin/whisper-cli")
        done
        if [[ ${#slices[@]} -gt 1 ]]; then
            xcrun lipo -create "${slices[@]}" -output "$working/whisper-cli"
        else
            cp "${slices[0]}" "$working/whisper-cli"
        fi
        install -m 755 "$working/whisper-cli" "$destination/whisper-cli"
        install -m 644 "$source_dir/LICENSE" "$contents/Resources/whisper-LICENSE.txt"
        xcrun lipo "$destination/whisper-cli" -verify_arch "${arches[@]}"
        codesign --force --sign - "$destination/whisper-cli"
        codesign --verify --strict "$destination/whisper-cli"
        ;;
    Linux)
        destination="$(dirname "$binary")/videron-voice"
        options=(-DCMAKE_EXE_LINKER_FLAGS='-static-libstdc++ -static-libgcc')
        if [[ -n ${VD_LINUX_ARM64_TOOLCHAIN:-} ]]; then
            options+=("-DCMAKE_TOOLCHAIN_FILE=$VD_LINUX_ARM64_TOOLCHAIN" -DGGML_CPU_ARM_ARCH=armv8-a)
        fi
        build_cli "$working/build" "${options[@]}"
        if [[ -n ${VD_LINUX_ARM64_TOOLCHAIN:-} ]]; then
            require_linux_arm64 "$working/build/bin/whisper-cli"
        fi
        install -d "$destination"
        install -m 755 "$working/build/bin/whisper-cli" "$destination/whisper-cli"
        install -m 644 "$source_dir/LICENSE" "$destination/LICENSE"
        ;;
    *) echo 'Voice runtime packaging supports macOS and Linux.' >&2; exit 1 ;;
esac
if [[ -n ${VD_LINUX_ARM64_TOOLCHAIN:-} && -n ${VD_ARM64_RUNNER:-} ]]; then
    # One executable wrapper, e.g. qemu-aarch64 with a target sysroot.
    "$VD_ARM64_RUNNER" "$destination/whisper-cli" --help >/dev/null
else
    "$destination/whisper-cli" --help >/dev/null 2>&1
fi
