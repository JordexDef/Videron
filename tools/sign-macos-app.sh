#!/usr/bin/env bash
# Final packaging step for native builds and universal bundles after lipo.
# Sign only locally built staging copies. This never changes Keychain trust.
set -euo pipefail

fail() { echo "$*" >&2; exit 1; }
[[ $(uname -s) == Darwin ]] || fail 'Run on macOS.'
bundle_id='identifier "app.videron.map"'
verify_app() {
    /usr/bin/codesign --verify --deep --strict --all-architectures "-R=$bundle_id" "$1"
}

# Check actual signing requirements across all slices, including universal builds.
# Matching bundle identifiers alone do not establish Keychain compatibility.
check_update() {
    local previous=$1 next=$2 requirement
    verify_app "$previous"
    verify_app "$next"
    requirement=$(/usr/bin/codesign -d -r- "$previous" 2>/dev/null |
        sed -nE 's/^(# )?designated => //p')
    [[ -n $requirement ]] || fail 'Cannot read the previous signing requirement.'
    /usr/bin/codesign --verify --strict --all-architectures "-R=$requirement" "$next" ||
        fail 'Signing identity changed. This update may require setting up Touch ID again.'
}

if [[ ${1:-} == --check-update ]]; then
    [[ $# == 3 ]] || fail 'Usage: --check-update previous.app next.app'
    check_update "$2" "$3"
    echo 'The new app satisfies the previous signing requirement.'
    exit 0
fi

[[ $# == 1 ]] || fail 'Pass the locally built staging copy of Videron.app.'
app=$1
[[ -d $app && ! -L $app ]] || fail 'Expected a staged application directory.'
app=$(cd -P "$app" && pwd)
[[ $app != /Applications/* && $app != "$HOME"/Applications/* ]] ||
    fail 'Sign a staging copy before installation.'
helper="$app/Contents/Helpers/whisper-cli"
[[ ! -L $app/Contents && ! -L $app/Contents/Helpers && ! -L $app/Contents/MacOS &&
   -f $helper && ! -L $helper && -x $app/Contents/MacOS/Videron &&
   ! -L $app/Contents/MacOS/Videron ]] ||
    fail 'Incomplete Videron bundle.'
[[ $(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$app/Contents/Info.plist") == app.videron.map ]] ||
    fail 'Unexpected bundle identifier.'

# Only a public certificate fingerprint is stored here. The private key stays
# in Keychain. An invalid pin or missing identity must never produce ad hoc output.
pin="$(cd -P "$(dirname "$0")/.." && pwd)/.local/macos-signing.sha1"
identity=${VD_MACOS_SIGN_IDENTITY-}
if [[ -f $pin ]]; then
    saved=$(cat "$pin")
    [[ -n $saved && ( -z $identity || $identity == "$saved" ) ]] ||
        fail 'Invalid or conflicting macOS signing fingerprint.'
    identity=$saved
elif [[ -e $pin || -L $pin || ( -n ${VD_MACOS_SIGN_IDENTITY+x} && -z $identity ) ]]; then
    fail 'Missing macOS signing fingerprint.'
fi

previous=/Applications/Videron.app
check_previous=false
# The older Go client can occupy the same path under a different bundle ID.
if [[ -d $previous && $(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' \
    "$previous/Contents/Info.plist" 2>/dev/null) == app.videron.map ]]; then
    signature=$(/usr/bin/codesign -dv "$previous" 2>&1) || fail 'Cannot inspect installed app.'
    if grep -q '^Signature=adhoc$' <<<"$signature"; then
        if [[ -n $identity ]]; then
            echo 'Switching from ad hoc signing may require one last Touch ID setup.' >&2
        fi
    else
        [[ -n $identity ]] || fail 'Missing signing identity for the installed Videron. Refusing an ad hoc downgrade.'
        check_previous=true
    fi
fi

if [[ -n $identity ]]; then
    [[ $identity =~ ^[[:xdigit:]]{40}$ ]] || fail 'Expected a 40-digit certificate fingerprint.'
    /usr/bin/codesign --force --sign "$identity" "$helper"
    /usr/bin/codesign --force --sign "$identity" "$app"
    for target in "$helper" "$app"; do
        /usr/bin/codesign --verify --strict --all-architectures \
            "-R=certificate leaf = H\"$identity\"" "$target"
    done
else
    echo 'Ad hoc test build. Touch ID enrollment may not survive code changes.' >&2
    /usr/bin/codesign --force --sign - "$app"
fi
verify_app "$app"
if [[ $check_previous == true ]]; then
    check_update "$previous" "$app"
fi
