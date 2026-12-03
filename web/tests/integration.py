"""Runs the dashboard's real Flux queries against a throwaway InfluxDB. Needs INFLUX_URL, INFLUX_ORG, INFLUX_BUCKET and INFLUX_TOKEN (read and write)."""
import json
import os
import sys
import threading
import time
import urllib.parse
import urllib.request
from pathlib import Path

os.environ["DEFAULT_PC_NAME"] = "Lumi"
sys.path.insert(0, str(Path(__file__).parents[1]))
import server

now = int(time.time())
start = now - 3600
match = "minutes=10,stalls=4i,lost_packets=2i,fps_avg={fps},server=\"8.8.8.8:7000\",gpu_driver=\"566.30\",end_unix={end}i {start}"
second = "fps={fps},max_rx_gap_ms=60i,stall=1i {t}"
# The same match second on two tagged PCs and one collector from before PCs had names.
PCS = {"": 240.0, ",pc=Living\\ room": 150.0, ",pc=007": 90.0}
lines = []
for tag, fps in PCS.items():
    lines.append(f"hopwatch_match{tag},game=The\\ Finals,region=Test " + match.format(fps=fps, end=start + 600, start=start))
    for t in (start + 1, start + 2, now - 2):
        lines.append(f"hopwatch_second{tag},game=The\\ Finals,server=8.8.8.8:7000 " + second.format(fps=fps, t=t))
query = urllib.parse.urlencode({"org": server.ORG, "bucket": server.BUCKET, "precision": "s"})
urllib.request.urlopen(urllib.request.Request(f"{server.INFLUX}/api/v2/write?{query}", "\n".join(lines).encode(), {"Authorization": f"Token {server.TOKEN}"}))

http = server.ThreadingHTTPServer(("127.0.0.1", 0), server.Handler)
threading.Thread(target=http.serve_forever, daemon=True).start()
get = lambda path: json.load(urllib.request.urlopen(f"http://127.0.0.1:{http.server_port}{path}"))

names = {"Lumi": 240, "Living room": 150, "007": 90}
assert {p["name"] for p in get("/api/pcs")["pcs"]} == set(names)
matches = get("/api/matches")["matches"]
assert {m["pc"]: m["fps_avg"] for m in matches} == names, matches
assert {m["gpu_driver"] for m in matches} == {"566.30"}
assert [m["pc"] for m in get("/api/matches?pc=Living+room")["matches"]] == ["Living room"]
assert len(get("/api/overview")["sessions"]) == 3
for m in matches:
    detail = get(f"/api/match/{urllib.parse.quote(str(m['id']))}")
    assert detail["match"]["pc"] == m["pc"]
    assert detail["series"]["fps"] == [m["fps_avg"]] * 2, (m["pc"], detail["series"])  # only this PC's seconds
    assert get(f"/api/session/{urllib.parse.quote(str(m['id']))}")["pc"] == m["pc"]
assert {p["name"]: p["now"]["fps"] for p in get("/api/live")["pcs"]} == names
for name, fps in names.items():
    live = f"/api/live/series?{urllib.parse.urlencode({'pc': name})}"
    assert get(live)["series"]["fps"] == [fps], name  # the match an hour ago is not part of this one
    assert get(f"{live}&since={now - 2}")["series"] == {}, name
assert {r["name"] for r in get("/api/compare?by=pc")["rows"]} == set(names)
assert get("/api/network")["regions"][0]["count"] == 3
print("ok: three PCs, one second, no collisions")
