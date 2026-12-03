# Working on PlayScope

GitHub is the record of every change. Nothing should exist only on one machine or only on a running server.

- Work on `main`. No long-lived branches and no pull requests unless asked. Commit and push finished work the same day rather than leaving it uncommitted.
- Before pushing, run the tests listed in `.github/workflows/checks.yml` that this machine can run, and `python3 scripts/changelog.py check origin/main`. After pushing, make sure Checks pass; if they fail, fix that first.
- Any change someone would notice gets a line under **Unreleased** in `CHANGELOG.md`, in the same push. Say what is different for the person using it, under Dashboard or Windows app. Checks fail without it.
- Update `README.md` in the same push when setup, settings or behaviour it describes changes.
- Deploy only commits that are on GitHub's `main` with Checks passing. Build the image from that commit, tag it with the short commit id and pass the full id as `VCS_REF`. Never edit files on the server or inside a container.

## Releasing

1. Rename **Unreleased** to `X.Y.Z - YYYY-MM-DD`, add an empty **Unreleased** above it, and set the version in `app/Cargo.toml`, `app/Cargo.lock`, `compose.yaml`, `.env.example` and `README.md`.
2. Run `python3 scripts/changelog.py release vX.Y.Z` to check the versions agree and preview the notes.
3. Push, and once Checks pass tag that commit `vX.Y.Z` and push the tag. This publishes the images and the release, so only do it when asked.
