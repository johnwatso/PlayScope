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

    def test_release_notes_have_a_footer_and_larger_headings(self):
        notes = changelog.release_notes("PlayScope 1.2.0 is new.\n\n### 🚀 A\n\n- b ### c", "1.2.0", "abc1234")
        self.assertTrue(notes.startswith("PlayScope 1.2.0 is new.\n\n## 🚀 A\n\n- b ### c\n\n"))
        self.assertIn("/blob/v1.2.0/README.md", notes)
        self.assertIn("gh attestation verify ./PlayScope-Setup.exe -R johnwatso/PlayScope", notes)
        self.assertIn("--signer-workflow johnwatso/PlayScope/.github/workflows/release.yml --source-ref refs/tags/v1.2.0", notes)
        self.assertTrue(notes.endswith("**Version 1.2.0**\n\n[Release commit](https://github.com/johnwatso/PlayScope/commit/abc1234)"))

    def test_update_window_notes_are_html(self):
        notes = "New.\n\n### 🚀 A\n\n- **New** `a<b`\n- two\n\n### 🐛 Bug fixes\n\n- [x](https://e.com)\n"
        self.assertEqual(appcast.notes_html(notes), '<p>New.</p>\n<h3>🚀 A</h3>\n<ul>\n<li><b>New</b> <code>a&lt;b</code></li>\n<li>two</li>\n</ul>\n'
                         '<h3>🐛 Bug fixes</h3>\n<ul>\n<li><a href="https://e.com">x</a></li>\n</ul>')


    def test_update_window_notes_set_their_own_colours_for_both_themes(self):
        page = appcast.notes_page("<p>New.</p>")
        self.assertTrue(page.startswith("<!DOCTYPE html>") and "<body>\n<p>New.</p>\n</body>" in page)
        light, dark = page.split("@media (prefers-color-scheme: dark)")
        for part in (light, dark):
            self.assertRegex(part, r"html \{ background: #[0-9a-f]{6}; color: #[0-9a-f]{6}; \}")
        self.assertIn('content="light dark"', page)


if __name__ == "__main__":
    unittest.main()
