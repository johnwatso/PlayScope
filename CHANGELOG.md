# Changelog

What changed in PlayScope, newest first. Anything under **Unreleased** is on `main` but not in a published release yet.

**Windows app** entries need the new `playscope.exe` on each gaming PC. **Dashboard** entries only need the web container updated.

## Unreleased

## 0.7.1 - 2026-12-04

### Windows app

#### Fixed

- It said "Connected" before it had tried the server, so a blocked port or wrong token went unnoticed until after a match. It now checks when it starts and when you save, and says what is wrong. Settings shows the reason too.

## 0.7.0 - 2026-12-04

Updating the dashboard from 0.6.0: it updates itself, but the simpler setup is in `compose.yaml`. To get it, run the README's install command on the server. It finds your dashboard and keeps your matches and `.env`. If you download `compose.yaml` by hand instead and had turned automatic updates off, add `AUTO_UPDATE=0` to `.env` first.

### Dashboard

#### Changed

- One command installs it and prints the address to open, with nothing to edit. Running it again updates it. The password and tokens are made up on the first start, and `.env` is optional.
- Other devices on your network can open it without changing any addresses. Set `WEB_BIND_ADDRESS` and `INFLUX_BIND_ADDRESS` to `127.0.0.1` to limit it to the server.
- It refuses visitors it can see come from public internet addresses, because it has no login. Set `ALLOW_PUBLIC=true` to let them in.
- The PCs page links to the Windows installer, so a gaming PC can be set up from there.
- `AUTO_UPDATE=0` turns automatic updates off, in place of `COMPOSE_PROFILES`.
- The dashboard now works out each match's tuning profile (stock, undervolt, overclock or both) from the graphics card settings the Windows app recorded. Labels chosen by hand on earlier matches are kept.
- Match pages show the power limit and memory timing, when the Windows app reports them.

#### Fixed

- Fans are shown by their own names, such as "Chassis", without the motherboard chip in front. This includes matches already recorded.
- The graphics card's fan was listed twice on match pages.

### Windows app

#### Changed

- New window, built around how the game is running: FPS and 1% low with a two-minute chart, temperatures, ping, lag spikes, packet loss and your recent matches. The game server's address is now only in the tray menu.
- New, shorter settings window. The connection details are tucked away, because **Connect this PC** fills them in.
- **Open dashboard** button, in the window and the tray menu.
- A new install shows how to connect your dashboard, with a link to setting one up, instead of opening the settings. **Use without one** keeps matches on the PC only.
- The app records graphics card settings instead of choosing a tuning label, so the label setting is gone. It now also records the power limit and memory timing. This still needs the AMD part of the installer.

#### Fixed

- Some matches on AMD cards had no tuning settings or profile, because the AMD helper's answer was lost about one time in five.

### Project

- The README is now a short setup guide that starts with the dashboard. The details moved to `docs/`.

## 0.6.0 - 2026-12-04

PlayScope is now public, under the MIT licence.

Updating from 0.5.1: download the new `compose.yaml`, and set `PLAYSCOPE_IMAGE` in `.env` to `ghcr.io/johnwatso/playscope-dashboard:latest`. The image has a new name. Add `COMPOSE_PROFILES=auto-update` for automatic updates. On each gaming PC, run `PlayScope-Setup.exe`.

### Dashboard

#### Added

- **Connect this PC** button on the PCs page: opens the Windows app with the server and upload token filled in. Set `CONNECT_BUTTON=false` to turn it off.
- The foot of the page shows the version, and says when a newer one is out. The server asks GitHub once a day; set `UPDATE_CHECK=false` to turn that off.
- The dashboard updates itself once a day, through a separate `updater` container that has access to Docker. Set `COMPOSE_PROFILES=` to turn it off, or set a version in `PLAYSCOPE_IMAGE` to stay on it.
- Docker setup creates the database tokens itself, so `docker compose up -d` is all it takes. Tokens already in `.env` keep working.
- Live page: charts a match while it is being played, refreshed every two seconds, for any PC.
- Several gaming PCs on one dashboard, with a PC picker, a PCs page and comparison by PC. Set `DEFAULT_PC_NAME` to name matches uploaded by earlier versions.
- Network page: history for each region and server, a note when one region repeatedly loses far more packets than another, and links to the matches behind it.
- Server advice: Insufficient history, No repeated issues, Watch or Consider blocking. Blocking is only suggested after repeated loss across several sessions, when other servers were cleaner.
- Server locations come from the cloud providers' published address lists, refreshed daily and kept for offline use. Older matches gain locations too.
- Fan speeds, PC details and tuning information on match pages, when the Windows app reports them.

#### Changed

- Rebuilt the interface: plainer layout, larger text, no external fonts, and one axis per chart.
- "Stalls" are now "lag spikes", shown as how often they happen ("every 1m 12s"), with a Smooth, Some lag or Rough rating for each match.
- Lag spikes only count gaps of 100 ms or more that stand out from the server's usual rate. Loading at the start and end of a match, changes in the server's update rate and moments when the PC itself froze no longer count. Existing matches are re-rated. The Windows app still shows its own, higher count.
- Match ratings use packet loss as a percentage, so a handful of lost packets no longer makes a match Rough.
- Drivers and Profiles are now one Compare page. Old links redirect.
- Database errors say which setting to check.
- The Network icon is an Ethernet port instead of a Wi-Fi symbol.

#### Fixed

- The downloaded server region lists were lost whenever the container was recreated.
- The PC status light was always green.
- Latency was labelled as display latency when that had not been measured.
- A few odd mouse-click readings skewed latency averages.
- Chart zoom did not work as described.
- A slow page could replace the one you had moved on to.

### Windows app

#### Added

- Installer, `PlayScope-Setup.exe`. Closes a running copy first. Includes PresentMon and LibreHardwareMonitor, adds the PawnIO driver for CPU temperature unless you untick it, and can start PlayScope when you sign in. What it did is recorded in `install-log.txt` in the data folder.
- Installs new versions by itself, once a day at most and only while no game is running. **Check for updates** in the tray menu does it sooner, and Server settings can turn it off. Updates are signed. This starts with the first version installed by the installer.
- Opens from the dashboard's **Connect this PC** button with the server settings filled in, ready to check and save.
- Starting PlayScope while it is already running shows its window instead of starting a second copy.
- Steam games are recognised automatically, including those installed on other drives, so more than The Finals and Call of Duty can be recorded. No Steam login or API key is needed. Only games that send enough online traffic produce matches. This still needs checking on a Windows PC.
- A name for each PC in Server settings (the Windows computer name by default), sent with every upload.
- Automatic, read-only detection of AMD GPU overclocks and undervolts. This is an optional part of the installer with its own terms; without it, Auto records `unknown`.
- Read-only PC details once per match: CPU, memory, Windows version, power plan and known tuning tools. Fan speeds are included where available.
- A low-frequency background ping and received-packet totals, so packet loss can be shown as a percentage. This still needs checking on a Windows PC.

### Project

- Added this changelog. Changes to PlayScope must add to it, and each release publishes its own section.

## 0.5.1 - 2026-12-02

### Added

- Server settings window with a masked token field, input checks and a connection test. It opens on first launch, and existing upload settings are loaded automatically.

### Known limits

- The Windows app is unsigned and needs administrator access.
- PresentMon and LibreHardwareMonitor are separate, optional downloads.
- Uploads use HTTP and the dashboard has no login, so keep both on a trusted home network or VPN.

## 0.5.0 - 2026-12-02

First version packaged as PlayScope, combining the Hopwatch Windows app and the Gamestats dashboard. Tagged, but not published as a GitHub release.

### Added

- Windows tray app that records network quality for each match in The Finals and Call of Duty, with optional FPS and hardware sensors.
- Web dashboard for sessions, matches, drivers and tuning profiles, with Docker images for AMD64 and ARM64.
- Installation guide and automated release builds.
