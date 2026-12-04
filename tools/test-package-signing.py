"""Exercise signed packaging gates with synthetic PE and source archives only."""
import importlib.util
import hashlib
import struct
import subprocess
import tempfile
import unittest
import warnings
from pathlib import Path
from unittest.mock import patch
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location("package_zip", ROOT / "tools/package-zip.py")
PACKAGE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(PACKAGE)


class SignedPackagingTests(unittest.TestCase):
    def setUp(self):
        scratch = ROOT / "target/test-runs"
        scratch.mkdir(parents=True, exist_ok=True)
        self.temporary = tempfile.TemporaryDirectory(prefix="package-signing-", dir=scratch)
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        self.dist = self.root / "dist"
        self.dist.mkdir()
        self.source = self.root / "README.md"
        self.source.write_bytes(b"reviewed documentation\n")
        self.binary = self.root / "deckstream.exe"
        data = bytearray(512)
        struct.pack_into("<I", data, 0x3C, 0x80)
        data[0x80:0x86] = b"PE\0\0\x64\x86"
        self.binary.write_bytes(data)
        (self.root / "target").mkdir()
        (self.root / "target/metadata-windows.json").write_text(
            '{"workspace_members":[],"packages":[]}', encoding="utf-8")
        self.output = self.dist / (PACKAGE.NAME + ".zip")
        self.output.write_bytes(b"previous reviewed release")
        for name, value in (("ROOT", self.root), ("DIST", self.dist),
                            ("RUNTIME_FILES", ("README.md",))):
            replacement = patch.object(PACKAGE, name, value)
            replacement.start()
            self.addCleanup(replacement.stop)
        public = patch.object(PACKAGE, "check_public_files", return_value=[self.source])
        self.public = public.start()
        self.addCleanup(public.stop)
        self.write_source()

    def write_source(self, names=("README.md",)):
        with warnings.catch_warnings(), ZipFile(self.dist / "DeckStream-Source.zip", "w") as archive:
            warnings.simplefilter("ignore", UserWarning)
            for name in names:
                path = self.root / name
                archive.writestr(name, path.read_bytes() if path.is_file() else b"unexpected")

    def test_exact_source_archive_is_accepted(self):
        PACKAGE.verify_source_package([self.source])

    def test_modified_source_archive_is_rejected(self):
        self.source.write_bytes(b"edited after source export")
        with self.assertRaisesRegex(RuntimeError, "inaktuellt"):
            PACKAGE.verify_source_package([self.source])

    def test_missing_extra_and_duplicate_source_members_are_rejected(self):
        for names in ((), ("README.md", "unexpected.txt"), ("README.md", "README.md")):
            with self.subTest(names=names):
                self.write_source(names)
                with self.assertRaisesRegex(RuntimeError, "fillistan"):
                    PACKAGE.verify_source_package([self.source])

    def test_source_mismatch_stops_before_signature_or_output_changes(self):
        self.source.write_bytes(b"unreviewed")
        with patch.object(PACKAGE.subprocess, "run") as verify:
            with self.assertRaises(RuntimeError):
                PACKAGE.package(self.binary, require_signature=True)
            verify.assert_not_called()
        self.assertEqual(self.output.read_bytes(), b"previous reviewed release")

    def test_signature_failure_preserves_previous_release(self):
        failure = subprocess.CalledProcessError(1, "synthetic signature checker")
        with patch.object(PACKAGE.subprocess, "run", side_effect=failure) as verify:
            with self.assertRaises(subprocess.CalledProcessError):
                PACKAGE.package(self.binary, require_signature=True)
            self.assertEqual(verify.call_args.kwargs, {"check": True})
        self.assertEqual(self.output.read_bytes(), b"previous reviewed release")

    def test_binary_aba_swap_cannot_validate_a_different_snapshot(self):
        original = self.binary.read_bytes()

        def verify(command, **kwargs):
            expected = command[command.index("-ExpectedSHA256") + 1]
            self.assertEqual(expected, hashlib.sha256(original).hexdigest())
            self.binary.write_bytes(original + b"different verifier input")
            try:
                observed = hashlib.sha256(self.binary.read_bytes()).hexdigest()
                if observed != expected:
                    raise subprocess.CalledProcessError(1, command)
            finally:
                self.binary.write_bytes(original)

        with patch.object(PACKAGE.subprocess, "run", side_effect=verify):
            with self.assertRaises(subprocess.CalledProcessError):
                PACKAGE.package(self.binary, require_signature=True)
        self.assertEqual(self.binary.read_bytes(), original)
        self.assertEqual(self.output.read_bytes(), b"previous reviewed release")

    def test_runtime_and_font_mutation_cannot_change_verified_source_bytes(self):
        font = self.root / "assets/fonts/license.txt"
        font.parent.mkdir(parents=True)
        font.write_bytes(b"reviewed font license")
        self.public.return_value = [self.source, font]
        self.write_source(("README.md", "assets/fonts/license.txt"))

        def mutate(*args, **kwargs):
            self.source.write_bytes(b"changed runtime document")
            font.write_bytes(b"changed font license")

        with patch.object(PACKAGE.subprocess, "run", side_effect=mutate):
            PACKAGE.package(self.binary, require_signature=True)
        with ZipFile(self.output) as runtime, ZipFile(self.dist / "DeckStream-Source.zip") as source:
            self.assertEqual(runtime.read("README.md"), source.read("README.md"))
            self.assertEqual(runtime.read("licenses/fonts/license.txt"), source.read("assets/fonts/license.txt"))

    def test_pe_checks_and_output_use_one_binary_snapshot(self):
        expected = self.binary.read_bytes()
        read_bytes = Path.read_bytes
        reads = []

        def read(path):
            if path == self.binary:
                reads.append(path)
                return expected if len(reads) == 1 else b"not a PE file"
            return read_bytes(path)

        with patch.object(Path, "read_bytes", read), patch.object(PACKAGE.subprocess, "run"):
            PACKAGE.package(self.binary, require_signature=True)
        self.assertEqual(len(reads), 1)
        with ZipFile(self.output) as archive:
            self.assertEqual(archive.read("deckstream.exe"), expected)

    def test_signed_package_contains_the_exact_verified_binary(self):
        expected = self.binary.read_bytes()
        with patch.object(PACKAGE.subprocess, "run") as verify:
            PACKAGE.package(self.binary, require_signature=True)
            verify.assert_called_once()
            command = verify.call_args.args[0]
            self.assertIn(str(self.root / "tools/check-signature.ps1"), command)
            self.assertEqual(command[-3], str(self.binary.resolve()))
            self.assertEqual(command[command.index("-ExpectedSHA256") + 1], hashlib.sha256(expected).hexdigest())
        with ZipFile(self.output) as archive:
            self.assertIsNone(archive.testzip())
            self.assertEqual(archive.read("deckstream.exe"), expected)
            self.assertEqual(archive.read("README.md"), self.source.read_bytes())
            self.assertIn("THIRD-PARTY-NOTICES.txt", archive.namelist())

    def test_unsigned_ci_build_does_not_invoke_signature_tools(self):
        with patch.object(PACKAGE.subprocess, "run") as verify:
            PACKAGE.package(self.binary)
            verify.assert_not_called()
        with ZipFile(self.output) as archive:
            self.assertEqual(archive.read("deckstream.exe"), self.binary.read_bytes())


if __name__ == "__main__":
    unittest.main()
