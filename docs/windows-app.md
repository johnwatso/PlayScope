# Windows app

## What the installer includes

| Part | What it adds | Ticked at first |
| --- | --- | --- |
| Frame rate (PresentMon) | FPS, 1% lows, frame times | Yes |
| Sensors (LibreHardwareMonitor) | GPU temperature, clocks, power and fans | Yes |
| AMD tuning detection | Labels matches as stock, undervolted or overclocked on AMD cards | If you have AMD's driver |
| CPU sensor driver (PawnIO) | CPU temperature and power, motherboard fans | Yes |
| Start when I sign in | Starts in the system tray, without a Windows prompt each time | Yes |

PresentMon, LibreHardwareMonitor and the AMD helper are inside the installer. The AMD helper has its own [terms](../amd/EULA.txt), which the installer shows when it is ticked. PawnIO is a kernel driver, downloaded from [its official release](https://github.com/namazso/PawnIO.Setup/releases) and checked before it runs.

Running the installer again updates PlayScope and keeps the parts you have. To add one, tick it.

For an unattended install, run `PlayScope-Setup.exe /S`. Add `/NODRIVER` to leave out PawnIO, or `/AMD` to accept [the AMD helper's terms](../amd/EULA.txt) and include it.

To remove PlayScope, use **Settings → Apps**. Your matches and settings are kept. PawnIO is listed separately, because other tools may use it.

## Updates

PlayScope looks for a new version once a day and installs it when no game is running, then starts again. To update sooner, choose **Check for updates** from the tray icon. To stop automatic updates, untick them in Server settings. Updates are signed, and one that has been changed is refused. The check contacts GitHub and sends no match data.

## Which games are recorded

- Steam games are found from Steam's files on your PC, including other drives. No Steam login or internet lookup is needed.
- The Finals (`Discovery*.exe`) and Call of Duty (`cod.exe`, labelled Modern Warfare 4) are also recognised outside Steam. Other games outside Steam, including shortcuts added to Steam, are not.
- A match starts after three seconds of at least 20 packets a second over public UDP. Offline games, TCP-only games and games with little traffic may not produce matches.
- A launcher or tool inside a game's folder can be recorded as that game.

PlayScope must run as administrator to see network events. It listens to traffic passively and doesn't touch the game.

## Entering the server settings by hand

**Connect this PC** on the dashboard does this for you. It needs the installer, and nothing changes until you choose **Save settings**. If a link you didn't expect opens the settings window, close it.

To do it yourself, open **Server settings** from the tray menu:

1. Enter the **InfluxDB server URL**, **Organization**, **Bucket** and **Write-only API token**. The URL is the InfluxDB address the gaming PC can reach, usually port 8086, not the dashboard's.
2. Set the **PC name**. Every PC needs a different one.
3. Leave the tuning profile on `auto`, or choose a label such as `stock` or `undervolt`.
4. Choose **Test connection**. This adds one `playscope_connection_check` point to the database, which doesn't appear as a match.
5. Tick **Upload gaming and network performance** and choose **Save settings**. This takes effect within seconds; a new tuning profile applies from the next match.

Matches recorded before you connect are not uploaded.

The same settings are in `C:\ProgramData\Hopwatch\push.ini`:

```ini
enabled=true
url=http://YOUR_SERVER_LAN_IP:8086
org=home
bucket=hopwatch
token=YOUR_WRITE_ONLY_TOKEN
profile=auto
pc=Living room
```

## Files

Data is in `C:\ProgramData\Hopwatch`, the name used by earlier versions.

| File | Contents |
| --- | --- |
| `matches.csv` | One summary per match |
| `hopwatch-seconds.csv` | Network and performance, second by second |
| `network-health.csv` | Ping and packet loss |
| `hopwatch-log.txt` | Servers joined and diagnostic messages |
| `install-log.txt` | What the installer did |
| `push.ini` | Server settings |
| `push-queue.lp` | Uploads waiting for the server |
| `diagnostics-latest.json` | PC details from the latest match |
| `sensors-found.txt` | Every sensor found on this PC |
| `regions.tsv` | Cached server locations |
| `frames\` | Optional raw PresentMon captures |

CSV files and logs are kept for seven days. Raw captures are capped at about 2 GB. Waiting uploads are capped at 50 MB; beyond that, new uploads may be dropped, but recording on the PC continues.

## Tuning labels

**Auto** reads AMD's driver settings once, when a match starts, and labels the match as stock, undervolted, overclocked or both. It needs the AMD helper, `playscope-amd.exe`.

- A GPU voltage below the default means undervolt. A maximum GPU or memory frequency above the default means overclock. The driver's automatic modes count too.
- If it can't tell, it records the preset's name, `custom tuning` or `unknown` instead of guessing. Other makes of graphics card, unsupported drivers and PCs with several AMD cards give `unknown`.
- Older drivers may not report default values, and newer cards may report offsets.
- The label covers the GPU only, not the CPU. It doesn't mean the tuning is stable or faster.
- Change tuning before a match. Changes during one aren't noticed.

You can choose a label yourself instead: `stock`, `undervolt`, `overclock`, `overclock + undervolt` or your own text. Labels come from the app and can't be edited on the dashboard.

## PC details

When a match starts, PlayScope records:

- CPU model and cores, usable memory, Windows version and power plan.
- Which known tuning tools are installed or running: MSI Afterburner, Fan Control, AMD Software, Ryzen Master, Intel XTU, HWiNFO, GPU Tweak, EVGA Precision, RTSS and LibreHardwareMonitor. Portable tools are only noticed while running.
- Up to eight fans, along with GPU fan, memory, clock, voltage, power and temperature readings where the hardware reports them.

It only reads, and never changes clocks, voltages or fans. Full lists of software and processes, usernames, serial numbers and file paths are not recorded. With uploads on, these details go to your server with the match.

Sensors are read every two seconds and motherboard fans every ten, in a separate low-priority process. `sensor_poll_ms` shows how long each reading takes. USB fan controllers and drives are not read.

## Fixes

- **No game detected:** check that PlayScope is running as administrator and that no older Hopwatch copy is open. New Steam games are noticed within 30 seconds. See [which games are recorded](#which-games-are-recorded).
- **No FPS or sensors:** check that their parts are installed, look in `hopwatch-log.txt` and `sensors-found.txt`, then restart PlayScope and join a new match. Available sensors depend on your hardware.
- **Uploads failing:** the tray window shows the upload state and how many are waiting. Check the address, firewall, organization, bucket and token. Uploads resume once the settings are right.

## Without the installer

Extract `playscope-windows-x64.zip` to a permanent folder and run `playscope.exe` as administrator.

- For FPS, put the [PresentMon 2.6.0 x64 console build](https://github.com/GameTechDev/PresentMon/releases/tag/v2.6.0) beside it, named `PresentMon.exe`.
- For sensors, put the DLLs from [LibreHardwareMonitor 0.9.6](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/releases/tag/v0.9.6) (`LibreHardwareMonitor.zip`) in a folder named `lhm` beside it.

This copy doesn't update itself. To update it, exit PlayScope, replace `playscope.exe` and start it again.

## Upgrading from Hopwatch

The installer closes the old app and turns off its scheduled task. Settings and history carry over. The old program folder is left for you to delete.
