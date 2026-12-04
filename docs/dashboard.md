# Dashboard

The Windows app sends data to InfluxDB 2.x, and the dashboard reads it from there. Docker Compose runs both, on Linux AMD64 or ARM64. InfluxDB 3 does not work.

## First start

The first start creates the database, a read-only token for the dashboard and a write-only token for the gaming PCs. The `tokens` container does this and then stops, which is normal.

- To use your own tokens, set `INFLUX_READ_TOKEN` and `INFLUX_WRITE_TOKEN` in `.env`.
- The admin password and token only apply to a new, empty database. Changing them later does nothing.
- Data is kept in Docker volumes through updates. `docker compose down -v` deletes it.
- After changing `.env`, run `docker compose up -d`.

## Access and privacy

- The dashboard has no login. Keep it on a trusted network, or put it behind a reverse proxy with HTTPS and a login.
- Anyone who can open it can see the upload token, which can add data but not read or delete it. Set `CONNECT_BUTTON=false` in `.env` to hide it, then [enter the settings by hand](windows-app.md#entering-the-server-settings-by-hand).
- The Windows app uploads over plain HTTP. Never open port 8086 to the internet; use a VPN.
- The web page loads nothing from other sites. The server asks GitHub for new versions once a day; set `UPDATE_CHECK=false` to stop that.

## Several gaming PCs

Choose **Connect this PC** on each one and give each a different **PC name**. The dashboard then has a PC picker, shows every match in progress, and compares PCs under **Compare → PC**.

If InfluxDB isn't at the dashboard's own address on port 8086, set `INFLUX_PUBLIC_URL` in `.env` to the address the PCs should use.

Change a PC's name between matches. Matches already uploaded keep the old name. Matches from versions before PC names appear as `Gaming PC`; set `DEFAULT_PC_NAME` in `.env` to that PC's current name to show them together. Only one PC can be unnamed, so update the app on every PC before adding a second.

## Updates

The `updater` container installs new dashboard versions once a day. Your matches, tokens and settings are kept. To update sooner, run this in the folder with `compose.yaml`:

```sh
docker compose pull && docker compose up -d
```

- **Turning it off:** the updater needs access to Docker on your server (`/var/run/docker.sock`), which is as powerful as an administrator account. It opens no ports, and the dashboard itself has no such access. To stop it, set `COMPOSE_PROFILES=` in `.env` and run `docker compose --profile auto-update rm -sf updater`.
- **Choosing a version:** set `PLAYSCOPE_IMAGE` in `.env`. `:latest` is the newest release, `:0.6` gets fixes to 0.6 only, and `:0.6.0` never changes. To go back, set the older number and run `docker compose up -d`.
- **When the release notes mention Compose or settings changes,** download the new `compose.yaml` and add any new settings from `env.example` to your `.env`.
- **InfluxDB** is never updated automatically. It stays on 2.7 and gets its fixes when you run the command above. Back up before changing it, and don't move to 3.
- **From 0.5.1 or earlier:** download the new `compose.yaml`, set `PLAYSCOPE_IMAGE` to `ghcr.io/johnwatso/playscope-dashboard:latest`, and add `COMPOSE_PROFILES=auto-update`.

## Backups

```sh
docker compose exec influxdb influx backup /tmp/playscope-backup
docker compose cp influxdb:/tmp/playscope-backup ./playscope-backup
```

Keep the backup and your `.env` somewhere safe.

## Fixes

- **Empty or showing an error:** run `docker compose logs web influxdb tokens`, and check that a new match has been uploaded. An empty dashboard is normal until you connect a PC and play.
- **Port already in use:** change `WEB_PORT` in `.env`.
- **PC can't connect:** check `INFLUX_BIND_ADDRESS` in `.env`, and allow port 8086 through the server's firewall.

## Without the image registry

Each release has a Linux AMD64 image as a file:

```sh
gunzip -c playscope-docker-linux-amd64.tar.gz | docker load
```

Set `PLAYSCOPE_IMAGE` in `.env` to the name this prints and `COMPOSE_PROFILES=` to nothing, then run `docker compose up -d --pull never`.

## Without Docker

You need Python 3.10 or later and [InfluxDB OSS 2.x](https://docs.influxdata.com/influxdb/v2/install/). In InfluxDB, create an organization, a bucket, and separate read-only and write-only tokens. Then, from a copy of this repository:

```sh
export INFLUX_URL=http://YOUR_INFLUX_SERVER:8086
export INFLUX_ORG=home
export INFLUX_BUCKET=hopwatch
export INFLUX_TOKEN=YOUR_READ_ONLY_TOKEN
# Optional, for the Connect this PC button:
export INFLUX_WRITE_TOKEN=YOUR_WRITE_ONLY_TOKEN
export INFLUX_PUBLIC_URL=http://YOUR_INFLUX_SERVER:8086
export PORT=3060
python3 web/server.py
```

In PowerShell, set each one with `$env:INFLUX_URL = '...'` and run `python web/server.py`. The server listens on every network interface, so use your firewall to control access.
