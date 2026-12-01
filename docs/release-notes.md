The first packaged PlayScope release brings the former Hopwatch Windows collector and Gamestats dashboard together under one name.

### Install

Start with the [installation guide](https://github.com/johnwatso/PlayScope/blob/v0.5.1/README.md). The Windows client works independently; Python or Docker plus InfluxDB 2.x provides the optional dashboard.

- **Windows x64:** download `playscope-windows-x64.zip` (executable and third-party notices), extract, and run `playscope.exe` as administrator. A standalone executable is also attached.
- **Docker AMD64/ARM64:** `ghcr.io/johnwatso/playscope:0.5.1`. The image digest is in `docker-image.txt`. Private packages require GitHub package access.
- **Standalone Docker AMD64:** load `playscope-docker-linux-amd64.tar.gz` with `gunzip -c ... | docker load`, then set `PLAYSCOPE_IMAGE=playscope:0.5.1` in `.env`.
- **Server configuration:** download `compose.yaml` and `.env.example`, copy the latter to `.env`, and follow the guide to create InfluxDB credentials and separate read/write tokens. `README.md` is attached for offline instructions.
- **Verification:** `SHA256SUMS` covers the downloadable installation assets.

### Included

Native server settings with a masked token field, input validation, connection testing, and a first-launch setup window. Existing upload settings are loaded automatically.

Windows tray collector for The Finals and Call of Duty (`cod.exe`), per-second network observations and per-match history, optional PresentMon and hardware sensor integration, and a web dashboard for sessions, matches, drivers, and tuning profiles.

### Limits

The Windows executable is unsigned and requires administrator access for ETW. Optional PresentMon and LibreHardwareMonitor dependencies are downloaded separately. The uploader uses HTTP on a trusted LAN/VPN, and the dashboard has no built-in login. Local history is retained in the legacy Hopwatch data folder and is not automatically backfilled to InfluxDB. This private release does not redeploy existing installations.

### Validation

The release workflow runs collector logic tests, builds the Windows executable, checks imported DLLs, and starts the Docker Compose stack with InfluxDB to exercise the dashboard API. Interactive Windows tray behavior still needs testing on a Windows PC.
