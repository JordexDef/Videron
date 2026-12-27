"""Sign a Windows release offline. Requires Windows and Python cryptography >= 40."""
import argparse
import ctypes
import hashlib
import json
import os
import re
from pathlib import Path

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey


ROOT = Path(__file__).resolve().parents[1]
PUBLIC = ROOT / "assets/windows/update-public.hex"


class Blob(ctypes.Structure):
    _fields_ = [('size', ctypes.c_uint32), ('data', ctypes.c_void_p)]


def protect(data, *, decrypt=False):
    """Use current-user Windows DPAPI. No secrets in command lines or logs."""
    dll = ctypes.WinDLL("crypt32", use_last_error=True)
    fn = dll.CryptUnprotectData if decrypt else dll.CryptProtectData
    fn.argtypes = [ctypes.POINTER(Blob), ctypes.c_void_p, ctypes.c_void_p,
                   ctypes.c_void_p, ctypes.c_void_p, ctypes.c_uint32, ctypes.POINTER(Blob)]
    fn.restype = ctypes.c_int
    free = ctypes.WinDLL("kernel32").LocalFree
    free.argtypes = [ctypes.c_void_p]
    free.restype = ctypes.c_void_p
    buf = ctypes.create_string_buffer(data)
    source = Blob(len(data), ctypes.addressof(buf))
    out = Blob()
    try:
        # CRYPTPROTECT_UI_FORBIDDEN
        if not fn(ctypes.byref(source), None, None, None, None, 1, ctypes.byref(out)):
            raise ctypes.WinError(ctypes.get_last_error())
        return ctypes.string_at(out.data, out.size)
    finally:
        ctypes.memset(source.data, 0, source.size)
        if out.data:
            ctypes.memset(out.data, 0, out.size)
            free(out.data)


def sign(directory, version, arch, key):
    if not re.fullmatch(r"(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)(?:-preview\.[1-9][0-9]*)?", version):
        raise ValueError("Invalid version")
    installer = directory / f"Videron-Setup-{arch}.exe"
    size = installer.stat().st_size
    if not 0 < size <= 160 * 1024 * 1024:
        raise ValueError("Unexpected installer size")
    with installer.open("rb") as stream:
        if stream.read(2) != b"MZ":
            raise ValueError("Expected Windows executable")
        stream.seek(0)
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    message = f"Videron/windows/1\n{version}\n{arch}\n{size}\n{digest}\n".encode("ascii")
    signature = key.sign(message)
    key.public_key().verify(signature, message)
    manifest = dict(version=version, arch=arch, size=size, sha256=digest, signature=signature.hex())
    out = directory / f"Videron-Update-{arch}.json"
    out.write_text(json.dumps(manifest, indent=2) + "\n", encoding="ascii")
    print(f"Signed {installer.name} for {version} -> {out.name}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--init", action="store_true", help="Only for a new distribution with no public key")
    parser.add_argument("--arch", choices=("amd64", "arm64"))
    parser.add_argument("--directory", type=Path)
    args = parser.parse_args()
    secret = Path(os.environ["LOCALAPPDATA"]) / "Videron-Release" / "update-ed25519.dpapi"
    if args.init:
        if PUBLIC.exists() or secret.exists():
            parser.error("Refusing to overwrite an existing signing identity")
        key = Ed25519PrivateKey.generate()
        secret.parent.mkdir(parents=True, exist_ok=True)
        with secret.open("xb") as file:
            file.write(protect(key.private_bytes_raw()))
        with PUBLIC.open("x", encoding="ascii") as file:
            file.write(key.public_key().public_bytes_raw().hex() + "\n")
        return
    if not args.arch or not args.directory:
        parser.error("--arch and --directory are required")
    import tomllib
    version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
    key = Ed25519PrivateKey.from_private_bytes(protect(secret.read_bytes(), decrypt=True))
    if key.public_key().public_bytes_raw() != bytes.fromhex(PUBLIC.read_text(encoding="ascii")):
        parser.error("Signing key does not match the client")
    sign(args.directory, version, args.arch, key)


if __name__ == "__main__":
    main()
