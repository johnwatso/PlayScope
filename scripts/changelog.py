#!/usr/bin/env python3
"""Keep CHANGELOG.md in step with the code.

  changelog.py check BASE      fail if PlayScope changed since BASE without a changelog entry
  changelog.py release vX.Y.Z  print that version's notes; fail if a file still names another version
"""
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SHIPPED = ("app/", "amd/", "installer/", "web/", "Dockerfile", "compose.yaml", ".env.example")
NOT_SHIPPED = ("app/tests/", "web/tests/")
VERSIONED = {
    "app/Cargo.toml": 'version = "{}"',
    "app/Cargo.lock": 'name = "playscope"\nversion = "{}"',
}


def needs_entry(paths):
    """The changed files people would notice, or [] when the changelog was updated too."""
    if "CHANGELOG.md" in paths:
        return []
    return [p for p in paths if p.startswith(SHIPPED) and not p.startswith(NOT_SHIPPED)]


def section(text, version):
    """The notes under '## version', without the heading."""
    found = re.search(rf"^## {re.escape(version)}(?: - [^\n]*)?\n(.*?)(?=^## |\Z)", text, re.M | re.S)
    return found.group(1).strip() if found else ""


def release_notes(notes, version, commit):
    """A version's notes as they appear on its GitHub release."""
    repo = "https://github.com/johnwatso/PlayScope"
    return f"""{re.sub("^###", "##", notes, flags=re.M)}

To install or update, follow the [guide]({repo}/blob/v{version}/README.md). `SHA256SUMS` covers the downloads.

[Verify the installer]({repo}/blob/v{version}/docs/windows-app.md#verify-the-download) in PowerShell before opening it.

```powershell
gh attestation verify ./PlayScope-Setup.exe -R johnwatso/PlayScope --signer-workflow johnwatso/PlayScope/.github/workflows/release.yml --source-ref refs/tags/v{version} --deny-self-hosted-runners
```

**Version {version}**

[Release commit]({repo}/commit/{commit})"""


def main(args):
    if len(args) != 2 or args[0] not in ("check", "release"):
        sys.exit(__doc__)
    if args[0] == "check":
        if subprocess.run(["git", "cat-file", "-e", f"{args[1]}^{{commit}}"], cwd=ROOT, capture_output=True).returncode:
            print(f"Nothing to compare with: {args[1]} is not in this history (a first push, or rewritten).")
            return
        diff = subprocess.run(["git", "diff", "--name-only", f"{args[1]}...HEAD"], cwd=ROOT, check=True, capture_output=True, text=True)
        missing = needs_entry(diff.stdout.splitlines())
        if missing:
            sys.exit("Add a line under Unreleased in CHANGELOG.md. Changed without one:\n  " + "\n  ".join(missing))
        return
    version = args[1].removeprefix("v")
    notes = section((ROOT / "CHANGELOG.md").read_text(encoding="utf-8"), version)
    if not notes:
        sys.exit(f"CHANGELOG.md has no notes under '## {version}'")
    stale = [f for f, want in VERSIONED.items() if want.format(version) not in (ROOT / f).read_text(encoding="utf-8")]
    if stale:
        sys.exit(f"These files do not name version {version}: " + ", ".join(stale))
    commit = subprocess.run(["git", "rev-parse", "--short=7", "HEAD"], cwd=ROOT, check=True, capture_output=True, text=True).stdout.strip()
    print(release_notes(notes, version, commit))


if __name__ == "__main__":
    main(sys.argv[1:])
