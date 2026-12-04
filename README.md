# PlayScope

PlayScope records how your games and connection perform. A small Windows app notices when you join a match and records the server, lag spikes, packet loss, frame rate and temperatures. An optional web dashboard shows your history, a live view, and comparisons between drivers, tuning profiles and PCs.

<img src="docs/window.png" width="440" alt="The PlayScope window during a match: FPS, temperatures, ping, lag spikes and recent matches">

## Install the Windows app

You need 64-bit Windows and a graphics driver that supports Vulkan.

1. Download [`PlayScope-Setup.exe`](https://github.com/johnwatso/PlayScope/releases/latest/download/PlayScope-Setup.exe) and run it. It isn't code-signed, so Windows may warn you: choose **More info → Run anyway**.
2. Choose **Next**, then **Install**. Everything it needs is included and already ticked. On a PC with an AMD graphics card it also shows AMD's terms; choose **I Agree**.
3. PlayScope opens its settings. To use it without a dashboard, choose **Save**. Otherwise, carry on below.

Play an online match, then click the PlayScope icon in the system tray to see it. Steam games are recognised automatically.

The installer adds a driver called PawnIO for CPU temperature. If your anti-cheat software objects to it, untick it.

## Set up the dashboard (optional)

You need an always-on computer with Docker, such as a home server. In an empty folder on it, run:

```sh
curl -fLO https://github.com/johnwatso/PlayScope/releases/latest/download/compose.yaml
curl -fLo .env https://github.com/johnwatso/PlayScope/releases/latest/download/env.example
```

Edit `.env`:

- `INFLUX_ADMIN_PASSWORD`: a password of at least eight characters.
- `INFLUX_ADMIN_TOKEN`: a long random value, such as the output of `openssl rand -hex 32`.
- `WEB_BIND_ADDRESS` and `INFLUX_BIND_ADDRESS`: the server's address on your network, so that other devices can connect.

Then start it:

```sh
docker compose up -d
```

Open `http://YOUR_SERVER_IP:3060`. If it doesn't load from another device, allow ports 3060 and 8086 through the server's firewall.

**Keep it on your home network.** The dashboard has no login. See [access and privacy](docs/dashboard.md#access-and-privacy).

## Connect your PC

On the gaming PC, open the dashboard, go to **PCs** and choose **Connect this PC**. PlayScope opens with everything filled in. Choose **Save**, then play a match. Repeat on each gaming PC, giving each its own name.

## Updates

Both parts update themselves once a day. The Windows app waits until no game is running, and only installs signed updates. The dashboard's updater needs control of Docker on your server; [here is how to turn it off](docs/dashboard.md#updates).

## More

- [Windows app](docs/windows-app.md): settings, files, graphics card settings, and fixes when a game, FPS or sensors are missing
- [Dashboard](docs/dashboard.md): several PCs, updates, backups, running without Docker, and fixes
- [What the numbers mean](docs/measurements.md): lag spikes, packet loss, regions and server advice
- [Building PlayScope](docs/development.md)
- [Changelog](CHANGELOG.md)

## Licence

PlayScope is under the [MIT licence](LICENSE), with these exceptions:

- `raven-src/` is [Raven](raven-src/NOTICE), under the Apache License 2.0, with its own third-party parts.
- `playscope-amd.exe`, the optional AMD helper in releases, is built with AMD's ADLX SDK and has [its own agreement](amd/EULA.txt). Its source in `amd/` is MIT. AMD's SDK is not in this repository.
- The installer includes [other programs](installer/THIRD-PARTY.txt) under their own licences.
