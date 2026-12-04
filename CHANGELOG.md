# Changelog

What changed in PlayScope, newest first. Anything under **Unreleased** is on `main` but not in a published release yet.

Each version's section becomes its release notes on GitHub and in the Windows app's update window.

## Unreleased

### 🎮 In-game overlay

- The Windows app can show CPU and GPU temperature and power, and FPS, in a small black pill at the top of the screen during a match. It needs no other software. It is off until you turn it on in **Settings**, which warns you first that anti-cheat software could flag it, then shows an example. It can't show over games in exclusive full screen.

### 🚪 Starting and updating

- The Windows app's **Settings** has a **Start when I sign in** switch. Before, changing your mind meant running the installer again or using Task Scheduler.
- **Check for updates** is in **Settings** as well as the tray menu.

### 🎨 Windows app design

- When no game is running, the Windows app shows a sleeping face instead of a list. **Recent matches** opens the past 7 days.
- **Recent matches** starts with your last session: how many matches, how long, average FPS and lag spikes. Below it is each game you played, with a square for each match: green without lag spikes, amber with them. Point at a square for that match's details. Your last 10 matches are listed at the bottom.
- Games show the poster Steam already keeps on your PC. Nothing is downloaded, and games without one show their initials.
- **Settings** shows the version number in the bottom corner.
- Buttons and switches in the Windows app are PlayScope's green instead of blue.
- Point at the FPS line during a match to see the FPS and how many seconds ago it was. Before, it showed a number that meant nothing.
- The match cards and recent matches move or fade in when they appear, unless animations are turned off in Windows.
- The Windows app uses a newer version of Raven, the library that draws its windows (0.3.1). They look the same, and the program is about 1 MB larger.

### 🐛 Bug fixes

- Seconds without an FPS reading leave a gap in the Windows app's chart, instead of being left out.
- The Windows app has its own icon in the taskbar, Start menu and Explorer, instead of Windows' plain one.

## 0.7.1 - 2026-12-04

PlayScope 0.7.1 fixes the Windows app saying it was connected when it wasn't.

### 🐛 Bug fixes

- The Windows app said "Connected" before it had tried the server, so a blocked port or wrong token went unnoticed until after a match. It now checks when it starts and when you save, and says what is wrong.
- Settings shows the reason too.

## 0.7.0 - 2026-12-04

PlayScope 0.7.0 adds a one-command dashboard install, a new Windows app window and automatic tuning profiles.

### ⬆️ Updating from 0.6.0

- The dashboard updates itself, but the simpler setup is in `compose.yaml`. To get it, run the README's install command on the server. It finds your dashboard and keeps your matches and `.env`.
- If you download `compose.yaml` by hand instead and had turned automatic updates off, add `AUTO_UPDATE=0` to `.env` first.

### 📦 Dashboard install

- One command installs the dashboard and prints the address to open, with nothing to edit. Running it again updates it. The password and tokens are made up on the first start, and `.env` is optional.
- Other devices on your network can open it without changing any addresses. Set `WEB_BIND_ADDRESS` and `INFLUX_BIND_ADDRESS` to `127.0.0.1` to limit it to the server.
- It refuses visitors it can see come from public internet addresses, because it has no login. Set `ALLOW_PUBLIC=true` to let them in.
- The PCs page links to the Windows installer, so a gaming PC can be set up from there.
- `AUTO_UPDATE=0` turns automatic updates off, in place of `COMPOSE_PROFILES`.
- The README is now a short setup guide that starts with the dashboard. The details moved to `docs/`.

### 🖥️ Windows app

- The new window shows FPS and 1% low with a two-minute chart, temperatures, ping, lag spikes, packet loss and your recent matches. The game server's address is now only in the tray menu.
- Settings are shorter. The connection details are hidden by default, because **Connect this PC** fills them in.
- **Open dashboard** is in the window and the tray menu.
- A new install shows how to connect your dashboard, with a link to setting one up, instead of opening the settings. **Use without one** keeps matches on the PC only.

### 🎛️ Tuning profiles

- The dashboard works out each match's profile (stock, undervolt, overclock or both) from the graphics card settings the Windows app recorded. Labels chosen by hand on earlier matches are kept.
- The Windows app records those settings instead of choosing a label, so the label setting is gone. This still needs the AMD part of the installer.
- The power limit and memory timing are recorded too, and shown on match pages.

### 🐛 Bug fixes

- Some matches on AMD cards had no tuning settings or profile, because the AMD helper's answer was lost about one time in five.
- Fans are shown by their own names, such as "Chassis", without the motherboard chip in front. This includes matches already recorded.
- The graphics card's fan was listed twice on match pages.

## 0.6.0 - 2026-12-04

PlayScope 0.6.0 is the first public release. It has a Windows app that records game and network performance for each match, and a self-hosted dashboard for viewing the results.

### 🎮 Match recording

- The Windows app runs in the system tray and records each online match from start to finish.
- Steam games are recognised automatically, including those on other drives. No Steam login or API key is needed. The Finals and Call of Duty are also recognised outside Steam. Games that send little or no online traffic aren't recorded.
- Records FPS, 1% lows, frame times and latency, plus temperatures, clocks, power and fan speeds where the hardware reports them.
- Saves the CPU, memory, Windows version, power plan and graphics driver with each match.

### 📈 Live view

- Charts the current match, refreshed every two seconds: frame rate, lag spikes, latency, temperatures, power and network traffic.
- Starts when a match begins, and works on a phone or second screen.

### 🌐 Network and servers

- Rates each match Smooth, Some lag or Rough, from lag spikes and packet loss. Freezes on the PC itself are listed separately.
- Shows where game servers are hosted, with a history for each region and server.
- Gives advice for each server: Insufficient history, No repeated issues, Watch or Consider blocking. It suggests blocking only after repeated loss across several sessions, when other servers were cleaner. It never blocks anything itself.

### 🎛️ Drivers and tuning

- Compares graphics drivers, tuning profiles or PCs for one game.
- Detects stock, undervolted and overclocked AMD cards. This is an optional part of the installer with its own terms. Other cards can be labelled by hand.
- Only reads settings. It doesn't change clocks, voltages or fans.

### 🖥️ Several PCs

- One dashboard can hold matches from several gaming PCs.
- **Connect this PC** on the dashboard opens the Windows app with the server details filled in.

### 📦 Installing and updating

- `PlayScope-Setup.exe` includes PresentMon for frame rates and LibreHardwareMonitor for sensors. It can also install the PawnIO driver for CPU temperature, and start PlayScope when you sign in.
- The dashboard and its database run in Docker, on AMD64 and ARM64.
- Both can update themselves. The Windows app waits until no game is running, and its updates are signed.

### 🔒 Privacy

- Matches are stored on your PC for a week, and on your own server if you use the dashboard. There is no account or cloud service.
- Server locations are looked up locally, from the cloud providers' published address lists.
- PlayScope uses the MIT licence. The optional AMD helper and the bundled tools have their own licences.

### ⚠️ Limits

- The Windows app needs 64-bit Windows and administrator access. The installer isn't code-signed, so Windows may show a warning.
- The dashboard has no login and uploads use plain HTTP, so keep both on your home network or a VPN.
- Anti-cheat software may object to PlayScope or the PawnIO driver.
