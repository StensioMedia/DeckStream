"""Package the release and third-party notices with a verified ZIP directory."""
import json
import argparse
import os
import struct
import subprocess
import hashlib
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile

from public_release import RUNTIME_FILES, check_public_files

ROOT = Path(__file__).resolve().parents[1]
DIST = ROOT / "dist"
NAME = "DeckStream-Windows-x64"
LICENSE_PREFIXES = ("license", "licence", "copying", "notice", "copyright", "unlicense")


def verify_windows_binary(binary, data=None):
    data = binary.read_bytes() if data is None else data
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    if data[pe:pe + 6] != b"PE\0\0\x64\x86":
        raise RuntimeError("Paketet kräver ett Windows x64-bygge")
    count = struct.unpack_from("<H", data, pe + 6)[0]
    optional_size = struct.unpack_from("<H", data, pe + 20)[0]
    optional = pe + 24
    sections = [struct.unpack_from("<8sIIII", data, optional + optional_size + i * 40)
                for i in range(count)]

    def offset(rva):
        return next(rva - address + position for _, size, address, raw, position in sections
                    if address <= rva < address + max(size, raw))

    imports = struct.unpack_from("<I", data, optional + 120)[0]
    if not imports:
        return
    cursor = offset(imports)
    while name_rva := struct.unpack_from("<I", data, cursor + 12)[0]:
        start = offset(name_rva)
        name = data[start:data.index(0, start)].decode("ascii").lower()
        if name.startswith(("vcruntime", "msvcp")):
            raise RuntimeError(f"Windows-paketet kräver statisk C-runtime, men importerar {name}. Kör tools/package.ps1.")
        cursor += 20


def notices(archive):
    metadata = json.loads((ROOT / "target/metadata-windows.json").read_text(encoding="utf-8-sig"))
    members = set(metadata["workspace_members"])
    records = []
    for package in sorted(metadata["packages"], key=lambda item: item["id"]):
        if package["id"] in members:
            continue
        name, version = package["name"], package["version"]
        base = Path(package["manifest_path"]).parent
        destination = f"licenses/{name}-{version}"
        files = {item for item in base.iterdir() if item.name.lower().startswith(LICENSE_PREFIXES)}
        if package.get("license_file"):
            files.add(base / package["license_file"])
        if not files:
            raise RuntimeError(f"Licenstext saknas för {name} {version}")
        for item in sorted(files):
            leaves = item.rglob("*") if item.is_dir() else [item]
            for leaf in sorted(filter(Path.is_file, leaves)):
                archive.write(leaf, f"{destination}/{leaf.relative_to(base).as_posix()}")
        records.append(f"{name} {version}  {package.get('license') or 'se licensfil'}\n"
                       f"  https://crates.io/crates/{name}/{version}\n")
    records += ["\nInter och JetBrains Mono distribueras enligt SIL Open Font License.\n",
                "PDF-manualen använder även Bitstream Vera.\n",
                "Se licenses/fonts för typsnittens fullständiga licensvillkor.\n"]
    archive.writestr("THIRD-PARTY-NOTICES.txt", "".join(records))


def verify_source_package(paths):
    with ZipFile(DIST / "DeckStream-Source.zip") as source:
        names = [path.relative_to(ROOT).as_posix() for path in paths]
        if sorted(source.namelist()) != sorted(names) or source.testzip():
            raise RuntimeError("Källarkivet motsvarar inte den granskade offentliga fillistan")
        contents = {name: source.read(name) for name in names}
        for path, name in zip(paths, names):
            if contents[name] != path.read_bytes():
                raise RuntimeError(f"Källarkivet är inaktuellt: {name}")
        return contents


def package(binary=None, require_signature=False):
    paths = check_public_files()
    DIST.mkdir(exist_ok=True)
    temporary = DIST / (NAME + ".tmp")
    output = DIST / (NAME + ".zip")
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    binary = Path(binary) if binary else target / "release/deckstream.exe"
    binary_data = binary.read_bytes()
    verify_windows_binary(binary, binary_data)
    if require_signature:
        contents = verify_source_package(paths)
        subprocess.run(["pwsh", "-NoProfile", "-File", str(ROOT / "tools/check-signature.ps1"),
                        "-File", str(binary.resolve()), "-ExpectedSHA256",
                        hashlib.sha256(binary_data).hexdigest()], check=True)
    else:
        contents = {path.relative_to(ROOT).as_posix(): path.read_bytes() for path in paths}
    with ZipFile(temporary, "w", compression=ZIP_DEFLATED, compresslevel=9, strict_timestamps=False) as archive:
        archive.writestr("deckstream.exe", binary_data)
        for relative in RUNTIME_FILES:
            archive.writestr(relative, contents[relative])
        for name in sorted(contents):
            if name.startswith("assets/fonts/") and name.endswith(".txt"):
                archive.writestr("licenses/fonts/" + Path(name).name, contents[name])
        notices(archive)
    with ZipFile(temporary) as archive:
        invalid = archive.testzip()
        if invalid or len(archive.namelist()) != len(set(archive.namelist())):
            raise RuntimeError(f"Ogiltigt zip-arkiv: {invalid}")
        if archive.read("deckstream.exe") != binary_data:
            raise RuntimeError("Paketets programfil skiljer sig från den kontrollerade filen")
    temporary.replace(output)
    print(f"{output} ({output.stat().st_size:,} byte)")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', type=Path)
    parser.add_argument('--require-signature', action='store_true')
    args = parser.parse_args()
    package(args.binary, args.require_signature)
