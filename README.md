<h1 align="center">
  <img src="docs/media/videron.svg" alt="Videron" width="100%">
</h1>

<p align="center"><strong>Rust · 0.1.0 Preview 4</strong><br>A native desktop client for your note map, built with Rust and GPUI.</p>

<p align="center">
  <a href="#downloads">Downloads</a> ·
  <a href="docs/guide.md">Guide</a> ·
  <a href="https://github.com/JordexDef/Videron/releases/latest">Stable builds</a> ·
  <a href="README.ru.md">Русский</a>
</p>

<p align="center">
  <a href="docs/media/map-demo.gif">
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/media/map-demo.png">
      <img src="docs/media/map-demo.gif" alt="Zooming in, dragging a note, double-clicking to open it and checking off a task" width="100%">
    </picture>
  </a>
  <br><sub>Pan with two fingers. Pinch or use the mouse wheel to zoom. Drag a note to move it. Double-click to open it. &nbsp;·&nbsp; <a href="docs/media/map-demo.gif">View GIF</a></sub>
</p>

Connect notes with tags, open folders as smaller maps and zoom in to read a passage. Keep text, drawings and formulas together, then search your workspace offline.

## Downloads

Choose the **desktop app** for your computer. You only need the server to host your own sync service.

| Platform | Desktop app | Videron Sync server |
|:--|:--|:--|
| macOS | [Apple silicon ZIP](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.4/Videron-0.1.0-preview.4-macOS-arm64.zip) · [Intel ZIP](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.4/Videron-0.1.0-preview.4-macOS-x86_64.zip) | [TAR.GZ](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.2/Videron-Sync-0.1.0-preview.2-macOS-universal.tar.gz) |
| Windows · x64 | [**Setup**](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.4/Videron-Setup-amd64.exe) · [ZIP](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.4/Videron-0.1.0-preview.4-windows-amd64.zip) | [EXE](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.2/Videron-Sync-0.1.0-preview.2-windows-amd64.exe) |
| Windows · ARM64 | [**Setup**](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.4/Videron-Setup-arm64.exe) · [ZIP](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.4/Videron-0.1.0-preview.4-windows-arm64.zip) | [EXE](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.2/Videron-Sync-0.1.0-preview.2-windows-arm64.exe) |
| Linux · x64 | [TAR.GZ](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.4/Videron-0.1.0-preview.4-linux-amd64.tar.gz) | [TAR.GZ](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.2/Videron-Sync-0.1.0-preview.2-linux-amd64.tar.gz) |
| Linux · ARM64 | [TAR.GZ](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.4/Videron-0.1.0-preview.4-linux-arm64.tar.gz) | [TAR.GZ](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.2/Videron-Sync-0.1.0-preview.2-linux-arm64.tar.gz) |

[Desktop · Preview 4](https://github.com/JordexDef/Videron/releases/tag/rust-v0.1.0-preview.4) · [SHA-256](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.4/SHA256SUMS.txt) · [Windows setup and updates](docs/windows-updates.md)

[Videron Sync · Preview 2](https://github.com/JordexDef/Videron/releases/tag/rust-v0.1.0-preview.2) · [SHA-256](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.2/SHA256SUMS.txt) · [Stable release](https://github.com/JordexDef/Videron/releases/latest)

**Try the preview on a copy.** Before syncing, back up the full server data directory and local workspaces, update all clients and read the [upgrade instructions](https://github.com/JordexDef/Videron/releases/tag/rust-v0.1.0-preview.2). Sync can automatically trim history to 64 versions. Earlier servers cannot open packed projects.

- **macOS** — Choose the ZIP for your Mac, extract it and drag `Videron.app` to Applications. This build is signed ad hoc and lacks Apple notarization. Gatekeeper may block the first launch. If you signed a local build with your own certificate, [check signing compatibility](docs/macos-preflight.md#signing-updates) before replacing it.
- **Windows** — Run Setup once. Use **Settings → General** to check for signed updates or turn automatic checks off. For a portable profile, extract the ZIP and create an empty `videron-portable.txt` next to `Videron-Map.exe` before launch. Windows may show an unknown publisher warning. ARM64 is cross-compiled, has no dictation and still needs a hardware test.
- **Linux** — Extract the archive and run `./Videron-Map` from the extracted folder. Keep the `videron-voice` folder next to the executable.

<details>
<summary><strong>Map routes and canvas notes</strong></summary>

<p align="center">
  <a href="docs/media/route.png"><img src="docs/media/route.png" width="49%" alt="Map route and a reading card"></a>
  <a href="docs/media/canvas.png"><img src="docs/media/canvas.png" width="49%" alt="A canvas note with shapes and a table"></a>
  <br><sub>Follow a route on the map in light mode, or sketch beside a table on a dark canvas.</sub>
</p>

</details>

<details>
<summary><strong>See the full map in both themes</strong></summary>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/media/map-dark.png">
  <img src="docs/media/map-light.png" alt="A sample Videron workspace with linked notes on the map" width="100%">
</picture>

[Dark theme](docs/media/map-dark.png) · [Light theme](docs/media/map-light.png)

</details>

## Explore

- [Desktop guide](docs/guide.md) covers editing, search, encryption, sync and workspace recovery.
- [Code guide](docs/desktop-code.md) maps features to source files and tests.
- [Windows ARM64](docs/windows-arm64.md), [Linux](docs/linux-arm64.md) and [macOS](docs/macos-preflight.md) have separate build instructions.

## Development builds

Rust desktop development happens on `main`. [GitHub Actions](https://github.com/JordexDef/Videron/actions?query=branch%3Amain) runs tests and packages Windows x64, Linux x64 and macOS builds after code changes. Sign in to GitHub and open a successful run to download the package and its SHA-256 checksum under **Artifacts**. These builds are for testing.

[Windows and Linux ARM64 builds](https://github.com/JordexDef/Videron/actions/workflows/arm64.yml) run on demand in GitHub Actions.

**[Mac builds](https://github.com/JordexDef/Videron/actions/workflows/macos.yml?query=branch%3Amain)** · Choose `arm64` for Apple silicon or `x86_64` for Intel. Extract the download and open the enclosed `Videron.zip`. Test builds are signed ad hoc without Developer ID or notarization.

For optional compatibility tests, clone the `go` branch into a sibling folder named `Videron` next to `Videron-Rust`. The desktop build works with this checkout alone.

## Build for Windows x64

<details>
<summary><strong>Requirements, build and test commands</strong></summary>

Use PowerShell with Rust GNU (`x86_64-pc-windows-gnu`), MinGW-w64 (GCC, G++ and windres), CMake, Ninja, and Go 1.26.11 or newer with cgo for the sync adapter.

```powershell
git clone --branch main --single-branch https://github.com/JordexDef/Videron.git Videron-Rust
cd Videron-Rust
./tools/build-local.ps1 -Package
```

The script runs the tests, starts a window smoke test and packages the client in `output/windows-amd64/Videron-Map.zip`. For core tests without the desktop use `cargo test --locked --no-default-features`. For Setup, run `./tools/windows-delivery.ps1 -Arch amd64 -TestInstall` after packaging. See [the Windows release guide](docs/windows-updates.md).

</details>

---

<p align="center">
  <a href="docs/guide.md">Guide</a> ·
  <a href="https://github.com/JordexDef/Videron/tree/go">Go client and server</a> ·
  <a href="https://github.com/JordexDef/Videron/issues">Report an issue</a> ·
  <a href="README.ru.md">Русский</a>
</p>
