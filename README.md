# PlayScope

PlayScope records how your games and connection perform, and shows it on a dashboard you host yourself. A small Windows app on each gaming PC notices when you join a match and records the server, lag spikes, packet loss, frame rate and temperatures. Steam games played without an online match, such as single-player games, are recorded as play sessions. The dashboard keeps every match, with a live view and comparisons between drivers, tuning profiles and PCs. It also shows frame stutters separately from connection lag, with possible causes when the frame data supports them.

<img src="docs/dashboard.png" alt="The dashboard's Overview page with example data: 30-day averages, the latest session's FPS by match, the games played with their Steam icons, and recent sessions">

[Tuning Assistant](docs/tuning.md) works locally on Windows. It records 3DMark scores and helps you compare GPU settings through gameplay. You make changes in your tuning utility. Assisted and Automatic are simulation-only. The dashboard adds matched comparisons, incident timelines and shareable PNGs.

For the full dashboard setup you need an always-on Linux computer or Mac with Docker, such as a home server, and a gaming PC with 64-bit Windows and a graphics driver that supports Vulkan.

## 1. Set up the dashboard

In a terminal on the server, run:

```sh
curl -fsSL https://github.com/johnwatso/PlayScope/releases/latest/download/install.sh | sh
```

It starts the dashboard and prints its local address. You can also [set it up without the script](docs/dashboard.md#without-the-install-script), for example in Portainer.

**Keep it on your home network.** Sign-in is off by default. You can [require a dashboard password](docs/dashboard.md#access-and-privacy). Don’t forward its ports on your router or run it on a rented server without protection.

## 2. Connect your gaming PC

> [!WARNING]
> **Anti-cheat software could still flag PlayScope.** It is designed to stay out of your games: it doesn't read or change a game's memory, inject anything into it or alter its traffic. But it runs as administrator, watches network and frame timing through Windows, and can install a hardware sensor driver (PawnIO). No anti-cheat maker has approved it, so check your game's rules and use it at your own risk. To lower the chance, untick **CPU sensor driver** in the installer. You only lose CPU temperature and power, and motherboard fans.

1. On the gaming PC, download [`PlayScope-Setup.exe`](https://github.com/johnwatso/PlayScope/releases/latest/download/PlayScope-Setup.exe). **[Verify the GitHub attestation](docs/windows-app.md#verify-the-download) before running it as administrator.** A Windows publisher certificate is optional. Stop if verification fails.
2. Choose **Next**, then **Install**. Everything it needs is included and already ticked. On a PC with an AMD graphics card it also shows AMD's terms; choose **I Agree**.
3. Open the dashboard in a browser on the gaming PC, go to **Settings → Upload tokens**, and create a token pinned to this PC’s name. Choose **Connect this PC** in the one-time result. PlayScope opens with everything filled in; choose **Save**.

Now play an online match. Steam games are recognised automatically, and single-player Steam games are recorded too. To change how a Steam game is recorded, or to add a game from another store, use **Settings → Game detection** in the Windows app. Repeat on each gaming PC, giving each its own name.

<img src="docs/preview-overview.png" width="640" alt="Windows app preview with a session summary and three recent matches">

The app sits in the system tray; click its icon to open its window, with **Overview**, **Activity**, **Tuning**, **Video archive** and **Settings** in the sidebar. **Video archive** can copy your gameplay videos to a network share outside online matches; it is off until you turn it on ([details](docs/windows-app.md#recording-manager)).

The app also [works without a dashboard](docs/windows-app.md#without-a-dashboard), keeping the last seven days on the PC.

If the dashboard rejects an upload, the Windows app shows how many rows are waiting. Correcting the token in Settings resumes uploads for that destination. [How the queue works](docs/windows-app.md#upload-recovery).

## Updates

Both parts update themselves once a day. You can turn that off in the Windows app's settings and on the dashboard's **Settings** page. Both accept only releases signed by PlayScope's update key; the dashboard also pins every image by digest. The dashboard's updater needs control of Docker on your server; [here is how to remove it](docs/dashboard.md#updates).

Choose **Glass** (default) or **Classic** in the dashboard’s gear menu or **Settings → Dashboard style**. The choice is saved in this browser. Both the dashboard and the Windows app follow your device’s light or dark theme until you choose one. To change theme or accent colour, use the dashboard’s gear menu or the Windows app’s settings.

Steam library icons are cached by your server; [you can turn them off](docs/dashboard.md#game-artwork).

Players of THE FINALS can add a [finals.id](https://finals.id) key on the dashboard's **Settings** page to see which arena and mode each match was played in, and their FPS in each arena. [More about The Finals page](docs/dashboard.md#the-finals).

New recordings also show [display and sync settings](docs/measurements.md#display-and-sync), with FreeSync details where available and a filter in Compare. Unknown readings stay separate from off; actual VRR activity is not measured.

Open **Overview** to see your latest recording. Choose **Explore key moments** to see how frame rate and network activity changed at the same time. [How PlayScope picks key moments](docs/measurements.md#key-moments).

[Customise Overview](docs/dashboard.md#finding-your-way-around), explore hosting regions under **Servers**, or use **Compare → Before and after** to check a driver or hardware change. [System health](docs/dashboard.md#system-health) shows PC check-ins, sensor coverage, database access and backup reports.

The dashboard’s **GPU** and **CPU** pages show component metrics as cards and line graphs. Choose an overview card to open its graph, then inspect a recording or watch live readings.

A green light beside the PC name shows a recent dashboard check-in, even between recordings. For [3DMark](docs/windows-app.md#3dmark-results), look under **Benchmarks** for scores and **Sessions → Play sessions** for time in the app.

Opening **Live** makes the selected PC upload more often. When nobody is watching, uploads use larger batches while keeping every recorded second. The Windows app also lets you know when the dashboard has an update available.

## More

- [Windows app](docs/windows-app.md): settings, files, graphics card settings, and fixes when a game, FPS or sensors are missing
- [Dashboard](docs/dashboard.md): several PCs, updates, backups, running without Docker, and fixes
- [What the numbers mean](docs/measurements.md): lag spikes, packet loss, regions and server advice
- [Building PlayScope](docs/development.md)
- [Roadmap](ROADMAP.md)
- [Changelog](CHANGELOG.md)

## Licence

PlayScope is under the [MIT licence](LICENSE), with these exceptions:

- `raven-src/` is [Raven](raven-src/NOTICE), under the Apache License 2.0, with its own third-party parts.
- `app/smooth/` is part of [Smooth](app/smooth/README.md), under the MIT licence or the Apache License 2.0. The rest of Smooth is under the GPL and isn't used here.
- `playscope-amd.exe`, the optional AMD helper in releases, is built with AMD's ADLX SDK and has [its own agreement](amd/EULA.txt). Its source in `amd/` is MIT. AMD's SDK is not in this repository.
- The installer includes [other programs](installer/THIRD-PARTY.txt) under their own licences.

- The country flags in [`web/static/flags/`](web/static/flags/LICENSE.txt) are Twemoji graphics by Twitter and contributors, under CC BY 4.0.
- The dashboard's charts are drawn with [Apache ECharts](https://echarts.apache.org), under the Apache License 2.0.
