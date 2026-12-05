#!/usr/bin/env python3
"""Signs the Windows installer and writes the update feed that WinSparkle reads.

  appcast.py vX.Y.Z PlayScope-Setup.exe PRIVATE_KEY.pem > appcast.xml

The key must match PUBLIC_KEY in app/src/updates.rs, or installed copies would refuse the update.
Needs OpenSSL 3 (set OPENSSL if it isn't the one on PATH).
"""
import base64
import html
import os
import re
import subprocess
import sys
from email.utils import formatdate
from pathlib import Path
from xml.sax.saxutils import escape, quoteattr

sys.path.insert(0, str(Path(__file__).parent))
import changelog

OPENSSL = os.environ.get("OPENSSL", "openssl")
DOWNLOADS = "https://github.com/johnwatso/PlayScope/releases/download"


def openssl(*args) -> bytes:
    return subprocess.run([OPENSSL, *map(str, args)], check=True, capture_output=True).stdout


def public_key(key) -> str:
    return base64.b64encode(openssl("pkey", "-in", key, "-pubout", "-outform", "DER")[-32:]).decode()


def sign(key, file) -> str:
    return base64.b64encode(openssl("pkeyutl", "-sign", "-rawin", "-inkey", key, "-in", file)).decode()


def notes_html(notes: str) -> str:
    """A changelog section as HTML, for the Windows app's update window."""
    out, in_list = [], False
    for line in notes.splitlines():
        text = re.sub(r"`([^`]+)`", r"<code>\1</code>", re.sub(r"\*\*([^*]+)\*\*", r"<b>\1</b>", html.escape(line.lstrip("#- "), quote=False)))
        text = re.sub(r"\[([^\]]+)\]\((https://[^)\s\"]+)\)", r'<a href="\2">\1</a>', text)
        if line.startswith("- ") != in_list and (line.startswith("- ") or line.strip()):
            in_list = not in_list
            out.append("<ul>" if in_list else "</ul>")
        if line.startswith("- "):
            out.append(f"<li>{text}</li>")
        elif line.strip():
            out.append(f"<h3>{text}</h3>" if line.startswith("#") else f"<p>{text}</p>")
    return "\n".join(out + ["</ul>"] * in_list)


# WinSparkle shows the notes in a web view whose background can follow the dark Windows theme while the text stays black,
# so the page sets both itself. Without prefers-color-scheme support (the older Internet Explorer view) it stays light.
NOTES_STYLE = """
html { background: #ffffff; color: #1b1b1b; }
body { font: 14px/1.45 "Segoe UI", system-ui, sans-serif; margin: 12px 16px; }
h3 { font-size: 15px; margin: 16px 0 4px; }
ul { margin: 4px 0; padding-left: 20px; }
li { margin: 3px 0; }
a { color: #0a5cc2; }
code { font: 13px Consolas, monospace; background: #eeeeee; padding: 0 3px; border-radius: 3px; }
@media (prefers-color-scheme: dark) {
  html { background: #202020; color: #e8e8e8; }
  a { color: #75b6ff; }
  code { background: #333333; }
}
"""


def notes_page(body: str) -> str:
    """The notes as a whole page with its own colours, readable in both Windows themes."""
    return ('<!DOCTYPE html><html><head><meta charset="utf-8"><meta name="color-scheme" content="light dark">'
            f"<style>{NOTES_STYLE}</style></head><body>\n{body}\n</body></html>")


def feed(version: str, url: str, signature: str, length: int, notes: str) -> str:
    # /S installs without questions, keeping the parts already chosen; /UPDATE starts PlayScope again afterwards.
    return f"""<?xml version="1.0" encoding="utf-8"?>
<rss version="2.0" xmlns:sparkle="http://www.andymatuschak.org/xml-namespaces/sparkle">
  <channel>
    <title>PlayScope</title>
    <item>
      <title>PlayScope {escape(version)}</title>
      <pubDate>{formatdate()}</pubDate>
      <sparkle:version>{escape(version)}</sparkle:version>
      <description>{escape(notes)}</description>
      <enclosure url={quoteattr(url)} sparkle:edSignature={quoteattr(signature)} length="{length}" sparkle:os="windows-x64" sparkle:installerArguments="/S /UPDATE" type="application/octet-stream"/>
    </item>
  </channel>
</rss>
"""


def main(args):
    if len(args) != 3:
        sys.exit(__doc__)
    version, installer, key = args[0].removeprefix("v"), Path(args[1]), args[2]
    expected = re.search(r'PUBLIC_KEY: &str = "(.+?)"', (changelog.ROOT / "app/src/updates.rs").read_text(encoding="utf-8")).group(1)
    if public_key(key) != expected:
        sys.exit("This key does not match PUBLIC_KEY in app/src/updates.rs. Installed copies would refuse the update.")
    notes = changelog.section((changelog.ROOT / "CHANGELOG.md").read_text(encoding="utf-8"), version)
    print(feed(version, f"{DOWNLOADS}/v{version}/{installer.name}", sign(key, installer), installer.stat().st_size, notes_page(notes_html(notes))), end="")


if __name__ == "__main__":
    main(sys.argv[1:])
