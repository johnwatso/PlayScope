# FanControl.PlayScope

A lightweight [Fan Control](https://getfancontrol.com) plugin that exposes PlayScope's live game and match state as virtual temperature sensors.

## Sensors exposed

| Sensor | Value | When active |
| --- | --- | --- |
| **PlayScope - In Match** | `100 °C` / `0 °C` | An online match is being played (stays `0 °C` in lobbies and menus) |
| **PlayScope - In Session** | `100 °C` / `0 °C` | Any online match or single-player play session is active |
| **PlayScope - Game Active** | `100 °C` / `0 °C` | Any detected game is running, including lobbies and menus |

If PlayScope closes or stops updating its state file for more than 15 seconds, all sensors reset to `0 °C` so fans never stay stuck at gaming speed.

## Setup in Fan Control

1. Copy `FanControl.PlayScope.dll` into your Fan Control `Plugins\` folder.
   - If you downloaded the DLL directly from GitHub, right-click it → **Properties** → tick **Unblock**.
2. Restart Fan Control (or click **Refresh sensors**).
3. Add a **Trigger** fan curve (or **Mix** curve) using **PlayScope - In Match** (or **PlayScope - In Session**):
   - Trigger on at `50 °C`, trigger off at `50 °C` (or add a response time / hold delay to smooth brief transitions).
   - Combine it with your normal temperature curve in a **Mix (Max)** curve so fans hold a steady floor while in a match and stay quiet in lobbies.

## Building from source

Requires the [.NET SDK](https://dotnet.microsoft.com/download) (8.0 or newer). The plugin targets `netstandard2.0` with no external dependencies, so a single DLL works in both `.NET Framework 4.8` and `.NET 8/10` builds of Fan Control.

```sh
./scripts/build-fancontrol-plugin.sh
```

The script downloads a pinned Fan Control release archive to extract `FanControl.Plugins.dll` as a compile-time reference (not redistributed) and builds `fancontrol-plugin/build/FanControl.PlayScope.dll`.
