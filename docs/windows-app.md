# Windows app

Runs on each gaming PC, records its matches and chosen play sessions and sends them to [your dashboard](dashboard.md).

## Verify the download

Before opening the installer, check the [release notes](https://github.com/johnwatso/PlayScope/releases/latest) for the version and whether the installer also has a Windows publisher certificate. Install the [GitHub CLI](https://cli.github.com/) and sign in with `gh auth login` if needed.

For the latest release, open PowerShell in your downloads folder and run the following commands. For a specific release, set `$tag` to its exact tag instead.

```powershell
$tag = gh release view -R johnwatso/PlayScope --json tagName --jq .tagName
if ($LASTEXITCODE -ne 0 -or !$tag) { throw "Could not identify the release" }
gh attestation verify .\PlayScope-Setup.exe -R johnwatso/PlayScope --signer-workflow johnwatso/PlayScope/.github/workflows/release.yml --source-ref "refs/tags/$tag" --deny-self-hosted-runners
if ($LASTEXITCODE -ne 0) { throw "Verification failed. Do not run the installer." }
```

A successful check ties the exact file to PlayScope's release workflow and tag. Use the same command with `playscope-windows-x64.zip` to check the portable build. Stop if verification fails or an attestation is missing. Older releases can predate attestations.

Without Authenticode, Windows may show **Unknown publisher** even after a successful GitHub check. If the release advertises Authenticode, Windows must also show **PlayScope** as the verified publisher. Cancel if the publisher differs or a signature is invalid. An attestation does not certify the code is safe.

## What the installer includes

| Part | What it adds | Ticked at first |
| --- | --- | --- |
| Frame rate (PresentMon) | FPS, 1% lows, frame times | Yes |
| Sensors (LibreHardwareMonitor) | GPU temperature, clocks, power and fans | Yes |
| AMD tuning detection | Records the graphics card's tuning settings on AMD cards | If you have AMD's driver |

NVIDIA cards need nothing extra: the power limit is read with `nvidia-smi`, which comes with NVIDIA's driver.
| CPU sensor driver (PawnIO) | CPU temperature and power, motherboard fans | Yes |
| Start when I sign in | Starts in the system tray, without a Windows prompt each time | Yes |

PresentMon, LibreHardwareMonitor and the AMD helper are inside the installer. The AMD helper has its own [terms](../amd/EULA.txt), which the installer shows when it is ticked. PawnIO is a kernel driver, downloaded from [its official release](https://github.com/namazso/PawnIO.Setup/releases) and checked before it runs.

Running the installer again updates PlayScope and keeps the parts you have. To add one, tick it. If PresentMon is missing, the **Fix FPS** button in the app's window also adds it.

To change **Start when I sign in** later, use the switch in **Settings**. It opens in the system tray, as administrator and without a prompt, so only a copy in Program Files can do it.

For an unattended install, run `PlayScope-Setup.exe /S`. Add `/NODRIVER` to leave out PawnIO, or `/AMD` to accept [the AMD helper's terms](../amd/EULA.txt) and include it.

To remove PlayScope, use **Settings → Apps**. Your matches and settings are kept. PawnIO is listed separately, because other tools may use it.

## The window

Hover over the tray icon to check recording and upload status. Click it to open the window. Closing the window sends PlayScope back to the tray and recording continues. Choose **Quit** in the tray menu to stop it.

The sidebar has four pages. Press **Ctrl+1** through **Ctrl+4** to switch between them.

- **Overview** shows your last session and the three latest results. Select a row for details. During a match, you can see the game, elapsed time, FPS, 1% low, ping, packet loss, frame rate over the last two minutes, temperatures and the latest network event. Single-player sessions leave out network measurements.
- **Activity** shows seven-day totals and up to 40 recent results. The game filter applies to those rows only. Expand **Games and network history** to see up to six games and the latest 34 results per game, newest on the right. A green circle means no lag spikes, an amber square means one or more spikes and a grey dash means a play session. Choose **View live** to follow an active recording.
- **Video archive** opens the [Recording Manager](#recording-manager) for copying gameplay videos to a network share.
- **Settings** has shortcuts to each group. Choose **Save** or **Discard** for connection and PC name edits. Choose **Apply** for the overlay shortcut. Other settings apply immediately.

<img src="preview-live.png" width="640" alt="Windows app preview during a match with frame rate history, a lag event and temperatures">

<img src="preview-activity.png" width="640" alt="Activity preview with weekly totals, a game filter and recent results">

<img src="preview-settings.png" width="640" alt="Settings preview with section shortcuts, connection details and game detection">

The light on the PC icon turns green when the dashboard replies to PlayScope’s check-in and there’s no upload error. It works while idle and in the narrow sidebar. The bottom bar shows the dashboard connection. If uploads fail, choose **Check connection** to open the connection settings. **Open dashboard** remains available in the tray menu. PlayScope remembers the window size and position. The sidebar switches to icons in narrow windows.

## Updates

PlayScope looks for a new version once a day and installs it when no game is running, then starts again. To stop automatic updates, turn them off in **Settings**.

To update sooner, choose **Check for updates** in **Settings** or from the tray icon. You can install a manual update while a game stays open. PlayScope saves the active recording before closing; measurements pause during installation and resume in a new recording after it restarts.

When updating from 0.10.1 or earlier, close the game for that first update; the older installed updater still has its old restriction.

Updates are signed, and one that has been changed is refused. The check contacts GitHub and sends no match data.

## Which games are recorded

- Steam games are found from Steam's files on your PC, including other drives. No Steam login or internet lookup is needed.
- The Finals (`Discovery*.exe`) and Call of Duty (`cod.exe`, labelled Modern Warfare 4) are also recognised outside Steam. Other games outside Steam can be added under **Settings → Game detection → Games from other stores**.
- A match starts after three seconds of at least 20 packets a second over public UDP.
- Steam games without an online match are recorded as play sessions, as described below. Games outside Steam can be added for that.
- A Steam game is found by the folder its program runs from. If its program runs from somewhere else, such as a game moved to another drive behind a link, it is found by the game Steam says it is running, when Steam or that game's own folder started the program.
- A launcher or tool inside a game's folder can be recorded as that game.

### Single-player games

Steam lists each game's modes in its store categories, and keeps a copy in its files on your PC. PlayScope reads that copy, with no internet lookup, and records Steam games by it:

- **Single-player only**, including games whose only multiplayer is split screen or LAN: a play session, whatever network traffic the game has.
- **Online multiplayer only**: online matches, as before.
- **Both**, or no categories listed: online matches are recorded as usual. After 3 minutes in the game without a match, a play session starts, and it ends when a match starts. A play session cut short by a match is kept only if it lasted 2 minutes, so lobbies and matchmaking don't add short sessions.

To record only online matches and the games you choose, turn off **Record single-player Steam games** in **Settings → Game detection**. It applies at once. If Steam's files can't be read, Steam games are treated as having both.

Nothing needs adding: every installed Steam game is recorded this way by itself. To see how a game is recorded, or to change it when Steam has it wrong, open **Change how a Steam game is recorded** in **Settings → Game detection** and choose the game. PlayScope says what Steam lists it as, and how it is recorded because of that. To change it, choose:

- **Automatic**: the way Steam describes it, as above.
- **Play sessions**: a play session while it runs, whatever its network traffic.
- **Online matches only**: no play sessions.
- **Don't record**: nothing, not even online matches. The overlay still shows over it.

The choice applies at once, and changed games are listed under **Changed games**. Select one and choose **Back to automatic** to undo it. Versions before 0.13 read only the games set to **Play sessions**.

To record a game from Xbox, Epic or another store as play sessions, open **Games from other stores**, enter the game’s `.exe` name as shown in Task Manager’s **Details** tab, give it a name and choose **Add**. Choose the actual game, rather than its launcher. Select an entry and choose **Remove** to stop recording it.

A play session starts when the game is brought to the front. It continues through alt-tab, and ends when the process exits, the game's choice changes, or another game PlayScope records is brought to the front. PlayScope discards recordings shorter than a minute, except for 3DMark sessions. Chosen games use this mode even when they have network traffic, so online matches aren’t recorded as duplicates.

Play sessions keep FPS, frame times, sensors, tuning and stutters, with no ping, packet-loss statistics or server rating. The app keeps them in recent history even without a dashboard; when connected, the dashboard’s **Play sessions** page shows them.

PlayScope must run as administrator to see network events. It listens to traffic passively. It asks Windows which programs are running and where their files are, but doesn't read or change a game's memory, inject anything into it or alter its traffic. Anti-cheat software could still flag it, or the PawnIO driver. If you installed PawnIO and want it gone, remove it in **Settings → Apps**.

## Tuning Assistant

Open **Tuning** to inspect detected settings, choose a baseline and objective, and review benchmark and gameplay history. This works offline. GPU changes are manual. Only the isolated simulator enables Assisted and Automatic. See the [workflow, supported controls and recovery instructions](tuning.md).

## 3DMark results

With **Record single-player Steam games** on, bringing 3DMark to the front starts a play session. PlayScope also recognises standalone installations. The session follows the benchmark as it switches processes. When it ends, you can find it in **Activity** and on the dashboard under **Sessions → Play sessions**, even if the test produced no score.

When 3DMark finishes a test, it saves the result in `Documents\3DMark` (including when you’ve moved Documents or use OneDrive). PlayScope looks there every 30 seconds and sends each new result to the dashboard's **Benchmarks** page: the test, its scores, each test's frame rate, the graphics card and when it ran. PlayScope associates settings only when matching observations bracket the test and cover the interval. It keeps scores with uncertain settings out of tuning comparisons.

- Results saved before PlayScope looked for them are sent the first time it does, without the driver and tuning.
- Stress tests and feature tests have no score and are skipped.
- PlayScope extracts the scores, run ID, timestamps, card and benchmark version. It does not store or send licence keys from the archive.
- Score imports work independently of play session recording. Importing an older score can’t recreate time in the app or missing sensor readings.
- PlayScope queues scores only when a dashboard is configured. It retries unreadable files and records successful queue entries in `benchmarks-sent.txt`. The first scan after updating rechecks older files in case a previous import failed.

## Recording Manager

Copies the videos your recording program saves, such as Radeon ReLive, NVIDIA ShadowPlay or OBS, from the gaming PC to a network share, and can delete them from the PC afterwards. It is on the **Video archive** page, off until you turn on **Archive recordings to a network share**, and only copies until you choose otherwise.

Videos go straight from the PC to the share. They never pass through the dashboard or its server.

### Setting it up

Everything you need is under **Set up**. The rest is under **More settings**, and its defaults suit most people.

1. Enter the **Network share**, such as `\\NAS\Gameplay` or a folder on a mapped drive, and choose **Test**. PlayScope writes a small file there, reads it back and deletes it, and says what went wrong if it can't. A folder that doesn't exist yet is made, as long as the folder it goes in exists.
2. Check the **Recording folders**. Until you first save, the ones found on this PC are filled in: Radeon ReLive (where AMD Software says it saves, and `Videos\Radeon ReLive`), NVIDIA, the Xbox Game Bar's `Captures`, `Discord Clips` and each OBS profile's recording folder. **Add folder…** adds another, and **Add found folder** one found later. Folders inside a source are included, apart from ReLive's `replay_cache` and `thumb_cache`.
3. Choose the **Names on the share** and what happens **After a recording is archived**, then **Save**.
4. Turn on **Archive recordings to a network share**.

Use **Save** or **Discard** in the bar that appears when you edit archive settings. Turning the archive off pauses transfers without saving edits. Turning it on uses the saved settings. PlayScope asks you to confirm before enabling local deletion or shortening the delay. This can also affect videos archived earlier.

A share can't be inside a source folder, or a source inside the share. PlayScope also leaves a hidden `.playscope-archive` file at the top of the share and never reads a folder that has one, so the archive is never copied into itself.

### Names

**Names on the share** offers:

| Choice | Folders | File name |
| --- | --- | --- |
| **By game and season** (at first) | `{Game}/{Season}` | `{Date} - {Map} - {Mode} - {Time}` |
| **By game** | `{Game}` | `{Date} - {Map} - {Mode} - {Time}` |
| **By game, with their original names** | `{Game}` | `{Original}` |
| **Custom** | your own | your own |

**Custom** shows the templates, starting from the choice before it. Names in braces are filled in:

| Name | What it is |
| --- | --- |
| `{Game}` | The game PlayScope recorded at the time, or the folder ReLive or ShadowPlay saved it in |
| `{Season}`, `{Version}` | Entered by hand under **Seasons and versions**; the version otherwise is the one written in the game's program file |
| `{Build}` | Steam's build number. It isn't a version: one version can have several builds |
| `{Date}`, `{Time}` | When the recording started, in this PC's time, such as `2026-12-09` and `21-42-10` |
| `{Map}`, `{Mode}` | The arena and mode, for THE FINALS only, from finals.id through your dashboard |
| `{Driver}`, `{GPU}`, `{FPS}`, `{PC}` | The graphics driver, card, average FPS and the name of this PC during the recording |
| `{Original}` | The recording's own name, without its extension |

**Preview** shows an example as you choose or type.

- Details are those recorded while the recording was made, not when it is copied. PlayScope keeps a short record of each match and play session in `recording-context.csv` for this.
- Anything not known is left out, with the separators around it, so `{Date} - {Map} - {Time}` is `2026-12-09 - 21-42-10` without a map. A group in brackets with nothing known in it, such as `[{FPS} fps]`, is left out whole. Missing details never stop a recording being copied.
- A recording whose game isn't known, such as one made before PlayScope was installed, uses the name under **More settings** › **When the game isn't known**, `Other recordings/{Original}` at first.
- Under **More settings** › **Seasons and versions**, enter a game, **Season** or **Version**, the date it started and its name, such as `Season 12.2`. It applies to that game's recordings from that date until the next one you enter.
- For THE FINALS, a recording waits up to an hour for the dashboard to read its round from finals.id, then is copied with what is known. Without a dashboard, or a finals.id key on it, there is no map or mode.
- A name that is already taken on the share gets ` (2)`, ` (3)` and so on. Nothing on the share is ever replaced. If the same file is already there, it counts as archived.
- Characters Windows doesn't allow in names are replaced, and each folder or file name is kept under 100 characters.

### When it copies

Copying never happens during an online match, so it can't affect ping or frame rate. The settings below are under **More settings**:

- When a match starts, the transfer stops at once and waits. It carries on where it stopped, after **Wait after an online match** (2 minutes at first), unless another match starts.
- In menus, lobbies and between matches, it copies.
- For games whose matches PlayScope can't see, such as games set to play sessions or added from other stores, it waits until the game closes. Choose **Transfer anyway** under **Games whose matches PlayScope can't see** to copy while they run.
- **Wait while any game is running** waits for every game, matches or not.
- **Speed limit** caps copying, and reading copies back to check them, in megabytes a second. 0 is no limit.
- Copying runs at Windows' lowest disk and processor priority.

A recording is copied once its program has finished it: it must have stopped changing for a minute and not be open for writing. If the share can't be reached, PlayScope tries again every minute and the page says **Waiting for network share**. If the share is full, it says **Network share is full** and carries on within a minute of there being room. Neither counts as a failed try. What is waiting is kept in `recordings-queue.txt`, so a restart of PlayScope or the PC carries on where it stopped.

If a program saves a new video over one already archived, the new one is archived as well, and the first copy on the share is left alone.

### Checking and deleting

Each recording is copied to a temporary file on the share, ending in `.playscope-partial`, and compared with the original byte for byte. Only then is it given its name. A match stops the check too, and it carries on from there afterwards, or from the start if PlayScope was restarted or the temporary file has changed. A copy that doesn't match is copied again, up to five times, then listed as failed; **Retry transfers** tries again.

With **Delete it from this PC** under **After a recording is archived**, the original is deleted after **Keep it on this PC for** days, 0 for straight away. It is deleted only if it hasn't changed since it was copied and its copy on the share still matches it byte for byte.

Otherwise the original is kept and the page says why:

- If it couldn't be checked, for example because a video player has it open, PlayScope checks it again after 10 minutes, then an hour, then every 6 hours.
- If its copy on the share is missing or different, nothing more happens until you choose **Retry transfers**, which copies it to the share again. That includes copies you deleted from the share yourself. A copy that is different is left alone, and the new one gets another name.

The original is deleted for good, not moved to the Recycle Bin.

The page shows what it is doing, such as **Transferring recordings** with the speed and time left, **Verifying recording**, **Checking before deleting**, **Waiting for online match to finish** or **All recordings archived**, how many recordings are waiting and their size, how many have been archived, the space freed on this PC, and the recent transfers. Select a transfer to read the full entry, including the path and outcome. **Open share** opens the share in File Explorer.

PlayScope only reads the recording files. It doesn't connect to the recording program or the game.

PlayScope runs as administrator, but the Recording Manager reads recordings and uses the share with your own Windows account, borrowed from File Explorer while you are signed in. So it opens the share as File Explorer does, with the passwords you saved there and your mapped drives, and it can't delete anything you couldn't. If the share asks for a password in File Explorer, tick **Remember my credentials**.

## Appearance

In **Settings → Appearance**, choose **Follow Windows**, **Dark** or **Light**, and a green, blue, purple or rose **Accent colour**. They apply at once. Follow Windows is the default, and changes when Windows does. It uses the mode Windows has for apps, in **Settings → Personalization → Colors**.

The accent colours buttons, switches, the selected page and icons. Green, amber and red keep their meaning in every accent. The [in-game overlay](#in-game-overlay) stays black. The dashboard has [its own choice](dashboard.md#appearance).

## In-game overlay

A small black pill at the top of the screen, with CPU and GPU temperature and power, and FPS. It is off until you turn on **Show CPU, GPU and FPS over the game** in **Settings** and accept the warning about anti-cheat. The switch works at once. While the Settings page is open, an example shows where the pill goes.

- It shows while a [recognised game](#which-games-are-recorded) is running, in a match or not, and needs the game's window in front. It also stays while you use a window on another screen. Clicks go through it.
- **Ctrl+Shift+F10** hides it, and shows it again. It stays hidden until you press it again or PlayScope restarts. To use another shortcut, type it in **Settings** and press Enter or choose **Apply**. Letters and digits need Ctrl or Alt, and F1 to F24, Insert, Delete, Home, End, PageUp and PageDown work alone too. The game doesn't receive the shortcut. Leave it empty for none.
- Windows tells PlayScope when the shortcut is pressed. PlayScope doesn't watch the keyboard.
- Outside a recorded match or chosen play session, FPS and temperatures are measured only for the overlay, and only while it is on and not hidden. Nothing is recorded.
- When a match starts or ends, measuring starts again, so FPS can show a dash for a moment.
- It is a window of PlayScope's own, on top of the game. Nothing else is installed, and nothing is added to the game. Anti-cheat software could still object to a window on top of a game, so check your game's rules.
- It can't show over a game in exclusive full screen. Use borderless or windowed mode.
- Readings this PC doesn't have are left out. CPU temperature and power need the CPU sensor driver.
- The GPU temperature is the core's. PlayScope's window shows the hottest spot where the card reports it, which is higher.
- A window on top can change how Windows displays the game. To check, compare `present_mode`, `fps` and `display_latency_ms` in `hopwatch-seconds.csv` with it on and off.

## Fan Control plugin

PlayScope writes its current game and match state to `C:\ProgramData\Hopwatch\fancontrol-state.json` while running, and resets it to idle on exit. With the optional `FanControl.PlayScope.dll` plugin copied into [Fan Control](https://getfancontrol.com)'s `Plugins\` folder, Fan Control shows three virtual temperature sensors (`100 °C` when active, `0 °C` when idle or if PlayScope stops updating for more than 15 seconds):

- **PlayScope - In Match**: active during an online match, quiet in lobbies and menus.
- **PlayScope - In Session**: active during an online match or single-player play session.
- **PlayScope - Game Active**: active whenever a recognised game is running.

Wire any of these into a Fan Control **Trigger** or **Mix** curve to keep fans quiet in lobbies and steady during matches. See [fancontrol-plugin/README.md](../fancontrol-plugin/README.md) for setup and build details.

## Without a dashboard

Choose **Use this PC only** when PlayScope first opens. **Overview** then shows the current match and your last session, and **Activity** shows seven-day totals and up to 40 recent results, also while a game is running. Square tiles use Steam's local game icons or initials when an icon is missing. The tall game cards use posters from the same local cache. Everything is in [CSV files](#files) on the PC. History beyond that, charts of past matches, tuning profiles and comparisons need [the dashboard](dashboard.md).

You can connect one at any time, but matches recorded before then are not uploaded.

## Entering the server settings by hand

Create a PC-pinned upload token under **Settings → Upload tokens** on the dashboard, then choose **Connect this PC** in its one-time result. It needs the installer, and nothing changes until you choose **Save**. If a link you didn't expect opens the Settings page, leave it without saving.

To do it yourself, open **Settings** from the tray menu:

1. Turn on **Send matches to my dashboard** and set **Name of this PC**. Every PC needs a different name.
2. Open **Connection details** and enter the dashboard upload address (for example `https://playscope.example.com/api/ingest`) and the upload token. Organization and bucket can keep the values shown by the dashboard.
   Use HTTPS for remote connections. HTTP is supported only on loopback.
3. Choose **Test connection**. This adds one `playscope_connection_check` point to the database, which doesn't appear as a match. So does each start of the app.
4. Choose **Save**. It takes effect within seconds and says whether the server answered.

During a recording, every second is kept. With dashboard 0.10.0 or later, the app uploads in 15-second batches until someone opens **Live** for this PC, then uploads every two seconds. The app asks the dashboard for viewing interest every five seconds, so switching to faster uploads can take a few seconds. Older or unreachable dashboards keep the usual two-second uploads. These check-ins send the PC name, app version and, when available, the number of queued rows and time of the last successful upload. The app can also include a game server address when it needs a location. The upload token stays out of the check-in. **System health** shows the latest report for each PC. Testing a connection does not count as an upload.

When the dashboard reports a newer release, the app shows a dashboard update notice with a button opening its settings. If the dashboard uses a custom address, connect from its **Connect this PC** link or set `dashboard=` in `push.ini`.

Matches recorded before you connect are not uploaded.

The same settings are in `C:\ProgramData\Hopwatch\push.ini`:

```ini
enabled=true
url=https://playscope.example.com/api/ingest
org=home
bucket=hopwatch
token=YOUR_UPLOAD_TOKEN
dashboard=https://playscope.example.com
pc=Living room
overlay=true
overlay_hotkey=Ctrl+Shift+F10
theme=system
accent=green
```

`theme` is `system`, `dark` or `light`. `accent` is `green`, `blue`, `purple` or `rose`.

`dashboard` is what **Open dashboard** opens. Without it, PlayScope tries port 3060 on the InfluxDB server.

For a LAN server, terminate TLS at the dashboard or a reverse proxy and use its `/api/ingest` address. The certificate must be trusted by Windows; install your LAN certificate authority in Windows' trusted root store before connecting, or use a certificate from a public authority. PlayScope uses Windows certificate validation and does not send upload credentials after a certificate error. Revoke or rotate any upload token previously used with a non-loopback HTTP address.

## Files

Data is in `C:\ProgramData\Hopwatch`, the name used by earlier versions.

| File | Contents |
| --- | --- |
| `matches.csv` | One summary per match or play session |
| `hopwatch-seconds.csv` | Network and performance, second by second |
| `network-health.csv` | Ping and packet loss |
| `hopwatch-log.txt` | Servers joined and diagnostic messages |
| `install-log.txt` | What the installer did |
| `push.ini` | Settings |
| `fancontrol-state.json` | Live game and match state for the Fan Control plugin |
| `push-queue*.lp` and `push-queue*.target` | Pending uploads and the destination for each queue |
| `push-held.txt` | The old `http://` address whose uploads are waiting for an HTTPS one |
| `diagnostics-latest.json` | PC details from the latest match |
| `sensors-found.txt` | Every sensor found on this PC |
| `regions.tsv` | Cached server locations |
| `benchmarks-sent.txt` and `benchmarks-local.txt` | 3DMark results queued for upload or imported locally |
| `tuning-v1.json` and `stability\` | Local tuning history and pending incident windows |
| `recordings.ini` | Recording Manager settings |
| `recordings-queue.txt` | Recordings found, waiting, archived and deleted |
| `recording-context.csv` | The game, version, driver and FPS of each match and play session, for naming recordings, kept for 400 days |
| `frames\` | Optional raw PresentMon captures |

CSV files and logs are kept for seven days. Raw captures are capped at about 2 GB.

### Upload recovery

The status bar shows the pending row count for the current destination. A row can be a second of readings, a match summary or a benchmark. If the server refuses access, check the address and token in **Settings**. The app retries on the next upload cycle after a settings change. It also retries automatically after five minutes for access or address errors and 30 seconds for temporary failures. If a batch is too large or contains an invalid row, the app tries smaller batches and keeps rejected rows for retry.

Each upload destination has a separate queue. Changing only the token resumes the same queue. Switching servers, paths or direct InfluxDB buckets leaves pending rows on this PC until you switch back. Rows held for an `http://` address on another computer are the exception: they go to the first address that connects after it, because PlayScope no longer uploads to the old one. An older queue without a destination marker is assigned to the first configured destination after upgrading. The app warns when a queue reaches 90% of its 50 MB limit. Once full, new uploads may be dropped. Local recording continues.

## Graphics card settings

When a match starts, PlayScope records what AMD's driver is set to: voltage, GPU and memory frequency, power limit, memory timing, presets and automatic tuning, with the defaults where the driver reports them. This needs the AMD helper, `playscope-amd.exe`, and an AMD card.

On an NVIDIA card, PlayScope reads GPU temperature, power, clocks, load, VRAM, fan speed, driver version and power limit directly from the driver's `nvml.dll` (with `nvidia-smi` as a fallback). Clock and voltage offsets set in tools such as MSI Afterburner can't be read this way, so they aren't recorded. Intel cards, and PCs with several AMD or several NVIDIA cards, aren't recorded for tuning profiles.

The driver version is AMD's Adrenalin version or NVIDIA's version (such as 566.36) where the app can tell, and the Windows driver version otherwise.

From these the app labels the match **Stock**, **OC**, **UV** or **OC + UV** ([how](measurements.md#tuning-profiles)) and sends the label to the dashboard. The settings themselves are also in the `gpu_settings` column of `matches.csv`.

Change settings before a match. Changes during one aren't noticed.

## Display settings

During a match or play session the app samples the game’s monitor, output mode and game window size. Windows HDR is recorded where its newer display API is available; legacy Advanced Color stays a separate reading. The optional AMD helper also reads FreeSync support and enabled status at recording start, without changing any settings. Ambiguous monitor matches stay unknown.

These fields and frame time inside the monitor-advertised FreeSync range are uploaded to the dashboard. The existing local CSV columns are unchanged. Actual VRR activity, G-Sync, internal render resolution, effective V-Sync and frame caps are not measured. See [what the numbers mean](measurements.md#display-and-sync) for coverage and limitations.

## PC details

When a match starts, PlayScope records:

- The game's version, read from its program file on disk, and Steam's build number for Steam games.
- CPU model and cores, usable memory, Windows version and power plan.
- Which known tuning tools are installed or running: MSI Afterburner, Fan Control, AMD Software, Ryzen Master, Intel XTU, HWiNFO, GPU Tweak, EVGA Precision, RTSS and LibreHardwareMonitor. Portable tools are only noticed while running.
- Up to eight fans, along with GPU fan, memory, clock, voltage, power and temperature readings where the hardware reports them.

It only reads, and never changes clocks, voltages or fans. Full lists of software and processes, usernames, serial numbers and file paths are not recorded. With uploads on, these details go to your server with the match.

Sensors are read every two seconds and motherboard fans every ten, in a separate low-priority process. `sensor_poll_ms` shows how long each reading takes. USB fan controllers and drives are not read.

## Fixes

- **No game detected:** check that PlayScope is running as administrator and that no older Hopwatch copy is open. New Steam games are noticed within 30 seconds. See [which games are recorded](#which-games-are-recorded).
- **No FPS:** open the PlayScope window, which says why, and choose **Fix FPS**. If PresentMon is missing or damaged, this downloads it from [its official release](https://github.com/GameTechDev/PresentMon/releases/tag/v2.6.0) and checks it. During a match it also starts PresentMon again. If antivirus software keeps removing `PresentMon.exe`, allow it there first. The reason is also in `hopwatch-log.txt`, on a line starting "No FPS".
- **No sensors:** check that their part is installed and that `sensors.ps1` is beside `playscope.exe`. Inspect `sensors-found.txt` locally. Available sensors depend on your hardware.
- **Sharing diagnostics:** choose **Export diagnostics…** in **Settings** or the tray menu. The Windows app saves a local text file with versions, helper and runtime status, and selected NVIDIA and LibreHardwareMonitor readings. Review it before sharing. Logs, settings files, URLs, paths, names and match history are excluded. **Do not share reports saved by 0.15.0.** Update and export again.
- **Dashboard needs HTTPS:** this PC was connected before 0.17, to an `http://` address on another computer. Recordings wait here until you [connect it to the dashboard's HTTPS address](dashboard.md#upgrading-from-0160-or-earlier).
- **Can't reach server:** PlayScope keeps matches and tries again every 30 seconds. Check that the server is on, that it and this PC are on the same network, and that its firewall allows the dashboard port (3060 by default).
- **Antivirus warning:** Stop the installation and [verify the download](#verify-the-download). If the alert persists, investigate it before allowing administrator access.
- **Server refused:** the token, organization or bucket is wrong. Choose **Connect this PC** on the dashboard again.

## Without the installer

Extract `playscope-windows-x64.zip` to a permanent folder and run `playscope.exe` as administrator. Keep `sensors.ps1` and `setup.ps1` beside it: `sensors.ps1` reads the PC's hardware details and sensors.

- For FPS, put the [PresentMon 2.6.0 x64 console build](https://github.com/GameTechDev/PresentMon/releases/tag/v2.6.0) beside it, named `PresentMon.exe`.
- For sensors, put the DLLs from [LibreHardwareMonitor 0.9.6](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/releases/tag/v0.9.6) (`LibreHardwareMonitor.zip`) in a folder named `lhm` beside it.

This copy doesn't update itself. To update it, exit PlayScope, replace `playscope.exe`, `sensors.ps1` and `setup.ps1`, and start it again.

## Upgrading from Hopwatch

The installer closes the old app and turns off its scheduled task. Settings and history carry over. The old program folder is left for you to delete.

## Frame stutter recording

During a recorded match, PlayScope checks frames from PresentMon for unusually long frame times, and saves the counts in the local second and match CSVs and uploads. No setting is needed. Missing capture stays blank; zero means frames were checked without finding a stutter. The dashboard shows counts and likely causes. See [the counting rules](measurements.md#frame-stutters).
