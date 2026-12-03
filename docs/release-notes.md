## Unreleased

- Replaced numerical network health with evidence-based server avoidance recommendations: Insufficient history, No repeated issues, Watch and Consider blocking. Blocking advice requires repeated estimated percentage loss across multiple sessions and cleaner other-server comparisons, with missing-data and broad-connection-issue guards.
- Added recommendation reasons, comparison match links, attention sorting and a Watch / Consider blocking filter. Diagnostic flags remain separate and do not change recommendations.
- Retained average ICMP ping, probe coverage and estimated loss percentage as independent metrics. Missing ping, stalls and FPS never cause avoidance advice. Older loss counts can support Watch but cannot support blocking.
- Added a low-frequency background IPv4/IPv6 ping collector and received-packet totals. New telemetry requires the updated Windows executable; native probe runtime still needs Windows verification.

- Replaced the game-specific octet list with daily refreshed provider CIDRs, IPv4/IPv6 lookup, persistent caches and an offline fallback. Existing captures gain provider hosting locations without database writes.
- Added Network history by server IP with configurable repeated-loss/stall flags, exposure/session guards and recent-match links.

- Games charts default to equal match spacing so inactive days do not compress the plotted data; elapsed-time spacing remains optional.
- Tuning labels are owned and uploaded by the Windows app. Added read-only automatic AMD GPU OC/UV detection; removed dashboard label editing, editing keys and web overrides.
- Clarified that PresentMon mouse/keyboard input-latency metrics do not measure native controller input-to-photon latency.

- Redesigned dashboard with a desktop sidebar, session chart, responsive match cards and readable metric explanations.
- Driver/profile baseline selection, region filters and filters for the other tuning dimension; session gaps break game trend lines.
- Keyboard sorting and match links, latency coverage, network callouts and expandable raw metrics with minimum/maximum labels.
- Read-only PC diagnostics: known tuning-tool detection, CPU/memory/Windows/power-plan inventory, available fan RPM and GPU fan percentage. Inventory is captured once per match; existing two-second CPU/GPU polling is retained, with motherboard fans polled every ten seconds.
- Diagnostic metadata and available fan timelines in match details. Sensor-read timing is recorded to evaluate overhead on the PC. New diagnostic fields require an updated Windows collector; historical matches are unchanged.
- Added dashboard aggregation/helper checks and PowerShell inventory checks to release validation.

- Several gaming PCs can share one dashboard. Each PC has a name in Server settings (the Windows computer name by default), uploaded as a `pc` tag. Adds a PC picker, a PCs page, comparison by PC, per-PC sessions and simultaneous live matches. Set `DEFAULT_PC_NAME` to name matches uploaded by earlier versions. Needs the updated Windows app on each PC.
- Rebuilt the web interface: plainer layout, one text and colour system with nothing below 12px, no external fonts, and charts with a single axis each. Drivers and Profiles are now one Compare page; old links redirect.
- "Stalls" are now "lag spikes", shown as how often they happen ("every 1m 12s") with a Smooth / Some lag / Rough rating per match and a timeline whose bar height is how long the server went quiet. Stored field names are unchanged.
- Added a Live page that charts a match while it is being played, for any PC, refreshed every two seconds. Overview opens with the latest session.
- Network leads with regions and points out one that repeatedly loses far more packets than another.
- Fixed: a PC status light that was always green, latency labelled as display latency when that was not measured, averages skewed by a few odd mouse-click readings, chart zoom that didn't work as described, and slow pages replacing the one you had moved on to.
- Database errors in the dashboard now say which setting to check.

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
