"""Verify local Videron downloads without executing or extracting any program.

Check a pair with --platform windows|linux --arch amd64|arm64 --client FILE --server FILE.
Use --windows-zip with --directory for GNU builds containing WebView2Loader.dll.
Check all ten downloads with --directory DIR --version X.Y.Z or X.Y.Z-preview.N.
This creates or verifies SHA256SUMS.txt. Check macOS binaries and signatures natively.
"""
import argparse
import gzip
import hashlib
import os
from pathlib import Path
import re
import stat
import struct
import tarfile
import tempfile
import zipfile
import zlib


SUMS = "SHA256SUMS.txt"
PE_MACHINE = {"amd64": 0x8664, "arm64": 0xaa64}
ELF_MACHINE = {"amd64": 62, "arm64": 183}
WHISPER = "videron-voice/whisper-cli"
LICENSES = {"inter-LICENSE.txt", "excalifont-LICENSE.txt", "videron-voice/LICENSE"}


def regular(path):
    info = path.lstat()
    if not stat.S_ISREG(info.st_mode) or not info.st_size:
        raise ValueError(f"{path} must be a nonempty regular file, without symlinks")


def check_pe(path, arch, *, client):
    with path.open("rb") as stream:
        check_pe_stream(stream, path, arch, client=client)


def check_pe_stream(stream, path, arch, *, client, dll=False):
    # The PE32+ optional header starts after the signature and COFF header.
    # Read through its two-byte Subsystem field at offset 68.
    subsystem = 24 + 68
    dos = stream.read(64)
    if len(dos) != 64 or dos[:2] != b"MZ":
        raise ValueError(f"{path} has no DOS header")
    offset = struct.unpack_from("<I", dos, 60)[0]
    stream.seek(offset)
    header = stream.read(subsystem + 2)
    if offset < 64 or len(header) != subsystem + 2 or header[:4] != b"PE\0\0":
        raise ValueError(f"{path} has no PE header")
    machine, sections, optional, flags, magic = struct.unpack_from("<HH12xHHH", header, 4)
    # Both images must be PE32+. Only the loader may have the DLL flag.
    if (machine != PE_MACHINE[arch] or not sections or optional < 70
            or flags & 0x2002 != (0x2002 if dll else 2) or magic != 0x20b):
        raise ValueError(f"{path} is not a {arch} PE executable")
    if dll:
        return
    # Videron-Map is a Windows GUI application. Videron Sync is a console app.
    if struct.unpack_from("<H", header, subsystem)[0] != (2 if client else 3):
        role = "GUI client" if client else "console server"
        raise ValueError(f"{path} does not have the Windows subsystem for the {role}")


def check_windows_bundle(path, arch):
    required = {"Videron-Map.exe", "WebView2Loader.dll", "inter-LICENSE.txt", "excalifont-LICENSE.txt"}
    with zipfile.ZipFile(path) as archive:
        if len(archive.infolist()) != len(required) or set(archive.namelist()) != required:
            raise ValueError(f"{path} has an unexpected Windows package layout")
        for entry in archive.infolist():
            kind = stat.S_IFMT(entry.external_attr >> 16)
            if (kind not in (0, stat.S_IFREG) or entry.flag_bits & 1
                    or not 0 < entry.file_size <= 512 * 1024 * 1024):
                raise ValueError(f"Invalid Windows package member {entry.filename}")
            with archive.open(entry) as stream:
                if entry.filename.endswith((".dll", ".exe")):
                    check_pe_stream(stream, entry.filename, arch, client=True,
                                    dll=entry.filename.endswith(".dll"))
                # Reading through the last chunk also checks the member CRC.
                while stream.read(1024 * 1024):
                    pass


def check_linux(path, arch, client, *, release=False):
    binaries = {"Videron-Map", WHISPER} if client else {"videron-sync"}
    required = binaries | LICENSES if client else binaries
    optional = set() if client else {"install.sh", "server-setup.md", "server-setup.ru.md"}
    if release:
        required = required | optional
    seen = set()
    # Read in archive order so duplicate members and links cannot hide behind
    # a lookup of the final member with the same name.
    with gzip.open(path, "rb") as stream, tarfile.open(fileobj=stream, mode="r|") as archive:
        for item in archive:
            name = item.name.removeprefix("./")
            if item.isdir() and (name == "." or client and name == "videron-voice"):
                continue
            if (name in seen or name not in required | optional
                    or not item.isfile() or item.size <= 0):
                raise ValueError(f"{path} has an unexpected, linked, duplicate or empty member {name}")
            seen.add(name)
            if release and name == "install.sh" and not item.mode & 0o100:
                raise ValueError(f"{path} installer is not executable")
            if name in binaries:
                with archive.extractfile(item) as binary:
                    elf = binary.read(64)
                # Both fixed-address and position-independent ELF64 executables.
                if (not item.mode & 0o100 or len(elf) != 64 or elf[:7] != b"\x7fELF\x02\x01\x01"
                        or struct.unpack_from("<H", elf, 16)[0] not in (2, 3)
                        or struct.unpack_from("<H", elf, 18)[0] != ELF_MACHINE[arch]):
                    raise ValueError(f"{path} member {name} is not an executable {arch} ELF")
        # Consume any remaining padding so gzip checks its trailer.
        while stream.read(1024 * 1024):
            pass
    if required - seen:
        raise ValueError(f"{path} is missing {sorted(required - seen)}")


def check_pair(platform, arch, client, server, *, release=False):
    regular(client)
    regular(server)
    if client.samefile(server):
        raise ValueError("Client and server must be separate files")
    if platform == "windows":
        if client.suffix.lower() == ".zip":
            check_windows_bundle(client, arch)
        else:
            check_pe(client, arch, client=True)
        check_pe(server, arch, client=False)
    else:
        check_linux(client, arch, client=True)
        check_linux(server, arch, client=False, release=release)


def pairs(version, *, windows_zip=False):
    for arch in PE_MACHINE:
        suffix = "" if arch == "amd64" else "-windows-arm64"
        windows_client = (f"Videron-{version}-windows-{arch}.zip" if windows_zip
                          else f"Videron-{version}{suffix}.exe")
        yield ("windows", arch, windows_client,
               f"Videron-Sync-{version}-windows-{arch}.exe")
        yield ("linux", arch, f"Videron-{version}-linux-{arch}.tar.gz",
               f"Videron-Sync-{version}-linux-{arch}.tar.gz")


def inventory(directory, expected):
    if not stat.S_ISDIR(directory.lstat().st_mode):
        raise ValueError(f"{directory} must be a directory without symlinks")
    actual = {file.name for file in directory.iterdir()}
    extra = actual - expected - {SUMS}
    missing = expected - actual
    if extra or missing:
        raise ValueError(f"Missing files {sorted(missing)}, unexpected files {sorted(extra)}")
    for name in actual:
        regular(directory / name)
    return SUMS in actual


def checksums(directory, expected):
    lines = []
    for name in sorted(expected):
        digest = hashlib.sha256()
        with (directory / name).open("rb") as stream:
            for block in iter(lambda: stream.read(1024 * 1024), b""):
                digest.update(block)
        lines.append(f"{digest.hexdigest()}  {name}\n")
    return "".join(lines).encode("ascii")


def publish(path, data):
    # Link a completed file into place atomically. Unlike replace(), this
    # cannot clobber a manifest another process published in the meantime.
    tmp = tempfile.NamedTemporaryFile(dir=path.parent, delete=False)
    try:
        with tmp:
            tmp.write(data)
        os.link(tmp.name, path)
    finally:
        Path(tmp.name).unlink()


def check_release(directory, version, *, windows_zip=False):
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:-preview\.[1-9][0-9]*)?", version):
        raise ValueError("Expected release version X.Y.Z or X.Y.Z-preview.N")
    expected = {f"Videron-{version}-macOS.dmg", f"Videron-Sync-{version}-macOS-universal.tar.gz"}
    downloads = list(pairs(version, windows_zip=windows_zip))
    for _, _, client, server in downloads:
        expected.update((client, server))
    existing = inventory(directory, expected)
    for platform, arch, client, server in downloads:
        check_pair(platform, arch, directory / client, directory / server, release=True)
    path = directory / SUMS
    if not existing:
        publish(path, checksums(directory, expected))
        inventory(directory, expected)
    canonical = checksums(directory, expected)
    with path.open("rb") as stream:
        if stream.read(len(canonical) + 1) != canonical:
            raise ValueError(f"{path} does not match the downloads. Existing checksums preserved.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--directory", type=Path)
    mode.add_argument("--platform", choices=("windows", "linux"))
    parser.add_argument("--version", help="X.Y.Z or X.Y.Z-preview.N")
    parser.add_argument("--windows-zip", action="store_true", help="Require both Windows GNU client ZIPs")
    parser.add_argument("--arch", choices=PE_MACHINE)
    parser.add_argument("--client", type=Path)
    parser.add_argument("--server", type=Path)
    args = parser.parse_args()
    pair = (args.arch, args.client, args.server)
    try:
        if args.directory:
            if not args.version or any(pair):
                parser.error("--directory requires --version and no pair options")
            check_release(args.directory, args.version, windows_zip=args.windows_zip)
            print(f"Verified ten downloads and {SUMS}. macOS universal binaries and signatures "
                  "require separate checks on macOS.")
        else:
            if args.version is not None or args.windows_zip or not all(pair):
                parser.error("--platform requires --arch, --client and --server only")
            check_pair(args.platform, *pair)
            print(f"Verified {args.platform} {args.arch} client and server package headers")
    except (ValueError, OSError, tarfile.TarError, zipfile.BadZipFile, NotImplementedError, EOFError, zlib.error) as error:
        parser.exit(1, f"Delivery check failed: {error}\n")


if __name__ == "__main__":
    main()
