# Linux ARM64 builds

From an ARM64 Linux desktop, run `bash tools/build-unix.sh`. On an x86-64 Linux host the following setup also builds the ARM64 application and its Whisper helper. It keeps the native output in a separate directory.

## Before building

- Install the Rust target with `rustup target add aarch64-unknown-linux-gnu` for the same toolchain that builds the host tools.
- Provide AArch64 GNU C and C++ compilers, a matching linker, an assembler, an archiver, and a sysroot with glibc and the development libraries for ALSA, fontconfig, xkbcommon, xkbcommon-x11 and XCB. Set the target pkg-config paths to the guest libraries only. Keep the Go toolchain for the Videron Sync adapter available on the host.
- Provide a CMake toolchain file with `CMAKE_SYSTEM_NAME Linux`, `CMAKE_SYSTEM_PROCESSOR aarch64` and the target C and C++ compilers. Configure their sysroot in the toolchain or compiler wrappers.
- Use an ARM64 runner which can open a window. With QEMU user mode, provide an ARM64 dynamic loader, libc, the linked libraries and a Vulkan driver, for example Mesa lavapipe, with its ARM64 dependencies. An executable wrapper that ends in `exec qemu-aarch64 -L /path/to/guest "$@"` keeps the emulator PID. Use QEMU's `-E` for guest library paths and driver configuration so host tools retain their own libraries. The runner must be readable by the isolated test user.

## Example environment

Adjust the paths to the local toolchain. The runner is optional with working transparent emulation. The cross toolchain variable enables the cross build explicitly. If a checked, local copy of whisper.cpp 1.9.2 is available, set `VD_WHISPER_ARCHIVE` to it.

```bash
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc
export CC_aarch64_unknown_linux_gnu=aarch64-linux-gnu-gcc
export CXX_aarch64_unknown_linux_gnu=aarch64-linux-gnu-g++
export AR_aarch64_unknown_linux_gnu=aarch64-linux-gnu-ar
export PKG_CONFIG_ALLOW_CROSS_aarch64_unknown_linux_gnu=1
export PKG_CONFIG_SYSROOT_DIR_aarch64_unknown_linux_gnu=/path/to/guest
export PKG_CONFIG_LIBDIR_aarch64_unknown_linux_gnu=/path/to/guest/usr/lib/aarch64-linux-gnu/pkgconfig:/path/to/guest/usr/share/pkgconfig
export VD_LINUX_ARM64_TOOLCHAIN=/path/to/arm64.cmake
export VD_ARM64_RUNNER=/path/to/arm-runner
xvfb-run -a -s '-screen 0 1600x1000x24 -noreset' dbus-run-session -- bash tools/build-unix.sh
python3 tools/check_linux_launch.py output/linux-aarch64/Videron-Map.tar.gz --runner "$VD_ARM64_RUNNER"
```

The build verifies the architecture of both executables before packaging. The launch test opens the archive on a private X display, sends Ctrl+N, closes the app, restarts it, and compares the saved note. Emulation checks binary compatibility and startup. It does not measure native ARM64 performance or exercise real input devices.
