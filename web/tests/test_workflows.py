import re
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]


class Workflows(unittest.TestCase):
    def test_release_actions_are_pinned_to_commits(self):
        workflow = (ROOT / ".github/workflows/release.yml").read_text(encoding="utf-8")
        action_refs = re.findall(r"^\s*(?:-\s+)?uses:\s+(\S+)", workflow, re.MULTILINE)
        self.assertTrue(action_refs)
        for action_ref in action_refs:
            with self.subTest(action=action_ref):
                self.assertRegex(action_ref, r"^[^@\s]+@[0-9a-f]{40}$")


if __name__ == "__main__":
    unittest.main()
