# Working on PlayScope

GitHub is the record of every change. Nothing should exist only on one machine or only on a running server.

- Work on `main`. No long-lived branches and no pull requests unless asked. Commit and push finished work the same day rather than leaving it uncommitted.
- Before pushing, run the tests listed in `.github/workflows/checks.yml` that this machine can run, and `python3 scripts/changelog.py check origin/main`. After pushing, make sure Checks pass; if they fail, fix that first.
- Any change someone would notice gets a line under **Unreleased** in `CHANGELOG.md`, in the same push. Say what is different for the person using it, as a plain bullet under a themed `### <emoji> Heading` (fixes go under `### 🐛 Bug fixes`), and make clear whether it is the dashboard or the Windows app. Keep headings short and literal ("Tuning profiles", not "Tuning profiles that work themselves out"), with no slogans or marketing tone. Checks fail without it.
- Update `README.md` and `docs/` in the same push when setup, settings or behaviour they describe changes. Keep the README to what a new user needs, and put detail in `docs/`.
- For any WebUI work in `web/`, follow `DESIGN.md` (colour tokens, button hierarchy, navigation grouping, chart rules, responsive breakpoints, and WCAG 2.2 AA requirements) and visually verify rendered changes in both Dark and Light appearances.
- Deploy only commits that are on GitHub's `main` with Checks passing. Build the image from that commit, tag it with the short commit id and pass the full id as `VCS_REF`. Never edit files on the server or inside a container.

## Releasing

1. Rename **Unreleased** to `X.Y.Z - YYYY-MM-DD`, add an empty **Unreleased** above it, open the notes with one sentence starting "PlayScope X.Y.Z" that sums up the release (the same style as SwiftBot and SwiftMiner), and set the version in `app/Cargo.toml` and `app/Cargo.lock`. If `compose.yaml` or `.env.example` changed, say so in the notes, because people have to download those themselves.
2. Run `python3 scripts/changelog.py release vX.Y.Z` to check the versions agree and preview the notes.
3. Push, and once Checks pass tag that commit `vX.Y.Z` and push the tag. This publishes the images and the release, and installed Windows apps will offer it as an update, so only do it when asked.

Windows updates are signed with the GitHub secret `UPDATE_SIGNING_KEY`, also in the login Keychain on John's Mac as "PlayScope update signing key". Its public half is in `app/src/updates.rs`. Never replace the key: installed copies would refuse every later update.
