import importlib.util
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("changelog", ROOT / "scripts" / "changelog.py")
changelog = importlib.util.module_from_spec(spec)
spec.loader.exec_module(changelog)


class Changelog(unittest.TestCase):
    def test_shipped_changes_need_an_entry(self):
        self.assertEqual(changelog.needs_entry(["web/server.py", "README.md"]), ["web/server.py"])
        self.assertEqual(changelog.needs_entry(["web/server.py", "CHANGELOG.md"]), [])
        self.assertEqual(changelog.needs_entry(["web/tests/test_server.py", "README.md"]), [])

    def test_section_stops_at_the_next_version(self):
        text = "# Changelog\n\n## Unreleased\n\n- new\n\n## 1.2.0 - 2026-01-02\n\n### Added\n\n- a\n\n## 1.1.0 - 2026-01-01\n\n- b\n"
        self.assertEqual(changelog.section(text, "1.2.0"), "### Added\n\n- a")
        self.assertEqual(changelog.section(text, "1.1.0"), "- b")
        self.assertEqual(changelog.section(text, "1.2"), "")


if __name__ == "__main__":
    unittest.main()
