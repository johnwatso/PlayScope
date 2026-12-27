#!/bin/sh
# Installs the PlayScope dashboard with Docker, or brings an existing one up to date. Matches and settings are kept.
#   curl -fsSL https://github.com/johnwatso/PlayScope/releases/latest/download/install.sh | sh
# It downloads compose.yaml to a playscope folder in your home folder (or PLAYSCOPE_DIR) and starts it.
set -eu

fail() { printf '\n%s\n' "$*" >&2; exit 1; }

# The private half of this Ed25519 key is kept outside GitHub and signs both Windows and container releases.
UPDATE_PUBLIC_KEY=${PLAYSCOPE_UPDATE_PUBLIC_KEY:-MCowBQYDK2VwAyEAAZ/Jsojsmi0xft13+x4pqOw2tJ+iOSRIXjLfMi8w3Dg=}

# This computer's address on the network, or nothing if it can't tell.
lan_address() {
  if command -v ip >/dev/null 2>&1; then
    ip -4 route get 1.1.1.1 2>/dev/null | sed -n 's/.* src \([0-9.]*\).*/\1/p' | head -n 1
  elif command -v ipconfig >/dev/null 2>&1; then
    ipconfig getifaddr "$(route -n get default 2>/dev/null | sed -n 's/.*interface: //p')" 2>/dev/null || true
  fi
}

# Use the installed web image so this also works before the update has been
# downloaded. SQLite's online backup includes committed changes in the WAL.
back_up_metadata() {
  web=$(docker ps -q --latest --filter label=com.docker.compose.project=playscope --filter label=com.docker.compose.service=web) || return 1
  [ -n "$web" ] || return 0
  image=$(docker inspect -f '{{.Image}}' "$web") || return 1
  # The connection is read-only. SQLite may need to create its shared-memory file.
  docker run --rm --network none --volumes-from "$web" --entrypoint python "$image" -c '
import pathlib, shutil, sqlite3, sys, tempfile
source = pathlib.Path("/data/playscope.sqlite3")
if source.exists():
    with tempfile.TemporaryDirectory() as tmp:
        snapshot = pathlib.Path(tmp) / source.name
        db = sqlite3.connect(source.as_uri() + "?mode=ro", uri=True)
        dest = sqlite3.connect(snapshot)
        db.backup(dest)
        dest.close()
        db.close()
        with snapshot.open("rb") as f:
            shutil.copyfileobj(f, sys.stdout.buffer)
' </dev/null > "$1/metadata.tmp" || return 1
  if [ -s "$1/metadata.tmp" ]; then
    mv "$1/metadata.tmp" "$1/playscope.sqlite3"
  else
    rm -f "$1/metadata.tmp" # older installations did not have a SQLite store
  fi
}

# Copies the database and settings to a new folder in backups/. Old copies are left for the owner to remove.
back_up() {
  copy=backups/update-$(date +%Y%m%d-%H%M%S)
  echo "Backing up to $PWD/$copy"
  if [ "$(docker inspect -f '{{.State.Running}}' "$1")" != true ]; then
    echo "InfluxDB is stopped. Only the dashboard metadata can be backed up."
    (umask 077 && mkdir -p "$copy" && chmod 700 backups "$copy" && back_up_metadata "$copy") ||
      fail "The dashboard metadata backup failed, so nothing was changed."
    return
  fi
  # A container of its own does the work, so nothing is left behind in the database's.
  worker=$(docker run -d --network "container:$1" --volumes-from "$1:ro" --entrypoint influx \
    "$(docker inspect -f '{{.Config.Image}}' "$1")" backup /tmp/backup </dev/null) || fail "The backup didn't start, so nothing was changed."
  finished=$(docker wait "$worker")
  if [ "$finished" = 0 ] && (
    umask 077 # it holds passwords and tokens
    mkdir -p "$copy" && chmod 700 backups "$copy" || exit 1
    for file in compose.yaml .env; do
      if [ -f "$file" ]; then cp "$file" "$copy/" || exit 1; fi
    done
    docker cp "$worker:/tmp/backup" "$copy/influx" >/dev/null 2>&1 && back_up_metadata "$copy" || exit 1
    # Only report the timestamp and allocated KiB. The backup stays on the host.
    if [ -n "${web:-}" ] && [ -n "${image:-}" ]; then
      size=$(du -sk "$copy" | cut -f1)
      docker run --rm --network none --volumes-from "$web" --entrypoint python "$image" -c '
import pathlib, sys, time
path = pathlib.Path("/data/last-backup")
tmp = path.with_suffix(".tmp")
tmp.write_text(f"{int(time.time())} {int(sys.argv[1])}")
tmp.replace(path)' "$size" </dev/null || echo "Backup succeeded but its status could not be recorded."
    fi
  ); then
    docker rm "$worker" >/dev/null
  else
    docker logs --tail 5 "$worker" >&2 || true
    docker rm "$worker" >/dev/null || true
    fail "The backup failed, so nothing was changed. Check that there is enough disk space, then run this again."
  fi
}

# All in one function, so that a download that stops halfway runs nothing.
main() {
  release_url=${PLAYSCOPE_RELEASE_URL:-https://github.com/johnwatso/PlayScope/releases/latest/download}
  url=${PLAYSCOPE_COMPOSE_URL:-$release_url/compose.yaml}
  manifest_url=${PLAYSCOPE_MANIFEST_URL:-$release_url/container-release.env}
  signature_url=${PLAYSCOPE_MANIFEST_SIGNATURE_URL:-$manifest_url.sig}
  verify_image=${PLAYSCOPE_VERIFY_IMAGE:-alpine/openssl@sha256:0000000000000000000000000000000000000000000000000000000000000000}

  if ! printf '%s\n' "$verify_image" | grep -Eq '^[a-zA-Z0-9._:/-]+@sha256:[0-9a-f]{64}$'; then
    fail "The signature verifier requires an immutable image digest."
  fi
  command -v curl >/dev/null 2>&1 || fail "PlayScope needs curl. Install it, then run this again."
  command -v docker >/dev/null 2>&1 || fail "PlayScope needs Docker. Install it from https://docs.docker.com/get-docker/ then run this again."
  docker compose version >/dev/null 2>&1 || fail "PlayScope needs Docker Compose. Install it from https://docs.docker.com/compose/install/ then run this again."
  if ! error=$(docker info 2>&1 >/dev/null); then
    case $error in
      *"permission denied"*) fail "You don't have permission to use Docker. Run this again with \"sudo sh\" in place of \"sh\" at the end." ;;
      *) fail "Docker isn't running. Start it, then run this again." ;;
    esac
  fi

  # An existing dashboard stays in its own folder, where its settings are.
  dir=
  open_port=
  database=$(docker ps -aq --filter label=com.docker.compose.project=playscope --filter label=com.docker.compose.service=influxdb | head -n 1)
  if [ -n "$database" ]; then
    dir=$(docker inspect -f '{{index .Config.Labels "com.docker.compose.project.working_dir"}}' "$database")
    [ -d "$dir" ] || fail "PlayScope is already installed, but its folder is missing: $dir
Put the folder back, with its .env file if it had one, then run this again."
    # The downloaded compose.yaml would start an empty database beside one that is kept anywhere else.
    data=$(docker inspect -f '{{range .Mounts}}{{if eq .Destination "/var/lib/influxdb2"}}{{.Type}}:{{.Name}}{{end}}{{end}}' "$database")
    [ "$data" = volume:playscope_influx-data ] || fail "The dashboard in $dir has its own setup, with the database kept somewhere else, so nothing was changed.
Replacing its compose.yaml would start an empty database. To update only the dashboard, see
https://github.com/johnwatso/PlayScope/blob/main/docs/dashboard.md#a-setup-of-your-own"
    # Which address the database's port is open on. Left empty if that is only this server, or none.
    bindings=$(docker inspect -f '{{json .HostConfig.PortBindings}}' "$database")
    case $bindings in
      *'"HostIp":"127.'* | *'"HostIp":"::1"'*) ;;
      *'"HostIp":""'*) open_port=0.0.0.0 ;;
      *'"HostIp":"'*) open_port=$(printf '%s\n' "$bindings" | sed 's/.*"HostIp":"\([^"]*\)".*/\1/') ;;
    esac
  fi
  dir=${dir:-${PLAYSCOPE_DIR:-$HOME/playscope}}
  mkdir -p "$dir"
  cd "$dir"
  echo "Installing PlayScope in $dir"

  # Download everything before touching the installed configuration. The verifier is itself digest-pinned and sees
  # only this temporary directory; a registry tag change or unsigned release therefore cannot choose what Docker runs.
  verify_dir=$(mktemp -d "$PWD/.verify-release.XXXXXX") || fail "Couldn't make a temporary verification folder."
  trap 'rm -rf "$verify_dir"' 0 HUP INT TERM
  curl -fsSL "$url" -o "$verify_dir/compose.yaml" || fail "The Compose download failed. Check the internet connection, then run this again."
  curl -fsSL "$manifest_url" -o "$verify_dir/container-release.env" || fail "The signed release manifest couldn't be downloaded, so nothing was changed."
  curl -fsSL "$signature_url" -o "$verify_dir/container-release.env.sig" || fail "The release signature couldn't be downloaded, so nothing was changed."
  printf '%s\n%s\n%s\n' '-----BEGIN PUBLIC KEY-----' "$UPDATE_PUBLIC_KEY" '-----END PUBLIC KEY-----' > "$verify_dir/public.pem"
  if ! docker run --rm --network none --mount "type=bind,src=$verify_dir,dst=/verify,readonly" --tmpfs /work \
       --entrypoint sh "$verify_image" -ec \
       'openssl base64 -d -A -in /verify/container-release.env.sig -out /work/signature
        openssl pkeyutl -verify -pubin -inkey /verify/public.pem -rawin -in /verify/container-release.env -sigfile /work/signature' \
       >/dev/null 2>&1; then
    fail "The release manifest signature is invalid, so the installed dashboard was left unchanged."
  fi
  expected=$(sed -n 's/^compose_sha256=//p' "$verify_dir/container-release.env")
  count=$(grep -c '^compose_sha256=' "$verify_dir/container-release.env" || true)
  actual=$(docker run --rm --network none --mount "type=bind,src=$verify_dir,dst=/verify,readonly" \
    --entrypoint openssl "$verify_image" dgst -sha256 -r /verify/compose.yaml | sed 's/ .*//') ||
    fail "The verified Compose checksum couldn't be calculated, so nothing was changed."
  if [ "$count" != 1 ] || ! printf '%s\n' "$expected" | grep -Eq '^[0-9a-f]{64}$'; then count=0; fi
  [ "$count" = 1 ] && [ "$actual" = "$expected" ] || fail "The Compose file doesn't match the signed release manifest, so the installed dashboard was left unchanged."
  if [ -f .env ]; then
    images=$(docker compose --env-file .env -f "$verify_dir/compose.yaml" config --images) ||
      fail "The verified Compose file couldn't be read with the current .env, so nothing was changed."
  else
    images=$(docker compose -f "$verify_dir/compose.yaml" config --images) ||
      fail "The verified Compose file couldn't be read with the current environment, so nothing was changed."
  fi
  if [ -z "$images" ] || printf '%s\n' "$images" | grep -Ev '@sha256:[0-9a-f]{64}$' >/dev/null; then
    fail "Every container image must use an immutable name@sha256 digest. Remove mutable image overrides from .env or the shell, then run this again."
  fi

  [ -z "$database" ] || back_up "$database"

  mv "$verify_dir/compose.yaml" compose.yaml.new
  if [ -f compose.yaml ] && ! cmp -s compose.yaml compose.yaml.new; then
    cp compose.yaml compose.yaml.old
    echo "Replacing compose.yaml. The previous one is now compose.yaml.old."
  fi
  mv compose.yaml.new compose.yaml
  rm -rf "$verify_dir"
  trap - 0 HUP INT TERM
  # 0.6.0 turned automatic updates off with an empty COMPOSE_PROFILES. Keep them off.
  if [ -f .env ] && grep -q '^COMPOSE_PROFILES=[[:space:]]*$' .env && ! grep -q '^AUTO_UPDATE=' .env; then
    printf '\nAUTO_UPDATE=0\n' >> .env
  fi

  # Until 0.16.0 gaming PCs uploaded straight to the database. Keep its port open on a server where it was, or they'd stop.
  if [ -n "$open_port" ] && ! grep -qs '^INFLUX_BIND_ADDRESS=' .env; then
    printf '\nINFLUX_BIND_ADDRESS=%s\n' "$open_port" >> .env
    echo "Port 8086 stays open so that connected PCs keep uploading. To close it, see https://github.com/johnwatso/PlayScope/blob/main/docs/dashboard.md#upgrading-from-0160-or-earlier"
  fi

  docker compose pull </dev/null || fail "Docker couldn't download PlayScope. The reason is above."
  # The updater may be replacing the dashboard right now, and two at once get in each other's way. It starts again below.
  docker compose stop -t 30 updater </dev/null || true
  docker compose up -d </dev/null || fail "PlayScope didn't start. The reason is above.
If a port is already in use, put WEB_PORT=3061 in $dir/.env then run this again. For anything else, run: cd \"$dir\" && docker compose logs"

  published=$(docker compose port web 8080 | head -n 1)
  port=${published##*:}
  host=${published%:*}
  case $host in
    0.0.0.0 | "[::]") host=$(lan_address) ;;
  esac
  echo
  echo "PlayScope is ready. Open http://${host:-localhost}:$port"
  if [ -n "$host" ] && [ "$host" != 127.0.0.1 ]; then
    echo "If another device can't open it, allow port $port through this computer's firewall."
  fi
  echo "To connect a gaming PC, open that address on it and go to Settings, then Upload tokens."
  echo "Keep the dashboard on your home network. To reach it from outside, use a reverse proxy with PUBLIC_PROXY=true and a dashboard password."
}

main
