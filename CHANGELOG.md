# Changelog

What changed in PlayScope, newest first. Anything under **Unreleased** is on `main` but not in a published release yet.

Each version's section becomes its release notes on GitHub and in the Windows app's update window.

## Unreleased

## 0.18.1 - 2027-01-01

PlayScope 0.18.1 helps Highlighter line up video with rounds in THE FINALS and fixes two cases where the Windows app switched to Classic unexpectedly.

### 🎮 THE FINALS

- The dashboard now shares the round ID and start and end times from finals.id with Highlighter. If more than one round meets the overlap threshold, the dashboard marks the recording as unclear and leaves out the timing.

### 🐛 Bug fixes

- The Windows app no longer switches to Classic just because a desktop automation tool is listening. If Windows rejects a blur effect, PlayScope now tries Glass with a solid background. Choose **Open log** from the tray menu to see why PlayScope started in Classic.
- Start the Windows app with `--glass` to request Glass for one launch, or `--classic` to use the sidebar.
- The Windows design guide now identifies the Tuning and sidebar issues fixed in 0.18.0.

## 0.18.0 - 2026-12-31

PlayScope 0.18.0 brings Glass to the Windows recorder and the dashboard, with live readings on every Windows page and a choice of Glass or Classic in the browser.

### 📊 Dashboard

- The new **Glass** dashboard pairs a floating sidebar with translucent panels over a soft gradient. Switch back to **Classic** in the gear menu or **Settings → Dashboard style**. Each browser remembers its choice.

### 🪟 Windows app

- Glass now runs inside the Windows recorder. Use the floating bar to switch between Overview, Activity, Videos, Tuning and Settings. Open the status pill on any page to see live readings and return to the match.
- The Windows app keeps your saved theme and accent. New installations start with blue. The in-game overlay stays black.
- Live temperatures sit above the Windows navigation bar. Drag the scrollbar to move through longer pages.
- Save and Discard stay within reach while you scroll through connection or video archive settings. Text and list controls open Windows dialogs with searchable lists.
- Windows uses the previous layout when a screen reader or high contrast is active at launch, or if Glass cannot start. You can also launch with `--classic`.

### 🧰 Building PlayScope

- Windows checks exercise the recorder's controls and capture all five Glass pages. The compatibility window can also be checked on Linux and macOS.

## 0.17.0 - 2026-12-28

PlayScope 0.17.0 adds a Tuning Assistant for comparing GPU settings, updates the Windows app's pages, checks signatures on dashboard updates and helps the video archive recover from interruptions.

### ⚠️ Before you update

- **compose.yaml and .env.example changed.** Run the install command again, or download `compose.yaml` and `env.example` from this release.
- PCs that are already connected keep uploading. If you download `compose.yaml` yourself, also put `INFLUX_BIND_ADDRESS=0.0.0.0` in `.env` first. The database's port 8086 is now closed to your network by default, and versions up to 0.16.0 uploaded to it. The install command does this for you.
- If your `.env` chooses a dashboard version by tag, such as `PLAYSCOPE_IMAGE=…:latest`, remove that line first. The install command stops without changing anything until you do.
- With the new `compose.yaml`, a dashboard behind the bundled Cloudflare Tunnel needs `DASHBOARD_PASSWORD`, or `PROXY_AUTHENTICATED=true` if the tunnel has its own sign-in. It doesn't start without one. If another reverse proxy opens your dashboard to the internet, set `PUBLIC_PROXY=true` and one of those too. A proxy used only on your home network keeps working as it is.
- `CONNECT_BUTTON` and `INFLUX_PUBLIC_URL` in the dashboard's `.env` no longer do anything.

### 🔒 Security

- The dashboard keeps database credentials private, limits telemetry uploads and requires authentication in proxy mode.
- Container updates verify signed image digests. GitHub attestations cover release downloads and the dashboard image. Windows publisher signing is optional.
- The Windows app protects saved upload tokens and checks the full archive copy before deleting a recording.
- Provider downloads, XML expansion and web view messages now have resource limits.

### 🎛️ Tuning Assistant

- Compare 3DMark scores with observed GPU settings in the Windows app, even without a dashboard. Choose a baseline and goal, review results and keep checking them through normal gameplay.
- Use **Tuning** on the dashboard to name configurations, compare similar recordings, review Windows incident evidence and export a PNG.
- Real GPU changes stay manual. Try Assisted or Automatic with a simulated Radeon. Licensed Enterprise installations can opt in to local Time Spy launches.

### 🖥️ Windows app

- Overview puts the last session and recent results together. During play, larger readings, a time axis and a chart that fits the window keep the latest lag event in view.
- Square tiles in Overview and Activity use Steam's local game icons. Games without an icon show their initials.
- Activity lets you filter recent results by game and expand a row for details. Choose **View live** when a match starts, or check recording and upload status from the tray icon.
- **Video archive** replaces **Recordings** in the sidebar. Select a transfer to see its full path and status. Settings has shortcuts to each section and shows pending connection edits.
- **Video archive** shows about how long a transfer has left, and says when it is checking a copy before deleting the original.
- The Windows app records 3DMark in **Activity**, including short sessions. The light on the PC icon turns green when the dashboard replies and uploads have no errors.

### 📊 Dashboard

- The PC light shows recent check-ins even between recordings. **Servers** centres the map using the browser’s time zone.
- To connect a PC, create an upload token on the dashboard's **Settings** page and choose **Connect this PC**. It works whether you open the dashboard over HTTP or HTTPS.
- The dashboard still keeps recorded data for good. To set a limit, put `INFLUX_RETENTION` in `.env`, such as `INFLUX_RETENTION=8760h` for a year. This also deletes older data you already have.
- **Benchmarks** has a refresh button and a link to **Play sessions** for time spent in 3DMark.

### 🐛 Bug fixes

- The dashboard's upload token list fits the screen when tokens have long names. On phones, **Revoke** ran off the edge and couldn't be tapped.
- On the dashboard, **Copy invite link** and copying a recording's summary work when the dashboard is opened over HTTP.
- The Windows app looks for 3DMark results in redirected Documents folders and retries files it couldn’t read or queue. It rechecks saved scores once after updating.
- The Windows app shows missing FPS support on first launch. **Check connection** opens Settings when uploads fail.
- Changing the Windows app’s archive switch no longer saves other edits. New or shorter local deletion rules require confirmation. Automatic updates wait for unsaved archive edits.
- Saving the Windows app’s dashboard connection leaves pending overlay shortcut edits alone.
- The Windows app’s video archive carries on checking a copy after a match instead of starting again, so long recordings can finish between matches.
- When the network share is full, the Windows app’s video archive waits for room instead of marking recordings as failed.
- The Windows app checks an archived video again later if it was open in another program when it was due to be deleted. Before, it was kept for good. **Retry transfers** also copies videos again when their copy on the share is missing or different.
- The Windows app archives a video saved over one it had already archived.
- **Archived** and **Space freed** in the Windows app no longer drop after 30 days. Space freed stayed near zero if videos were kept for 30 days or more before deletion.
- The Windows app’s archive speed limit also applies when copies are read back to check them.

## 0.16.0 - 2026-12-15

PlayScope 0.16.0 fixes a privacy issue in Windows diagnostics and adds dashboard tools to explore recordings, compare performance and check system health.

**Do not share diagnostics saved by 0.15.0.** Update the Windows app, export a fresh report and review it before sharing. If you already shared a report, check it privately and rotate any exposed credentials.

### 🖥️ Windows app

- **Export diagnostics…** now includes selected status fields, versions and sensor readings. It leaves out logs, settings files, paths, URLs, names and match history.
- Fixed a crash when exporting diagnostics with Unicode text or missing sensor data.

### 📊 Dashboard

- Overview shows the most recently finished recording that matches your filters, with average FPS, 1% low, stutters and connection quality.
- Choose **Explore key moments** on Overview to review up to three highlights from the recording. Each highlight shows what the frame, CPU, GPU or network readings suggest, with up to ten seconds of context on either side. You can share the selected time by copying the page link.
- Customise the dashboard’s Overview cards, see weekly changes and play activity, and open personal bests for each game.
- The dashboard’s Servers page has a hosting region map, comparison cards, connection history and filters. Save favourite servers, names and notes in your browser. Advice shows the available evidence and uses more neutral wording.
- In **Compare → Before and after**, compare two recordings, date ranges, driver updates or hardware changes. Save selections in your browser and check sample counts and other changes alongside the results.
- Search the dashboard with Ctrl+K or ⌘K, collapse the sidebar, use mobile shortcuts, expand charts and save a recording summary as a PNG.

### 🩺 System health

- The dashboard shows uptime, updates, database access, retention, PC check-ins and available sensors. The Windows app reports its version, pending rows and last successful upload.
- **compose.yaml changed.** Download the updated file for hourly database size reports. The updater checks for dashboard updates before measuring storage. The updated **install.sh** reports the time and size of the last full backup it completed.

### 🐛 Bug fixes

- Dashboard ping comparisons show measured rates when the baseline is zero and flag missing readings or small samples. Overview insights count only recordings with the relevant readings.

## 0.15.0 - 2026-12-15

**Privacy warning for Windows users** — Do not share diagnostics exported by 0.15.0. Reports can contain private server names, folder paths and tokens embedded in URLs. If you already shared a report, review it privately and rotate any exposed credentials.

PlayScope 0.15.0 protects queued uploads and recordings, improves dashboard comparisons and adds direct NVIDIA monitoring, diagnostics export and Fan Control support to the Windows app.

### 🖥️ Windows app

- Added direct NVIDIA GPU telemetry via the driver's own `nvml.dll` (temperature, power, core and memory clocks, load, VRAM, fan speed, driver version and power limit), so NVIDIA cards no longer rely on LibreHardwareMonitor for core metrics and filter out stuck or bogus hotspot readings.
- Added **Export diagnostics…** to **Settings** and the tray menu. It saves a local text report. See the privacy warning above before using it.
- Added the `FanControl.PlayScope.dll` plugin for [Fan Control](https://getfancontrol.com) and live game/match state output (`fancontrol-state.json`), exposing **PlayScope - In Match**, **PlayScope - In Session**, and **PlayScope - Game Active** virtual sensors so Fan Control curves can stay quiet in lobbies and ramp during matches.

### 📊 Dashboard

- Renamed the **Network** page to **Servers** (keeping `#/network` working as an alias) and replaced **Insufficient history** in server advice with **Too few matches**.
- Cleaned up game version labels: strips Unreal Engine metadata and trailing `.0` padding, and shows `Build <id>` directly when a game's `.exe` version stays static across Steam patches (such as THE FINALS).
- Added **Ping vs performance** insights on the **Servers** page (comparing connection stability, lag spikes, and PC latency across ping tiers) and **Ping vs in-game performance** on **The Finals** page (comparing your K/D, win rate, average eliminations, and placement across ping tiers).
- Refined the dashboard navigation and layout: grouped the sidebar into **Activity**, **Performance**, **Integrations**, and bottom **PCs / Settings** links; merged **Matches** and **Play sessions** into a single **Sessions** page with **All | Matches | Play sessions** counts; added a static green recording dot on **Live** plus an improved idle state with a most-recent-session summary; and kept the active PC selector visible in the top bar on tablets and phones.
- Refined individual dashboard pages: adopted a two-column desktop layout on **Settings**, moved performance charts above display and stutter details on session detail pages, flattened nested boxes on **Compare**, added a compact two-run comparison view on **Benchmarks**, added a quick-jump bar on **Games**, persisted search and filter state on **Servers**, and improved **The Finals** table responsiveness on laptops.
- Improved dashboard accessibility and design consistency (`DESIGN.md`): darkened filled primary button accent tokens and lightened `--inactive` text in dark mode to meet WCAG 2.2 AA contrast across all three accents, added distinct primary/secondary/destructive button tiers, and replaced browser `confirm()` prompts with an accessible modal confirmation dialog.

### 🐛 Bug fixes

- The Windows app keeps rejected uploads, retries them after a token change, separates queues by destination and warns when a queue is nearly full. It splits oversized batches and retries valid rows separately.
- Dashboard uploads with pinned PC names preserve spaces and punctuation in game and PC names. Hiding the Connect button keeps per-PC uploads working.
- The dashboard can delete a recording again. It preserves adjacent samples from other recordings, allows retries after partial failure and refuses ambiguous legacy deletions.
- Dashboard session links keep the selected game and recording type, including on mixed-game evenings. Hidden recordings stay out of session totals.
- Dashboard **What changed** uses matching conditions for performance comparisons, flags simultaneous changes together and links each temperature peak to the right recording.
- The dashboard offers a reload button if a script fails to load. The install script now backs up dashboard notes, tags, hidden flags and upload token records alongside the match database.
- Kept dashboard PC status current on phones and tablets, made global PC changes follow Live deep links, and retained session refreshes deferred while a filter is being edited. Historical recordings no longer imply a PC is currently connected.
- Fixed dashboard confirmation cleanup and focus restoration when cancelled, closed or navigated away from; retained overall Compare values when matching changes the weights without excluding recordings; and respected reduced motion in Games shortcuts.
- Fixed the dashboard Live page treating unavailable network readings as zero and showing an old sensor reading as the current value after that sensor stopped reporting.
- Improved dashboard THE FINALS contrast for text on red badges and selected controls, and arena names in the light appearance.
- Fixed the dashboard Compare “About these averages” link returning to Overview instead of focusing its explanation.
- Fixed a dashboard runtime error on the **Servers** page when grouping matches into ping tiers (`ping_tiers` now reads `network_metrics(rows)` directly).
- Fixed **Compare** showing overall averages beside like-for-like percentage deltas when matched comparison is active: headline KPIs now show the matched dataset with the overall average underneath, and per-recording trend charts no longer create spline loops when multiple recordings occur on the same day.

## 0.14.0 - 2026-12-12

PlayScope 0.14.0 adds the Recording Manager to the Windows app, proxied uploads with per-PC tokens and optional dashboard sign-in, smoother mobile-friendly line charts, match ping and recalibrated lag spike detection, fan curve insights, and a customisable in-game overlay. `compose.yaml` and `.env.example` changed (adding `DASHBOARD_PASSWORD`, `DASHBOARD_PASSWORD_FILE`, and the optional Cloudflare Tunnel `tunnel` profile), so download the updated files if you want those settings.

### 🔌 Proxied uploads and access

- The dashboard now accepts telemetry uploads at `/api/ingest`, so gaming PCs can upload through the dashboard instead of connecting straight to InfluxDB.
- The dashboard's **Settings** page lets you create and revoke per-PC or friend upload tokens, optionally pinned to one PC name.
- The Windows app now supports `https://` upload addresses and `/api/ingest` paths in addition to direct InfluxDB URLs.
- The dashboard supports optional password sign-in via `DASHBOARD_PASSWORD` or `DASHBOARD_PASSWORD_FILE`.

### 🔍 Insights, notes and export

- The dashboard's **Overview** page now highlights notable driver, tuning or game-version FPS/stutter changes, thermal peaks and repeated rough connections under **What changed**.
- Match pages now let you save notes and tags, hide or restore recordings, and copy a Discord-friendly summary.
- The **Matches** and **Play sessions** pages now support filtering by tag, toggling hidden recordings, and exporting CSV or JSON.
- The dashboard persists its computed match quality cache in SQLite, pools InfluxDB HTTP connections, caches recent match queries across concurrent requests, and streams **Live** updates over Server-Sent Events (SSE).
- Added local store metadata discovery for Epic Games Launcher, GOG and Xbox/Game Pass in the Windows collector.

### 📊 Dashboard

- Line charts across the dashboard now use smoother curves, soft gradient fills on single-series graphs, solid dark-ringed point markers, and cleaner gridlines, and adapt their height, stroke width, axis spacing and point density to stay readable on phones.
- Match and Live line charts now use semantic metric colours matching the summary cards, and the **Frame rate** chart marks lag spikes, PC freezes and frame stutters along the timeline.
- Creating an upload token in **Settings** now includes a one-click **Connect this PC** link and **Copy invite link** button pointed at `/api/ingest`.
- Match detail pages, the **Matches** list, and **Compare** (under **Refine**) now show and filter by THE FINALS arena and mode when `finals.id` is enabled.
- Added `DASHBOARD_PASSWORD` and `DASHBOARD_PASSWORD_FILE` examples to `.env.example`, disabled crosshair animation lag when hovering across linked match charts, and refreshed the dashboard screenshots in `docs/`.
- Match pages now put **Copy summary** (with ping and THE FINALS arena/mode) and a confirmed **Delete** button in the page header, and **Session** pages highlight best/lowest FPS, thermal/FPS drift, and rough matches across the night.
- Added an optional `tunnel` Cloudflare Tunnel profile to `compose.yaml` (`CLOUDFLARE_TUNNEL_TOKEN` in `.env.example`) for HTTPS access and friend uploads without opening router ports.
- The Windows app's optional in-game overlay now shows live **ping** and **packet loss** when available, and lets you choose its screen **Position** (`Top centre`, `Top left`, `Top right`, `Bottom left`, `Bottom right`) in **Settings**.
- The **GPU** and **CPU** pages now show a **Fan curve insights** card based on recorded core/hotspot temperatures and fan speeds.
- Match ping now appears as a column in **Matches**, in the **Connection** card on match pages, and as a **Ping (ms)** timeline chart on match and **Live** pages when recorded.
- Recalibrated lag spike detection (150 ms and 4× usual interval, up from 100 ms and 3×) and connection ratings (30/90 spikes per hour and 0.5%/2% estimated loss) so ordinary server jitter no longer flags smooth matches as laggy; cached match ratings recompute automatically.
- The Windows app now uses matching 150 ms stall and 100 ms packet-loss gap floors so routine jitter no longer flags smooth matches in **Activity**.
- The **Notes and tags** section on match and play session pages is now off by default and can be toggled on or off from **Settings**.

### 🐛 Bug fixes

- Fixed `/api/match/<id>` returning a 500 error for THE FINALS matches when checking `finals.id` pairing status.

### 📼 Recording Manager

- The Windows app has a new **Recordings** page that copies the videos saved by Radeon ReLive, NVIDIA, OBS or any folder to a network share, straight from the PC. It is off until you turn it on, and only copies until you choose to delete recordings from the PC.
- Copying stops the moment an online match starts and carries on where it stopped two minutes after it ends. You can change the wait, set a speed limit, and choose what happens with games whose matches PlayScope can't see.
- Each copy is checked against the original before it is given its name. An original is deleted only after that, after the number of days you choose, and only while its copy is still on the share. Nothing on the share is replaced: a name already taken gets a number.
- Setting it up takes the share and a choice of names: **By game and season**, **By game**, or **By game, with their original names**. The folders Radeon ReLive, NVIDIA, OBS and Discord save to are filled in for you, and the rest of the settings are under **More settings**.
- **Custom** names are made from templates such as `{Game}/{Season}` and `{Date} - {Map} - {Mode} - {Time}`, with the game, version, driver and FPS recorded at the time. Seasons and versions can be entered by hand, and anything not known is left out of the name.
- It opens the share with your own Windows account, as File Explorer does, so the passwords you saved there and your mapped drives work, even though PlayScope runs as administrator. A share folder that doesn't exist yet is made.
- Recordings waiting to be copied are remembered across restarts, and the page shows progress, speed, what is waiting, what has been archived and the space freed.
- The Windows app's pages are now on **Ctrl+1** to **Ctrl+4**, with **Settings** on **Ctrl+4**.
- For THE FINALS, the dashboard tells the Windows app the arena, mode and season of the round a recording covers, so names can include them.

### 🎨 Icons

- Every icon in the dashboard, in the menu, on the headline numbers, the settings button and the Compare page, now comes from the Lucide icon set instead of being drawn for PlayScope. The menu and close buttons use Lucide icons too, instead of the ☰ and × characters.
- Lag spikes are marked with a warning triangle.

## 0.13.0 - 2026-12-09

PlayScope 0.13.0 adds a page for THE FINALS with each match's arena and mode from finals.id, a Benchmarks page for 3DMark results, a redesigned Compare page that compares like-for-like, and tuning labels set by the Windows app itself.

### 🏆 The Finals

- The dashboard can show which arena and mode each match of THE FINALS was played in. Save a personal [finals.id](https://finals.id) API key on the **Settings** page and a **The Finals** page appears at the bottom of the menu.
- The page pairs each recording with its finals.id round by time, then shows your FPS and 1% low per arena, fastest first, with the resolutions played as badges. It also shows FPS by mode and what is known about your last round.
- Its matches table has the same columns as **Matches**. A Ranked match is one row that opens into its rounds. Recordings that don't line up with a single round are listed as unclear, and **Hide unclear matches** leaves them out.
- Arena pictures come from THE FINALS Wiki. Like game icons, they are cached by the server and follow the **Game icons** setting.
- The key stays on the server and is never shown again. PlayScope reads only your own matches, and **Remove the key** deletes it and everything read from finals.id.

### 🎛️ Tuning profiles

- The Windows app now labels each match's graphics card tuning itself, as **Stock**, **OC**, **UV** or **OC + UV**, from the driver settings it reads when the match starts. The dashboard shows that label instead of working one out.
- The dashboard uses the same short names for older matches, worked out from the settings they recorded: **OC + UV** instead of **overclock + undervolt**, and so on. A raised power limit now counts as **OC**.
- Labels chosen by hand in old versions are no longer used, so the same setup no longer shows up under two names. Old matches without recorded settings have no profile.

### 🏁 3DMark benchmarks

- The Windows app now sends each 3DMark result to the dashboard after the test finishes, with the graphics driver and tuning it ran with. Results saved before are sent once too, without the driver and tuning. Stress tests and feature tests are skipped.
- The dashboard has a new **Benchmarks** page: each test's latest and best score, every run's score over time, and runs grouped by driver and tuning.
- The Windows app no longer records 3DMark as a play session.

### ⚖️ Compare page

- The dashboard's **Compare** page is redesigned. One driver, tuning profile, PC or game version is shown in detail: average FPS, 1% and 0.1% lows and PC latency as large numbers, then stutters, slow seconds, GPU clock and voltage, and a chart with a point for each recording.
- Comparisons are now like-for-like. When you compare two drivers, only recordings made on the same PC, with the same tuning profile, output settings, game version and recording type are set against each other, and each match-up counts by how much both drivers were played in it. The panel lists what was matched and how many recordings were left out. **Use all recordings** shows the plain averages instead, with a note on what differs. Tuning profiles, PCs and game versions are matched the same way.
- A change is only shown in green or red when it's bigger than the usual variation between recordings. Smaller changes, and changes with too few recordings to judge, stay grey. Clocks, voltage and power are always shown as different, never better or worse.
- A note under each comparison says the numbers are averages over whatever was played, and that maps, modes, graphics settings and frame caps aren't recorded.
- The filter row is replaced by the game picker and a **Refine** button for the tuning profile, driver, output settings and game version. The **Region** filter is gone: it only changed which servers were included, not how the PC performed. Game version is a new filter.
- Output settings are shown as small badges (resolution, refresh rate, HDR, FreeSync and the game's VSync request) instead of long text. Hover or focus a badge for the exact values. Unknown readings show as **?**, separately from off.
- With only one driver (or profile, PC, version) recorded, the page still shows all its numbers, and the panel says what is needed to compare. Bars and the **Full table** still show every one's overall averages.

### 📦 Release downloads

- Releases no longer include a separate `playscope.exe`, `README.md`, `docker-image.txt` or `windows-dependencies.txt`. For the Windows app without the installer, use `playscope-windows-x64.zip`, which contains `playscope.exe` and the files it needs.

### 📊 Dashboard

- The dashboard's **Latest session** card shows average FPS as a plain number with a small label above it, instead of in a box of its own, with a thin line between it and **View session**.
- On phones and tablets, the dashboard's charts no longer zoom in when you drag across them, and their tooltips no longer flash while you scroll past. Tap a chart to see its readings; tap anywhere else to close them.
- The **Lag spikes** and **Lost packets** charts draw thinner bars when a match is long or the screen is narrow, so frequent spikes show as separate bars instead of solid blocks.

## 0.12.0 - 2026-12-08

PlayScope 0.12.0 redesigns the Windows app as one window, records Steam and single-player games without adding them, records game versions and NVIDIA cards' driver, fans and power limit, estimates ping for servers that ignore it, adds GPU and CPU cards and graphs, places servers outside Google Cloud and Vultr, and stops the Windows app looking like malware to antivirus software.

### 🟩 NVIDIA graphics cards

- The Windows app now records NVIDIA's own driver version, such as 566.36, instead of the Windows one, so the dashboard's driver filters and **Compare → Driver** read the way NVIDIA numbers its drivers.
- The Windows app now records NVIDIA cards' fan speed, which was missing for most of them.
- The Windows app now records an NVIDIA card's power limit against its default when a match starts, read from `nvidia-smi`, which comes with NVIDIA's driver. The dashboard shows a raised or lowered limit as the **higher power limit** or **lower power limit** tuning profile. Clock and voltage offsets on NVIDIA cards aren't readable this way, so other NVIDIA matches have no profile.
- The dashboard's match details say **Tuning status** instead of **AMD tuning status**.

### 🪟 Windows app window

- The Windows app is now one window with a sidebar: **Overview**, **Activity** and **Settings**. Settings and the recent matches no longer open in a window of their own, and **Ctrl+1**, **Ctrl+2** and **Ctrl+3** switch between them.
- **Overview** shows **Ready to record** with your last session (average FPS, lag spikes, matches) and your recent games. During a recording it shows the game and its picture, elapsed time, FPS, 1% low, ping, packet loss, the frame rate of the last two minutes, GPU and CPU temperature and lag spikes. Single-player sessions leave out the network figures.
- **Activity** replaces **Recent matches**: totals for the last seven days, each game, and up to 40 matches grouped by day.
- **Settings** is grouped into Dashboard, Game detection, Appearance, In-game overlay, and Starting and updating. The theme, accent, games and switches apply as soon as they change; the dashboard connection and the overlay shortcut still wait for **Save** or **Apply**.
- A bar along the bottom says whether the dashboard is connected, connecting, unreachable or not set up, with **Open dashboard** beside it. The sidebar shows the PC's name and the app's version.
- The window can be resized, remembers its size and place, and shows only icons in the sidebar when it is narrow. Closing it still leaves PlayScope recording in the tray.
- New dark and light colours, with the same four accents.

### 🎮 Steam and single-player games

- The Windows app records Steam games by what Steam lists them as, read from Steam's files on the PC. Single-player games are recorded as play sessions without being chosen first, and online-only games as matches. Games with both are recorded as online matches, and as play sessions after 3 minutes in the game without a match. Turn this off with **Record single-player Steam games** in the Windows app's **Settings → Game detection**.
- The dashboard's **Recordings** page is now two pages: **Matches** for online matches, and **Play sessions** for everything played without one. Play sessions leave out the connection columns.
- Steam games never need adding: each is recorded by itself, the way Steam describes it. When Steam has a game wrong, open **Change how a Steam game is recorded** in the Windows app's **Settings → Game detection**, choose the game to see what Steam lists it as and how it is recorded, and change it to **Play sessions**, **Online matches only** or **Don't record**. **Back to automatic** undoes it.
- Adding a game by its program's name has moved under **Games from other stores**.
- The Windows app now finds a Steam game whose program runs from outside its Steam folder, such as a game moved to another drive behind a link, by the game Steam says is running.
- When Steam has no tall picture of a game, the Windows app uses its banner or background instead, cut to fit, rather than its initials.

### 📶 Ping

- When a game server doesn't answer ping, the Windows app now times the last network router on the way to it instead, so most servers get a ping figure. The app's window shows it with a ~, for example ~156 ms.
- The dashboard shows these figures as estimated, with a ~ in tables and an **Estimated ?** note on server and match pages that opens a short explanation of where the number came from. They are never averaged with real pings, and don't count toward a server's connection rating. Matches recorded before this update still show **Not recorded**.

### 🏷️ Game versions

- The Windows app records which version of the game each recording is from: the version written in the game's program file, and Steam's build number for Steam games. The program file is read on disk; the running game is not touched.
- The dashboard shows the game version on each recording. On **Games**, a dashed line marks where each new version was first played, and games with more than one version have a **Compare versions** link. **Compare → Game version** puts each version's FPS, 1% low, stutters, temperatures and power side by side.
- When a game's program file keeps the same version across Steam updates, the dashboard adds the Steam build to tell them apart. Games whose file has no version are shown by Steam build. Recordings made before this update show **Not recorded**.

### 📊 GPU and CPU

- The dashboard's **GPU** and **CPU** pages open with eight cards in the same style as the Overview, each with its recent history. Choosing a card or metric changes the graph straight away, without loading the page again. Other measurements are grouped under the graph, such as temperatures, clocks, memory and fans.
- The graph on those pages looks like a larger card: the card's colour with a soft fill, recordings side by side so days without play don't stretch the line, and a dashed line at the card's value. Pointing at a recording shows its date, PC, game and value.
- The dashboard's GPU and CPU graphs show a game's icon where you switched to that game, so you can see which game each stretch of the line came from. **Game icons** and **Line only** above the graph switch the icons on and off, and the dashboard remembers the choice.
- GPU and CPU have new icons in the dashboard's menu and page headings.
- Dashboard pages load faster, especially over Wi-Fi: the server compresses its pages and data, and the GPU and CPU pages reuse data they have already downloaded.
- With a single recording chosen, summary-only metrics such as 1% low show that recording's value instead of a dash.

### 🖥️ Dashboard

- The dashboard downloads less: browsers keep its scripts and stylesheet until they change instead of fetching them on every visit, the chart library is about 40% smaller, and the Matches and Play sessions lists fetch only the columns they show.
- **Load earlier sessions** on the dashboard's Overview fetches 20 sessions at a time instead of every recording in the range.
- When no PC is playing, the dashboard checks for a new game every 15 seconds instead of every 2. It goes back to every 2 seconds as soon as a game starts or a live view is open.
- Dashboard graphs fit their space when it changes without the window resizing, such as in a tablet's split view.
- In the dashboard, small labels are at least 12 pixels, the CPU links under the Overview cards are easier to tap, and the drop-down arrows match the light theme.
- After opening a page in the dashboard, screen readers start at its heading, and changing a filter reads out what is now shown.
- The dashboard can be added to a phone's home screen with PlayScope's icon, and the phone's browser bar matches the dashboard's theme.

### 🌍 Server locations

- Servers that aren't on Google Cloud or Vultr now have a location, such as The Finals' North American servers that Embark runs itself, which show as Los Angeles. The dashboard estimates them from DB-IP's free city database, which it downloads once a month, and marks them **Estimated by DB-IP**. Matches already recorded on those servers get a location too.
- The Windows app asks the dashboard where a server is when it can't place it itself, so it shows "Playing in Los Angeles, US" instead of "Playing". This needs a dashboard with this update.

### 🔒 Dashboard security

- The dashboard tells browsers to run only its own scripts and not to show it inside other sites, so another page on your network can't trick someone into changing its settings.
- A link to a recording that doesn't exist says **Match not found**. Server errors no longer show Python details in the dashboard; they are in its log.

### 🛡️ Antivirus

- The Windows app makes its own web requests for updates, server locations and the dashboard connection instead of starting hidden PowerShell windows, and runs its sensor and setup scripts as files in its install folder. Windows Defender should be less likely to flag PlayScope as a trojan.
- The Windows app's ZIP download now includes `sensors.ps1` and `setup.ps1`. Keep them beside `playscope.exe`.

### 🐛 Bug fixes

- The dashboard shows icons for games whose Steam community page has no icon, such as Cyberpunk 2077 and Baldur's Gate 3, and tries again after 15 minutes instead of a day when Steam is busy.
- The dashboard no longer lists fans that never turned during a recording. The Windows app reports every fan connector on the motherboard, including empty ones, so recordings showed more fans than the PC has. This also tidies recordings made before this update.

## 0.11.0 - 2026-12-06

PlayScope 0.11.0 adds GPU and CPU metric graphs, links overview cards to their graphs, and lets manual Windows updates run while a game stays open.

### 📊 GPU and CPU

- The dashboard has dedicated **GPU** and **CPU** pages with line graphs for recorded temperatures, power, load, clocks, voltage, fans, memory and frame measurements. Choose a metric, inspect individual recordings, or watch live readings.
- Overview cards open the matching metric graph. CPU temperature and power beneath the GPU cards have their own links. Recording history keeps PCs separate and missing readings as gaps.

### 🐛 Bug fixes

- The Windows app allows manually installing an update while a game is open. Automatic installation still waits for the game to close. Active recordings are saved before installation starts or PlayScope quits. If installation fails to start, recording resumes as a new recording.
- The dashboard’s hamburger button is on the left, beside the navigation drawer. Choosing a page closes the menu even when that page is already open.

## 0.10.1 - 2026-12-06

PlayScope 0.10.1 brings Steam’s compact library icons and country flags to the dashboard.

### 🖼️ Game icons

- Games now use Steam’s square App Icons instead of cropped store banners in recordings, sessions, Games and Live. The server caches the icons locally; browsers never need to contact Steam.
- Older The Finals and Call of Duty recordings can show their icons even without a recorded Steam app ID. The recording’s original ID and telemetry remain unchanged. Other games use their recorded or previously learned Steam app ID, with initials when an icon is unavailable.
- The existing game-artwork setting controls icon downloads and display. No Windows app changes are needed to send icons.

### 🌍 Server locations

- Country flags appear before known location names in recordings, Live, Network, server details and region comparisons, for a consistent left edge.
- Flags are bundled locally and render on Windows as well as other platforms. Unknown or ambiguous locations keep their original labels without a guessed flag.

## 0.10.0 - 2026-12-06

PlayScope 0.10.0 refreshes the dashboard, speeds up uploads while someone watches Live, and lets the Windows app report dashboard updates.

### 📡 Live uploads

- The Windows app checks whether someone is watching the dashboard’s Live page and uploads every two seconds while watched, or every 15 seconds otherwise. Every recorded second is kept. Older or unreachable dashboards keep the usual two-second uploads.
- The Windows app shows when its dashboard reports an available update, with a button opening the dashboard’s settings.

### 🎨 Dashboard

- The dashboard has a refreshed layout with metric history sparklines, a wider latest-session chart, game-time proportions, and recent-session previews.
- The dashboard puts theme and accent controls in a gear menu beside the PC name, with a link to all settings. Smaller screens use a collapsible navigation menu.
- Dashboard charts and session previews keep missing readings as gaps and use cached artwork from the same game where available.

## 0.9.3 - 2026-12-05

PlayScope 0.9.3 starts each match page in the dashboard with a short list of insights.

### 💡 Match insights

- Each match page in the dashboard starts with a short **Insights** list, such as whether the CPU and GPU were evenly matched or which one set the frame rate, high temperatures, a rough connection, steady or uneven frame times, frame stutters, and FPS against the refresh rate and FreeSync range.

## 0.9.2 - 2026-12-05

PlayScope 0.9.2 shows game artwork on older dashboard recordings once the same game has been recorded by a newer Windows app.

### 🖼️ Game artwork

- Older recordings in the dashboard now show game artwork too, once the same game has been recorded by Windows app 0.9.0 or later. Before, only recordings that carried a Steam app ID themselves showed it.

## 0.9.1 - 2026-12-05

PlayScope 0.9.1 adds a Settings page to the dashboard for turning game artwork on or off, and makes the Windows app's update window readable in dark mode.

### 🖼️ Game artwork

- Turn game artwork on or off on the dashboard's new **Settings** page, which replaces **Updates** at the bottom of each page and also holds the update settings. The choice applies to everyone using the dashboard. `GAME_ARTWORK=false` in `.env` still keeps artwork off whatever is chosen there.

### 🐛 Bug fixes

- The Windows app's update window shows what's new in readable colours in both dark and light Windows themes. Before, the text could be hard or impossible to read in dark mode.

## 0.9.0 - 2026-12-05

PlayScope 0.9.0 records display settings and FreeSync status, adds game artwork, single-player play sessions, frame stutter counts and light themes, and makes the in-game overlay show whenever a game is running.

### 📊 Display stats

- The Windows app records output resolution, refresh rate, game window size, Windows HDR where available, and the V-Sync interval requested by the game. Output changes during a recording are flagged; these readings do not reveal the game’s internal render resolution or frame cap.
- With the AMD helper, new recordings include FreeSync support and enabled status read at recording start when the game’s monitor can be matched unambiguously. The dashboard keeps unknown readings separate from off or unsupported. Actual VRR activity and G-Sync remain unmeasured.
- The dashboard’s recording page shows frame time inside, below and above the monitor-advertised FreeSync range, with the amount of captured frame time checked. This does not prove FreeSync was active. **Compare** can filter by captured output settings and warns about changed, mixed or missing settings.

### 🖼️ Game artwork

- The dashboard shows Steam game thumbnails in recordings, sessions, Games and Live. The Windows app now sends the Steam app ID with new recordings; games without a known ID or available artwork show initials.
- The server downloads and keeps artwork locally. Browsers contact only your dashboard. Set **GAME_ARTWORK=false** in `.env` to turn downloads and artwork display off. `compose.yaml` and `.env.example` changed; download the updated Compose file or rerun the README’s install command to use this setting.

### 🎮 Single-player games

- Choose games in the Windows app to record as play sessions, without needing online match traffic. Sessions start when a chosen game is brought to the front, continue through alt-tab and end when it exits, is removed from the selection or another chosen game is brought to the front. Games from other stores can be added explicitly.
- The dashboard’s **Recordings** page and recording-type filter show online matches and play sessions. Play sessions keep FPS, frame times, sensors, tuning and stutters, without network ratings or stats; their time never dilutes online network averages.

### 📉 Frame stutters

- The Windows app counts unusually slow frames during matches and records a likely GPU or CPU/game cause only when that part’s busy time jumps in the same frame. Other causes stay unclear. Missing frame capture is kept separate from a measured zero.
- The dashboard’s match page shows the counts, possible causes and a timeline, separately from network lag spikes. **Compare** shows stutters per hour of checked capture time for drivers, tuning profiles and PCs.
- Older matches can show **Slow seconds (estimate)** from their second-by-second frame data. These count slow seconds, cannot identify a cause, and stay separate from measured frame stutters in comparisons.

### 🎨 Dashboard themes

- Choose **Follow device**, **Dark** or **Light**, and a blue, purple or rose accent, at the bottom of the dashboard. Choices are remembered in this browser. Hidden chart legends stay readable in both themes. Charts change with the theme, including while watching live, and keep their colours independent of the accent.

### 🖌️ Windows app themes

- The Windows app has a light theme. In **Settings → Appearance**, choose **Follow Windows**, **Dark** or **Light**, and a green, blue, purple or rose accent, then **Save**. It follows Windows until you choose, so it turns light if Windows is set to light for apps. The in-game overlay stays black.
- The Windows app's red and grey status colours are a little lighter in the dark theme, to be easier to read.
- The Windows app's Settings window scrolls when its connection details are open, and **Save** stays in view.

### 🕹️ In-game overlay

- The Windows app's overlay now shows whenever a game is running, also in menus, lobbies and offline games. Before, it only showed during a recorded match.
- **Ctrl+Shift+F10** shows or hides it while a game is running. Change or remove the shortcut in **Settings**.
- The overlay's switch in **Settings** now works at once, without **Save**. Before, the example disappeared when a match started and no overlay took its place unless you had saved.
- It stays on the game's screen while you use a window on another screen.
- Automatic updates of the Windows app now also wait while a game is open outside a match.

## 0.8.3 - 2026-12-05

PlayScope 0.8.3 lets you open your games and recent matches in the Windows app while a game is running.

### 🖥️ Windows app

- **See all** opens your games and recent matches while a game is running. **Back** returns to the match. Before, they could only be opened with no game running.

### 🐛 Bug fixes

- Opening the Windows app or its settings now asks Windows to put the window in front. It could open behind other windows.

## 0.8.2 - 2026-12-04

PlayScope 0.8.2 makes the Windows app say why FPS is missing, and adds a button to fix it.

### 🎯 Missing FPS

- The Windows app now says why when FPS isn't being recorded, in its window and in `hopwatch-log.txt`.
- **Fix** beside that message downloads PresentMon, the part that measures FPS, if it is missing or damaged. During a match it also starts PresentMon again.

## 0.8.1 - 2026-12-04

PlayScope 0.8.1 is the first public release. It has a Windows app that records game and network performance for each match, and a self-hosted dashboard for viewing the results. It replaces the early versions 0.6.0 to 0.8.0, and these notes cover everything in them.

### ⬆️ Updating from an early version

- The Windows app and the dashboard update themselves, unless you turned that off. Matches and settings are kept.
- `compose.yaml` and `.env.example` changed. Run the README's install command on the server once to get the dashboard's update controls. It finds your dashboard and keeps your matches and `.env`.
- If you download `compose.yaml` by hand instead and had turned automatic updates off in 0.6.0, add `AUTO_UPDATE=0` to `.env` first. It takes the place of `COMPOSE_PROFILES`.

- If you changed where the database is kept, the install command stops without changing anything. See [A setup of your own](https://github.com/johnwatso/PlayScope/blob/main/docs/dashboard.md#a-setup-of-your-own).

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

### 📊 Summaries

- The dashboard sums up each session, each game and the last 30 days: FPS and 1% low, latency, temperatures, GPU and CPU power, GPU clock, how busy the GPU was, lag spikes and lost packets.
- The dashboard's version is beside the PlayScope name, with a link when there is an update.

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

- One command installs the dashboard and prints the address to open, with nothing to edit. Running it again updates it, after backing up the database and settings. It runs in Docker with its database, on AMD64 and ARM64.
- `PlayScope-Setup.exe` includes PresentMon for frame rates and LibreHardwareMonitor for sensors. It can also install the PawnIO driver for CPU temperature, and start PlayScope when you sign in.
- Both can update themselves. The Windows app waits until no game is running, and its updates are signed.
- The dashboard's **Updates** page turns automatic updates on or off, and installs a new version straight away. If a new version doesn't start, the previous one comes back. `AUTO_UPDATE=0` removes the updater.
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
