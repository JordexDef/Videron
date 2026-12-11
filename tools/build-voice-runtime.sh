#!/usr/bin/env bash
set -euo pipefail

binary=${1:?Pass the path to the built Videron executable}
version=1.9.2
sha256=a6abd064fcca8b85e794d205abf328c522e9451db43a3eadc178b883b7d0e9cd
working=$(mktemp -d "${TMPDIR:-/tmp}/videron-voice.XXXXXXXX")
trap 'rm -rf -- "$working"' EXIT

curl --fail --location --proto '=https' --proto-redir '=https' --retry 2 \
  --silent --show-error "https://codeload.github.com/ggml-org/whisper.cpp/tar.gz/refs/tags/v$version" \
  --output "$working/whisper.tar.gz"
printf '%s  %s\n' "$sha256" "$working/whisper.tar.gz" | shasum -a 256 -c -
tar -xzf "$working/whisper.tar.gz" -C "$working"
source="$working/whisper.cpp-$version"

build_cli() {
  local directory=$1
  shift
  cmake -S "$source" -B "$directory" \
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
    read -r -a arches <<< "$(lipo -archs "$binary")"
    slices=()
    for arch in "${arches[@]}"; do
      build_cli "$working/$arch" -DCMAKE_OSX_ARCHITECTURES="$arch" -DCMAKE_OSX_DEPLOYMENT_TARGET=11.0
      slices+=("$working/$arch/bin/whisper-cli")
    done
    if [ "${#slices[@]}" -gt 1 ]; then
      lipo -create "${slices[@]}" -output "$working/whisper-cli"
    else
      cp "${slices[0]}" "$working/whisper-cli"
    fi
    install -m755 "$working/whisper-cli" "$destination/whisper-cli"
    install -m644 "$source/LICENSE" "$contents/Resources/whisper-LICENSE.txt"
    codesign --force --sign - "$destination/whisper-cli"
    bash "$(dirname "${BASH_SOURCE[0]}")/build-touch-id-helper.sh" "$binary"
    codesign --force --sign - "$(dirname "$contents")"
    ;;
  Linux)
    destination="$(dirname "$binary")/videron-voice"
    build_cli "$working/build" -DCMAKE_EXE_LINKER_FLAGS='-static-libstdc++ -static-libgcc'
    install -d "$destination"
    install -m755 "$working/build/bin/whisper-cli" "$destination/whisper-cli"
    install -m644 "$source/LICENSE" "$destination/LICENSE"
    ;;
  *) echo 'Voice runtime packaging supports macOS and Linux.' >&2; exit 1 ;;
esac
