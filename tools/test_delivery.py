"""Local synthetic release tests. Run with python tools/test_delivery.py."""
import hashlib
import io
from pathlib import Path
import struct
import tarfile
import tempfile
import unittest
import zipfile
from unittest import mock

if __package__:
    from . import check_delivery as delivery
else:
    import check_delivery as delivery


def pe(machine, subsystem=2):
    image = bytearray(512)
    image[:2] = b"MZ"
    struct.pack_into("<I", image, 60, 128)
    struct.pack_into("<4sHH12xHHH", image, 128, b"PE\0\0", machine, 1, 240, 2, 0x20b)
    struct.pack_into("<H", image, 128 + 24 + 68, subsystem)
    return image


def elf(machine):
    header = bytearray(64)
    header[:7] = b"\x7fELF\x02\x01\x01"
    struct.pack_into("<HHI", header, 16, 3, machine, 1)
    return header


def linux_client(machine):
    return {"Videron-Map": elf(machine), "videron-voice/whisper-cli": elf(machine),
            "inter-LICENSE.txt": b"Inter", "excalifont-LICENSE.txt": b"Excalifont",
            "videron-voice/LICENSE": b"Whisper"}


def linux_server(machine):
    return {"videron-sync": elf(machine), "install.sh": b"#!/bin/sh\n",
            "server-setup.md": b"setup", "server-setup.ru.md": b"setup ru"}


def package(path, files, duplicate=None):
    with tarfile.open(path, "w:gz") as archive:
        for name in list(files) + ([duplicate] if duplicate else []):
            entry = tarfile.TarInfo(name)
            data = files[name]
            if data is None:
                entry.type = tarfile.SYMTYPE
                entry.linkname = "Videron-Map"
                archive.addfile(entry)
            else:
                entry.size = len(data)
                entry.mode = 0o755 if data.startswith((b"\x7fELF", b"#!")) else 0o644
                archive.addfile(entry, io.BytesIO(data))


class DeliveryTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = root = Path(work.name)
        self.sums = root / "SHA256SUMS.txt"
        self.mac = root / "Videron-1.2.3-macOS.dmg"
        self.mac.write_bytes(b"fixture")
        (root / "Videron-Sync-1.2.3-macOS-universal.tar.gz").write_bytes(b"fixture")
        for arch, suffix, win, linux in [("amd64", "", 0x8664, 62),
                                       ("arm64", "-windows-arm64", 0xaa64, 183)]:
            (root / f"Videron-1.2.3{suffix}.exe").write_bytes(pe(win))
            (root / f"Videron-Sync-1.2.3-windows-{arch}.exe").write_bytes(pe(win, subsystem=3))
            package(root / f"Videron-1.2.3-linux-{arch}.tar.gz", linux_client(linux))
            package(root / f"Videron-Sync-1.2.3-linux-{arch}.tar.gz", linux_server(linux))
        self.client = root / "Videron-1.2.3-linux-amd64.tar.gz"
        self.server = root / "Videron-Sync-1.2.3-linux-amd64.tar.gz"

    def verify(self):
        delivery.check_release(self.root, "1.2.3")

    def rejected(self):
        with self.assertRaises(ValueError):
            self.verify()
        self.assertFalse(self.sums.exists())

    def test_exact_matrix_and_repeat_verification(self):
        files = sorted(self.root.iterdir(), key=lambda p: p.name)
        self.assertEqual(len(files), 10)
        expected = "".join(f"{hashlib.sha256(p.read_bytes()).hexdigest()}  {p.name}\n" for p in files)
        self.verify()
        self.verify()
        self.assertEqual(self.sums.read_bytes(), expected.encode())
        self.assertEqual(len(list(self.root.iterdir())), 11)

    def test_windows_bundle_checks_loader_role_and_architecture(self):
        client = self.root / "Videron-Map.zip"
        server = self.root / "Videron-Sync-1.2.3-windows-arm64.exe"
        for machine, dll, valid in ((0xaa64, True, True), (0x8664, True, False), (0xaa64, False, False)):
            with self.subTest(machine=machine, dll=dll):
                loader = pe(machine)
                if dll:
                    struct.pack_into("<H", loader, 128 + 22, 0x2002)
                with zipfile.ZipFile(client, "w", zipfile.ZIP_DEFLATED) as bundle:
                    bundle.writestr("Videron-Map.exe", pe(0xaa64))
                    bundle.writestr("WebView2Loader.dll", loader)
                    bundle.writestr("inter-LICENSE.txt", "Inter")
                    bundle.writestr("excalifont-LICENSE.txt", "Excalifont")
                if valid:
                    delivery.check_pair("windows", "arm64", client, server)
                else:
                    with self.assertRaises(ValueError):
                        delivery.check_pair("windows", "arm64", client, server)

    def test_gnu_release_requires_both_windows_bundles(self):
        for arch, suffix in (("amd64", ""), ("arm64", "-windows-arm64")):
            exe = self.root / f"Videron-1.2.3{suffix}.exe"
            loader = pe(delivery.PE_MACHINE[arch])
            struct.pack_into("<H", loader, 128 + 22, 0x2002)
            path = self.root / f"Videron-1.2.3-windows-{arch}.zip"
            with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as bundle:
                bundle.write(exe, "Videron-Map.exe")
                bundle.writestr("WebView2Loader.dll", loader)
                bundle.writestr("inter-LICENSE.txt", "Inter")
                bundle.writestr("excalifont-LICENSE.txt", "Excalifont")
            exe.unlink()
            if arch == "amd64":
                with self.assertRaises(ValueError):
                    delivery.check_release(self.root, "1.2.3", windows_zip=True)
                self.assertFalse(self.sums.exists())
        self.rejected()
        for _ in range(2):
            delivery.check_release(self.root, "1.2.3", windows_zip=True)
        self.assertEqual(self.sums.read_bytes().count(b".zip\n"), 2)

    def test_preview_version_and_manifest(self):
        version = "1.2.3-preview.12"
        for path in list(self.root.iterdir()):
            path.rename(self.root / path.name.replace("1.2.3", version))
        for _ in range(2):
            delivery.check_release(self.root, version)
        self.assertEqual(self.sums.read_bytes().count(version.encode()), 10)

    def test_invalid_preview_names(self):
        for suffix in ("", "0", "01", "-1", "1.2", "1/extra", "1\n", "2-rc"):
            with self.subTest(suffix=suffix), self.assertRaisesRegex(ValueError, "Expected release version"):
                delivery.check_release(self.root, "1.2.3-preview." + suffix)
        self.assertFalse(self.sums.exists())

    def test_existing_manifest_cannot_be_replaced(self):
        self.verify()
        original = self.sums.read_bytes()
        self.mac.write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "does not match"):
            self.verify()
        self.assertEqual(self.sums.read_bytes(), original)
        self.sums.write_bytes(b"stale")
        with self.assertRaisesRegex(ValueError, "does not match"):
            self.verify()
        self.assertEqual(self.sums.read_bytes(), b"stale")
        with self.assertRaises(FileExistsError):
            delivery.publish(self.sums, b"concurrent write")
        self.assertEqual(self.sums.read_bytes(), b"stale")

    def test_reads_back_published_checksums(self):
        def altered(path, data):
            path.write_bytes(data[:-1])

        with mock.patch.object(delivery, "publish", altered):
            with self.assertRaisesRegex(ValueError, "does not match"):
                self.verify()

    def test_missing_empty_extra(self):
        (self.root / ".extra").write_bytes(b"unexpected")
        self.rejected()
        (self.root / ".extra").unlink()
        self.mac.write_bytes(b"")
        self.rejected()
        self.mac.unlink()
        self.rejected()

    def test_symlink(self):
        self.mac.unlink()
        try:
            self.mac.symlink_to(self.client)
        except OSError as error:
            self.skipTest(f"Symlinks unavailable: {error}")
        self.rejected()

    def test_wrong_pe_headers(self):
        client = self.root / "Videron-1.2.3.exe"
        server = self.root / "Videron-Sync-1.2.3-windows-amd64.exe"
        delivery.check_pair("windows", "amd64", client, server)
        for file, subsystem in ((client, 2), (server, 3)):
            original = file.read_bytes()
            short = bytearray(original)
            struct.pack_into("<H", short, 128 + 20, 68)
            for bad in (pe(0xaa64, subsystem), b"MZ", elf(62), short, original[:128 + 24 + 69]):
                file.write_bytes(bad)
                self.rejected()
            file.write_bytes(original)

    def test_swapped_or_duplicated_windows_executables(self):
        client = self.root / "Videron-1.2.3.exe"
        server = self.root / "Videron-Sync-1.2.3-windows-amd64.exe"
        gui, console = client.read_bytes(), server.read_bytes()
        for binaries in ((console, gui), (gui, gui), (console, console)):
            client.write_bytes(binaries[0])
            server.write_bytes(binaries[1])
            self.rejected()

    def test_full_release_requires_installer_and_both_guides(self):
        for name in ("install.sh", "server-setup.md", "server-setup.ru.md"):
            files = linux_server(62)
            del files[name]
            package(self.server, files)
            self.rejected()
        files = linux_server(62)
        files["install.sh"] = b"echo not executable"
        package(self.server, files)
        self.rejected()
        package(self.server, {"videron-sync": elf(62)})
        delivery.check_pair("linux", "amd64", self.client, self.server)

    def test_wrong_elf_headers(self):
        delivery.check_pair("linux", "amd64", self.client, self.server)
        for name in ("Videron-Map", "videron-voice/whisper-cli"):
            files = linux_client(62)
            files[name] = elf(183)
            package(self.client, files)
            self.rejected()
        package(self.client, linux_client(62))
        package(self.server, linux_server(183))
        self.rejected()

    def test_invalid_tar_members(self):
        for name in linux_client(62):
            files = linux_client(62)
            del files[name]
            package(self.client, files)
            self.rejected()
        files = linux_client(62)
        package(self.client, files, duplicate="Videron-Map")
        self.rejected()
        files["videron-voice/whisper-cli"] = None
        package(self.client, files)
        self.rejected()

    def test_truncated_gzip(self):
        self.client.write_bytes(self.client.read_bytes()[:-4])
        with self.assertRaises((EOFError, tarfile.ReadError)):
            self.verify()
        self.assertFalse(self.sums.exists())


if __name__ == "__main__":
    unittest.main()
