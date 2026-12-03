#!/usr/bin/env bash
# Follows the README's Docker setup from an empty folder, using the image named in $1, then removes it all.
set -euo pipefail
cd "$(dirname "$0")/.."
image=${1:?Usage: test-compose.sh IMAGE}
work=$(mktemp -d)
cp compose.yaml "$work/"
sed -e "s|^PLAYSCOPE_IMAGE=.*|PLAYSCOPE_IMAGE=$image|" \
    -e "s|^INFLUX_ADMIN_PASSWORD=.*|INFLUX_ADMIN_PASSWORD=$(openssl rand -hex 24)|" \
    -e "s|^INFLUX_ADMIN_TOKEN=.*|INFLUX_ADMIN_TOKEN=$(openssl rand -hex 32)|" .env.example > "$work/.env"
compose() { docker compose --project-name playscope-test --project-directory "$work" -f "$work/compose.yaml" "$@"; }
trap 'compose logs tokens web | tail -40; compose down -v' EXIT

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
echo "Docker setup works."
