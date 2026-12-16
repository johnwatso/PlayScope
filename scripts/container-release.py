#!/usr/bin/env python3
"""Render immutable container release files and sign their digest manifest.

  container-release.py render VERSION WEB UPDATER VERIFIER INFLUXDB CLOUDFLARED OUT
  container-release.py sign MANIFEST PRIVATE_KEY SIGNATURE

Every image argument is a sha256 digest. Release tags remain useful for discovery, but neither
the installer nor the updater grants a tagged image access to credentials or the Docker API.
"""
import base64
import hashlib
import re
import shutil
import sys
from pathlib import Path

import appcast


ROOT = Path(__file__).resolve().parent.parent
ZERO = "0" * 64
IMAGES = {
    "web_image": "ghcr.io/johnwatso/playscope-dashboard",
    "updater_image": "docker:cli",
    "verifier_image": "alpine/openssl",
    "influxdb_image": "influxdb:2.7",
    "cloudflared_image": "cloudflare/cloudflared",
}
PLACEHOLDERS = {name: f"{repository}@sha256:{ZERO}" for name, repository in IMAGES.items()}
EXPECTED_COMPOSE_USES = {
    "web_image": 1,
    "updater_image": 1,
    "verifier_image": 1,
    "influxdb_image": 3,
    "cloudflared_image": 1,
}


def update_public_keys() -> tuple[str, str]:
    raw = re.search(
        r'PUBLIC_KEY: &str = "(.+?)"',
        (ROOT / "app/src/updates.rs").read_text(encoding="utf-8"),
    ).group(1)
    der = base64.b64encode(bytes.fromhex("302a300506032b6570032100") + base64.b64decode(raw, validate=True)).decode()
    return raw, der


def immutable(repository: str, digest: str) -> str:
    if not re.fullmatch(r"sha256:[0-9a-f]{64}", digest):
        raise SystemExit(f"Not an immutable image digest: {digest!r}")
    return f"{repository}@{digest}"


def replace_exact(text: str, old: str, new: str, count: int, path: str) -> str:
    if text.count(old) != count:
        raise SystemExit(f"Expected {count} release placeholder(s) for {old} in {path}")
    return text.replace(old, new)


def render(args: list[str]) -> None:
    if len(args) != 7:
        raise SystemExit(__doc__)
    version, *digests, output = args
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]*", version):
        raise SystemExit(f"Unsafe release version: {version!r}")
    refs = {name: immutable(repository, digest) for (name, repository), digest in zip(IMAGES.items(), digests)}
    destination = Path(output)
    destination.mkdir(parents=True, exist_ok=True)

    compose = (ROOT / "compose.yaml").read_text(encoding="utf-8")
    _, public_der = update_public_keys()
    if compose.count(public_der) != 1:
        raise SystemExit("compose.yaml does not contain the Windows updater's Ed25519 public key")
    for name, ref in refs.items():
        compose = replace_exact(compose, PLACEHOLDERS[name], ref, EXPECTED_COMPOSE_USES[name], "compose.yaml")
    if f"sha256:{ZERO}" in compose:
        raise SystemExit("An unrendered image placeholder remains in compose.yaml")
    (destination / "compose.yaml").write_text(compose, encoding="utf-8")

    installer = (ROOT / "install.sh").read_text(encoding="utf-8")
    if installer.count(public_der) != 1:
        raise SystemExit("install.sh does not contain the Windows updater's Ed25519 public key")
    installer = replace_exact(installer, PLACEHOLDERS["verifier_image"], refs["verifier_image"], 1, "install.sh")
    (destination / "install.sh").write_text(installer, encoding="utf-8")
    shutil.copymode(ROOT / "install.sh", destination / "install.sh")

    compose_hash = hashlib.sha256(compose.encode()).hexdigest()
    fields = {"version": version, **refs, "compose_sha256": compose_hash}
    manifest = "".join(f"{name}={value}\n" for name, value in fields.items())
    (destination / "container-release.env").write_text(manifest, encoding="utf-8")


def sign(args: list[str]) -> None:
    if len(args) != 3:
        raise SystemExit(__doc__)
    manifest, key, signature = map(Path, args)
    expected, _ = update_public_keys()
    if appcast.public_key(key) != expected:
        raise SystemExit("This key does not match the public update key; container releases would refuse it.")
    encoded = base64.b64encode(appcast.openssl("pkeyutl", "-sign", "-rawin", "-inkey", key, "-in", manifest)).decode()
    signature.write_text(encoded + "\n", encoding="ascii")


def main(args: list[str]) -> None:
    if not args:
        raise SystemExit(__doc__)
    if args[0] == "render":
        render(args[1:])
    elif args[0] == "sign":
        sign(args[1:])
    else:
        raise SystemExit(__doc__)


if __name__ == "__main__":
    main(sys.argv[1:])
