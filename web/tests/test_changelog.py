import importlib.util
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("changelog", ROOT / "scripts" / "changelog.py")
changelog = importlib.util.module_from_spec(spec)
spec.loader.exec_module(changelog)
spec = importlib.util.spec_from_file_location("appcast", ROOT / "scripts" / "appcast.py")
appcast = importlib.util.module_from_spec(spec)
spec.loader.exec_module(appcast)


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


    def test_windows_update_window_shows_only_windows_notes(self):
        notes = "### Dashboard\n\n- web\n\n### Windows app\n\n#### Added\n\n- **New** `a<b`\n- two\n\n#### Fixed\n\n- [x](https://e.com)\n"
        self.assertEqual(appcast.windows_notes(notes), '<h3>Added</h3>\n<ul>\n<li><b>New</b> <code>a&lt;b</code></li>\n<li>two</li>\n</ul>\n'
                         '<h3>Fixed</h3>\n<ul>\n<li><a href="https://e.com">x</a></li>\n</ul>')
        self.assertIn("No changes", appcast.windows_notes("### Dashboard\n\n- web\n"))


if __name__ == "__main__":
    unittest.main()
