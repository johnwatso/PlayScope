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
# Use the disposable registry for the exact repository allowlist in this test only.
python3 - "$work/compose.yaml" <<'PYTEST'
from pathlib import Path
import sys
source = Path("compose.yaml").read_text()
pattern = r"^ghcr\.io/johnwatso/playscope-dashboard@sha256:"
assert source.count(pattern) == 1
Path(sys.argv[1]).write_text(source.replace(pattern, "^localhost:5000/playscope@sha256:"))
PYTEST
mkdir "$work/feed"
openssl genpkey -algorithm ed25519 -out "$work/update-key.pem"
export PLAYSCOPE_UPDATE_PUBLIC_KEY
PLAYSCOPE_UPDATE_PUBLIC_KEY=$(openssl pkey -in "$work/update-key.pem" -pubout -outform DER | base64 -w0)
export INFLUXDB_IMAGE=influxdb:2.7
export PLAYSCOPE_UPDATER_IMAGE=docker:cli
export PLAYSCOPE_VERIFY_IMAGE=alpine/openssl
export PLAYSCOPE_UPDATE_MANIFEST_URL=http://host.docker.internal:38080/container-release.env
registry_ref() {
  digest=$(curl -fsSI -H 'Accept: application/vnd.docker.distribution.manifest.v2+json' \
    http://127.0.0.1:5000/v2/playscope/manifests/latest | sed -n 's/^[Dd]ocker-[Cc]ontent-[Dd]igest: *//p' | tr -d '\r')
  printf '%s@%s\n' "${image%:*}" "$digest"
}
sign_manifest() {
  ref=$1
  compose_hash=$(sha256sum "$work/compose.yaml" | cut -d' ' -f1)
  printf 'version=test\nweb_image=%s\ncompose_sha256=%s\n' "$ref" "$compose_hash" > "$work/feed/container-release.env.new"
  openssl pkeyutl -sign -rawin -inkey "$work/update-key.pem" -in "$work/feed/container-release.env.new" | \
    base64 -w0 > "$work/feed/container-release.env.sig.new"
  mv "$work/feed/container-release.env.new" "$work/feed/container-release.env"
  mv "$work/feed/container-release.env.sig.new" "$work/feed/container-release.env.sig"
}
export PLAYSCOPE_IMAGE
PLAYSCOPE_IMAGE=$(registry_ref)
sign_manifest "$PLAYSCOPE_IMAGE"
python3 -m http.server 38080 --bind 0.0.0.0 --directory "$work/feed" > "$work/feed.log" 2>&1 &
feed_pid=$!
for _ in $(seq 30); do curl -fsS http://127.0.0.1:38080/container-release.env >/dev/null 2>&1 && break; sleep 1; done
compose() { docker compose --project-name playscope-test --project-directory "$work" -f "$work/compose.yaml" "$@"; }
trap 'compose logs secrets tokens web updater | tail -60; compose down -v; kill "$feed_pid"; docker rm -f playscope-test-registry >/dev/null' EXIT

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

# A scoped token can upload through the dashboard but cannot access InfluxDB directly.
upload=$(curl -fsS -H 'Content-Type: application/json' -d '{"label":"Compose test","pc":"Test"}' http://127.0.0.1:3060/api/tokens)
python3 - "$upload" "$before" <<'PY'
import json, sys, time, urllib.error, urllib.request
token, info = json.loads(sys.argv[1]), json.loads(sys.argv[2])
def call(url, body, kind):
    req = urllib.request.Request(url, body.encode(), {"Authorization": f"Token {token['token']}", "Content-Type": kind})
    return urllib.request.urlopen(req).read().decode()
now = int(time.time())
call("http://127.0.0.1:3060/api/ingest?precision=s", f'hopwatch_match,game=Test,pc=Spoofed minutes=10,fps_avg=100,server="8.8.8.8:1",end_unix={now}i {now - 600}', "text/plain")
try:
    rows = call(f"http://127.0.0.1:8086/api/v2/query?org={info['org']}", f'from(bucket:"{info["bucket"]}") |> range(start:-1d)', "application/vnd.flux")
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

# Retargeting the registry tag alone is ignored; only a digest in the signed manifest is installed.
web_image() { docker inspect -f '{{.Image}}' "$(compose ps -q web)"; }
old=$(web_image)
database=$(compose ps -q influxdb)
printf 'FROM %s\nLABEL test=newer\n' "$image" | docker build -q -t "$image" - >/dev/null
docker push -q "$image"
docker tag "$old" "$image" # as on a server, which hasn't seen the new one yet
compose restart updater
sleep 15
test "$(web_image)" = "$old"
new_ref=$(registry_ref)
sign_manifest "$new_ref"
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
sign_manifest "$(registry_ref)"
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
sign_manifest "$(registry_ref)"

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
sign_manifest "$(registry_ref)"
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

# Recorded data is kept for good, unless a limit is set. Removing the setting leaves the limit alone, and 0 lifts it.
kept_for() {
  curl -fsS -H 'Authorization: Token my-own-token' 'http://127.0.0.1:8086/api/v2/buckets?name=hopwatch' |
    python3 -c 'import json,sys; print(sum(r["everySeconds"] for r in json.load(sys.stdin)["buckets"][0]["retentionRules"]))'
}
test "$(kept_for)" = 0
cp "$work/.env" "$work/no-limit.env"
echo INFLUX_RETENTION=8760h >> "$work/.env"
compose up -d
ready
test "$(kept_for)" = 31536000
cp "$work/no-limit.env" "$work/.env"
compose up -d
ready
test "$(kept_for)" = 31536000
echo INFLUX_RETENTION=0 >> "$work/.env"
compose up -d
ready
test "$(kept_for)" = 0
compose down -v

# The README's install command, piped into sh as people will run it. Its project is called playscope.
PLAYSCOPE_IMAGE=$(registry_ref)
sign_manifest "$PLAYSCOPE_IMAGE"
INFLUXDB_IMAGE=$(docker image inspect -f '{{index .RepoDigests 0}}' influxdb:2.7)
PLAYSCOPE_UPDATER_IMAGE=$(docker image inspect -f '{{index .RepoDigests 0}}' docker:cli)
PLAYSCOPE_VERIFY_IMAGE=$(docker image inspect -f '{{index .RepoDigests 0}}' alpine/openssl)
export INFLUXDB_IMAGE PLAYSCOPE_UPDATER_IMAGE PLAYSCOPE_VERIFY_IMAGE
export HOME="$work/home" PLAYSCOPE_COMPOSE_URL="file://$work/compose.yaml"
export PLAYSCOPE_MANIFEST_URL="file://$work/feed/container-release.env"
export PLAYSCOPE_MANIFEST_SIGNATURE_URL="file://$work/feed/container-release.env.sig"
mkdir "$HOME"
installed() { docker compose -p playscope --project-directory "$folder" -f "$folder/compose.yaml" "$@"; }
trap 'installed logs | tail -60; installed down -v; kill "$feed_pid"; docker rm -f playscope-test-registry >/dev/null' EXIT
folder="$HOME/playscope"
sh < install.sh | tee "$work/output"
address=$(sed -n 's/^PlayScope is ready. Open //p' "$work/output")
case $address in *localhost*|*127.0.0.1*) echo "It printed no network address: $address" >&2; exit 1;; esac
grep -q PlayScope <<<"$(curl -fsS "$address")"
test "$(installed port influxdb 8086)" = 127.0.0.1:8086 # a new database is private to the server
before=$(curl -fsS "$address/api/connect")

# A legacy mutable image override is rejected before replacing Compose or restarting the dashboard.
cp "$folder/compose.yaml" "$work/installed-compose.yaml"
printf 'PLAYSCOPE_IMAGE=%s\n' "$image" > "$folder/.env"
container_before=$(installed ps -q web)
if env -u PLAYSCOPE_IMAGE sh -c 'sh < install.sh' 2> "$work/output"; then exit 1; fi
grep -q 'Every container image must use an immutable' "$work/output"
cmp "$folder/compose.yaml" "$work/installed-compose.yaml"
test "$container_before" = "$(installed ps -q web)"
rm "$folder/.env"

# A changed Compose file cannot use the valid manifest signature, and verification failure changes no container or file.
printf '\n# changed after signing\n' >> "$work/tampered-compose.yaml"
if PLAYSCOPE_COMPOSE_URL="file://$work/tampered-compose.yaml" sh < install.sh 2> "$work/output"; then exit 1; fi
grep -q "doesn't match the signed release manifest" "$work/output"
cmp "$folder/compose.yaml" "$work/installed-compose.yaml"
test "$container_before" = "$(installed ps -q web)"

# Running it again, from anywhere, updates the same one.
curl -fsS -H 'Content-Type: application/json' -d '{"note":"test restore","tags":["saved"],"hidden":true}' "$address/api/match/123~Desk/meta" >/dev/null
curl -fsS -H 'Content-Type: application/json' -d '{"label":"backup check","pc":"Desk"}' "$address/api/tokens" >/dev/null
echo WEB_PORT=3061 > "$folder/.env"
PLAYSCOPE_DIR="$work/elsewhere" sh < install.sh | tee "$work/output"
grep -q "Open ${address%:*}:3061" "$work/output"
test ! -e "$work/elsewhere"
ls "$folder"/backups/update-*/influx/*.manifest "$folder"/backups/update-*/.env # it was backed up first
test "$(cat "$folder/.env")" = WEB_PORT=3061 # and stays private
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
# With the database open to the network, as versions up to 0.16.0 had it for gaming PCs to upload to.
sed 's/{INFLUX_BIND_ADDRESS:-127.0.0.1}/{INFLUX_BIND_ADDRESS:-0.0.0.0}/' scripts/playscope-0.6.0/compose.yaml > "$folder/compose.yaml"
grep -q 'INFLUX_BIND_ADDRESS:-0.0.0.0' "$folder/compose.yaml"
sed -e 's/^COMPOSE_PROFILES=.*/COMPOSE_PROFILES=/' -e 's/dashboard:latest/dashboard:0.6.0/' -e '/^INFLUX_BIND_ADDRESS=/d' \
  -e 's/^INFLUX_ADMIN_PASSWORD=.*/INFLUX_ADMIN_PASSWORD=old-password/' -e 's/^INFLUX_ADMIN_TOKEN=.*/INFLUX_ADMIN_TOKEN=old-token/' scripts/playscope-0.6.0/env.example > "$folder/.env"
# Let the historical .env select 0.6.0 instead of inheriting the candidate digest.
(cd "$folder" && unset PLAYSCOPE_IMAGE && docker compose up -d &&
  test "$(docker inspect -f '{{.Config.Image}}' "$(docker compose ps -q web)")" = ghcr.io/johnwatso/playscope-dashboard:0.6.0)
ready
legacy_connect=$(curl -fsS http://127.0.0.1:3060/api/connect)
curl -fsS -H 'Authorization: Token old-token' "http://127.0.0.1:8086/api/v2/write?org=home&bucket=hopwatch&precision=s" \
  --data-binary "hopwatch_match,game=Test,pc=Old minutes=10,fps_avg=100,server=\"8.8.8.8:1\",end_unix=$(date +%s)i $(($(date +%s) - 600))"
sed -i "s|^PLAYSCOPE_IMAGE=.*|PLAYSCOPE_IMAGE=$PLAYSCOPE_IMAGE|" "$folder/.env"
sh < install.sh
ready
test "$(docker inspect -f '{{.Config.Image}}' "$(installed ps -q web)")" = "$PLAYSCOPE_IMAGE"
cmp "$folder/compose.yaml" "$work/compose.yaml"
python3 - "$legacy_connect" "$(curl -fsS http://127.0.0.1:3060/api/connect)" <<'PY'
import json, sys
old, new = map(json.loads, sys.argv[1:])
assert old["token"] and new == {"org": old["org"], "bucket": old["bucket"]}
PY
grep -q '"Old"' <<<"$(curl -fsS http://127.0.0.1:3060/api/matches)"
test -z "$(installed ps -q updater)"
test "$(installed exec -T influxdb cat /secrets/password)" = old-password
test "$(grep -c '^INFLUX_BIND_ADDRESS=0.0.0.0$' "$folder/.env")" = 1 # PCs that upload to the database carry on
grep -q '^0.0.0.0:8086$' <<<"$(installed port influxdb 8086)"
ls "$folder"/backups/update-*/influx/*.manifest
echo "Docker setup works, updates itself and installs with one command."
