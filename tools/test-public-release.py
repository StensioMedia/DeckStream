"""Exercise privacy boundaries before producing public distribution artifacts."""
import unittest
from pathlib import Path

from public_release import PUBLIC_FILES, ROOT, public_paths, text_findings


class PublicReleaseTests(unittest.TestCase):
    def test_account_paths_and_private_keys_are_blocked(self):
        self.assertTrue(text_findings("C:/" + "Users/person/.ssh/key"))
        self.assertTrue(text_findings("-----BEGIN " + "OPENSSH PRIVATE KEY-----"))

    def test_live_ip_is_blocked_but_loopback_and_examples_are_allowed(self):
        self.assertTrue(text_findings("server " + ".".join(["8"] * 4)))
        self.assertEqual(text_findings("127.0.0.1 192.0.2.1 198.51.100.1 203.0.113.1"), [])

    def test_export_contains_no_history_evidence_or_operations(self):
        names = {path.relative_to(ROOT).as_posix() for path in public_paths()}
        self.assertTrue(set(PUBLIC_FILES).issubset(names))
        self.assertFalse(any(name.startswith((".git/", "docs/reviews/evidence/", "target/")) for name in names))
        self.assertEqual({name for name in names if name.startswith("docs/reviews/")}, {
            "docs/reviews/mcp-server.md", "docs/reviews/arkitektur-v020.md",
        })
        self.assertNotIn("BYGGPLAN.md", names)
        self.assertNotIn("tools/kora-serverkommando.ps1", names)
        self.assertNotIn("server-scripts/enable-deck-controls.sh", names)
        self.assertTrue(all(not Path(name).is_absolute() for name in names))


if __name__ == "__main__":
    unittest.main()
