#!/usr/bin/env bash
# Bash 3.2, local macOS only. See docs/macos-preflight.ru.md.
set -euo pipefail
umask 077

usage() {
    cat <<'HELP'
Usage: bash tools/test-macos-desktop.sh [options]
Default: offline debug build, Mach-O checks and synthetic tests.
  --suite          Run the full Rust test suite in the isolated profile.
  --smoke          Run the hidden-window GPUI checks in a desktop session.
  --pasteboard     Test a new private AppKit pasteboard, never the general one.
  --audio-devices  Enumerate Core Audio inputs without starting capture.
  --keychain       Create, read and remove synthetic login Keychain items.
  --webkit         Run a local WKWebView fixture with a loopback listener.
  --manual         Launch a disposable encrypted library interactively.
No option downloads dependencies or uploads results. Never use real data.
HELP
}
die() { printf '%s\n' "$*" >&2; exit 1; }
suite=0 smoke=0 pasteboard=0 audio=0 keychain=0 webkit=0 manual=0
for flag in "$@"; do
    case "$flag" in
        --suite) suite=1 ;;
        --smoke) smoke=1 ;;
        --pasteboard) pasteboard=1 ;;
        --audio-devices) audio=1 ;;
        --keychain) keychain=1 ;;
        --webkit) webkit=1 ;;
        --manual) manual=1 ;;
        -h|--help) usage; exit 0 ;;
        *) usage >&2; die "Unknown option: $flag" ;;
    esac
done

[[ $(uname -s) == Darwin ]] || die 'Run on a Mac. Cross-compilation is not a native check.'
[[ $EUID != 0 ]] || die 'Use a normal macOS user account.'
if (( manual )) && [[ ! -t 0 ]]; then die '--manual requires an interactive terminal.'; fi
cd -P "$(dirname "$0")/.."
root=$PWD
for tool in cargo rustc go xcrun codesign; do
    command -v "$tool" >/dev/null || die "Missing local tool: $tool"
done
for tool in clang swiftc nm otool; do
    xcrun --sdk macosx --find "$tool" >/dev/null || die "Missing Apple tool: $tool"
done
xcrun --sdk macosx --show-sdk-path >/dev/null
case $(uname -m) in
    arm64) host=aarch64-apple-darwin ;;
    x86_64) host=x86_64-apple-darwin ;;
    *) die 'Unsupported Mac architecture.' ;;
esac
[[ $(sysctl -n sysctl.proc_translated 2>/dev/null || echo 0) != 1 ]] || die 'Use a native Terminal outside Rosetta.'

# Keep toolchain caches, never use the normal Videron profile. Disable the
# test harness overrides before launching any helpers or synthetic sessions.
while IFS= read -r name; do
    case "$name" in VIDERON_*|VD_*) unset "$name" ;; esac
done < <(compgen -v)
unset GO GOFLAGS RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER CARGO_BUILD_TARGET
export CARGO_NET_OFFLINE=true RUSTUP_NO_UPDATE_CHECK=1
export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
export GOENV=off GOWORK=off GOPROXY=off GONOPROXY=none GOVCS='*:off' GOTOOLCHAIN=local
modcache=$(go env GOMODCACHE)
[[ $modcache == /* ]] || die 'An existing local Go module cache is required.'
export GOMODCACHE="$modcache"
[[ $(rustc -vV | awk '/^host: / {print $2}') == "$host" ]] || die "Install a native Rust toolchain for $host."
go_version=$(cd tools/opaque && go env GOVERSION)
case "$go_version" in go1.26.*) floor=12 ;; *) floor=13 ;; esac
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-$floor.0}"
if [[ ! $MACOSX_DEPLOYMENT_TARGET =~ ^[0-9]+([.][0-9]+){0,2}$ ]] ||
    (( 10#${MACOSX_DEPLOYMENT_TARGET%%.*} < floor )); then
    die "Choose MACOSX_DEPLOYMENT_TARGET >= $floor.0 for $go_version."
fi

# /tmp is a symlink on macOS. Videron intentionally rejects a symlinked
# profile. All target files, working libraries and UI state are disposable.
stage=$(mktemp -d /private/tmp/videron-mac.XXXXXXXX)
cleanup() {
    if [[ $stage == /private/tmp/videron-mac.???????? && -d $stage && ! -L $stage ]]; then
        rm -rf -- "$stage"
    fi
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
account_home=$HOME
export HOME="$stage/home" TMPDIR="$stage/tmp" CARGO_TARGET_DIR="$stage/target"
export GOPATH="$stage/go" GOCACHE="$stage/go-cache"
mkdir -p "$HOME/Library/Application Support" "$TMPDIR" "$stage/run/output"

printf 'Native offline build for %s\n' "$host"
cargo build --frozen --target "$host" --bin videron-map
exe="$CARGO_TARGET_DIR/$host/debug/videron-map"
xcrun nm "$exe" > "$stage/symbols"
for symbol in videron_touch_id_available videron_touch_id_transform \
    videron_saved_keychain_store videron_saved_keychain_load videron_saved_keychain_delete \
    videron_microphone_access vd_contact_install vd_contact_remove vd_pasteboard_read; do
    grep -Eq "[[:space:]][Tt][[:space:]]+_${symbol}$" "$stage/symbols" || die "Missing native code: $symbol"
done
xcrun otool -l "$exe" > "$stage/load-commands"
grep -Eq 'sectname[[:space:]]+__info_plist' "$stage/load-commands" || die 'Missing embedded Info.plist.'
grep -Eq 'path[[:space:]]+/usr/lib/swift[[:space:]]' "$stage/load-commands" || die 'Missing Swift runtime path.'
xcrun otool -P "$exe" > "$stage/plist"
grep -Fq 'NSMicrophoneUsageDescription' "$stage/plist" || die 'Missing microphone purpose string.'

# Exact allowlist. A renamed or platform-gated test must not silently pass.
run_tests() {
    local target=$1 mode=$2
    shift 2
    local -a spec flags
    case "$target" in
        lib) spec=(--lib) ;;
        app) spec=(--bin videron-map) ;;
        *) spec=(--test "$target") ;;
    esac
    flags=(--test-threads=1 --exact --color never)
    if [[ $mode == opt-in ]]; then flags+=(--ignored --nocapture); fi
    cargo test --frozen --target "$host" "${spec[@]}" -- "${flags[@]}" "$@" | tee "$stage/result"
    grep -Fq "test result: ok. $# passed; 0 failed; 0 ignored;" "$stage/result" || die "Unexpected test count in $target."
}
run_tests lib synthetic \
    device::touch_id::tests::touch_id_cancel_and_unavailable_never_fall_back_to_saved_plaintext \
    device::native::tests::rejects_invalid_ids_and_lengths_before_calling_os \
    profile::window::tests::only_a_valid_record_from_this_instance_can_replace_window_json \
    storage::quick_draft::tests::quick_draft_survives_exit_without_a_save_and_cannot_cross_projects \
    storage::quick_draft::tests::quick_draft_sealed_by_workspace_and_note_requires_fresh_authorization \
    storage::quick_draft::tests::quick_draft_submission_receipt_prevents_duplicates_but_preserves_uncommitted_text \
    storage::quick_draft::tests::quick_draft_refuses_to_replace_an_unknown_or_corrupted_journal \
    voice::tests::permission_denial_and_device_contention_are_distinct \
    voice::tests::meter_separates_silence_from_a_dead_stream_and_retains_short_peaks \
    voice::capture::tests::one_sided_and_opposite_microphones_keep_their_level_and_flush_on_stop
run_tests app synthetic \
    display::placement::tests::left_display_moves_above_primary_and_changes_dpi_without_zoom_drift \
    display::placement::tests::absent_display_centres_the_restore_rect_on_primary_and_keeps_maximized \
    protected_title::tests::protected_titles_use_fixed_geometry_without_background_or_reduced_motion \
    pen_input::native::tests::native_stylus_ranges_include_endpoints_and_ignore_bad_driver_axes \
    pen_input::native::tests::native_touch_is_not_scaled_twice_on_hidpi \
    native_clipboard::tests::native_html_reads_unicode_without_accepting_truncation_or_overflow \
    editor_doc::clipboard::tests::selected_runs_roundtrip_across_notes_and_cut_and_paste_have_independent_undo \
    editor_doc::clipboard::tests::selected_text_never_exports_credential_rows_or_local_paths_or_unknown_metadata
run_tests protected_titles synthetic \
    protected_titles_stay_out_of_grids_tabs_previews_and_public_store \
    protected_titles_do_not_treat_locked_drawings_as_private_notes

if (( suite )); then cargo test --frozen --target "$host"; fi
if (( pasteboard )); then
    run_tests app opt-in native_clipboard::macos::tests::macos_named_pasteboard_supports_html_and_plain_without_general_clipboard
fi
if (( audio )); then run_tests lib opt-in voice::tests::enumerate_native_inputs; fi
if (( keychain )); then
    # Intel linkers can leave the test executables unsigned. The Keychain
    # bridge requires a valid code signature on the actual calling process.
    # Only sign disposable test executables, never the installed application.
    cat > "$stage/keychain-runner" <<'RUNNER'
#!/bin/bash
set -euo pipefail
# Cargo can put test executables in deps/ or a per-unit build directory.
# Match the package, exact target, name, hash and physical directory.
name=${1##*/}
hash=${name##*-}
if [[ ! $name =~ ^(videron_map|device_keys)-[0-9a-f]{16}$ ]] ||
   [[ $1 != "$VD_DEBUG_DIR/deps/$name" &&
      $1 != "$VD_DEBUG_DIR/build/videron-map/$hash/out/$name" ]] ||
   [[ ! -f $1 || -L $1 || $(cd -P "${1%/*}" && pwd) != "${1%/*}" ]]; then
    echo 'Refusing to sign an unexpected test binary.' >&2
    exit 1
fi
/usr/bin/codesign --force --sign - "$1"
/usr/bin/codesign --verify --strict "$1"
# Security.framework cannot find the user default keychain under a fake
# HOME. Only these explicitly selected tests may use the account home.
export HOME="$VD_KEYCHAIN_HOME"
if [[ ${GITHUB_ACTIONS:-} == true ]]; then
    exec bash "$VD_KEYCHAIN_FIXTURE" "$@"
fi
exec "$@"
RUNNER
    chmod 700 "$stage/keychain-runner"
    (
        export VD_KEYCHAIN_HOME="$account_home" VD_KEYCHAIN_FIXTURE="$root/tools/with-ci-keychain.sh"
        export VD_DEBUG_DIR="$CARGO_TARGET_DIR/$host/debug"
        case "$host" in
            x86_64-*) export CARGO_TARGET_X86_64_APPLE_DARWIN_RUNNER="$stage/keychain-runner" ;;
            aarch64-*) export CARGO_TARGET_AARCH64_APPLE_DARWIN_RUNNER="$stage/keychain-runner" ;;
        esac
        run_tests lib opt-in device::native::tests::native_credential_round_trip
        run_tests device_keys opt-in \
            released_workspace_and_note_reopen_and_revoke_independently \
            same_note_id_and_ciphertext_in_another_inline_space_stay_locked \
            saved_workspace_rejects_replaced_key_and_detached_history \
            deleting_a_working_copy_forgets_only_its_workspace_and_note_keys
    )
fi
if (( webkit )); then
    run_tests extensions_unix opt-in webkit_container_closes_on_parent_loss_and_rejects_network_and_file_access
fi
if (( smoke )); then (cd "$stage/run" && bash "$root/tools/check-macos-launch.sh" "$exe"); fi
echo 'Requested automated checks passed. Hardware access and manual UX are not implied.'
if (( manual )); then
    profile="$HOME/Library/Application Support/Videron-Rust"
    mkdir -p "$profile"
    cp "$root/fixtures/protected/library.json" "$profile/library.json"
    if ! codesign --verify --strict "$exe" 2>/dev/null; then
        codesign --force --sign - "$exe"
        codesign --verify --strict "$exe"
    fi
    echo 'Synthetic passwords: workspace-fixture-only and document-fixture-only.'
    echo 'Do not open real files, connect a server or download a model.'
    echo 'Before finishing, forget any keys you saved in the system Keychain.'
    while true; do
        (cd "$stage/run" && "$exe")
        read -r -p 'Relaunch the same disposable library? [y/N] ' again || break
        case "$again" in y|Y) ;; *) break ;; esac
    done
    echo 'Manual session ended. Record actual observations separately.'
fi
