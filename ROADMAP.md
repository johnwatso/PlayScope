# Roadmap

What might come next for PlayScope. Nothing here is promised, and the order isn't fixed. Completed items stay crossed out below; the [changelog](CHANGELOG.md) has the details.

## Completed

Implemented on `main`, not yet in a published release.

- ~~**Themes:** light, dark and follow-device themes, with accent colours, in both the dashboard and Windows app.~~
- ~~**Stutter detection:** frame-level counts and likely causes, match timelines and comparisons, with older slow-second estimates shown separately.~~
- ~~**Single-player games:** opt-in play sessions for Steam and explicitly added games from other stores, with performance data and no network ratings.~~
- ~~**Game thumbnails:** Steam artwork cached by the server for recordings, sessions, Games and Live, with a setting to disable it and initials as a fallback.~~
- ~~**A better-looking Windows app:** one resizable window with Overview, Activity and Settings pages, which remembers its size and position.~~
- ~~**Recording Manager:** copies gameplay recordings to a network share outside online matches, checks each copy, names them from templates and can delete them from the PC afterwards.~~
- ~~**Proxied uploads, tokens and sign-in:** `/api/ingest` on the dashboard, per-PC/friend upload tokens with one-click invite links, HTTPS upload support in the Windows app, and optional password sign-in (`DASHBOARD_PASSWORD`).~~
- ~~**Insights, notes and export:** "What changed" on Overview, optional Notes and tags (toggleable in Settings), hide/restore recordings, Discord summary copy, and CSV/JSON export.~~
- ~~**Local store discovery:** Epic Games, GOG and Xbox/Game Pass install metadata discovery in the Windows collector.~~

## Planned

### Friends sending their stats to your server

Friends can send their matches to your dashboard from their own homes through `/api/ingest` and per-PC upload tokens (e.g. behind Cloudflare Tunnel or a reverse proxy), without exposing InfluxDB.

- ~~Off by default for the server, and each friend opts in on their own PC.~~
- ~~HTTPS and `/api/ingest` upload support in the Windows app and dashboard.~~
- ~~Per-PC / friend upload tokens with revocation and one-click `playscope://connect` invite links.~~
- ~~Optional dashboard password login (`DASHBOARD_PASSWORD` / `DASHBOARD_PASSWORD_FILE`).~~
- Optional Cloudflare Tunnel profile in `compose.yaml`, clear disclosure of what is sent before a friend opts in, and a way to delete a PC's or friend's matches from the dashboard.

### Enhanced Fan Control support & fan curve suggestions

Integrate with [Fan Control](https://github.com/Rem0o/FanControl.Releases) on Windows so PlayScope understands how your fans are actually controlled and can recommend better curves from real match telemetry.

- **Fan Control plugin:** ~~a lightweight plugin (`FanControl.PlayScope.dll`) using `FanControl.Plugins` to share PlayScope's active-game and match state (`In Match`, `In Session`, `Game Active`) so Fan Control can ramp curves during matches and stay quiet in lobbies.~~ Reading Fan Control's saved curve JSON so PlayScope knows which curve drives which fan and temperature sensor is still planned.
- **Fan curve suggestions:** correlate recorded GPU/CPU core & hotspot temperatures, hotspot-to-core delta, fan RPM, and sustained thermal load across matches to suggest concrete curve improvements — such as raising the ramp before hotspot hits 90°C, keeping a steadier floor to stop audible ramping, or tuning hysteresis when temperatures oscillate.
- **Before/after thermal & noise comparison:** track average fan RPM alongside peak and sustained temperatures across tuning or fan-curve changes on the **Compare** page.

### More detail for The Finals

Use [finals.id](https://finals.id) to add the map and mode to each match, then filter and compare by them. Map and mode affect FPS, so this would make driver and tuning comparisons fairer.

- ~~Read matches with a personal finals.id API key, pair them with recordings by time, and leave the map and mode empty when it isn't clear.~~ The dashboard's **The Finals** page does this.
- ~~Optional. PlayScope never asks for a game account's password.~~
- ~~Show the arena and mode on a match's own page, in **Matches**, and as filters in **Compare**.~~
- A dashboard holds one key, so it shows one player's matches. Several players would need a key each, tied to their PCs.

### More stats

Record more about the display and the game's settings, starting with FreeSync.

- ~~Show FreeSync support and enabled status at recording start when the AMD helper can identify the game’s monitor unambiguously.~~
- ~~Record output resolution, refresh rate, game window size, Windows HDR where available and requested V-Sync, with changed settings flagged and a filter in Compare.~~
- ~~Show captured frame time inside the monitor-advertised FreeSync range, with capture coverage and below/above totals.~~
- Establish whether FreeSync was actually working during the match. Support, enabled status and FPS inside the range do not prove this; activity is still shown as **Not measured**.
- Include G-Sync and other variable refresh rate displays where possible.
- Record the game’s internal render resolution, effective V-Sync and frame rate limits. Output settings and the game’s requested V-Sync are available, but driver overrides, upscalers and in-game caps are not yet measured.

### More for the in-game overlay

The Windows app has an optional overlay of its own, with CPU, GPU and FPS.

- Measure whether it costs FPS or adds latency, and whether FreeSync keeps working under it.
- Add 1% low, ping and packet loss, with a choice of what appears, where and how big.
- It can't show over games in exclusive full screen. Programs that can, such as RTSS, hook into the game to draw, so PlayScope won't use them.

### Games from other stores

Find games from Xbox and Game Pass, Epic, GOG, EA and Battle.net by themselves, so they don't have to be added by their program's name. Steam games are found today.

- Windows keeps its own list of the programs it recognises as games, whatever the store. Read that first.
- Read the stores' own install records too: Epic's manifests, GOG's registry entries and the Xbox game folders. Nothing is looked up online.
- These stores don't say whether a game is single-player, so record their games like Steam games that have both: online matches as usual, and a play session after 3 minutes without one.
- Read the games added to Steam from elsewhere, such as emulators, with their names and artwork.

### More for the Recording Manager

The Windows app's [Recording Manager](docs/windows-app.md#recording-manager) archives recordings to a network share. Next:

- **Game details from more places:** seasons and versions for more games found automatically, instead of entered by hand, from sources like finals.id is for THE FINALS.
- **Save AMD Instant Replay at the end of each match:** when a match ends, PlayScope presses the **Save Instant Replay** shortcut set in AMD Software, so each match is saved as its own replay without pressing anything. The replay covers as much of the match as the replay length set in AMD Software. It would read the shortcut from AMD Software's settings, and could do the same for NVIDIA's Instant Replay and OBS's replay buffer.
- **Recordings tied to their matches:** a small `.playscope.json` file next to each archived video, with the match it covers and its readings, so the dashboard can link a match to its video and the video can be matched up again after it is moved.
- **Performance overlays on videos:** a copy of a recording with FPS, frame times and temperatures drawn over it, made with FFmpeg when you ask, never during a match. The original is always kept.
- **Benchmark video comparisons:** two recordings of the same test side by side, with their readings, for comparing drivers or tuning.
- **Archive status in the dashboard:** whether each PC's recordings are archived, and how much is waiting.

### Linux

Record games on Linux gaming PCs, including Steam Deck and Windows games running through Proton. The dashboard already runs on Linux.

- Network events, frame rate and sensors all come from Windows-only tools today, so each needs a Linux replacement.
- A first version could cover Steam games and network quality, with FPS and sensors after that.

## Maybe

### SwiftBot

Connect to [SwiftBot](https://github.com/johnwatso/SwiftBot), a Discord bot app for Mac. It could post a summary after a play session, answer a command such as "how was my last match?", or warn a channel when a server is having a bad night. Posting would be opt-in for each person. A small, documented read-only API on the dashboard would let other tools do the same.

## Other ideas

Not planned yet, but they fit with the above.

- **Notes and tags on matches**, such as "new router" or "DLSS on", to filter and compare by.
- **Before and after:** point out when FPS, temperatures or packet loss changed after a driver update or tuning change.
- **Export and delete from the dashboard:** download matches as CSV, and remove a match, a PC or a friend's data.
- **Tuning details for NVIDIA and Intel cards.** NVIDIA cards have their power limit recorded; clock and voltage offsets on NVIDIA cards, and Intel cards, aren't covered yet.
- **Code signing for the installer**, so Windows stops warning about it.

## Always

- PlayScope itself stays out of games: no reading their memory, injecting code or altering traffic.
- It should need as little extra software as possible.
- Your data stays on your own machines unless you choose to send it somewhere.
- The basic setup stays one command and one installer. Everything above is optional.
