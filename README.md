# PlayScope

Gaming and network performance tracking: a Windows tray app and web dashboard.

The Windows app shows which game server **The Finals** or **Modern Warfare 4** is connected to, and logs how clean each match was. Keeps the last 7 days in `C:\ProgramData\Hopwatch`:

- `matches.csv`: one row per match (start, game, server, minutes, stalls, worst stall). A stall is a gap of 50 ms or more between packets from the server; the window shows the 7-day summary per game.
- `hopwatch-seconds.csv`: one row per second in a match (packets each way, longest gap each way). A gap in received packets while sent packets keep flowing means the network or server stalled, not the PC.
- `hopwatch-log.txt`: every server joined.

Installed on Lumi at `C:\Program Files\Hopwatch\hopwatch.exe`, started at login by the scheduled task "Hopwatch" (run with highest privileges, no time limit). Pure logic tests: `rustc --edition 2021 --test app/src/week.rs -o /tmp/week && /tmp/week`.

It doesn't ping. It reads Windows' own kernel network events (ETW, the same data Resource Monitor shows), so it needs admin and never opens the game process.

## FPS, temps and live push (optional, added 2026-11-28)

Each part switches on by itself when its files are present; without them PlayScope works exactly as before.

- **FPS and every PresentMon metric**: put Intel's `PresentMon.exe` (2.6.0 console build, renamed) next to `playscope.exe`. For each match PlayScope runs it against the game's process id with every tracking option that needs no extra hardware (GPU video, frame type, app timing, PC latency, hybrid present, display metadata). It reads Windows' present events (ETW), so it never opens the game. Every column is summarised per second (mean and worst) and per match (average, plus FPS 1% / 0.1% lows and dropped frames). The raw per-frame CSV of each match is kept in `frames\` until that folder passes 2 GB.
- **Temps, power, load, driver**: put the net472 build of LibreHardwareMonitor's `LibreHardwareMonitorLib.dll` (and `HidSharp.dll`) in `lhm\` next to `playscope.exe`. A hidden Windows PowerShell helper reads the sensors every 2 s during a match and exits if PlayScope quits. It uses the same PawnIO driver as FanControl. Every sensor name it found goes to `sensors-found.txt` in the data folder, for checking the mapping in `app/src/perf.rs`.
- **Tuning profiles and voltages**: set `profile=` in `push.ini` (e.g. `stock`, `undervolt`) and every match from then on is tagged with it; the UI's Profiles page compares them. Sensors also log GPU core voltage, memory clock and fan rpm, and CPU average/effective clock and highest core VID.
- **Live push**: tray menu > *Live push settings* creates and opens `push.ini`. Fill in the write-only token; edits apply within seconds, and `enabled=false` turns it off. Rows go to InfluxDB on JohnStudio (`~/Docker/gamestats`, Grafana at http://192.168.1.10:3050). While the server can't be reached, they wait in `push-queue.lp` (up to 50 MB).

**Web UI**: `web/` (Python stdlib server + one-page app, ECharts) runs on JohnStudio as the `gamestats-web` container, http://192.168.1.10:3060. Views: overview with a live card, play sessions (a 45-min gap starts a new one), matches, each match in detail (frame rate, frame-time breakdown, latency, temps, power, network, every PresentMon column), games, and drivers (change against the previous driver). Deploy: `scp -r web/server.py web/static john@192.168.1.10:Docker/gamestats/web/` then `docker compose restart gamestats-web` in `~/Docker/gamestats`. Bump the `?v=` in `static/index.html` after changing the CSS or JS.

The new columns are added on the right of `matches.csv` and `hopwatch-seconds.csv`. Old headers are rewritten at startup. Pure logic tests: `rustc --edition 2021 --test app/src/perf.rs -o /tmp/perf && /tmp/perf` (same for `push.rs`).

## Build (from macOS)

Needs Rust (`x86_64-pc-windows-gnu` target), `brew install mingw-w64 cmake`.

```bash
# 1. Raven UI library (vendored in raven-src, upstream commit 32722ad)
cmake -S raven-src -B raven-src/build-win -DCMAKE_SYSTEM_NAME=Windows \
  -DCMAKE_C_COMPILER=x86_64-w64-mingw32-gcc -DCMAKE_CXX_COMPILER=x86_64-w64-mingw32-g++ \
  -DCMAKE_RC_COMPILER=x86_64-w64-mingw32-windres -DCMAKE_BUILD_TYPE=Release \
  -DRAVEN_BUILD_EXAMPLES=OFF -DRAVEN_BUILD_TESTS=OFF -DRAVEN_BUILD_TOOLS=OFF -DRAVEN_BUILD_WEB=OFF
cmake --build raven-src/build-win --parallel

# 2. PlayScope
cd app && cargo build --release --target x86_64-pc-windows-gnu
```

Output: `app/target/x86_64-pc-windows-gnu/release/playscope.exe`.

## Notes

- MW4's exe name is assumed to be `cod.exe`. If MW4 never shows, check Task Manager > Details and edit `game_for` in `app/src/main.rs`.
- The Finals region labels come from FinalMon's server registry (July 2026); a moved server just shows no region.

## Rename and deployment status

PlayScope was previously called Hopwatch (Windows app), Gamestats (dashboard), and PingPing (local project folder). Source lives in `app/` and `web/`. New builds produce `playscope.exe`; existing local binaries and cached build outputs predate the rename and are excluded from Git.

The running installation on Lumi still uses `C:\Program Files\Hopwatch\hopwatch.exe` and the Hopwatch scheduled task. The deployed dashboard remains at https://gamestats.example.com, in `~/Docker/gamestats` on JohnStudio. Updating this source does not redeploy either installation.

For compatibility, PlayScope continues using `C:\ProgramData\Hopwatch`, the existing CSV/log filenames, ETW session names, the `hopwatch` InfluxDB bucket, and `hopwatch_match` / `hopwatch_second` measurements. Container names and the public hostname also retain their existing names. Existing history, push settings, and queued uploads remain in place.
