# Test the Rust desktop app on macOS

[Русский](macos-preflight.ru.md)

## Try a GitHub build

1. Sign in to GitHub and open a successful [macOS run on main](https://github.com/JordexDef/Videron/actions/workflows/macos.yml?query=branch%3Amain).
2. In **Artifacts**, choose `Videron-macos-arm64` for Apple silicon or `Videron-macos-x86_64` for Intel. Check **About This Mac** if unsure.
3. Extract the download. In that directory, run `shasum -a 256 -c SHA256SUMS.txt` and extract `Videron.zip`. Keep the whole `Videron.app` together.

These test builds use ad hoc signatures. They have no Apple Developer ID or notarization. If macOS blocks a downloaded build, you can build it locally from the same commit.

## Verified in CI

[The first full run](https://github.com/JordexDef/Videron/actions/runs/51854958861) tested Apple silicon on macOS 26 and Intel on macOS 15. Both passed 1,390 standard tests and eight additional native tests, including five Keychain cases. The app opened hidden GPUI windows before packaging and after ZIP extraction. These checks cover both themes, map interactions, protected data and session changes. The executable and Whisper helper were checked for architecture and code signature.

## Build from source

Use a native Terminal session with Xcode, the Metal compiler, Rust, Python 3, CMake and Go matching [the sync module](../tools/opaque/go.mod). From the repository root run

```bash
bash tools/prepare-macos-desktop.sh
bash tools/test-macos-desktop.sh --suite --smoke
bash tools/build-unix.sh
```

Preparation downloads the dependencies for Cargo, GPUI's shader generator and Go. Tests run with Cargo frozen and Go module downloads disabled. The packaging script fetches and verifies Whisper sources separately. It writes `output/macos-$(uname -m)/Videron.zip`.

The [test script](../tools/test-macos-desktop.sh) uses a disposable home and library. Add `--pasteboard` for a private AppKit pasteboard, `--webkit` for an offline extension window and `--audio-devices` for input enumeration. Use `--keychain` only with a test macOS account. It writes and removes synthetic keys in the user's login keychain. On GitHub Actions the five tests use the disposable runner account. They leave the default keychain selection unchanged.

## Signing updates

For local builds, choose a valid code signing identity from `security find-identity -v -p codesigning`. Save only its 40-character certificate fingerprint in `.local/macos-signing.sha1` (ignored by Git) or set `VD_MACOS_SIGN_IDENTITY` to that value. Keep the private key in Keychain. With a configured fingerprint, packaging fails if signing fails. Without one, test builds use ad hoc signatures unless a certificate-signed Rust version is installed in Applications. In that case packaging stops to prevent an accidental switch back to ad hoc signing.

`build-unix.sh` calls `tools/sign-macos-app.sh` during macOS packaging. For a universal build, run `bash tools/sign-macos-app.sh /path/to/staging/Videron.app` on your own build after combining the slices and before creating the DMG. The script signs the helper and main bundle, verifies all architectures and checks compatibility with a certificate-signed installation in Applications. It does not configure trust or notarize a release.

To check the new app against the installed one without changing either, run

```bash
bash tools/sign-macos-app.sh --check-update /Applications/Videron.app /path/to/staging/Videron.app
```

This checks the previous [designated requirement](https://developer.apple.com/library/archive/technotes/tn2206/_index.html). Verify actual Touch ID access separately on a test note. Switching from ad hoc signing may require one more enrollment.

## Check on a MacBook

- Start with a test user. Create a note, quit with ⌘Q, reopen, check edits and test ⌘Z, clipboard and keyboard layouts.
- Zoom and drag on the map with the trackpad. Check text, contrast, full screen and returning from sleep in both themes.
- Try microphone access, the input meter and a short transcription. The engine is bundled. The language model is a separate download.
- Try Touch ID acceptance and cancellation on a disposable encrypted note. Check lock and unlock after sleep.

For an interactive session with synthetic encrypted data, run `bash tools/test-macos-desktop.sh --manual`. The script prints the test passwords and removes its temporary library on exit. Forget any saved test credentials before leaving the session.
