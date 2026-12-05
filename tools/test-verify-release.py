"""Exercise the release boundary with synthetic, deliberately damaged archives."""
import hashlib
import importlib.util
import io
import json
import tempfile
import unittest
from unittest.mock import patch
from pathlib import Path
from zipfile import ZipFile, ZipInfo

spec = importlib.util.spec_from_file_location("verify_release", Path(__file__).with_name("verify-release.py"))
release = importlib.util.module_from_spec(spec)
spec.loader.exec_module(release)


class ReleaseGateTests(unittest.TestCase):
    def archive(self, entries):
        data = io.BytesIO()
        with ZipFile(data, "w") as archive:
            for name, value in entries:
                info = ZipInfo()
                info.filename = name  # Preserve deliberately unsafe names on Windows too.
                archive.writestr(info, value)
        data.seek(0)
        return ZipFile(data)

    def test_traversal_absolute_and_windows_aliases_are_rejected(self):
        for name in ("../outside", "/outside", "a/../outside", "a\\outside", "C:outside", "a//b",
                     "licenses/a.", "licenses/a ", "licenses/NUL.txt", "licenses/COM1", "licenses/LPT².txt",
                     "licenses/control\x01.txt", "licenses/a?.txt"):
            with self.subTest(name=name), self.archive([(name, b"value")]) as archive:
                with self.assertRaises(RuntimeError):
                    release.safe_archive(archive)

    def test_case_collisions_are_rejected(self):
        with self.archive([("A.txt", b"a"), ("a.txt", b"b")]) as archive:
            with self.assertRaises(RuntimeError):
                release.safe_archive(archive)

    def test_files_cannot_also_be_parent_directories(self):
        with self.archive([("licenses/A", b"file"), ("licenses/a/LICENSE", b"child")]) as archive:
            with self.assertRaises(RuntimeError):
                release.safe_archive(archive)

    def test_checksums_require_exact_names_and_unique_entries(self):
        base = release.ROOT / "target/release-verification-tests"
        base.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=base) as directory:
            root = Path(directory)
            digest = hashlib.sha256(b"fixture").hexdigest()
            entries = [f"{digest}  {name}\n" for name in sorted(release.ASSETS)]
            for name in release.ASSETS:
                (root / name).write_bytes(b"fixture")
            sums = root / "SHA256SUMS.txt"
            sums.write_text("".join(entries), encoding="ascii")
            self.assertEqual(len(release.checksums(root)), 2)
            for invalid in (entries[0], "".join(entries) + entries[0], "".join(entries).replace("Source.zip", "Other.zip")):
                sums.write_text(invalid, encoding="ascii")
                with self.assertRaises(RuntimeError):
                    release.checksums(root)
            sums.write_text("".join(entries), encoding="ascii")
            (root / sorted(release.ASSETS)[0]).write_bytes(b"changed")
            with self.assertRaises(RuntimeError):
                release.checksums(root)

    def test_source_must_match_the_release_commit(self):
        path = release.ROOT / "Cargo.toml"
        with self.archive([("Cargo.toml", path.read_bytes())]) as archive:
            release.source_matches(archive, [path])
        with self.archive([("Cargo.toml", b"changed")]) as archive:
            with self.assertRaises(RuntimeError):
                release.source_matches(archive, [path])

    def test_runtime_documents_cannot_differ_from_source(self):
        entries = [(name, b"original") for name in release.RUNTIME_FILES]
        runtime = entries + [("deckstream.exe", b"exe"), ("THIRD-PARTY-NOTICES.txt", b"licenses"),
                             ("licenses/fonts/license.txt", b"font")]
        entries += [("assets/fonts/license.txt", b"font")]
        with self.archive(entries) as source, self.archive(runtime) as archive:
            release.runtime_matches(archive, source)
        runtime[0] = (runtime[0][0], b"changed")
        with self.archive(entries) as source, self.archive(runtime) as archive:
            with self.assertRaises(RuntimeError):
                release.runtime_matches(archive, source)

    def test_font_licenses_must_match_source_names_and_bytes(self):
        source = [(name, b"doc") for name in release.RUNTIME_FILES] + [("assets/fonts/license.txt", b"font")]
        runtime = [(name, b"doc") for name in release.RUNTIME_FILES] + [
            ("deckstream.exe", b"exe"), ("THIRD-PARTY-NOTICES.txt", b"licenses")]
        for extra in ([('licenses/fonts/other.txt', b'font')], [('licenses/fonts/license.txt', b'changed')]):
            with self.archive(source) as original, self.archive(runtime + extra) as archive:
                with self.assertRaises(RuntimeError):
                    release.runtime_matches(archive, original)

    def test_smoke_uses_valid_port_bounded_wait_and_requires_initialized_layout(self):
        base = release.ROOT / "target/release-verification-tests"
        base.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=base) as directory:
            scratch = Path(directory)

            def started(arguments, **options):
                if "--version" in arguments:
                    version = release.tomllib.loads((release.ROOT / 'Cargo.toml').read_text(encoding='utf-8-sig'))['workspace']['package']['version']
                    return type("Result", (), {"returncode": 0, "stdout": f"DeckStream {version}\n".encode()})()
                self.assertEqual(options["timeout"], 25)
                self.assertIn("--virtual", arguments)
                self.assertIn("--headless", arguments)
                config = json.loads((scratch / "data/config.json").read_text())
                self.assertGreater(config["port"], 0)
                self.assertLessEqual(config["port"], 65535)
                original = json.loads((release.ROOT / 'assets/defaults/config.json').read_text(encoding='utf-8-sig'))
                original['port'] = config['port']
                self.assertEqual(config, original)
                self.assertTrue(config['commands'])
                return type("Result", (), {"returncode": 0})()

            with patch.object(release.subprocess, "run", side_effect=started):
                with self.assertRaisesRegex(RuntimeError, "initialize a layout"):
                    release.smoke(scratch / "deckstream.exe", scratch)

    def test_smoke_rejects_an_older_signed_binary_before_startup(self):
        result = type("Result", (), {"returncode": 0, "stdout": b"DeckStream 0.0.0\n"})()
        with patch.object(release.subprocess, "run", return_value=result) as process:
            with self.assertRaisesRegex(RuntimeError, "version differs"):
                release.smoke(Path("unused.exe"), Path("unused-data"))
            process.assert_called_once()


if __name__ == "__main__":
    unittest.main()
