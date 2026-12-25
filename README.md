# Videron for desktop · Rust preview

[Download for Windows x64](https://github.com/JordexDef/Videron/releases/download/rust-v0.1.0-preview.1/Videron-0.1.0-preview.1-windows-amd64.zip) · [Release notes and checksum](https://github.com/JordexDef/Videron/releases/tag/rust-v0.1.0-preview.1) · [Русский](README.ru.md)

Videron is a notebook with a spatial map. Arrange notes in folders, connect ideas with links, and zoom in to read without leaving the map. A note can hold formatted text, a drawing, a table with formulas, or a checklist.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/media/map-dark.png">
  <img src="docs/media/map-light.png" alt="A sample Videron workspace with linked notes on the map" width="100%">
</picture>

[Dark theme](docs/media/map-dark.png) · [Light theme](docs/media/map-light.png)

## Try the preview

1. Download the Windows x64 ZIP and extract the whole folder.
2. Run `Videron-Map.exe`. Keep `WebView2Loader.dll` next to it for HTML extensions.
3. Press **Ctrl+N** to create a note, **Ctrl+K** to search, or **F1** for the keyboard guide.

This branch contains the native Rust client built with GPUI. Try it on a copy of your workspace before using it with your primary notes. The [stable Go client and Videron Sync server](https://github.com/JordexDef/Videron/tree/main) remain on `main`.

## Explore

- [Desktop guide](docs/guide.md) covers editing, search, encryption, sync and workspace recovery.
- [Code guide](docs/desktop-code.md) maps features to source files and tests.
- [Windows ARM64](docs/windows-arm64.md) and [Linux](docs/linux-arm64.md) have separate build instructions.

## Build for Windows x64

Use PowerShell with Rust GNU (`x86_64-pc-windows-gnu`), MinGW-w64 (GCC, G++ and windres), CMake, Ninja, and Go 1.26.11 or newer with cgo for the sync adapter.

```powershell
git clone --branch rust --single-branch https://github.com/JordexDef/Videron.git Videron-Rust
cd Videron-Rust
./tools/build-local.ps1 -Package
```

The script runs the tests, starts a window smoke test and packages the client in `output/windows-amd64/Videron-Map.zip`. For core tests without the desktop use `cargo test --locked --no-default-features`.
