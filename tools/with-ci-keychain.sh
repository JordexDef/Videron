#!/usr/bin/env bash
# Only run in an ephemeral GitHub-hosted macOS VM. The native adapter
# deliberately accepts only a file-based login keychain.
set -euo pipefail
[[ ${GITHUB_ACTIONS:-} == true && ${RUNNER_ENVIRONMENT:-} == github-hosted && $(uname) == Darwin ]] || exit 2
dir=$(mktemp -d "$RUNNER_TEMP/videron-keys.XXXXXXXX")
keychain="$dir/login.keychain-db"
original=$(security default-keychain -d user | cut -d '"' -f 2)
cleanup() {
    if [[ -n $original ]]; then security default-keychain -d user -s "$original"; fi
    security delete-keychain "$keychain"
}
pass=$(openssl rand -hex 32)
security create-keychain -p "$pass" "$keychain"
trap cleanup EXIT
security unlock-keychain -p "$pass" "$keychain"
unset pass
security default-keychain -d user -s "$keychain"
[[ $(security default-keychain -d user | cut -d '"' -f 2) == "$keychain" ]] || exit 1
"$@"
