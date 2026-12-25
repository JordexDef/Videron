<h1 align="center">
  <img src="docs/media/videron.svg" alt="Videron" width="100%">
</h1>

<p align="center"><strong>Rust · 0.1.0 Preview 1</strong><br>A native desktop client for your note map, built with Rust and GPUI.</p>

<p align="center">
  <a href="https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.1/Videron-0.1.0-preview.1-windows-amd64.zip"><img src="docs/media/windows.svg" height="48" alt="Download for Windows x64 · ZIP"></a>
</p>

<p align="center">
  <a href="https://github.com/JordexDef/Videron/releases/tag/rust-v0.1.0-preview.1">Release</a> ·
  <a href="docs/guide.md">Guide</a> ·
  <a href="https://github.com/JordexDef/Videron/tree/go">Stable builds</a> ·
  <a href="README.ru.md">Русский</a>
</p>

<p align="center">
  <a href="docs/media/map-demo.gif">
    <picture>
      <source media="(prefers-reduced-motion: reduce)" srcset="docs/media/map-demo.png">
      <img src="docs/media/map-demo.gif" alt="Zooming in, dragging a note, double-clicking to open it and checking off a task" width="100%">
    </picture>
  </a>
  <br><sub>Scroll to zoom. Drag a note to move it. Double-click to open it. &nbsp;·&nbsp; <a href="docs/media/map-demo.gif">View GIF</a></sub>
</p>

Connect notes with tags, open folders as smaller maps and zoom in to read a passage. Keep text, drawings and formulas together, then search your workspace offline.

## Try the preview

**Preview build.** Try it on a copy of your workspace. The [stable desktop app and Videron Sync server](https://github.com/JordexDef/Videron/tree/go) are on `go`.

1. Download the Windows x64 ZIP and extract the whole folder.
2. Run `Videron-Map.exe`. Keep `WebView2Loader.dll` next to it for HTML extensions.
3. Press **Ctrl+N** to create a note, **Ctrl+K** to search, or **F1** for the keyboard guide.

<a href="https://github.com/JordexDef/Videron/releases/tag/rust-v0.1.0-preview.1">Release notes and SHA-256</a>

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

The script runs the tests, starts a window smoke test and packages the client in `output/windows-amd64/Videron-Map.zip`. For core tests without the desktop use `cargo test --locked --no-default-features`.

</details>

---

<p align="center">
  <a href="docs/guide.md">Guide</a> ·
  <a href="https://github.com/JordexDef/Videron/tree/go">Go client and server</a> ·
  <a href="https://github.com/JordexDef/Videron/issues">Report an issue</a> ·
  <a href="README.ru.md">Русский</a>
</p>
