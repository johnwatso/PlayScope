# Changelog

What changed in PlayScope, newest first. Anything under **Unreleased** is on `main` but not in a published release yet.

Each version's section becomes its release notes on GitHub and in the Windows app's update window.

## Unreleased

### 🎮 In-game overlay

- The Windows app can show CPU and GPU temperature and power, and FPS, in a small black pill at the top of the screen during a match. It needs no other software. It is off until you turn it on in **Settings**, which shows an example. Anti-cheat software could object to it, and it can't show over games in exclusive full screen.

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

PlayScope 0.6.0 is the first public release: a Windows app that records how your games and connection perform in every match, and a dashboard you host yourself to see it all.

### 🎮 Every match, recorded for you

- The Windows app sits in the system tray, notices when you join a match and records it until you leave. There is nothing to start or stop.
- It recognises your Steam games, including those on other drives, without a Steam login or API key. The Finals and Call of Duty are recognised outside Steam too. A game needs to send steady online traffic to be recorded.
- It records FPS, 1% lows, frame times and latency, along with temperatures, clocks, power and fan speeds where your hardware reports them.
- Each match also notes your CPU, memory, Windows version, power plan and graphics driver, so you can see what changed between a good night and a bad one.

### 📈 Watch it live

- The Live page charts a match while you play, refreshed every two seconds: frame rate, lag spikes, latency, temperatures, power and network traffic.
- It starts by itself when a match begins, so you can leave it open on a phone or second screen.

### 🌐 Is it you or the server?

- Each match is rated Smooth, Some lag or Rough, from its lag spikes and packet loss. Moments when your own PC froze are shown separately.
- PlayScope works out where game servers are hosted, and keeps a history for each region and server. It points out a region that keeps losing far more packets than the others.
- Each server gets advice, from No repeated issues to Consider blocking, with the matches behind it. Blocking is only suggested after repeated loss across several sessions, when other servers were cleaner. Nothing is blocked for you.

### 🎛️ See what your tuning and drivers changed

- Compare graphics drivers, tuning profiles or PCs side by side for one game, against a baseline you choose.
- On AMD cards, PlayScope can tell whether a match was played at stock, undervolted or overclocked. This is an optional part of the installer, with its own terms. On other cards you can choose a label yourself.
- It only reads your settings. It never changes clocks, voltages or fans.

### 🖥️ All your gaming PCs in one place

- One dashboard can hold several gaming PCs, with a PC picker and a live view of each.
- **Connect this PC** opens the Windows app with the server details filled in, ready to check and save.

### 🚀 Simple to set up and keep updated

- `PlayScope-Setup.exe` includes PresentMon for frame rates and LibreHardwareMonitor for sensors. It can add the PawnIO driver for CPU temperature, and start PlayScope when you sign in.
- The dashboard runs in Docker on AMD64 and ARM64, with its database. It makes its own access tokens on the first start.
- Both can update themselves, and the Windows app only does so while no game is running. Its updates are signed.

### 🔒 Your data stays yours

- Matches stay on your PC for a week, and on your own server for as long as you like if you use the dashboard. There is no account and no PlayScope cloud.
- Server locations are looked up on your own machines, from the cloud providers' published address lists.
- PlayScope is open source under the MIT licence. The optional AMD helper and the bundled tools have their own licences.

### 📝 Good to know

- The Windows app needs 64-bit Windows and administrator access. The installer isn't code-signed, so Windows may warn you before it runs.
- The dashboard has no login and uploads use plain HTTP, so keep both on your home network or a VPN.
- PlayScope watches network traffic and frame times from outside the game, but anti-cheat software may still object to it or to the PawnIO driver.
