# Windows ARM64 builds

Build the Windows GNU client from a Windows development host. Install the Rust target with `rustup target add aarch64-pc-windows-gnullvm`. Provide LLVM-MinGW UCRT, Ninja, CMake, Go and the normal Windows host tools. Keep the host GCC linker available for x64 helpers if the host Rust toolchain is GNU.

```powershell
./tools/build-windows-arm64.ps1 -LlvmMingw C:\tools\llvm-mingw
```

The optional `-Sysroot` directory must contain `lib\rustlib\aarch64-pc-windows-gnullvm\lib` from the exact same Rust toolchain. Use `-Offline` only with populated Cargo and Go caches. The script scopes the ARM64 compiler and resource tools to the build. Override `VD_CGO_CC` and `VD_CGO_AR` only when the sync adapter requires a different cross compiler or archiver.

The desktop build embeds [Videron’s icon](../assets/windows/videron.ico) in the executable. GPUI uses icon group 1 when registering the native window. With PowerShell 7.4 or newer on a matching Windows host, run the following check on the extracted client. It opens a temporary profile, compares both the small and large window icons with the source, then closes the test client.

```powershell
./tools/check-window-icon.ps1 -Exe ./output/Videron-Map.exe
```

The [packager](../tools/package-windows.ps1) checks the architecture of both the GUI program and its WebView2 extension loader. Extract the entire `output/windows-arm64/Videron-Map.zip` before starting the application. For the native x64 GNU package run `./tools/build-local.ps1 -Package`.

The ARM64 archive was cross-compiled and checked at the PE level. It still needs a Windows ARM64 device for a launch test. Dictation has no Windows ARM64 runtime. The [Linux ARM64 checks](linux-arm64.md) run in a separate environment.

Run `python tools/test_delivery.py` for packaging tests. For a full local ten-file release directory use `python tools/check_delivery.py --directory DIR --version X.Y.Z --windows-zip`. This requires both GNU client ZIPs, named `Videron-X.Y.Z-windows-amd64.zip` and `Videron-X.Y.Z-windows-arm64.zip`. Omit the flag for the original standalone Windows EXE layout. The check creates or verifies SHA256SUMS.txt and never publishes files.
