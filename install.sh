#!/bin/sh
# Installs the PlayScope dashboard with Docker, or brings an existing one up to date. Matches and settings are kept.
#   curl -fsSL https://github.com/johnwatso/PlayScope/releases/latest/download/install.sh | sh
# It downloads compose.yaml to a playscope folder in your home folder (or PLAYSCOPE_DIR) and starts it.
set -eu

fail() { printf '\n%s\n' "$*" >&2; exit 1; }

# This computer's address on the network, or nothing if it can't tell.
lan_address() {
  if command -v ip >/dev/null 2>&1; then
    ip -4 route get 1.1.1.1 2>/dev/null | sed -n 's/.* src \([0-9.]*\).*/\1/p' | head -n 1
  elif command -v ipconfig >/dev/null 2>&1; then
    ipconfig getifaddr "$(route -n get default 2>/dev/null | sed -n 's/.*interface: //p')" 2>/dev/null || true
  fi
}

# All in one function, so that a download that stops halfway runs nothing.
main() {
  url=${PLAYSCOPE_COMPOSE_URL:-https://github.com/johnwatso/PlayScope/releases/latest/download/compose.yaml}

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
  database=$(docker ps -aq --filter label=com.docker.compose.project=playscope --filter label=com.docker.compose.service=influxdb | head -n 1)
  if [ -n "$database" ]; then
    dir=$(docker inspect -f '{{index .Config.Labels "com.docker.compose.project.working_dir"}}' "$database")
    [ -d "$dir" ] || fail "PlayScope is already installed, but its folder is missing: $dir
Put the folder back, with its .env file if it had one, then run this again."
  fi
  dir=${dir:-${PLAYSCOPE_DIR:-$HOME/playscope}}
  mkdir -p "$dir"
  cd "$dir"
  echo "Installing PlayScope in $dir"

  curl -fsSL "$url" -o compose.yaml.new || { rm -f compose.yaml.new; fail "The download failed. Check the internet connection, then run this again."; }
  if [ -f compose.yaml ] && ! cmp -s compose.yaml compose.yaml.new; then
    cp compose.yaml compose.yaml.old
    echo "Replacing compose.yaml. The previous one is now compose.yaml.old."
  fi
  mv compose.yaml.new compose.yaml
  # 0.6.0 turned automatic updates off with an empty COMPOSE_PROFILES. Keep them off.
  if [ -f .env ] && grep -q '^COMPOSE_PROFILES=[[:space:]]*$' .env && ! grep -q '^AUTO_UPDATE=' .env; then
    printf '\nAUTO_UPDATE=0\n' >> .env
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
    echo "If another device can't open it, allow ports $port and 8086 through this computer's firewall."
  fi
  echo "Next, open that address on your gaming PC, go to PCs and follow the steps there."
  echo "There is no login, so keep it on your home network."
}

main
