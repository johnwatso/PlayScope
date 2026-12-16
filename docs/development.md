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

`scripts/preview-ui.sh FOLDER [ARTWORK]` draws the app's windows on a Mac with made-up data, in each theme and accent, and saves them as pictures, to check a design. The pictures in `docs/` (`window.png`, `window-activity.png`, `window-settings.png`) are taken from the real app on Windows instead, so that fonts and game artwork look as they do there.

`raven-src/` is [Raven](https://github.com/oscar-soirey/Raven) 0.3.1 (tag `v0.3.1`), unchanged except that the 5 MB `tools/designer/images/SplashScreenNew.psd` is left out. To update it, replace the whole folder with a newer tag, run `cargo update -p raven-gui` in `app/` and `app/preview/`, and compare the pictures from `preview-ui.sh` before and after.

## Dashboard

```sh
docker build -t playscope:local .
```

Set `PLAYSCOPE_IMAGE=playscope:local`, `INFLUXDB_IMAGE=influxdb:2.7` and `AUTO_UPDATE=0` in `.env`, then run `docker compose up -d --pull never`. Released Compose files replace these development choices with the signed image digests.

`python3 scripts/preview-dashboard.py` runs it with made-up matches, without Docker or a database, at `http://127.0.0.1:3070`. Add a file name to save a picture of the Overview page instead, which is how `docs/dashboard.png` is made, in the dark theme. `docs/dashboard-gpu.png` and `docs/dashboard-games.png` are the `#/gpu` and `#/games` pages, taken with the same Chrome options while it runs.

The dashboard's pages are plain scripts in `web/static/js/`, with no build step. They share one global scope and load in the order `index.html` lists them: `core.js` first, then the charts, header and one file per page under `views/`, and `router.js` last, which starts the page. A new file needs a `<script>` line there; the server adds each file's hash to its link so browsers keep it until it changes, and the tests load the scripts from the same list.

`web/static/echarts.min.js` is a copy of ECharts with only the charts and parts the dashboard uses, listed in `web/echarts/entry.js`. After changing that list or the version in `web/echarts/package.json`, run `scripts/build-echarts.sh` (needs Node.js) and commit the new file.

## Tests

[`checks.yml`](../.github/workflows/checks.yml) runs on every push to `main` and lists every test. These run on any computer with Rust, Python and Node:

```sh
for module in appearance benchmarks week overlay autostart display perf push regions ping steam version agent winhttp recordings; do
  rustc --edition 2021 --test "app/src/$module.rs" -o "/tmp/test-$module" && "/tmp/test-$module"
done
rustc --edition 2021 --test app/tests/settings.rs -o /tmp/test-settings && /tmp/test-settings
python3 -m unittest discover -s web/tests
node --test web/tests/*.test.cjs
```

`python3 scripts/update-regions.py` refreshes the built-in list of server locations.

## Releases

Pushing a `v*` tag builds and tests everything, publishes the dashboard image for AMD64 and ARM64, and creates a release with the installer, the Windows zip, the dashboard's `compose.yaml`, `install.sh`, `env.example` and offline image, checksums, and signed update feeds for Windows and containers. The container manifest records every image digest and the verified Compose checksum. Changes to the app, dashboard or Docker files must add to the [changelog](../CHANGELOG.md).

The release workflow Authenticode-signs the installer before writing the update feed or checksums. `WINDOWS_SIGNING_CERTIFICATE` must contain a base64-encoded PFX whose simple subject name is `PlayScope`, and `WINDOWS_SIGNING_PASSWORD` must contain its password. The workflow requires a trusted RFC 3161 timestamp and checks the same publisher again after downloading the public release asset; signing or verification failure stops publication.

## Old names

PlayScope used to be Hopwatch (the Windows app), Gamestats (the dashboard) and PingPing (the project folder). The `C:\ProgramData\Hopwatch` folder, CSV names, `hopwatch` bucket and `hopwatch_match` / `hopwatch_second` measurements keep those names so that existing data still works.
