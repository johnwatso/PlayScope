## Network health update

- Replaced loss/stall penalty scores with a health percentage: the share of measured intervals meeting both ping ≤100 ms and estimated game-packet loss ≤1%.
- Added an IPv4/IPv6 ICMP probe on a background worker, about once every five seconds during active matches. No blocking on the capture or UI thread.
- Displayed average ICMP ping, estimated loss percentage and probe coverage. Stalls and FPS stay separate from health.
- Excluded unanswered pings and historical captures without the required measurements, rather than inventing a score. Missing ICMP replies are not game-packet loss.
- Saved new telemetry in InfluxDB and a separate local `network-health.csv`, retaining the existing match CSV format.
- New measurements require the updated Windows executable. The Windows build cross-compiles; live ICMP behavior still needs verification on a Windows PC.

## Unreleased

- Added percentage-based per-server network health from packet loss and ICMP ping, with probe coverage, provisional/history labels and best/worst sorting.

- Replaced the game-specific octet list with daily refreshed provider CIDRs, IPv4/IPv6 lookup, persistent caches and an offline fallback. Existing captures gain provider hosting locations without database writes.
- Added Network history by server IP with configurable repeated-loss/stall flags, exposure/session guards and recent-match links.

- Games charts default to equal match spacing so inactive days do not compress the plotted data; elapsed-time spacing remains optional.
- Added native tuning-tag presets, future web tags, and reversible match/session relabelling. Web changes require an editing key and persist separately from InfluxDB.
- Clarified that PresentMon mouse/keyboard input-latency metrics do not measure native controller input-to-photon latency.

- Redesigned dashboard with a desktop sidebar, session chart, responsive match cards and readable metric explanations.
- Driver/profile baseline selection, region filters and filters for the other tuning dimension; session gaps break game trend lines.
- Keyboard sorting and match links, latency coverage, network callouts and expandable raw metrics with minimum/maximum labels.
- Read-only PC diagnostics: known tuning-tool detection, CPU/memory/Windows/power-plan inventory, available fan RPM and GPU fan percentage. Inventory is captured once per match; existing two-second CPU/GPU polling is retained, with motherboard fans polled every ten seconds.
- Diagnostic metadata and available fan timelines in match details. Sensor-read timing is recorded to evaluate overhead on the PC. New diagnostic fields require an updated Windows collector; historical matches are unchanged.
- Added dashboard aggregation/helper checks and PowerShell inventory checks to release validation.

## 0.5.1

The first packaged PlayScope release brings the former Hopwatch Windows collector and Gamestats dashboard together under one name.

### Install

Start with the [installation guide](https://github.com/johnwatso/PlayScope/blob/main/README.md). The Windows client works independently; Python or Docker plus InfluxDB 2.x provides the optional dashboard.

- **Windows x64:** download `playscope-windows-x64.zip` (executable and third-party notices), extract, and run `playscope.exe` as administrator. A standalone executable is also attached.
- **Docker AMD64/ARM64:** `ghcr.io/johnwatso/playscope:0.5.1`. The image digest is in `docker-image.txt`. Private packages require GitHub package access.
- **Standalone Docker AMD64:** load `playscope-docker-linux-amd64.tar.gz` with `gunzip -c ... | docker load`, then set `PLAYSCOPE_IMAGE=playscope:0.5.1` in `.env`.
- **Server configuration:** download `compose.yaml` and `env.example`, copy the latter to `.env`, and follow the guide to create InfluxDB credentials and separate read/write tokens. `README.md` is attached for offline instructions.
- **Verification:** `SHA256SUMS` covers the downloadable installation assets.

### Included

Native server settings with a masked token field, input validation, connection testing, and a first-launch setup window. Existing upload settings are loaded automatically.

Windows tray collector for The Finals and Call of Duty (`cod.exe`), per-second network observations and per-match history, optional PresentMon and hardware sensor integration, and a web dashboard for sessions, matches, drivers, and tuning profiles.

### Limits

The Windows executable is unsigned and requires administrator access for ETW. Optional PresentMon and LibreHardwareMonitor dependencies are downloaded separately. The uploader uses HTTP on a trusted LAN/VPN, and the dashboard has no built-in login. Local history is retained in the legacy Hopwatch data folder and is not automatically backfilled to InfluxDB. This private release does not redeploy existing installations.

### Validation

The release workflow runs collector logic tests, builds the Windows executable, checks imported DLLs, and starts the Docker Compose stack with InfluxDB to exercise the dashboard API. Interactive Windows tray behavior still needs testing on a Windows PC.
