# PlayScope

PlayScope tracks gaming and network performance. A Windows tray app detects your game server, records packet timing and match history, and optionally collects frame times and hardware sensors. An optional web dashboard lets you review sessions, compare drivers and tuning profiles, and watch a live match.

**Start here:** [Download the latest release](https://github.com/johnwatso/PlayScope/releases/latest). You can use the Windows app on its own. The dashboard needs a server and InfluxDB 2.x; setup is below.

## What is supported?

- **Client:** 64-bit Windows. Run as administrator to capture Windows network events (ETW). A Vulkan-capable graphics driver is required for the tray window. The installer is not code-signed.
- **Games:** Steam-installed games are identified from their local manifests and the executable path of the process sending game traffic, including libraries on other drives. No Steam login, API key or internet lookup is needed. The Finals (`Discovery*.exe`) and Call of Duty (`cod.exe`, currently labelled Modern Warfare 4) also retain process-name detection for non-Steam installations. Server regions use provider hosting locations and may be unknown.
- **Dashboard server:** Python 3.10+ with InfluxDB **2.x**, or Docker Compose. The dashboard Docker image supports Linux AMD64 and ARM64. InfluxDB 3 is not compatible with the current Flux queries.
- **Network metrics:** Server address, packet rates, gaps/stalls, and local match history. This is passive monitoring, not a ping/latency probe. A packet gap alone does not prove packet loss or its cause.
- **Optional metrics:** FPS/frame times via PresentMon; temperatures, clocks, power, and driver information via LibreHardwareMonitor.

## 1. Install the Windows app

1. Download `PlayScope-Setup.exe` from the [release page](https://github.com/johnwatso/PlayScope/releases/latest) and run it. It isn't code-signed, so Windows may say it doesn't recognise it: choose **More info → Run anyway**.
2. Choose **Next**, then **Install**. The usual parts are already ticked:

   | Part | What it adds | On by default |
   | --- | --- | --- |
   | Frame rate (PresentMon) | FPS, 1% lows, frame times | Yes |
   | Sensors (LibreHardwareMonitor) | GPU temperature, clocks, power and fans | Yes |
   | AMD tuning detection | Labels matches as stock, undervolted or overclocked on AMD cards | If you have AMD's driver |
   | CPU sensor driver (PawnIO) | CPU temperature and power, motherboard fans | Yes |
   | Start when I sign in | Starts in the system tray, without a Windows prompt each time | Yes |

   PresentMon and LibreHardwareMonitor are inside the installer. AMD tuning detection is a small separate program with its own [terms](amd/EULA.txt), which the installer shows when it is ticked. Choose **I Agree** to include it. PawnIO is a kernel driver, downloaded from [its official release](https://github.com/namazso/PawnIO.Setup/releases) and checked before it runs. Some anti-cheat software may object to it; untick it if yours does.
3. PlayScope appears in the system tray and opens **Server settings** the first time. If you only want local monitoring, leave **Upload gaming and network performance** off and choose **Save settings**. To use a dashboard, see step 3 below.
4. Start a Steam-installed game, The Finals or Call of Duty and join a match. Open the tray window to see the server and recent match statistics.

PlayScope looks for a new version once a day and installs it by itself, only when no game is running. It closes and starts again when it does. To update sooner, choose **Check for updates** from the tray icon. To stop automatic updates, untick them in Server settings. Updates are signed, and one that has been changed is refused. The check contacts GitHub and sends no match data.

To remove PlayScope, use **Settings → Apps**. Your matches and settings are kept, and PawnIO is listed separately because other tools may use it. For an unattended install, run `PlayScope-Setup.exe /S`, adding `/NODRIVER` to leave out PawnIO, or `/AMD` to accept [the AMD helper's terms](amd/EULA.txt) and include it.

Data stays in `C:\ProgramData\Hopwatch` for compatibility with earlier versions:

| File | Contents |
| --- | --- |
| `matches.csv` | One summary per match |
| `hopwatch-seconds.csv` | Per-second network and optional performance metrics |
| `hopwatch-log.txt` | Servers joined and diagnostic messages |
| `push.ini` | Optional dashboard upload configuration |
| `push-queue.lp` | Uploads waiting for the server |
| `frames\` | Optional raw PresentMon frame captures |

The app keeps seven days of CSV/log history. Raw frame captures are capped at approximately 2 GB. Pending uploads are capped at 50 MB; beyond that cap, new uploads may be dropped, while local CSV recording continues.

### Without the installer

Extract `playscope-windows-x64.zip` to a permanent folder and run `playscope.exe` as administrator. For FPS, put the [PresentMon 2.6.0 x64 console build](https://github.com/GameTechDev/PresentMon/releases/tag/v2.6.0) beside it, named `PresentMon.exe`. For sensors, put the DLLs from [LibreHardwareMonitor 0.9.6](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/releases/tag/v0.9.6) (`LibreHardwareMonitor.zip`) in a folder named `lhm` beside it. The dashboard's **Connect this PC** button needs the installer; enter the server settings by hand instead.

If sensors are missing, see `sensors-found.txt` in the data folder. Available sensors depend on your hardware.

### Upgrading from Hopwatch

The installer closes the old app and turns off its scheduled task. The old program folder is left for you to delete. Settings and history carry over, because PlayScope uses the same data folder.

## 2. Set up the dashboard (optional)

The data flow is **Windows app → InfluxDB 2.x → PlayScope dashboard**. Docker runs the dashboard and database, not the Windows collector. Grafana is not required.

### Option A: Docker Compose

Install Docker with the Compose plugin (or Docker Desktop). Download `compose.yaml` and `env.example` from the release into an empty folder, then create your local configuration:

```sh
cp env.example .env
```

If you cloned the repository instead, its template is named `.env.example`; run `cp .env.example .env` from the repository root.

Edit `.env` before starting:

- Set `INFLUX_ADMIN_PASSWORD` to a unique password of at least eight characters.
- Set `INFLUX_ADMIN_TOKEN` to a long random value (for example, the output of `openssl rand -hex 32`).
- For access from another PC, set `INFLUX_BIND_ADDRESS` and `WEB_BIND_ADDRESS` to the server's LAN IP. They default to `127.0.0.1` for local access. Allow the gaming PC through the server firewall on TCP 8086; allow dashboard clients on TCP 3060.

**Choose an image source.** The registry image is `ghcr.io/johnwatso/playscope-dashboard`, and the `latest` tag is the newest release. No sign-in is needed.

You can also load the release's standalone **Linux AMD64** image without registry access:

```sh
gunzip -c playscope-docker-linux-amd64.tar.gz | docker load
# Set PLAYSCOPE_IMAGE in .env to the image name this prints.
```

For ARM64, use the multi-platform registry image or build from source: clone the repository and run `docker compose build web`, then `docker compose up -d --pull never` when starting the full stack. The build uses the image name configured in `.env`.

Then start it:

```sh
docker compose up -d
```

Open **`http://YOUR_SERVER_IP:3060`**. An empty dashboard is expected until you connect a PC and play a match.

The first start creates the database, a read-only token for the dashboard and a write-only token for the gaming PCs. The `tokens` container does this and then stops, which is normal. To use your own tokens, set `INFLUX_READ_TOKEN` and `INFLUX_WRITE_TOKEN` in `.env`; tokens already set there keep working. Named Docker volumes preserve the database and tokens through updates. Do not run `docker compose down -v` unless you intend to delete them. Influx initialization environment variables only apply to a new, empty database; changing them later does not rotate existing credentials.

### Option B: Python and an existing InfluxDB server

Install Python **3.10+** and [InfluxDB OSS 2.x](https://docs.influxdata.com/influxdb/v2/install/). Create an organization, a bucket, and separate read-only/write-only tokens under **Load Data → API Tokens**. Download the release source archive or clone this repository; Python has no extra package requirements.

On Linux/macOS:

```sh
export INFLUX_URL=http://YOUR_INFLUX_SERVER:8086
export INFLUX_ORG=home
export INFLUX_BUCKET=hopwatch
# Set your actual read-only token here, locally.
export INFLUX_TOKEN=YOUR_READ_ONLY_TOKEN
# Optional: your write-only token, for the Connect this PC button.
export INFLUX_WRITE_TOKEN=YOUR_WRITE_ONLY_TOKEN
# Optional: the InfluxDB address gaming PCs should use, if it is not on this server.
export INFLUX_PUBLIC_URL=http://YOUR_INFLUX_SERVER:8086
export PORT=3060
python3 web/server.py
```

In Windows PowerShell:

```powershell
$env:INFLUX_URL = 'http://YOUR_INFLUX_SERVER:8086'
$env:INFLUX_ORG = 'home'
$env:INFLUX_BUCKET = 'hopwatch'
$env:INFLUX_TOKEN = 'YOUR_READ_ONLY_TOKEN'
$env:PORT = '3060'
python web/server.py
```

The server listens on all interfaces; use your firewall to control access. Keep the process running, or configure your OS service manager for persistent use.

### Access and privacy

The dashboard has no built-in login. Use it on a trusted LAN, or put it behind an authenticated HTTPS reverse proxy. Anyone who can open it can also see the write-only upload token, which can add data but not read or delete it. Set `CONNECT_BUTTON=false` in `.env` to stop that and enter the settings on each PC by hand. The Windows uploader currently supports plain HTTP only: keep the Influx write endpoint on a trusted LAN or VPN. Do not expose port 8086 directly to the internet. The web page loads nothing from other sites.

## 3. Connect the Windows app to the dashboard

On the gaming PC, open the dashboard in a browser, go to **PCs** and choose **Connect this PC**. The browser and Windows each ask before opening PlayScope. It opens with the server filled in: check the **PC name**, then choose **Save settings**. Nothing changes until you save, so if a link you didn't expect opens this window, close it.

If InfluxDB isn't at the dashboard's own address on port 8086, set `INFLUX_PUBLIC_URL` in `.env` to the address gaming PCs should use.

### By hand

Open **Server settings** from the tray menu or the main window (it opens automatically on first launch):

1. Enter your **InfluxDB server URL**, **Organization**, **Bucket**, and **Write-only API token**. The token is masked in the form.
2. Set the **PC name**, which is how this PC appears in the dashboard. It starts as the Windows computer name. Every PC needs a different name.
3. Leave the tuning profile on `auto` for AMD GPU detection, or select a manual label such as `stock` or `undervolt`.
4. Click **Test connection**. This confirms write access by adding one `playscope_connection_check` diagnostic point to the bucket; it does not appear as a match.
5. Enable **Upload gaming and network performance** and click **Save settings**. The settings take effect within seconds, and profile changes apply from the next match.

The Windows app configures uploads to an existing InfluxDB server. Database creation and dashboard hosting are covered in step 2. A server is optional; keep uploads off for standalone use.

For advanced users, the same settings are stored in `C:\ProgramData\Hopwatch\push.ini` and remain compatible with older installations:

```ini
enabled=true
url=http://YOUR_SERVER_LAN_IP:8086
org=home
bucket=hopwatch
token=YOUR_WRITE_ONLY_TOKEN
profile=auto
pc=Living room
```

Use your actual organization and bucket if you changed them. The URL must be the InfluxDB server address reachable from the gaming PC, **not** the dashboard port or a Docker service name. Settings reload within seconds. Join a match: per-second metrics appear in the live view, with the match summary after the match ends. Existing local CSV history is not automatically uploaded.

Choose **Auto** in the Windows app’s Server settings to detect AMD GPU tuning, or choose a manual tuning label before a match. The `.exe` uploads the label with the match; the dashboard displays collector labels without overrides. The dashboard compares sessions, matches, games, drivers, and profiles. A gap of 45 minutes starts a new session by default (`SESSION_GAP_MIN` on the server).

### Several gaming PCs

One server can hold any number of gaming PCs. Install the Windows app on each, point them all at the same InfluxDB address and bucket, and give each a different **PC name**. They can share one write-only token, or you can make a token for each so that one can be revoked by itself.

The dashboard then shows a PC picker at the top of every page, keeps each PC's sessions separate, shows every match in progress, and compares PCs under **Compare → PC**. The **PCs** page lists them all.

Versions of the app before PC names upload without one. Those matches appear as `Gaming PC`; set `DEFAULT_PC_NAME` in `.env` to the name that PC uses now, and its old and new matches are shown together. Upper and lower case don't matter. Only one PC can be unnamed, so update the app on every PC before adding a second one. Change a PC's name between matches, not during one. Renaming a PC doesn't rename the matches it has already uploaded.

## Region detection and server history

Region detection uses provider-declared CIDRs from [Google Cloud](https://www.gstatic.com/ipranges/cloud.json) and [Vultr](https://docs.vultr.com/vultr-ip-space). The collector and dashboard refresh the complete public feeds automatically every 24 hours, off their capture/request threads. They retain the last valid cache if offline and ship a generated fallback. Lookups are local; game-server IPs and telemetry are not sent to geolocation services. IPv4, IPv6 and IPv4-mapped IPv6 are supported. Global/anycast ranges without a specific provider location remain unknown. A hosting location is not necessarily the game's official matchmaking-region name.

The dashboard resolves existing captures without rewriting InfluxDB, retains the originally recorded region, and shows the provider source. Region data is cached in the dashboard's persistent data directory; the Windows collector uses `C:\ProgramData\Hopwatch\regions.tsv`. Refresh the checked-in fallback for a release with `python3 scripts/update-regions.py`.

**Network** starts with regions, because many games hand out a new server address almost every match. For each game and region it shows how often lag spikes happen, lost packets per hour, and how many matches were rough. A region is called out only if it has at least 3 matches, 30 minutes and 2 sessions, loses at least 60 packets an hour and 3 times as many as the best region for that game, and still does with its worst match left out.

A **lag spike** is a second in which the game server sent nothing for at least 100 ms and at least three times its usual interval. The first and last 15 seconds of a match are left out, as are moments when the server changes how often it sends, and gaps where a frame hung on the PC in the same second, which are shown separately as the PC freezing (this needs PresentMon). The dashboard works this out from the per-second rows, so it applies to existing history; matches without those rows show no spikes and no rating. Matches are rated **Rough** (one spike a minute or more, or 1% packet loss), **Some lag** (one every four minutes, or 0.1% loss) or **Smooth**. The 100 ms limit is a judgement, not a measurement of what a player feels.

The Windows app's own window, CSV files and the `stall`/`stalls` fields in InfluxDB still use a looser rule, any gap of 50 ms or more (90 ms when the server is sending slowly), so their counts are higher.

Below the regions, servers are listed by game and IP address, combining changing ports. Adjustable thresholds mark repeat problems after at least three matches, fifteen minutes and two sessions, with at least two-thirds of matches crossing the selected rate. Defaults are 60 lag spikes or 60 lost packets an hour. They affect only the display and are remembered in the browser. These observations may originate from the PC, route, connection or server. The background collector probe described below supplies ICMP ping; the web server sends no probes.

The Network view gives a **server avoidance recommendation**, not an arbitrary health score: **Insufficient history**, **No repeated issues**, **Watch**, or **Consider blocking**. Every recommendation includes its evidence and links to comparable other-server matches. The selected date range controls the evidence. Nothing is blocked automatically.

Recommendation policy v1 requires at least 3 loss-measured matches of 3 minutes or longer, 15 minutes total and 2 sessions before judging a server. Older captures with estimated loss counts can support Watch (60 estimated lost packets/hour), but cannot support blocking or a clean bill of health without received-packet totals. Percentage loss is `estimated missing ÷ (received + estimated missing) × 100`; it remains inferred, not confirmed game telemetry.

**Consider blocking** requires at least 5 percentage-measured matches and 30 measured minutes, with at least two-thirds reaching 1% estimated loss across 3 sessions. Percentage measurements must cover at least 80% of recorded capture time. At least 2 sessions, and two-thirds of sessions with peer comparisons, must show cleaner alternatives: other IPs for the same game/session within 90 minutes, with matching tuning tags and graphics drivers, showing at most 0.2% estimated loss and at least a 3× / 0.5 percentage-point improvement. Conflicting peer comparisons within a session prevent that session from counting as a cleaner alternative. Broad problems on other servers are explicitly reported and do not establish a server-specific issue.

Ping is supporting information when available; unanswered ICMP, lag spikes and FPS never cause avoidance advice. The Windows collector sends one small IPv4/IPv6 ICMP echo about every five seconds during active matches on a separate worker, with a 750 ms timeout. ICMP ping is not game RTT. The web UI shows average ping, probe coverage and estimated loss percentage independently. New percentage and ping telemetry requires the updated executable; older captures retain diagnostics and limited recommendations. Data is pushed to InfluxDB and saved separately in `network-health.csv` (7-day retention), preserving `matches.csv`. IPs may host multiple game instances and their quality can change; the recommendation describes your observed connections and cannot establish the cause of a fault.

## Diagnostics and dashboard

**Live** shows a match while it is being played, refreshed every two seconds: frame rate, lag spikes, frame time, latency, temperatures, power and packets over the last 2, 10 or 30 minutes. It starts by itself when a match begins, so you can leave it open on a phone or second screen. With several PCs playing, choose which to watch.

**Compare** sets drivers, tuning profiles or PCs side by side for one game, against a baseline you choose. Filter by region, profile or driver to keep conditions similar. Map, mode and graphics settings are not recorded, so differences are observational. On a match page, drag across any chart to zoom all of them, and double-click to go back. The dashboard's **What the numbers mean** page, linked at the bottom of every page, explains each measurement.

On **Games**, charts space matches evenly by default. **By date** restores proportional gaps.

The Windows app owns tuning labels. **Auto** (the default for new settings) reads AMD ADLX once at match start in a separate process with a ten-second deadline. It detects active automatic GPU/VRAM overclock and GPU undervolt modes. When the driver exposes current and factory-default manual values, lower configured voltage means undervolt and higher maximum GPU/VRAM frequency means overclock. Both can be recorded together. The factory-settings check can confirm `stock`; otherwise the app reports a named preset, `custom tuning`, or `unknown` rather than guessing. The label describes GPU tuning, not CPU tuning, stability, or a measured performance benefit. Existing explicit labels remain manual until you select Auto and save.

AMD detection is a separate program, `playscope-amd.exe`, because AMD's SDK has its own terms. Tick **AMD tuning detection** in the installer to add it; without it, Auto records `unknown`. It does not need LibreHardwareMonitor. It loads the installed AMD ADLX driver from the Windows system directory. Unsupported drivers, non-AMD GPUs, or multiple AMD discrete GPUs produce `unknown`. Older drivers may expose automatic modes but lack manual default values. Configured voltage/frequency values can be offsets on newer GPUs. Raw available settings, defaults, selected GPU and detection status appear in match diagnostics. Change tuning before starting a match; settings are a start-of-match snapshot and changes during a match are not tracked.

Manual tags (`stock`, `undervolt`, `overclock`, `overclock + undervolt`, or custom text) remain available in the app. The dashboard has no label editing API, editing key, password form or label database. Previous web overrides are ignored; recorded collector labels are shown for historical matches. An old `web-data` volume can be kept as a backup but is no longer used. The collector still needs its write-only InfluxDB token for telemetry uploads, and the dashboard uses its existing read-only token.

PresentMon's click-to-photon measurement tracks mouse clicks; its all-input measurement covers keyboard and mouse. Native controller input-to-photon measurement is not available through the current capture path. Display/frame latency remains available and is labelled separately; do not substitute it for controller input latency. See the [PresentMon metric documentation](https://github.com/GameTechDev/PresentMon/blob/main/README-ConsoleApplication.md) and [controller-support request](https://github.com/GameTechDev/PresentMon/issues/366).

The updated Windows collector records the following at match start on a separate helper process:

- CPU model, core/thread count, usable RAM, Windows build and active power-plan name or identifier.
- Known tuning/monitoring tools from Windows uninstall registry entries, plus which known tools are running. Detection covers MSI Afterburner, Fan Control, AMD Software, Ryzen Master, Intel XTU, HWiNFO, GPU Tweak, EVGA Precision, RTSS and LibreHardwareMonitor. Portable tools are detected when their known process is running; installation detection is not exhaustive.
- Available fan RPM readings (up to eight named channels), GPU fan percentage, GPU memory temperature and memory load, alongside existing clocks, voltage, power and temperatures. These require the optional LibreHardwareMonitor library and hardware support.

This is read-only: PlayScope does not change clocks, voltages, fan speeds or curves. Installed tools do not prove that OC/UV is active; Auto uses AMD driver settings, while explicit tuning labels remain manual. The match details page shows the captured diagnostics and available fan timelines. Older matches show that the diagnostic inventory was not recorded.

CPU/GPU/memory sensors retain the existing two-second polling cadence; motherboard fan hardware is updated every ten seconds. Tool detection runs once per match, not on every sample. USB fan-controller and storage probing stay disabled. `sensor_poll_ms` records elapsed sensor-read time so overhead can be evaluated on the gaming PC; zero performance impact is not guaranteed. The helper runs outside the sampler thread at below-normal priority.

`C:\ProgramData\Hopwatch\diagnostics-latest.json` contains the latest inventory locally. With uploads enabled, the allowlisted diagnostic fields and numeric sensor readings are uploaded with match/per-second telemetry. Full software and process lists, usernames, serial numbers and installation paths are not included. Existing matches are not backfilled. Use a newly built Windows executable to collect these fields; updating the web container alone does not update the PC collector.

For a source installation, build the web image from this repository (`PLAYSCOPE_IMAGE=playscope:local docker compose build web`) and start it with `PLAYSCOPE_IMAGE=playscope:local docker compose up -d --no-deps web`. An existing bind mount over `/app` must be removed when switching to the packaged image so that it cannot hide the image's source files. Keep the existing database volumes and environment configuration.

## Updates, backups, and troubleshooting

- **Windows update:** PlayScope installs new versions itself, or run the newer `PlayScope-Setup.exe`. It keeps the parts you chose. Without the installer, exit the tray app, replace `playscope.exe`, then restart it as administrator. Data and settings remain in `C:\ProgramData\Hopwatch`.
- **Docker update:** new dashboard versions are installed once a day by the `updater` container. The foot of the dashboard says when one is out. To update by hand, in the folder with `compose.yaml`, run `docker compose pull`, then `docker compose up -d`. Your matches, tokens and settings are kept.
  - **Turning it off:** the updater needs access to Docker on your server (`/var/run/docker.sock`), which is as powerful as an administrator account. It opens no ports, and the dashboard itself has no such access. If you would rather not run it, set `COMPOSE_PROFILES=` in `.env` and run `docker compose --profile auto-update rm -sf updater`.
  - **Choosing a version:** `PLAYSCOPE_IMAGE` in `.env` decides what `pull` fetches. `:latest` is the newest release, `:0.6` gets fixes to 0.6 only, and `:0.6.0` never changes. To go back, set the older number and run `docker compose up -d`.
  - **When the release notes mention Compose or settings changes,** download the new `compose.yaml` first and add any new settings from `env.example` to your `.env`.
  - **InfluxDB** is never updated automatically. It stays on 2.7 and gets its fixes when you run `docker compose pull`. Don't change it to 3, which PlayScope can't use. Back up first if you change it at all.
  - **Moving from 0.5.1 or earlier:** download the new `compose.yaml`, set `PLAYSCOPE_IMAGE` to `ghcr.io/johnwatso/playscope-dashboard:latest`, and add `COMPOSE_PROFILES=auto-update` for automatic updates.
  For a release tarball, load it, set its local image tag in `.env`, and run `docker compose up -d --pull never`.
- **Back up InfluxDB:** `docker compose exec influxdb influx backup /tmp/playscope-backup`, then `docker compose cp influxdb:/tmp/playscope-backup ./playscope-backup`. Store the backup, your `.env`, and Windows data folder securely.
- **No game detected:** run as administrator and exit any older Hopwatch/PlayScope instance. Steam libraries refresh every 30 seconds; detection requires a readable Steam manifest and permission to query the executable path. Games outside Steam need an existing process-name rule. Only public UDP traffic is captured, and match recording requires at least 20 packets/second for three consecutive seconds. TCP-only, offline and low-traffic games may not produce matches. Steam launchers or tools inside a game installation can also be attributed to that title. Steam shortcuts for non-Steam games are not included. Game-specific stall/loss thresholds may need adjustment for other tick rates.
- **No FPS/sensors:** check helper locations and `hopwatch-log.txt` / `sensors-found.txt`; join a new match after restarting.
- **Live push disabled/unauthorized:** check the LAN address, firewall, bucket/org, `enabled=true`, and write-only token. The tray window shows push state and queued rows. Authentication errors cannot be retried successfully until configuration is fixed.
- **Dashboard empty or showing an error:** check `docker compose logs web influxdb`, check `docker compose logs tokens`, and confirm a new match has been uploaded. Changing `.env` requires recreating the web container with `docker compose up -d web`.
- **Port conflict:** change `WEB_PORT` in `.env`. An existing InfluxDB installation can be used through Option B; do not run a second copy on the same port.

## Build from source

The Windows executable is cross-compiled on Linux/macOS using Rust, CMake, and MinGW-w64. Raven's source and license are vendored in `raven-src/`.

```sh
# Debian/Ubuntu: sudo apt-get install mingw-w64 cmake
# macOS: brew install mingw-w64 cmake
rustup target add x86_64-pc-windows-gnu
scripts/build-windows.sh
scripts/build-amd.sh   # optional AMD helper: downloads AMD's ADLX headers, under AMD's licence
```

Output: `app/target/x86_64-pc-windows-gnu/release/playscope.exe`. To pack it into `dist/PlayScope-Setup.exe`, build the AMD helper too, install NSIS (Debian: `nsis`, Homebrew: `makensis`) and run `scripts/build-installer.sh`, which downloads PresentMon and LibreHardwareMonitor and checks them against fixed checksums. Use a fresh checkout if old CMake build caches contain paths from before the project rename.

Collector logic tests can run on any Rust host:

```sh
for module in week perf push; do
  rustc --edition 2021 --test "app/src/$module.rs" -o "/tmp/test-$module"
  "/tmp/test-$module"
done
rustc --edition 2021 --test app/tests/settings.rs -o /tmp/test-settings
/tmp/test-settings
```

Build the dashboard image with `docker build -t playscope:local .`. Release tags (`v*`) trigger GitHub Actions to test the collector logic, cross-compile Windows, test Docker Compose against InfluxDB, publish AMD64/ARM64 images to GHCR, and create a release with binaries, installation files, image digest, SHA-256 checksums and the signed update feed (`appcast.xml`) that installed copies read.

Changes are listed in [CHANGELOG.md](CHANGELOG.md). Changes to the app, dashboard or Docker files must add to it, and each release publishes its own section.

## Compatibility and project history

PlayScope was previously called Hopwatch (Windows client), Gamestats (dashboard), and PingPing (project folder). Existing data paths, CSV filenames, ETW sessions, the `hopwatch` bucket, and `hopwatch_match` / `hopwatch_second` measurement names remain compatible. Existing deployments are upgraded explicitly; creating a release does not change their containers, hostnames, or scheduled tasks.

## Licence

PlayScope is under the [MIT licence](LICENSE), with these exceptions:

- `raven-src/` is [Raven](raven-src/NOTICE), under the Apache License 2.0, with its own third-party parts.
- `playscope-amd.exe`, the optional AMD helper in releases, is built with AMD's ADLX SDK and has [its own agreement](amd/EULA.txt). Its source in `amd/` is MIT. AMD's SDK is not in this repository.
- The installer includes [other programs](installer/THIRD-PARTY.txt) under their own licences.
