# Windows setup and updates

[Русский](windows-updates.ru.md)

## Choose how to run Videron

**Setup** installs for your Windows account and adds Videron to Start. Pick an installation folder and, optionally, a desktop shortcut. Uninstalling from Windows Settings leaves the library and workspaces intact. If you have been using an ordinary ZIP on this PC, close it before starting Setup. Both use the same local profile. Keep the installation folder separate from any extracted ZIP.

**ZIP** works without installation. Extract all four files and run `Videron-Map.exe`. To keep a separate library and settings beside it, create an empty file named `videron-portable.txt` beside the executable before starting it. Videron creates `Videron-Data`. The folder must be writable. This creates a separate profile and does not migrate an existing library. External folders keep their original paths. Credentials saved for this Windows account may require signing in again on another machine. Back up the entire data folder before moving it.

## Get updates

Open **Settings → General** to check manually or turn automatic checks off. At startup Videron checks for a newer Windows build on GitHub at most once per day by default. These requests contain no note contents, workspace names or sync credentials. A dot next to Settings announces an available update.

In the installed app choose **Update and restart**. Videron downloads Setup, verifies the signed release information and the file, then follows the normal save and close flow. Return to Settings to resume if you left the panel during download. ZIP users can choose **Open release**, close Videron, then replace the four program files. Keep `Videron-Data` and the marker.

A preview accepts newer signed previews and stable Rust releases. Stable clients skip previews. Version 0.1.0-preview.3 is the first Windows build with this updater. Install it manually once. The updater verifies an Ed25519 signature. Windows may display an unknown publisher warning because the executable has no Authenticode certificate.

## Links to notes

Right-click an unprotected note in the tree or list and choose **Copy note link**. Setup registers `videron://note/…` for the current Windows user when available. Open the corresponding workspace first. A link contains a note ID and can only navigate within the active, unlocked workspace. It carries no password.

## Build and publish

Use PowerShell 7 with the [Windows build prerequisites](../README.md#build-for-windows-x64). The installer script verifies and extracts Inno Setup into the local build cache. GitHub Actions also packages the installer and ZIP. The x64 job tests installation, upgrade and removal with an isolated application ID.

```powershell
./tools/build-local.ps1 -Headless -Package
./tools/windows-delivery.ps1 -Arch amd64 -TestInstall
```

For ARM64 run the ARM64 workflow or cross-build the ZIP first and run `./tools/windows-delivery.ps1 -Arch arm64` on a Windows x64 host. Test on ARM hardware before relying on the result.

The release maintainer signs the final installer on a trusted Windows machine with Python 3.11+ and the cryptography package (40+). Keep the signing identity out of CI. Verify the commit, version in Cargo.toml, build provenance and exact installer before signing. The application version and the release tag after `rust-v` must match.

```powershell
python -P tools/sign-update.py --arch amd64 --directory output/windows-amd64
cargo test --locked --release --bin videron-map updater::tests::local_signed_package -- --exact --ignored
```

Upload `Videron-Setup-amd64.exe` and `Videron-Update-amd64.json` together under `rust-v<version>` alongside the ZIP and checksums. Use the same names with `arm64` for ARM. Keep published files immutable. After publishing, verify a fresh download using `updater::tests::published_release` with the same test command. No downloaded program runs in either test.

The private key is protected by [Windows DPAPI](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata) in the signing user's `%LOCALAPPDATA%\Videron-Release\update-ed25519.dpapi`. Protect and back up that Windows account and its key material. The encrypted file alone is insufficient to move the signing identity. The repository holds only the public verification key. The `--init` option is for a new independent distribution before its first build. Replacing the public key would require an explicit migration for existing clients.
