# Building PlayScope

## Windows app

It is cross-compiled on Linux or macOS with Rust, CMake and MinGW-w64.

```sh
# Debian/Ubuntu: sudo apt-get install mingw-w64 cmake nsis
# macOS: brew install mingw-w64 cmake makensis
rustup target add x86_64-pc-windows-gnu
scripts/build-windows.sh     # app/target/x86_64-pc-windows-gnu/release/playscope.exe
scripts/build-amd.sh         # the AMD helper; downloads AMD's ADLX headers, under AMD's licence
scripts/build-installer.sh   # dist/PlayScope-Setup.exe
```

The installer script downloads PresentMon, LibreHardwareMonitor and WinSparkle and checks them against fixed checksums.

`scripts/preview-ui.sh FOLDER [ARTWORK]` draws the app's windows on a Mac or Linux computer with made-up data, in each theme and accent, and saves them as pictures, to check a design. The `docs/preview-*.png` images use this preview with sample data. The preview also checks row expansion, game filtering, transfer details, first-run errors and the live layout at minimum size. The older `docs/window*.png` references were captured on Windows and show native fonts and Steam artwork.

The packages it needs are listed at the top of the script. On Linux it draws in software on a virtual screen, so no desktop or graphics card is needed. Checks run it on every push to `main` and every pull request, and keep the pictures for 30 days as the `app-previews` download at the bottom of the run's page. For before and after pictures of a design change, compare the download from the latest run on `main` with the one from the change.

![Six of the app's pages drawn on Linux in the dark green and light purple looks](preview-pages.png)

The [Windows app design guide](windows-design.md) covers its colours, type, spacing, controls and motion.

`raven-src/` is [Raven](https://github.com/oscar-soirey/Raven) 0.3.1 (tag `v0.3.1`), unchanged except that the 5 MB `tools/designer/images/SplashScreenNew.psd` is left out. To update it, replace the whole folder with a newer tag, run `cargo update -p raven-gui` in `app/` and `app/preview/`, and compare the pictures from `preview-ui.sh` before and after.

### The new window

`app/window/` is the start of a new window that will replace the Raven one. It is a separate test program with sample data, and isn't in the installer. It is drawn with the crates in [`app/smooth/`](../app/smooth/README.md), by Windows' own compositor, so it only runs on Windows.

```bash
cd app/window
cargo test
cargo build --release --target x86_64-pc-windows-gnu
```

On Windows, `playscope-window.exe --shots FOLDER` goes through the pages in dark and light, saves a picture of each and closes. Checks does this on every push, and keeps the program (`window-test`) and the pictures (`window-pictures`) for a week.

## Dashboard

```sh
docker build -t playscope:local .
```

Set `PLAYSCOPE_IMAGE=playscope:local`, `INFLUXDB_IMAGE=influxdb:2.7` and `AUTO_UPDATE=0` in `.env`, then run `docker compose up -d --pull never`. Released Compose files replace these development choices with the signed image digests.

`python3 scripts/preview-dashboard.py` runs it with made-up matches, without Docker or a database, at `http://127.0.0.1:3070`. Add a file name to save a picture of the Overview page instead, which is how `docs/dashboard.png` is made, in the dark theme. `docs/dashboard-gpu.png` and `docs/dashboard-games.png` are the `#/gpu` and `#/games` pages, taken with the same Chrome options while it runs.

The dashboard's pages are plain scripts in `web/static/js/`, with no build step. They share one global scope and load in the order `index.html` lists them: `core.js` first, then the charts, header and one file per page under `views/`, and `router.js` last, which starts the page. A new file needs a `<script>` line there; the server adds each file's hash to its link so browsers keep it until it changes, and the tests load the scripts from the same list.

`web/static/echarts.min.js` is a copy of ECharts with only the charts and parts the dashboard uses, listed in `web/echarts/entry.js`. After changing that list or the version in `web/echarts/package.json`, run `scripts/build-echarts.sh` (needs Node.js) and commit the new file.

## Tuning development

The local analysis and simulated provider live in `app/tuning`. The Windows coordinator uses the existing sampler and Raven window. Run `TUNING_PREVIEW=1 PLAYSCOPE_DATA_DIR="$(mktemp -d)" python3 scripts/preview-dashboard.py` and visit [Tuning](http://127.0.0.1:3070/#/tuning) for synthetic Radeon and GeForce examples. The [validation checklist](tuning.md#physical-validation-checklist) covers gaps between fixtures and hardware. Leave the experimental ADLX code excluded from packaged binaries.

## Tests

[`checks.yml`](../.github/workflows/checks.yml) runs on every push to `main` and lists every test. These run on any computer with Rust, Python and Node:

```sh
cargo test --locked --manifest-path app/Cargo.toml -p playscope-tuning
for module in appearance benchmarks week overlay autostart display nvml diagnostics fancontrol stability perf push regions ping steam stores version agent winhttp recordings; do
  rustc --edition 2021 --test "app/src/$module.rs" -o "/tmp/test-$module" && "/tmp/test-$module"
done
rustc --edition 2021 --test app/tests/settings.rs -o /tmp/test-settings && /tmp/test-settings
python3 -m unittest discover -s web/tests
node --test web/tests/*.test.cjs
```

`python3 scripts/update-regions.py` refreshes the built-in list of server locations.

## Releases

Pushing a `v*` tag builds and tests everything, publishes the dashboard image for AMD64 and ARM64, and creates a release with the installer, the Windows zip, the dashboard's `compose.yaml`, `install.sh`, `env.example` and offline image, checksums, and signed update feeds for Windows and containers. The container manifest records every image digest and the verified Compose checksum. Changes to the app, dashboard or Docker files must add to the [changelog](../CHANGELOG.md).

### Release verification

No Windows certificate is required. Leave both `WINDOWS_SIGNING_CERTIFICATE` and `WINDOWS_SIGNING_PASSWORD` unset for the default release. To enable Authenticode, set both repository secrets with a base64-encoded PFX for publisher `PlayScope` and its password. Partial configuration, a signing failure, an invalid timestamp or an unexpected publisher blocks publication. The signed path also verifies the public installer again on Windows.

The separate `UPDATE_SIGNING_KEY` is always required. Ed25519 signs the final installer for WinSparkle and the container manifest for dashboard updates. After that step the workflow calculates SHA-256 checksums. A separate job attests every release download and the multi-platform image digest using GitHub Actions. It verifies the bundles against the release workflow, tag and commit before creating the GitHub release. The Docker image is pushed first so its digest is available.

For Windows downloads see [Verify the download](windows-app.md#verify-the-download). To check the dashboard image, sign in to GHCR with Docker, set `tag` to the release tag and `image` to the full `web_image` value from that release's `container-release.env`, including the digest.

```sh
gh attestation verify "oci://$image" -R johnwatso/PlayScope --signer-workflow johnwatso/PlayScope/.github/workflows/release.yml --source-ref "refs/tags/$tag" --deny-self-hosted-runners
```

## Old names

PlayScope used to be Hopwatch (the Windows app), Gamestats (the dashboard) and PingPing (the project folder). The `C:\ProgramData\Hopwatch` folder, CSV names, `hopwatch` bucket and `hopwatch_match` / `hopwatch_second` measurements keep those names so that existing data still works.
