#!/usr/bin/env bash
# Run only against an isolated X display, clipboard, session bus and login keyring.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $(uname -s) = Linux ]] || { echo "Requires Linux" >&2; exit 2; }
for tool in xvfb-run setxkbmap xclip dbus-run-session gnome-keyring-daemon python3 cargo; do
    command -v "$tool" >/dev/null || { echo "Missing $tool" >&2; exit 2; }
done
d=$(mktemp -d /tmp/videron-ui.XXXXXXXXXX)
trap 'rm -rf -- "$d"' EXIT
runner=()
if [[ $EUID = 0 ]]; then
    # In a disposable root-owned WSL build, WebKit must still run unprivileged.
    runner=(setpriv --reuid=nobody --regid="$(id -g nobody)" --clear-groups)
fi
cargo test --release --config profile.release.package.videron-map.opt-level=1 \
    --locked --features screenshots --no-run --message-format=json-render-diagnostics \
    --test library_restart --test extensions_unix --test device_keys >"$d/binaries.jsonl"
python3 - "$d" <<'PY'
import json, pathlib, shutil, sys
d = pathlib.Path(sys.argv[1])
bins = {"videron-map", "library_restart", "extensions_unix", "device_keys"}
for line in (d/"binaries.jsonl").read_text().splitlines():
    record = json.loads(line)
    name = record.get("target", {}).get("name")
    if name in bins and record.get("executable"):
        shutil.copy(record["executable"], d/name)
        bins.remove(name)
if bins:
    raise SystemExit(f"missing test executables: {bins}")
PY
chmod 711 "$d"
mkdir -m 700 "$d/sandbox"
cp -R fixtures tools/check_idle_linux.py "$d/sandbox/"
if [[ $EUID = 0 ]]; then
    chown -R nobody "$d/sandbox"
fi
cd "$d/sandbox"
"${runner[@]}" env -i HOME="$PWD" XDG_RUNTIME_DIR="$PWD" PATH=/usr/bin:/bin LANG=C.UTF-8 \
    VD_TEST_WEBKIT_BIN="$d/videron-map" VD_TEST_XCLIP=isolated \
    xvfb-run -a -s '-screen 0 1600x1000x24 -noreset' dbus-run-session -- bash -euo pipefail <<'TEST'
mkdir -p output
VD_IDLE_PRIVATE_XVFB=1 timeout 80 python3 -u check_idle_linux.py ../videron-map
printf '%s' disposable-test-key | gnome-keyring-daemon --unlock --components=secrets >daemon.log
timeout 95 ../device_keys --ignored --nocapture --test-threads=1
../extensions_unix --ignored --nocapture --test-threads=1
for name in extension_webkit_access_undo_and_session_lock clipboard_html_in_existing_note_in_both_themes; do
    if [[ $name == clipboard_html_* ]]; then
        setxkbmap -layout us -variant intl
        export VD_TEST_XKB=us-intl
    fi
    ../library_restart --ignored --exact "$name" --nocapture --test-threads=1
done
setxkbmap -layout us -variant ""
unset VD_TEST_XKB
../library_restart --nocapture --test-threads=1 focus_mode_preserves_editor_context_ search_occurrences_in_both_themes \
    undo_session_isolates_workspace_and_note_ids_ mcp_windows ai_windows editor_autosave_and_restart_ \
    keyboard_windows_shortcuts_ project_view_survives_ free_layout_drag_ canvas_find_replace_ \
    map_box_selection_ map_file_drop_keeps_ folder_keys_in_both_themes editor_links_ editor_code_feedback_and_word_count_ relocation_inline_workspace_ startup_retry_ startup_resume_ canvas_media_ canvas_parity_ inline_sketch_ inline_drawing_edits_ editor_text_controls delayed_file_inserts_ forget_workspace_ map_routes_visit_ arrange_legacy_folder_once_undo_and_reopen_in_both_themes sheet_gestures_across_rotated_tables_in_both_themes grid_form_ sheet_formula_catalog_ sealed_conflict shared_details_ shared_deferred_ credentials_ui_filter_ credential_protection_lock_ map_picker_moves_ tree_drag_hover_ map_search_in_both_themes map_search_tracks_edits_ search_grid_creation_in_both_themes sheet_cut_preserves_ sheet_transfer_totals_ sheet_mixed_direct_ bulk_delete_locked_note_ editor_find_ editor_block_menu_ shared_folder_auto_merge_ \
    speech_capture_and_setup_ undo_session_survives_in_place_ quick_editor_history_ sheet_follow_cursor_ pen_touch_and_pinch_
TEST
