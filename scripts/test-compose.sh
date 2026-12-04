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
curl -fsS http://127.0.0.1:3060/ | grep -q PlayScope
before=$(curl -fsS http://127.0.0.1:3060/api/connect)

# The token the dashboard hands out must be able to add data and nothing else.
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
curl -fsS -H 'Authorization: Token my-own-token' http://127.0.0.1:8086/api/v2/buckets | grep -q hopwatch
echo "Docker setup works and updates itself."
