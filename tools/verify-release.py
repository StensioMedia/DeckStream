"""Verify downloaded release assets against this checkout before publication."""
import argparse
import hashlib
import importlib.util
import json
import re
import socket
import subprocess
import tempfile
import tomllib
from pathlib import Path, PurePosixPath
from zipfile import ZipFile

from public_release import ROOT, RUNTIME_FILES, public_paths

ASSETS = {"DeckStream-Windows-x64.zip", "DeckStream-Source.zip"}
RESERVED = {"CON", "PRN", "AUX", "NUL"} | {
    f"{prefix}{digit}" for prefix in ("COM", "LPT") for digit in "123456789¹²³"
}


def windows_name(part):
    return (part == part.rstrip(" .") and part.split(".", 1)[0].upper() not in RESERVED
            and not any(ord(char) < 32 or char in '<>:"/\\|?*' for char in part))


def checksums(directory):
    entries = {}
    for line in (directory / "SHA256SUMS.txt").read_text(encoding="ascii").splitlines():
        match = re.fullmatch(r"([0-9a-fA-F]{64})  (DeckStream-(?:Windows-x64|Source)\.zip)", line)
        if not match or match[2] in entries:
            raise RuntimeError("Invalid or duplicate checksum entry")
        entries[match[2]] = match[1].lower()
    if set(entries) != ASSETS:
        raise RuntimeError("Release requires exactly two archive checksums")
    for name, digest in entries.items():
        if hashlib.sha256((directory / name).read_bytes()).hexdigest() != digest:
            raise RuntimeError(f"Checksum mismatch: {name}")
    return entries


def safe_archive(archive):
    names = archive.namelist()
    if len(names) != len({name.casefold() for name in names}):
        raise RuntimeError("Archive contains duplicate names")
    folded = {name.casefold() for name in names}
    if any(parent.as_posix().casefold() in folded for name in names for parent in PurePosixPath(name).parents):
        raise RuntimeError("Archive uses a file as a directory")
    for item in archive.infolist():
        path = PurePosixPath(item.filename)
        if (path.is_absolute() or path.as_posix() != item.filename or item.orig_filename != item.filename or
                {"..", ".git", "target"}.intersection(path.parts) or not all(map(windows_name, path.parts)) or
                "\\" in item.filename or ":" in item.filename or
                item.is_dir() or (item.external_attr >> 16) & 0o170000 == 0o120000):
            raise RuntimeError("Archive contains unsafe paths or links")
    if sum(item.file_size for item in archive.infolist()) > 128 * 1024 * 1024:
        raise RuntimeError("Archive exceeds the release size limit")
    if archive.testzip():
        raise RuntimeError("Archive CRC check failed")
    return set(names)


def normalized(data, name):
    return data if Path(name).suffix in {".ttf", ".pdf"} else data.replace(b"\r\n", b"\n")


def source_matches(archive, paths):
    names = safe_archive(archive)
    expected = {path.relative_to(ROOT).as_posix(): path for path in paths}
    if names != set(expected):
        raise RuntimeError("Source archive differs from the public file manifest")
    for name, path in expected.items():
        if normalized(archive.read(name), name) != normalized(path.read_bytes(), name):
            raise RuntimeError(f"Source differs from the checked-out release commit: {name}")


def runtime_matches(archive, source):
    names = safe_archive(archive)
    required = set(RUNTIME_FILES) | {"deckstream.exe", "THIRD-PARTY-NOTICES.txt"}
    if not required <= names or any(name not in required and not name.startswith("licenses/") for name in names):
        raise RuntimeError("Runtime archive has missing or unexpected files")
    fonts = {"licenses/fonts/" + PurePosixPath(name).name: name for name in source.namelist()
             if name.startswith("assets/fonts/") and name.endswith(".txt")}
    if not fonts or {name for name in names if name.startswith("licenses/fonts/")} != set(fonts):
        raise RuntimeError("Font license manifest differs from source")
    for destination, original in fonts.items():
        if archive.read(destination) != source.read(original):
            raise RuntimeError("Font license content differs from source")
    for name in RUNTIME_FILES:
        if archive.read(name) != source.read(name):
            raise RuntimeError(f"Runtime document differs from the source archive: {name}")


def binary_version(binary):
    version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8-sig"))["workspace"]["package"]["version"]
    actual = subprocess.run([str(binary), "--version"], timeout=10, capture_output=True)
    if actual.returncode != 0 or actual.stdout.decode("utf-8").strip() != f"DeckStream {version}":
        raise RuntimeError("Signed binary version differs from the release source")


def smoke(binary, directory):
    binary_version(binary)
    data = directory / "data"
    data.mkdir()
    with socket.socket() as reservation:
        reservation.bind(("127.0.0.1", 0))
        port = reservation.getsockname()[1]
    config = json.loads((ROOT / "assets/defaults/config.json").read_text(encoding="utf-8-sig"))
    config["port"] = port
    (data / "config.json").write_text(json.dumps(config), encoding="utf-8")
    result = subprocess.run([str(binary), "--virtual", "--headless", "--run-ms", "1500",
                             "--data-dir", str(data)], timeout=25, capture_output=True)
    if result.returncode != 0:
        raise RuntimeError(f"Packaged virtual startup failed (exit {result.returncode})")
    if not (data / "layout.json").is_file():
        raise RuntimeError("Packaged startup did not initialize a layout")


def verify(directory, tag, run_smoke=True):
    version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8-sig"))["workspace"]["package"]["version"]
    if tag != f"v{version}":
        raise RuntimeError("Release tag does not match Cargo.toml")
    digests = checksums(directory)
    base = ROOT / "target/release-verification"
    base.mkdir(parents=True, exist_ok=True)
    spec = importlib.util.spec_from_file_location("package_zip", ROOT / "tools/package-zip.py")
    package_zip = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(package_zip)
    with ZipFile(directory / "DeckStream-Source.zip") as source, ZipFile(directory / "DeckStream-Windows-x64.zip") as runtime:
        source_matches(source, public_paths())
        runtime_matches(runtime, source)
        with tempfile.TemporaryDirectory(prefix="signed-", dir=base) as temporary:
            scratch = Path(temporary)
            binary = scratch / "deckstream.exe"
            binary.write_bytes(runtime.read("deckstream.exe"))
            package_zip.verify_windows_binary(binary)
            subprocess.run(["pwsh", "-NoProfile", "-File", str(ROOT / "tools/check-signature.ps1"),
                            "-File", str(binary), "-ExpectedSHA256", hashlib.sha256(binary.read_bytes()).hexdigest()], check=True)
            if run_smoke:
                smoke(binary, scratch)
            else:
                binary_version(binary)
            return {"tag": tag, "archives": digests, "signature": "valid", "timestamp": "verified",
                    "publisher": "Stensiö Media Enterprise AB", "virtual_startup": run_smoke,
                    "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest()}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--tag", required=True)
    parser.add_argument("--skip-smoke", action="store_true", help="For an occupied local desktop only")
    args = parser.parse_args()
    print(json.dumps(verify(args.directory.resolve(), args.tag, not args.skip_smoke), indent=2))
