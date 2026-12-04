# Changelog

What changed in PlayScope, newest first. Anything under **Unreleased** is on `main` but not in a published release yet.

Each version's section becomes its release notes on GitHub and in the Windows app's update window.

## Unreleased

## 0.8.1 - 2026-12-04

PlayScope 0.8.1 adds update controls to the dashboard, makes its updates safer and shows more in its summaries. The Windows app works the same as in 0.8.0.

`compose.yaml` changed. The dashboard updates itself without it, but run the README's install command on the server once to get the Updates page's controls. Your matches and settings are kept. If you have a setup of your own, see [the guide](https://github.com/johnwatso/PlayScope/blob/main/docs/dashboard.md#a-setup-of-your-own).

### 📊 Dashboard pages

- The dashboard shows its version beside the PlayScope name, with a link when there is an update.
- The summaries on Overview, Games and session pages also show GPU power, GPU clock, how busy the GPU was and the total lost packets. Their tiles fill every row, with no empty space at the end.

### 📦 Dashboard updates

- The dashboard has an Updates page, where you can turn automatic updates on or off and install a new version straight away. Choose the version number at the top, or Updates at the bottom. It needs the new `compose.yaml`, so run the README's install command on the server once to get it.
- If a new dashboard version doesn't start, the updater goes back to the one before. Earlier, the dashboard stayed broken until the next day's update. This also needs the new `compose.yaml`.
- The install command backs up the database and settings before it updates an existing dashboard.
- The install command stops if your database is kept somewhere other than the standard place. Before, it would have started an empty one, with your matches still on disk but not shown.

## 0.8.0 - 2026-12-04

PlayScope 0.8.0 is the first public release. It has a Windows app that records game and network performance for each match, and a self-hosted dashboard for viewing the results. It replaces the early versions 0.6.0 to 0.7.1, and these notes cover everything in them.

### ⬆️ Updating from an early version

- The Windows app and the dashboard update themselves, unless you turned that off. Matches and settings are kept.
- `compose.yaml` and `.env.example` changed after 0.6.0. If your dashboard started on 0.6.0, run the README's install command on the server once. It finds your dashboard and keeps your matches and `.env`.
- If you download `compose.yaml` by hand instead and had turned automatic updates off, add `AUTO_UPDATE=0` to `.env` first. It takes the place of `COMPOSE_PROFILES`.

### 🎮 Match recording

- The Windows app runs in the system tray and records each online match from start to finish.
- Steam games are recognised automatically, including those on other drives. No Steam login or API key is needed. The Finals and Call of Duty are also recognised outside Steam. Games that send little or no online traffic aren't recorded.
- Records FPS, 1% lows, frame times and latency, plus temperatures, clocks, power and fan speeds where the hardware reports them.
- Saves the CPU, memory, Windows version, power plan and graphics driver with each match.

### 🖥️ Windows app

- During a match, the window shows FPS and 1% low with a two-minute chart, temperatures, ping, lag spikes and packet loss. Point at the chart to see the FPS at that moment.
- **Recent matches** covers the past 7 days. It starts with your last session, then each game with a square for each match: green without lag spikes, amber with them. Your last 10 matches are at the bottom.
- Games show the poster Steam already keeps on your PC. Nothing is downloaded, and games without one show their initials.
- **Connect this PC** on the dashboard fills in the server details, and the app says whether it could reach the server. **Use without one** keeps matches on the PC only.
- **Settings** has a **Start when I sign in** switch, a **Check for updates** button and the version number.

### 🕹️ In-game overlay

- The Windows app can show CPU and GPU temperature and power, and FPS, in a small black pill at the top of the screen during a match. It needs no other software.
- It is off until you turn it on in **Settings**, which warns you first that anti-cheat software could flag it, then shows an example.
- It can't show over games in exclusive full screen.

### 📈 Live view

- The dashboard charts the current match, refreshed every two seconds: frame rate, lag spikes, latency, temperatures, power and network traffic.
- Starts when a match begins, and works on a phone or second screen.

### 🌐 Network and servers

- The dashboard rates each match Smooth, Some lag or Rough, from lag spikes and packet loss. Freezes on the PC itself are listed separately.
- Shows where game servers are hosted, with a history for each region and server.
- Gives advice for each server: Insufficient history, No repeated issues, Watch or Consider blocking. It suggests blocking only after repeated loss across several sessions, when other servers were cleaner. It never blocks anything itself.

### 🎛️ Drivers and tuning

- The dashboard compares graphics drivers, tuning profiles or PCs for one game.
- It works out each match's profile (stock, undervolt, overclock or both) from the graphics card settings the Windows app recorded. This covers AMD cards only, and needs an optional part of the installer with its own terms.
- Match pages show the power limit and memory timing.
- Only reads settings. It doesn't change clocks, voltages or fans.

### 📦 Installing and updating

- One command installs the dashboard and prints the address to open, with nothing to edit. Running it again updates it. It runs in Docker with its database, on AMD64 and ARM64.
- `PlayScope-Setup.exe` includes PresentMon for frame rates and LibreHardwareMonitor for sensors. It can also install the PawnIO driver for CPU temperature, and start PlayScope when you sign in.
- Both can update themselves. The Windows app waits until no game is running, and its updates are signed. `AUTO_UPDATE=0` turns the dashboard's updates off.
- One dashboard can hold matches from several gaming PCs.

### 🔒 Privacy

- Matches are stored on your PC for a week, and on your own server if you use the dashboard. There is no account or cloud service.
- Server locations are looked up locally, from the cloud providers' published address lists.
- The dashboard refuses visitors it can see come from public internet addresses, because it has no login. `ALLOW_PUBLIC=true` lets them in.
- PlayScope uses the MIT licence. The optional AMD helper and the bundled tools have their own licences.

### ⚠️ Limits

- The Windows app needs 64-bit Windows and administrator access. The installer isn't code-signed, so Windows may show a warning.
- The dashboard has no login and uploads use plain HTTP, so keep both on your home network or a VPN.
- Anti-cheat software may object to PlayScope, its overlay or the PawnIO driver.
