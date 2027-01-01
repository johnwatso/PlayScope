# Dashboard

Use **Tuning** to select a PC and GPU, compare settings within one workload, follow a guided session or review an incident. The dashboard can only change its own records. See [Tuning Assistant](tuning.md#use-the-dashboard) for examples and upgrade notes.

## Installing

In a terminal on an always-on Linux computer or Mac with Docker, such as a home server, run this. It doesn't work in Windows PowerShell, and running the dashboard on Windows hasn't been tested.

```sh
curl -fsSL https://github.com/johnwatso/PlayScope/releases/latest/download/install.sh | sh
```

[The script](../install.sh) checks that Docker is running, verifies the signed container manifest and `compose.yaml`, then installs only the image digests named there. It keeps the previous configuration and containers if verification fails. Running it again updates everything, including InfluxDB 2.7 and `compose.yaml`, and keeps your matches and `.env`. If `compose.yaml` changed, the previous one is kept as `compose.yaml.old`.

- To connect a gaming PC, open the dashboard on that PC, go to **Settings → Upload tokens**, create a token and choose **Connect this PC**.
- To use another folder, put `PLAYSCOPE_DIR` before `sh`: `... | PLAYSCOPE_DIR=/srv/playscope sh`
- If the page doesn't load from another device, allow port 3060 through the server's firewall.

### On a Mac

It has been tested with [OrbStack](https://orbstack.dev). Open OrbStack once before running the command, so that `docker` works in the terminal.

- In OrbStack's settings, keep it starting at login and keep ports available to other devices on the network. Otherwise the dashboard stops after a restart, or only opens on the Mac itself.
- Stop the Mac from sleeping. While it sleeps the dashboard can't be opened, and gaming PCs keep their matches and send them when it wakes.
- OrbStack lists five containers under `playscope`. `secrets` and `tokens` run once and then stop, which is normal.

### Without the install script

```sh
mkdir playscope && cd playscope
curl -fLO https://github.com/johnwatso/PlayScope/releases/latest/download/compose.yaml
docker compose up -d
```

Then open `http://YOUR_SERVER_IP:3060`.

In Portainer and similar, paste the contents of [`compose.yaml`](https://github.com/johnwatso/PlayScope/releases/latest/download/compose.yaml) as a new stack. Set `AUTO_UPDATE=0` and update from there instead, because the updater can't read a file that Portainer keeps to itself.

## How it fits together

The Windows app sends data to InfluxDB 2.x, and the dashboard reads it from there. Docker Compose runs both, on Linux AMD64 or ARM64. InfluxDB 3 does not work.

## Finding your way around

Use the search icon or **Ctrl+K** (**⌘K** on Mac) to find games, PCs, servers and visible recordings across all dates. On desktop, use the button at the bottom of the sidebar to show or hide navigation labels. PlayScope remembers this separately for each dashboard style. Phones have shortcuts along the bottom. Use the expand button on a chart to fill the window and **Esc** to return.

The green light next to the PC name means the Windows app checked in within the last 30 seconds, even if it’s idle. **All PCs** shows green when any PC has checked in. For the last successful upload and pending rows, see **System health**.

On **Overview**, choose **Edit cards** to hide or move metrics by dragging or using the arrows. **Play activity** groups the selected recordings by their start date in your browser’s time zone, up to 12 weeks. Select a day for play time and games. For longer ranges, the weekly comparison covers today and the previous six days against the seven days before that. Average FPS is weighted by recorded time. Each **Personal best** opens the recording with the highest average FPS for that game in the selection.

On **Servers**, choose a pin to filter by hosting region, or a card for one game in a region. Locations are approximate. The ring in the centre marks a city in your browser’s time zone, such as Auckland for mainland New Zealand. The browser does this locally without GPS or an external lookup. If it can’t place the time zone, you’ll see the standard world view. The map uses a local copy of [Natural Earth land outlines](https://www.naturalearthdata.com/downloads/110m-physical-vectors/110m-land/). Regions without a known location stay in the list. Connection history separates measured and estimated ping. Select a point to open the recording. Open an address to add a favourite, name or note for that game. **Connection preferences** controls which repeated readings the filter includes. [Server advice](measurements.md#server-advice) uses its own rules.

Card layouts, server favourites, names, notes and saved comparison selections live in the current browser. Clearing its site data removes them.

## System health

**System health** shows dashboard uptime, version and update status. It checks access to the InfluxDB bucket and shows retention when the read token can see it. The updater in the new `compose.yaml` measures database directory size hourly. The new `install.sh` reports the time and size of the last full backup it completed. This record does not track copies deleted or moved later. Older installations can show **Not reported**.

PC check-ins are self-reported. The dashboard keeps the latest report in memory for up to a day or until it restarts. Queue and upload details need an updated Windows app. Sensor coverage comes from the last visible recording on each PC. A missing reading can also mean the sensor is unsupported. Choose **Refresh** for a new report.

## Session history

Overview shows the most recently finished recording in the current date range, PC, game and recording type. **View recording** opens its full timeline. When the summary reports stutters, estimated slow seconds, lag spikes or likely PC freezes, **Explore key moments** opens the charts at the first highlighted timestamp.

On a recording, **Key moments** lists up to three [notable interruptions](measurements.md#key-moments). Choose an elapsed time to focus every chart on the same second, with up to ten seconds of context on either side. Copy the address to share that time with someone who has dashboard access. **Reset zoom** restores the whole timeline. FPS drops are detected when the timeline loads, so they can appear here even when **Explore key moments** was unavailable on Overview.

Overview groups recordings by PC and breaks between games. Filtering by game or recording type keeps those groups together. Session links remember those filters, including after a reload. Choose **Show full session** to see the other visible recordings. Hidden recordings stay out of the totals.

**What changed** holds tuning and game version constant when comparing drivers, and uses the corresponding Compare rules for profiles and game versions. When several settings changed together, a single observation explains why their effects are hard to separate. Temperature alerts link to the recording that reached the peak.

On an individual recording, **Save image** downloads a PNG summary including the game and time. It leaves out the PC name, server address and notes.

On an individual recording, **Delete** permanently removes its dashboard readings, summary and notes. A retry can finish a partial deletion. If an old recording without a PC tag overlaps another PC’s data and PlayScope cannot safely separate them, it refuses deletion. Enable **Notes and tags** in Settings and hide the recording instead.

## Display settings and comparisons

Open a recording for **Display and sync**: output resolution and refresh, Windows HDR where available, the game’s V-Sync request, and FreeSync readings where the AMD helper could identify the monitor. Unknown readings are shown separately from off or unsupported; actual VRR activity is not measured.

**Compare → Before and after** uses all visible dates for the selected game. Pick two recordings or two non-overlapping date ranges, or pick one PC and a recorded driver or hardware change. Each change compares consecutive groups with known readings, so a rollback gets its own entry. Check the other differences listed beside the results. **Save comparison** remembers the selection and recalculates it from available recordings when reopened.

The matched tabs in **Compare** set one driver, tuning profile, PC or game version of a game against another, like-for-like: only recordings made under the same conditions are compared, and the panel lists what was matched and what was left out. See [how comparisons work](measurements.md#comparisons). **Refine** narrows the page to one tuning profile, driver, output configuration or game version by hand.

Output settings are shown as badges: the resolution (named, such as **1440p** or **UWQHD**, when it matches a common mode exactly, otherwise its size), refresh rate, HDR, FreeSync and the game's VSync request. Green means on; **?** means the reading is unknown, which is kept separate from off. Hover or focus a badge for the exact value. The resolution is the output's, not the game's render resolution. Older recordings show **Output not recorded**. [Measurement details](measurements.md#display-and-sync).

## Game versions

Each recording shows the version of the game it was played on, from Windows app versions after 0.11.0. It is the version written in the game's program file. If a game keeps the same version there across Steam updates, Steam's build number is added, as in `2.21 (build 16438211)`; a game with no version in its file is shown by its Steam build alone. Older recordings show **Not recorded**.

On **Games**, a dashed line on each game's FPS chart marks where a new version was first played. **Compare → Game version** shows each version against a baseline version. It matches the PC, driver, tuning and output settings automatically, although the game mode, map or other conditions can still explain a difference.

## Appearance

Open **Settings → Dashboard style** or use the gear beside the PC name to switch styles. **Glass** is the default, with a soft gradient, translucent panels and a floating desktop sidebar. **Classic** restores the original layout. On desktop, the PC selector and gear are at the top right in Glass and at the bottom of the expanded sidebar in Classic.

The gear menu also lets you choose **Follow device**, **Dark** or **Light** and a blue, purple or rose **Accent**. Follow device is the default. Changing style keeps your theme and accent. These choices are saved in this browser.

## Settings

It works without any. To change something, such as the port, download [`env.example`](https://github.com/johnwatso/PlayScope/releases/latest/download/env.example), save it as `.env` beside `compose.yaml`, edit it, and run `docker compose up -d`.

## First start

The first start makes up the database's password and admin token, then creates read and write tokens used only by the dashboard server. The `secrets` and `tokens` containers do this and then stop, which is normal.

- InfluxDB listens only on this server by default. Open `http://127.0.0.1:8086` on the server (or through an SSH tunnel) to sign in as `admin`; this shows the password: `docker compose exec influxdb cat /secrets/password`
- A password or token of your own only applies to a new, empty database. Set them in `.env` before the first start.
- Data is kept in Docker volumes through updates. `docker compose down -v` deletes it.
- Recorded data is kept for good. To set a limit, put `INFLUX_RETENTION` in `.env`, such as `INFLUX_RETENTION=8760h` for a year, and run `docker compose up -d`. This also deletes older data you already have, so back it up first. `INFLUX_RETENTION=0` removes the limit, but doesn't bring anything back.

## Access and privacy

- By default the dashboard has no login, and anyone on your network can open it. To require a password, set `DASHBOARD_PASSWORD` or `DASHBOARD_PASSWORD_FILE` in `.env` and restart the dashboard. As a safety net the dashboard refuses visitors from public addresses unless `ALLOW_PUBLIC=true` is set (for example behind a reverse proxy or Cloudflare Tunnel with HTTPS).
- InfluxDB is bound to `127.0.0.1` by default. Keep it private; if direct database access is deliberately required, set `INFLUX_BIND_ADDRESS` explicitly and restrict port 8086 with a firewall.
- Gaming PCs upload through the dashboard at `/api/ingest` using per-PC or friend upload tokens created on the **Settings** page. Tokens are shown once, can be pinned to a PC name, and can be revoked independently; the browser never receives the database token.
- PCs can upload over HTTP or HTTPS. HTTP isn't encrypted, so others on the same network could read the uploads and the upload token. That is usually fine at home. For uploads over the internet, use HTTPS through a reverse proxy or the Cloudflare Tunnel.
- Anyone with dashboard access can delete recordings and manage upload tokens. Require a dashboard password if other devices on the network are not trusted.
- A public reverse proxy must use proxy mode because the dashboard sees the proxy's private address, not the visitor's. `CLOUDFLARE_TUNNEL_TOKEN` enables proxy mode automatically; set `PUBLIC_PROXY=true` for another proxy. In proxy mode PlayScope refuses to start unless a dashboard password is configured or `PROXY_AUTHENTICATED=true` confirms that an upstream login protects every dashboard route. Keep the dashboard port unreachable except through that authenticated proxy when relying on upstream login.
- Per-PC and friend tokens accept only PlayScope's telemetry schema and recent Unix-second timestamps. Each token has bounded request, concurrency, daily data, point, series and field budgets; exceeding a daily budget pauses that token until the next UTC day without affecting other PCs.
- On the **Settings** page you can also toggle the **Notes and tags** panel on match and play session pages (off by default; saved notes and tags are kept when hidden).
- The web page loads nothing from other sites. The server downloads game icons from Steam, and arena pictures from THE FINALS Wiki for [The Finals page](#the-finals), unless they are turned off on the **Settings** page or with `GAME_ARTWORK=false`. It contacts finals.id only after a key is saved for The Finals page. It asks GitHub for new versions once a day; set `UPDATE_CHECK=false` to stop that.

Known server locations also show country flags before their names. These flags are bundled with PlayScope, including on Windows; unknown locations keep their original label without a guessed country.

## Game artwork

<img src="dashboard-games.png" alt="The Games page with example data: each game with its Steam icon, its averages, and FPS by recording">

Steam’s square library-list icons appear in **Matches**, **Play sessions**, sessions, **Games** and **Live** when the Windows app sends a Steam app ID. Recordings from Windows apps before 0.9.0 have no Steam app ID, so they use the ID from the newest recording of the same game that has one. The Finals and Call of Duty also have the same known Steam app mappings as the Windows app, so their older recordings can show icons immediately. This lookup does not change the recording’s original ID or telemetry. Other games without a known ID, non-Steam games and games without available icons show initials. An unavailable or slow image never prevents a page from loading. The first time a game appears, its icon can take a few seconds to download; the page fills it in without a refresh.

The server looks up the App Icon in Steam’s public app list, or on the game’s community page if the list doesn't have it, downloads it over HTTPS from Steam’s image service and serves it locally. The browser loads nothing from Steam or other sites. Images are kept in the existing `web-cache` volume and refreshed after 30 days. The icon cache and the compatibility cache for existing header-art URLs are each limited to 64 MB. A lookup that fails because Steam is busy or the server is offline is tried again after 15 minutes, and other failures after a day; cached artwork remains usable while the server is offline.

To turn artwork off and show initials instead, open the gear menu beside the PC name and choose **All settings** and clear **Show game icons from Steam, and arena pictures on The Finals page**. Nothing more is downloaded, and the choice applies to everyone who uses the dashboard. Anyone who can open the dashboard can change it. Turning it off does not delete cached files.

To keep it off whatever is chosen on that page, set `GAME_ARTWORK=false` in `.env` and run `docker compose up -d`. This needs a `compose.yaml` from 0.9.0 or later; run the README’s install command again or replace the Compose file first.

## The Finals

The **The Finals** page shows which arena and mode each match of THE FINALS was played in, and how the PC did in each arena. It uses [finals.id](https://finals.id), which keeps a history of your matches. It is off until you add a key:

1. Sign in to finals.id and make a personal API key. A personal key can only read your own matches.
2. On the dashboard, open the gear menu beside the PC name, choose **All settings**, paste the key under **THE FINALS** and choose **Save**.

The dashboard checks the key with finals.id, then reads your matches from this season and the one before. The first read takes a few seconds. After that it checks for new matches every 15 minutes, and when the page is opened.

Each recording is paired with the finals.id round it covers. The Windows app starts a new recording for each game server, which in THE FINALS is one round, so a Ranked match is three recordings. A recording gets an arena only when at least 80% of it, or of the round, overlaps that round. Anything else is listed as an unclear match. It still counts everywhere else in the dashboard, and **Hide unclear matches** leaves it out of this page. That choice is saved in the browser.

Highlighter can use the dashboard’s `/api/finals` response to align video with these rounds. Each unambiguous pairing with a round ID includes `round_timing` version 1, with the Finals ID `id`, `match`, `mode`, UTC Unix seconds `start` and `end`, and the fraction `overlap` of the shorter interval. The outer times describe the PC session. Neither interval is a video timestamp. Sessions with multiple qualifying rounds stay unclear.

- **Arenas** are sorted by average FPS, weighted by time played. **+13% vs avg** compares an arena with your average across every arena shown. Arenas with fewer than 3 rounds are marked **Not much data**. The badges are the resolutions you played there; **Unknown** means recordings from Windows apps that didn't save the resolution.
- The mode buttons, resolution list and date range filter the whole page, and choosing an arena filters the matches table.
- The matches table has the same columns as **Matches**. Open a Ranked match to see its rounds, and choose a date to open the recording.
- Placings, scores and the other players in a match are not read or kept.
- The dashboard holds one key, so the page follows one player. If other people play THE FINALS on your other PCs, use the PC selector to choose your PC so their recordings don’t show as unclear.

The Windows app's [Recording Manager](windows-app.md#recording-manager) can name archived videos after their arena and mode. It asks the dashboard for the round a recording covers, by its start and end time only, and gets back the arena, mode and season. No video is sent.

The key is saved in the dashboard's data folder (the `web-cache` volume), readable only by the dashboard, and never sent back to a browser. **Remove the key** deletes it and the matches read from finals.id; recordings are not touched. Anyone who can open the dashboard can save or remove the key, but can't read it.

Arena pictures come from [THE FINALS Wiki](https://www.thefinals.wiki) and are cached like [game artwork](#game-artwork), so they follow the same setting. Match data is from finals.id under [CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/). PlayScope is not affiliated with Embark Studios or finals.id.

## GPU and CPU graphs

<img src="dashboard-gpu.png" alt="The GPU page with example data: cards for average FPS, 1% low, hotspot, power and clock, and the average FPS of each recording with the game's icon where the game changes">

Choose **GPU** or **CPU** in the navigation to explore that component’s recorded metrics. Each page opens with eight cards like the Overview's, each with its recent history, and a line graph below. Choose a card, or a metric in the selector, to show its graph. Across recordings, the graph puts each recording side by side in the order played, like the card's line, with a dashed line at the card's value. Choose a point, or a recording under **Readings**, to see that recording second by second. Every other measurement is listed under the graph in groups, such as temperatures, clocks and fans, and can be chosen the same way. Overview cards open their matching graphs; the CPU temperature and power readings underneath the GPU cards open the CPU page.

**Across recordings** shows one point per recording, with the game's icon wherever the game changes; pointing at a point names its game and PC. Choose **Line only** above the graph to hide the icons, or **Game icons** to show them again. The date, game, recording-type and PC filters apply. Averages use recorded play time; peaks show the highest recorded reading, and stutter counts are totals. Select a point or choose a recording to inspect second-by-second readings. Percentiles such as 1% low are recording summaries, so their points open the recording’s detail page instead of inventing per-second values.

While a PC is playing, choose **Live** in **Readings** for a rolling chart. **Time shown** chooses the window; it starts at ten minutes. It refreshes every two seconds while the tab is visible and requests faster uploads, just like the Live page. Missing or unsupported sensor readings remain gaps. Drag across a chart to zoom and use **Reset zoom** to return. On a phone or tablet, dragging scrolls the page instead, and tapping a chart shows its readings.

On smaller screens, the hamburger button at the left opens the navigation.

## Live view

While the browser tab is visible, the dashboard checks for games in progress every 15 seconds, and refreshes live data every two seconds while a PC is playing or a live view is open. With Windows app and dashboard 0.10.0 or later, opening **Live** also asks the selected PC to upload every two seconds. When nobody is watching, uploads are batched every 15 seconds. Every recorded second is kept either way. Closing, hiding or leaving Live lets the faster mode expire after ten seconds; the app checks for viewing interest every five seconds. Older or unreachable dashboards keep the app's usual two-second uploads.

The Windows app also shows a notice when the dashboard reports an available update. Open its dashboard settings from that notice to check the update controls. This follows the dashboard's existing release check; turning off `UPDATE_CHECK` means no latest-release notice.

## Play sessions

**Matches** lists online matches and **Play sessions** lists everything played without one, such as single-player games. Overview, Games, GPU, CPU and Compare include both, and their recording-type filter can narrow them to one. Performance charts and driver, tuning and PC comparisons work for both. Play sessions have no connection rating, ping, packet loss or server advice; their time is excluded from network averages.

## Benchmarks

Use **Sessions → Play sessions** for time spent in 3DMark. To see a newly completed score while the page is open, choose **Refresh** on **Benchmarks**.

**Benchmarks** shows the 3DMark results the [Windows app](windows-app.md#3dmark-results) sends. Each test has its latest and best score, the frame rate of each graphics test, the score of every run over time and a table of runs by graphics driver and tuning, so a new driver or an undervolt can be checked against a test that runs the same way every time. With several PCs, each has its own line on the chart, and a change in score is against the same PC's run before. Runs from before the Windows app looked for them say **Not recorded** for driver and tuning.

## Frame stutters

Open a match to see frame stutter counts, likely causes and the timeline, separately from network lag spikes. **Compare** shows measured stutters and older slow-second estimates separately; hover a rate for the checked time behind it. See [how they are counted](measurements.md#frame-stutters).

## Several gaming PCs

Create a separate upload token on **Settings** for each PC, pin it to that PC's name, and choose **Connect this PC** in the one-time result. The dashboard then has a PC picker, shows every match in progress, and compares PCs under **Compare → PC**.

Change a PC's name between matches. Matches already uploaded keep the old name. Matches from versions before PC names appear as `Gaming PC`; set `DEFAULT_PC_NAME` in `.env` to that PC's current name to show them together. Only one PC can be unnamed, so update the app on every PC before adding a second.

## Updates

The `updater` container installs new dashboard versions once a day. It verifies the release signature and pulls the exact image digest in that manifest; moving a registry tag cannot choose what runs. Your matches, tokens and settings are kept. If a new version doesn't start, it goes back to the one before and waits for a newer one.

To turn this off or update straight away, choose the version number at the top of the dashboard, or open the gear menu beside the PC name and choose **All settings**. Anyone who can open the dashboard can ask it to update, but the updater only installs the image in the signed release manifest. To update every container and the Compose configuration, run the install command again:

```sh
curl -fsSL https://github.com/johnwatso/PlayScope/releases/latest/download/install.sh | sh
```

- **Removing the updater:** it needs access to Docker on your server (`/var/run/docker.sock`), which is as powerful as an administrator account. It opens no ports, and the dashboard itself has no such access: the two only share a small folder of settings. To remove it, instead of only turning automatic updates off, put `AUTO_UPDATE=0` in `.env` and run `docker compose up -d`.
- **Choosing a version:** set `PLAYSCOPE_IMAGE` in `.env` to the complete `name@sha256` reference from that release's `container-release.env`, then run `docker compose up -d`. Do not use a mutable tag for a container that receives dashboard tokens.
- **Older `PLAYSCOPE_IMAGE=:latest` settings are refused:** remove that line to follow signed current releases, or replace it with a complete digest.
- **When the release notes mention Compose or settings changes,** run the [install command](#installing) again so the replacement is verified before Docker uses it.
- **The install command backs up first.** It copies the running InfluxDB database, a snapshot of `playscope.sqlite3` when present, `compose.yaml` and `.env` to a new folder in `backups`, beside `compose.yaml`. The copies contain passwords and tokens. It never removes old ones, so delete those you don't need.
- **InfluxDB** is never updated automatically. It stays on 2.7 and gets its fixes when you rerun the install command. Back up before changing it, and don't move to 3.

### Upgrading from 0.16.0 or earlier

PCs that are already connected keep uploading, and there is nothing to change on them. Those versions uploaded straight to the database on port 8086. New connections go through the dashboard instead, so the port is closed to your network on a new installation. The install command keeps it open on a server where it was, by adding `INFLUX_BIND_ADDRESS=0.0.0.0` to `.env`. If you replace `compose.yaml` yourself, add that line first.

To close the port, connect each PC again from **Settings → Upload tokens**, using the name it already has. Then remove the line from `.env` and run `docker compose up -d`.

If `.env` has a `PLAYSCOPE_IMAGE` line with a tag such as `:latest`, remove it before running the install command.

### A setup of your own

If you changed where the database is kept, the install command stops without changing anything, because the standard `compose.yaml` would start an empty database. Update only the dashboard instead. In your `compose.yaml`, use the complete `web_image` reference from that release's signed `container-release.env`:

```yaml
image: ghcr.io/johnwatso/playscope-dashboard@sha256:<64 hexadecimal characters>
```

Then run this in the same folder, now and for each update:

```sh
docker compose pull web && docker compose up -d --no-deps --wait web
```

The database isn't restarted or changed.

To update from the dashboard's **Settings** page instead, copy the `updater` service from the [standard `compose.yaml`](../compose.yaml) into yours. Then:

- Give `updater` the same `/data` volume as `web`, in place of `web-cache`. If `web` has none, add one to both.
- Write any folders `web` uses as full paths, such as `/home/me/playscope/data:/data`. The updater sees your files in a different place, so `./data` would point to the wrong folder.
- Set `name:` at the top of the file to your project's name, if it isn't there.

## Backups

InfluxDB holds the readings. The dashboard’s separate `playscope.sqlite3` holds notes, tags, hidden recordings and upload token records. The install script takes a consistent snapshot of that file before updating. If InfluxDB is stopped, the script can only back up dashboard metadata. For a manual backup of both databases on a running installation, use a fresh backup directory.

```sh
docker compose exec influxdb influx backup /tmp/playscope-backup
docker compose cp influxdb:/tmp/playscope-backup ./playscope-backup
```

If the dashboard has created its SQLite store, include it with the InfluxDB backup.

```sh
docker compose exec -T web python -c 'import sqlite3 as s; s.connect("file:/data/playscope.sqlite3?mode=ro", uri=True).backup(s.connect("/tmp/playscope.sqlite3"))'
docker compose cp web:/tmp/playscope.sqlite3 ./playscope-backup/playscope.sqlite3
```

Keep the backup and your `.env` somewhere safe. When restoring to a fresh dashboard volume, put the snapshot at `/data/playscope.sqlite3` before starting the web service and make it writable by the container user. Restoring an older snapshot restores token revocations only up to that date. Review upload tokens after recovery.

## Fixes

- **Empty or showing an error:** run `docker compose logs web influxdb secrets tokens`, and check that a new match has been uploaded. An empty dashboard is normal until you connect a PC and play.
- **Port already in use:** change `WEB_PORT` in `.env`.
- **PCs stopped uploading after you replaced `compose.yaml`:** they upload to the database's port, which is now closed by default. See [Upgrading from 0.16.0 or earlier](#upgrading-from-0160-or-earlier).
- **PC can't connect:** allow the dashboard's port (3060 by default) through the server's firewall and check that its upload token is active.

## Without the image registry

Each release has a Linux AMD64 image as a file:

```sh
gunzip -c playscope-docker-linux-amd64.tar.gz | docker load
```

Set `PLAYSCOPE_IMAGE` in `.env` to the name this prints and `AUTO_UPDATE=0`, then run `docker compose up -d --pull never`.

## Without Docker

You need Python 3.10 or later and [InfluxDB OSS 2.x](https://docs.influxdata.com/influxdb/v2/install/). In InfluxDB, create an organization, a bucket (without a retention limit, to keep recorded data for good), and separate read-only and write-only tokens. Then, from a copy of this repository:

```sh
export INFLUX_URL=http://YOUR_INFLUX_SERVER:8086
export INFLUX_ORG=home
export INFLUX_BUCKET=hopwatch
export INFLUX_TOKEN=YOUR_READ_ONLY_TOKEN
# Kept on the server for proxied uploads and recording deletion:
export INFLUX_WRITE_TOKEN=YOUR_WRITE_ONLY_TOKEN
export PORT=3060
python3 web/server.py
```

In PowerShell, set each one with `$env:INFLUX_URL = '...'` and run `python web/server.py`. The server listens on every network interface, so use your firewall to control access.
