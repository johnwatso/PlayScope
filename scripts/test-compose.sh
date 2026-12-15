#!/usr/bin/env bash
# Follows the README's Docker setup from an empty folder, using the local image named in $1, then removes it all.
# The image is served from a throwaway registry, so that updates can be tested.
set -euo pipefail
cd "$(dirname "$0")/.."
source_image=${1:?Usage: test-compose.sh IMAGE}
image=localhost:5000/playscope:latest
docker run -d --name playscope-test-registry -p 127.0.0.1:5000:5000 registry:2 >/dev/null
trap 'docker rm -f playscope-test-registry >/dev/null' EXIT
for _ in $(seq 30); do curl -fsS http://127.0.0.1:5000/v2/ >/dev/null 2>&1 && break; sleep 1; done
docker tag "$source_image" "$image"
docker push -q "$image"
work=$(mktemp -d)
sed "s|ghcr.io/johnwatso/playscope-dashboard:latest|$image|" compose.yaml > "$work/compose.yaml" # and no .env
grep -q "$image" "$work/compose.yaml"
compose() { docker compose --project-name playscope-test --project-directory "$work" -f "$work/compose.yaml" "$@"; }
trap 'compose logs secrets tokens web updater | tail -60; compose down -v; docker rm -f playscope-test-registry >/dev/null' EXIT

ready() {
  for _ in $(seq 60); do
    if curl -fsS http://127.0.0.1:3060/api/overview >/dev/null 2>&1; then return; fi
    sleep 2
  done
  echo "The dashboard did not start" >&2
  return 1
}
compose up -d
ready
grep -q PlayScope <<<"$(curl -fsS http://127.0.0.1:3060/)"
before=$(curl -fsS http://127.0.0.1:3060/api/connect)

# The token the dashboard hands out can write to the bucket but cannot query it.
python3 - "$before" <<'PY'
import json, sys, time, urllib.error, urllib.request
c = json.loads(sys.argv[1])
def call(path, body, kind):
    req = urllib.request.Request(f"http://127.0.0.1:8086{path}", body.encode(), {"Authorization": f"Token {c['token']}", "Content-Type": kind})
    return urllib.request.urlopen(req).read().decode()
now = int(time.time())
call(f"/api/v2/write?org={c['org']}&bucket={c['bucket']}&precision=s", f'hopwatch_match,game=Test,pc=Test minutes=10,fps_avg=100,server="8.8.8.8:1",end_unix={now}i {now - 600}', "text/plain")
try:
    rows = call(f"/api/v2/query?org={c['org']}", f'from(bucket:"{c["bucket"]}") |> range(start:-1d)', "application/vnd.flux")
    assert "hopwatch_match" not in rows, "the upload token can read data"
except urllib.error.HTTPError as e:
    assert e.code in (401, 403, 404), e
PY

# Recreating everything keeps the tokens, the match and the region cache.
compose down
compose up -d
ready
test "$before" = "$(curl -fsS http://127.0.0.1:3060/api/connect)"
curl -fsS http://127.0.0.1:3060/api/matches | python3 -c 'import json,sys; m=json.load(sys.stdin)["matches"]; assert [x["pc"] for x in m] == ["Test"], m'
compose exec -T web python -c 'open("/data/check", "w").close()'

# A new image under the same tag is installed by the updater, without touching the database.
web_image() { docker inspect -f '{{.Image}}' "$(compose ps -q web)"; }
old=$(web_image)
database=$(compose ps -q influxdb)
printf 'FROM %s\nLABEL test=newer\n' "$image" | docker build -q -t "$image" - >/dev/null
docker push -q "$image"
docker tag "$old" "$image" # as on a server, which hasn't seen the new one yet
compose restart updater
for _ in $(seq 60); do
  if [ -n "$(compose ps -q web)" ] && [ "$(web_image)" != "$old" ]; then break; fi
  sleep 2
done
test "$(web_image)" != "$old"
ready
test "$database" = "$(compose ps -q influxdb)"
test "$before" = "$(curl -fsS http://127.0.0.1:3060/api/connect)"

# One that never becomes healthy is replaced by the version before it.
good=$(web_image)
printf 'FROM %s\nHEALTHCHECK --interval=1s --retries=2 --start-period=1s CMD false\n' "$image" | docker build -q -t "$image" - >/dev/null
docker push -q "$image"
docker tag "$good" "$image"
compose restart updater
for _ in $(seq 60); do
  if [[ $(compose logs updater) == *"the previous one is back"* ]]; then break; fi
  sleep 2
done
[[ $(compose logs updater) == *"the previous one is back"* ]]
test "$(web_image)" = "$good"
ready
test "$database" = "$(compose ps -q influxdb)"
docker push -q "$image" # the good one again, for the rest

# The Updates page can stop automatic updates, and ask for one now.
updates() { curl -fsS http://127.0.0.1:3060/api/updates; }
set_updates() { curl -fsS -H 'Content-Type: application/json' -d "$1" http://127.0.0.1:3060/api/updates; }
settled() { # Wait for this update, not the status left behind by the previous one.
  for _ in $(seq 60); do
    if updates 2>/dev/null | python3 -c 'import json,sys; u=json.load(sys.stdin); sys.exit(not (u["available"] and u["state"] == sys.argv[1] and not u["requested"]))' "$1"; then return; fi
    sleep 2
  done
  echo "The updater did not settle" >&2
  return 1
}
compose restart updater
settled current
storage_reported() {
  curl -fsS http://127.0.0.1:3060/api/health | python3 -c 'import json,sys; sys.exit(not (json.load(sys.stdin)["storage"] or {}).get("bytes"))'
}
for _ in $(seq 15); do storage_reported && break; sleep 1; done
storage_reported
set_updates '{"auto": false}' | grep -q '"auto": false'
old=$(web_image)
printf 'FROM %s\nLABEL test=newest\n' "$image" | docker build -q -t "$image" - >/dev/null
docker push -q "$image"
docker tag "$old" "$image"
compose restart updater
sleep 25
test "$(web_image)" = "$old" # off, so it was left alone
set_updates '{"now": true}' >/dev/null
for _ in $(seq 60); do
  if [ -n "$(compose ps -q web)" ] && [ "$(web_image)" != "$old" ]; then break; fi
  sleep 2
done
test "$(web_image)" != "$old"
ready
settled updated
updates | grep -q '"state": "updated"'
updates | grep -q '"auto": false' # kept by the new version
test "$database" = "$(compose ps -q influxdb)"

# Settings can be added later: this one removes the updater and leaves everything else as it was.
test -n "$(compose ps -q updater)"
password=$(compose exec -T influxdb cat /secrets/password)
printf 'AUTO_UPDATE=0\nINFLUX_ADMIN_PASSWORD=too-late\n' > "$work/.env"
compose up -d
ready
test "$password" = "$(compose exec -T influxdb cat /secrets/password)"
test -z "$(compose ps -q updater)"
test "$before" = "$(curl -fsS http://127.0.0.1:3060/api/connect)"

# Starting afresh with a password and token of your own, as in 0.6.0.
compose down -v
printf 'AUTO_UPDATE=0\nINFLUX_ADMIN_PASSWORD=my-own-password\nINFLUX_ADMIN_TOKEN=my-own-token\n' > "$work/.env"
compose up -d
ready
grep -q hopwatch <<<"$(curl -fsS -H 'Authorization: Token my-own-token' http://127.0.0.1:8086/api/v2/buckets)"
compose down -v

# The README's install command, piped into sh as people will run it. Its project is called playscope.
export HOME="$work/home" PLAYSCOPE_COMPOSE_URL="file://$work/compose.yaml"
mkdir "$HOME"
installed() { docker compose -p playscope --project-directory "$folder" -f "$folder/compose.yaml" "$@"; }
trap 'installed logs | tail -60; installed down -v; docker rm -f playscope-test-registry >/dev/null' EXIT
folder="$HOME/playscope"
sh < install.sh | tee "$work/output"
address=$(sed -n 's/^PlayScope is ready. Open //p' "$work/output")
case $address in *localhost*|*127.0.0.1*) echo "It printed no network address: $address" >&2; exit 1;; esac
grep -q PlayScope <<<"$(curl -fsS "$address")"
before=$(curl -fsS "$address/api/connect")

# Running it again, from anywhere, updates the same one.
curl -fsS -H 'Content-Type: application/json' -d '{"note":"test restore","tags":["saved"],"hidden":true}' "$address/api/match/123~Desk/meta" >/dev/null
curl -fsS -H 'Content-Type: application/json' -d '{"label":"backup check","pc":"Desk"}' "$address/api/tokens" >/dev/null
echo WEB_PORT=3061 > "$folder/.env"
PLAYSCOPE_DIR="$work/elsewhere" sh < install.sh | tee "$work/output"
grep -q "Open ${address%:*}:3061" "$work/output"
test ! -e "$work/elsewhere"
ls "$folder"/backups/update-*/influx/*.manifest "$folder"/backups/update-*/.env # it was backed up first
python3 - "$folder"/backups/update-*/playscope.sqlite3 <<'PY'
import sqlite3, sys
db = sqlite3.connect(sys.argv[1])
assert db.execute("PRAGMA integrity_check").fetchone() == ("ok",)
assert db.execute("SELECT note, tags, hidden FROM match_meta").fetchone() == ("test restore", '["saved"]', 1)
assert db.execute("SELECT label, pc FROM ingest_tokens").fetchone() == ("backup check", "Desk")
PY
curl -fsS http://127.0.0.1:3061/api/health | python3 -c 'import json,sys; assert json.load(sys.stdin)["backup"]["bytes"] > 0'
test "$before" = "$(curl -fsS http://127.0.0.1:3061/api/connect)"
installed down -v

# A port that is already taken is explained.
rm "$folder/.env"
docker run -d --name playscope-test-port -p 3060:5000 registry:2 >/dev/null
if sh < install.sh 2> "$work/output"; then exit 1; fi
docker rm -f playscope-test-port >/dev/null
grep -q WEB_PORT=3061 "$work/output"
installed down -v

# A setup with its database somewhere else is left alone.
mkdir -p "$work/custom/db"
echo "# my own" > "$work/custom/compose.yaml"
docker run -d --name playscope-test-custom --label com.docker.compose.project=playscope --label com.docker.compose.service=influxdb \
  --label "com.docker.compose.project.working_dir=$work/custom" -v "$work/custom/db:/var/lib/influxdb2" --entrypoint sleep influxdb:2.7 600 >/dev/null
if sh < install.sh 2> "$work/output"; then exit 1; fi
docker rm -f playscope-test-custom >/dev/null
grep -q 'nothing was changed' "$work/output"
test "$(cat "$work/custom/compose.yaml")" = "# my own"
test "$(ls "$work/custom")" = "$(printf 'compose.yaml\ndb')"

# It updates a real 0.6.0, set up by that version's guide with automatic updates off, and keeps everything.
folder="$work/old"
mkdir "$folder"
cp scripts/playscope-0.6.0/compose.yaml "$folder/compose.yaml" # as it was released
sed -e 's/^COMPOSE_PROFILES=.*/COMPOSE_PROFILES=/' -e 's/dashboard:latest/dashboard:0.6.0/' \
  -e 's/^INFLUX_ADMIN_PASSWORD=.*/INFLUX_ADMIN_PASSWORD=old-password/' -e 's/^INFLUX_ADMIN_TOKEN=.*/INFLUX_ADMIN_TOKEN=old-token/' scripts/playscope-0.6.0/env.example > "$folder/.env"
(cd "$folder" && docker compose up -d)
ready
before=$(curl -fsS http://127.0.0.1:3060/api/connect)
curl -fsS -H 'Authorization: Token old-token' "http://127.0.0.1:8086/api/v2/write?org=home&bucket=hopwatch&precision=s" \
  --data-binary "hopwatch_match,game=Test,pc=Old minutes=10,fps_avg=100,server=\"8.8.8.8:1\",end_unix=$(date +%s)i $(($(date +%s) - 600))"
sed -i "s|^PLAYSCOPE_IMAGE=.*|PLAYSCOPE_IMAGE=$image|" "$folder/.env"
sh < install.sh
ready
test "$(docker inspect -f '{{.Config.Image}}' "$(installed ps -q web)")" = "$image"
cmp "$folder/compose.yaml" "$work/compose.yaml"
test "$before" = "$(curl -fsS http://127.0.0.1:3060/api/connect)"
grep -q '"Old"' <<<"$(curl -fsS http://127.0.0.1:3060/api/matches)"
test -z "$(installed ps -q updater)"
test "$(installed exec -T influxdb cat /secrets/password)" = old-password
ls "$folder"/backups/update-*/influx/*.manifest
echo "Docker setup works, updates itself and installs with one command."
