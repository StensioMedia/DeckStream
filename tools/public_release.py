"""Explicit public distribution manifest and a targeted privacy release gate."""
import hashlib
import ipaddress
import re
import subprocess
import sys
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile

ROOT = Path(__file__).resolve().parents[1]
PUBLIC_FILES = (
    ".gitattributes", ".gitignore", "Cargo.toml", "Cargo.lock", "clippy.toml", "deny.toml",
    "LICENSE", "README.md", "README.en.md", "GLOSSARY.md", "Starta DeckStream.cmd", "manual.pdf",
    "docs/manual.md", "docs/schema.md", "docs/server-setup.md", "docs/release.md",
    "server-scripts/deck-run", "server-scripts/test-deck-run.sh",
    "tools/build-manual.py", "tools/check.ps1", "tools/check-size.ps1",
    "tools/artifact-signing.json", "tools/sign.ps1", "tools/check-signature.ps1",
    "tools/check-release.ps1", "tools/release-draft.ps1", "tools/test-release-candidate.ps1", "tools/test-release-draft.ps1", "tools/test-packaged-app.ps1",
    "tools/package.ps1", "tools/package-zip.py", "tools/package-source.py",
    "tools/test-signing.ps1", "tools/test-package-signing.py",
    "tools/verify-release.py", "tools/test-verify-release.py",
    "tools/public_release.py", "tools/test-public-release.py",
    "tools/test-ssh-settings.ps1",
    "tools/test-architecture.py", "tools/architecture_contracts.py",
    "tools/test-codex-review.ps1",
    "tools/test-launcher.ps1",
    "tools/test-editor.mjs", "tools/test-editor-live.mjs",
    "tools/test-editor-mcp.mjs",
    "docs/reviews/mcp-server.md", "docs/reviews/arkitektur-v020.md",
    "tools/usb-probe/Cargo.toml", "tools/usb-probe/Cargo.lock", "tools/usb-probe/src/main.rs",
    ".github/dependabot.yml", ".github/workflows/check.yml", ".github/workflows/release.yml",
)
PUBLIC_TREES = {
    "crates": {".rs", ".toml", ".json", ".ps1"},
    "web": {".html", ".css", ".js"},
    "assets/defaults": {".json"},
    "assets/fonts": {".ttf", ".txt"},
}
RUNTIME_FILES = (
    "LICENSE", "README.md", "README.en.md", "Starta DeckStream.cmd", "manual.pdf",
    "docs/manual.md", "docs/schema.md", "docs/server-setup.md", "docs/release.md",
    "server-scripts/deck-run",
    "docs/mcp.md",
)
PRIVATE_PATTERNS = (
    r"(?:stensiomedia|techkoll|brankos)\.se\b|liveradar\.org\b",
    r"[A-Z]:[/\\]+Users[/\\]+(?!Public\b|Default\b)[^/\\\s]+",
    r"[A-Z]:[/\\]+dev[/\\]+DeckStream-data\b",
    r"-----BEGIN (?:OPENSSH |RSA |EC |)PRIVATE KEY-----",
)
IPV4 = re.compile(r"(?<![\w.])(?:\d{1,3}\.){3}\d{1,3}(?![\w.])")


def public_paths():
    paths = {ROOT / relative for relative in PUBLIC_FILES}
    for folder, extensions in PUBLIC_TREES.items():
        for path in (ROOT / folder).rglob("*"):
            if {"target", ".git", "__pycache__"}.intersection(path.relative_to(ROOT).parts):
                continue
            if path.is_file() and path.suffix in extensions:
                paths.add(path)
    mcp = ROOT / "docs/mcp.md"
    if mcp.is_file():
        paths.add(mcp)
    for path in sorted(paths):
        if path.is_symlink() or not path.resolve().is_relative_to(ROOT):
            raise RuntimeError(f"Public export rejects redirected path: {path}")
        if not path.is_file():
            raise RuntimeError(f"Public export requires: {path.relative_to(ROOT)}")
    return sorted(paths)


def text_findings(text):
    findings = []
    for number, line in enumerate(text.splitlines(), 1):
        if any(re.search(pattern, line, re.IGNORECASE) for pattern in PRIVATE_PATTERNS):
            findings.append(f"line {number}: private address, account path or key")
        for match in IPV4.finditer(line):
            try:
                address = ipaddress.ip_address(match[0])
            except ValueError:
                continue
            if address.is_global:
                findings.append(f"line {number}: public server IP address")
    return findings


def check_public_files():
    paths = public_paths()
    findings = []
    for path in paths:
        if path.suffix in {".ttf", ".pdf"}:
            continue
        for finding in text_findings(path.read_text(encoding="utf-8-sig")):
            findings.append(f"{path.relative_to(ROOT)}: {finding}")
    if findings:
        raise RuntimeError("Public export blocked:\n" + "\n".join(findings))
    return paths


def source_package():
    paths = check_public_files()
    subprocess.run([sys.executable, "-B", str(ROOT / "tools/build-manual.py")], check=True, cwd=ROOT)
    dist = ROOT / "dist"
    dist.mkdir(exist_ok=True)
    output = dist / "DeckStream-Source.zip"
    temporary = output.with_suffix(".tmp")
    with ZipFile(temporary, "w", ZIP_DEFLATED, compresslevel=9, strict_timestamps=False) as archive:
        for path in paths:
            archive.write(path, path.relative_to(ROOT).as_posix())
    with ZipFile(temporary) as archive:
        if archive.testzip():
            raise RuntimeError("Source ZIP validation failed")
    temporary.replace(output)
    print(f"{output} ({output.stat().st_size:,} bytes)")
    return output


def write_checksums():
    dist = ROOT / "dist"
    names = ("DeckStream-Windows-x64.zip", "DeckStream-Source.zip")
    lines = []
    for name in names:
        path = dist / name
        if not path.is_file():
            raise RuntimeError(f"Cannot checksum missing release artifact: {name}")
        with path.open("rb") as artifact:
            digest = hashlib.file_digest(artifact, "sha256").hexdigest()
        lines.append(f"{digest}  {name}\n")
    (dist / "SHA256SUMS.txt").write_text("".join(lines), encoding="ascii")
