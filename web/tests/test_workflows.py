import json
import os
import re
import shutil
import subprocess
import tempfile
import textwrap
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


    @unittest.skipUnless(shutil.which("bash"), "release verification runs on Linux")
    def test_files_and_image_must_verify_before_publication(self):
        workflow = (ROOT / ".github/workflows/release.yml").read_text(encoding="utf-8")
        publish = workflow.split("\n  publish:\n")[1].split("\n  try-it:")[0]
        self.assertEqual(publish.count("uses: actions/attest@"), 2)
        self.assertIn("subject-path: 'dist/*'", publish)
        self.assertIn("subject-digest: ${{ needs.docker.outputs.digest }}", publish)
        self.assertIn("push-to-registry: true", publish)
        self.assertNotIn("continue-on-error", publish)
        verify, release = publish.split("      - name: Publish release")
        self.assertIn("gh release create", release)
        script = textwrap.dedent(verify.split("      - name: Verify provenance before publishing")[1].split("run: |\n")[1])
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "dist").mkdir()
            for name in ("PlayScope-Setup.exe", "playscope-windows-x64.zip", "SHA256SUMS", "playscope-docker-linux-amd64.tar.gz"):
                (root / "dist" / name).touch()
            files = {"dist/" + f.name for f in (root / "dist").iterdir()}
            digest = "sha256:" + "a" * 64
            image = "oci://ghcr.io/johnwatso/playscope-dashboard@" + digest
            # Record CLI arguments and simulate a failed signature check on demand.
            cli = root / "gh"
            cli.write_text("""#!/usr/bin/env python3
import json, os, sys
with open("calls", "a") as log:
    print(json.dumps(sys.argv[1:]), file=log)
sys.exit(sys.argv[3] == os.environ["FAIL"])
""")
            cli.chmod(0o755)
            env = dict(os.environ, PATH=directory + os.pathsep + os.environ["PATH"],
                       GITHUB_REPOSITORY="johnwatso/PlayScope", GITHUB_REF="refs/tags/v1.2.3",
                       GITHUB_SHA="b" * 40, DIGEST=digest, FILE_BUNDLE="files", IMAGE_BUNDLE="image")
            def run(fail=""):
                return subprocess.run(["bash", "-eo", "pipefail", "-c", script],
                                      env=dict(env, FAIL=fail), cwd=root).returncode
            self.assertEqual(run(), 0)
            calls = [json.loads(line) for line in (root / "calls").read_text().splitlines()]
            self.assertEqual({call[2] for call in calls}, files | {image})
            for call in calls:
                self.assertEqual(call[:2], ["attestation", "verify"])
                for option, expected in [("--bundle", "image" if call[2] == image else "files"),
                                         ("-R", "johnwatso/PlayScope"),
                                         ("--signer-workflow", "johnwatso/PlayScope/.github/workflows/release.yml"),
                                         ("--source-ref", env["GITHUB_REF"]), ("--source-digest", env["GITHUB_SHA"])]:
                    self.assertEqual(call[call.index(option) + 1], expected)
                self.assertIn("--deny-self-hosted-runners", call)
            self.assertNotEqual(run("dist/PlayScope-Setup.exe"), 0)
            self.assertNotEqual(run(image), 0)


if __name__ == "__main__":
    unittest.main()
