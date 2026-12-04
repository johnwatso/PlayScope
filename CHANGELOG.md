# Changelog

What changed in PlayScope, newest first. Anything under **Unreleased** is on `main` but not in a published release yet.

Each version's section becomes its release notes on GitHub and in the Windows app's update window.

## Unreleased

## 0.7.1 - 2026-12-04

PlayScope 0.7.1 tells you straight away whether the Windows app can reach your dashboard.

### 🔌 A connection check you can trust

- The Windows app said "Connected" before it had tried the server, so a blocked port or wrong token went unnoticed until after a match. It now checks when it starts and when you save, and says what is wrong.
- Settings shows the reason too.

## 0.7.0 - 2026-12-04

PlayScope 0.7.0 installs the dashboard with one command, gives the Windows app a new window and works out tuning profiles by itself.

### ⬆️ Updating from 0.6.0

- The dashboard updates itself, but the simpler setup is in `compose.yaml`. To get it, run the README's install command on the server. It finds your dashboard and keeps your matches and `.env`.
- If you download `compose.yaml` by hand instead and had turned automatic updates off, add `AUTO_UPDATE=0` to `.env` first.

### 🚀 One-command dashboard

- One command installs the dashboard and prints the address to open, with nothing to edit. Running it again updates it. The password and tokens are made up on the first start, and `.env` is optional.
- Other devices on your network can open it without changing any addresses. Set `WEB_BIND_ADDRESS` and `INFLUX_BIND_ADDRESS` to `127.0.0.1` to limit it to the server.
- It refuses visitors it can see come from public internet addresses, because it has no login. Set `ALLOW_PUBLIC=true` to let them in.
- The PCs page links to the Windows installer, so a gaming PC can be set up from there.
- `AUTO_UPDATE=0` turns automatic updates off, in place of `COMPOSE_PROFILES`.
- The README is now a short setup guide that starts with the dashboard. The details moved to `docs/`.

### 🖥️ A new Windows app

- The new window is built around how the game is running: FPS and 1% low with a two-minute chart, temperatures, ping, lag spikes, packet loss and your recent matches. The game server's address is now only in the tray menu.
- Settings are shorter. The connection details are tucked away, because **Connect this PC** fills them in.
- **Open dashboard** is in the window and the tray menu.
- A new install shows how to connect your dashboard, with a link to setting one up, instead of opening the settings. **Use without one** keeps matches on the PC only.

### 🎛️ Tuning profiles that work themselves out

- The dashboard works out each match's profile (stock, undervolt, overclock or both) from the graphics card settings the Windows app recorded. Labels chosen by hand on earlier matches are kept.
- The Windows app records those settings instead of choosing a label, so the label setting is gone. This still needs the AMD part of the installer.
- The power limit and memory timing are recorded too, and shown on match pages.

### 🐛 Bug fixes

- Some matches on AMD cards had no tuning settings or profile, because the AMD helper's answer was lost about one time in five.
- Fans are shown by their own names, such as "Chassis", without the motherboard chip in front. This includes matches already recorded.
- The graphics card's fan was listed twice on match pages.

## 0.6.0 - 2026-12-04

PlayScope 0.6.0 is the first public release, under the MIT licence, with live charts, several PCs on one dashboard, server advice and a Windows installer.

### ⬆️ Updating from 0.5.1

- Download the new `compose.yaml`, and set `PLAYSCOPE_IMAGE` in `.env` to `ghcr.io/johnwatso/playscope-dashboard:latest`. The image has a new name.
- Add `COMPOSE_PROFILES=auto-update` for automatic updates.
- On each gaming PC, run `PlayScope-Setup.exe`.

### 📈 Live matches and a rebuilt dashboard

- The Live page charts a match while it is being played, refreshed every two seconds, for any PC.
- The interface is rebuilt, with a plainer layout, larger text, no external fonts and one axis per chart.
- Drivers and Profiles are now one Compare page. Old links redirect.
- Match pages show fan speeds, PC details and tuning information, when the Windows app reports them.
- Database errors say which setting to check.
- The Network icon is an Ethernet port instead of a Wi-Fi symbol.

### 🎮 Several gaming PCs

- One dashboard can hold several gaming PCs, with a PC picker, a PCs page and comparison by PC. Set `DEFAULT_PC_NAME` to name matches uploaded by earlier versions.
- **Connect this PC** on the PCs page opens the Windows app with the server and upload token filled in, ready to check and save. Set `CONNECT_BUTTON=false` to turn it off.
- Each PC has a name in Server settings (the Windows computer name by default), sent with every upload.

### 🌐 Network history and server advice

- The Network page shows the history of each region and server, a note when one region repeatedly loses far more packets than another, and links to the matches behind it.
- Each server gets advice: Insufficient history, No repeated issues, Watch or Consider blocking. Blocking is only suggested after repeated loss across several sessions, when other servers were cleaner.
- Server locations come from the cloud providers' published address lists, refreshed daily and kept for offline use. Older matches gain locations too.
- The Windows app records a low-frequency background ping and received-packet totals, so packet loss can be shown as a percentage. This still needs checking on a Windows PC.

### ⚡ Fairer lag spikes and ratings

- "Stalls" are now "lag spikes", shown as how often they happen ("every 1m 12s"), with a Smooth, Some lag or Rough rating for each match.
- Lag spikes only count gaps of 100 ms or more that stand out from the server's usual rate. Loading at the start and end of a match, changes in the server's update rate and moments when the PC itself froze no longer count. Existing matches are re-rated. The Windows app still shows its own, higher count.
- Match ratings use packet loss as a percentage, so a handful of lost packets no longer makes a match Rough.

### 🖥️ Windows installer and more games

- `PlayScope-Setup.exe` closes a running copy first. It includes PresentMon and LibreHardwareMonitor, adds the PawnIO driver for CPU temperature unless you untick it, and can start PlayScope when you sign in. What it did is recorded in `install-log.txt` in the data folder.
- Steam games are recognised automatically, including those installed on other drives, so more than The Finals and Call of Duty can be recorded. No Steam login or API key is needed. Only games that send enough online traffic produce matches. This still needs checking on a Windows PC.
- AMD GPU overclocks and undervolts are detected automatically, without changing anything. This is an optional part of the installer with its own terms; without it, Auto records `unknown`.
- PC details are read once per match: CPU, memory, Windows version, power plan and known tuning tools. Fan speeds are included where available.
- Starting PlayScope while it is already running shows its window instead of starting a second copy.

### 🔄 Automatic updates

- The Windows app installs new versions by itself, once a day at most and only while no game is running. **Check for updates** in the tray menu does it sooner, and Server settings can turn it off. Updates are signed. This starts with the first version installed by the installer.
- The dashboard updates itself once a day, through a separate `updater` container that has access to Docker. Set `COMPOSE_PROFILES=` to turn it off, or set a version in `PLAYSCOPE_IMAGE` to stay on it.
- The foot of the dashboard shows the version, and says when a newer one is out. The server asks GitHub once a day; set `UPDATE_CHECK=false` to turn that off.
- Docker setup creates the database tokens itself, so `docker compose up -d` is all it takes. Tokens already in `.env` keep working.
- Every release now has notes, taken from the new changelog.

### 🐛 Bug fixes

- The downloaded server region lists were lost whenever the container was recreated.
- The PC status light was always green.
- Latency was labelled as display latency when that had not been measured.
- A few odd mouse-click readings skewed latency averages.
- Chart zoom did not work as described.
- A slow page could replace the one you had moved on to.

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
