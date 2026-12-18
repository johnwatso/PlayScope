"""Runs the dashboard's real Flux queries against a throwaway InfluxDB. Needs INFLUX_URL, INFLUX_ORG, INFLUX_BUCKET and INFLUX_TOKEN (read and write)."""
import json
import os
import sys
import tempfile
import threading
import time
import urllib.parse
import urllib.request
from pathlib import Path

os.environ["DEFAULT_PC_NAME"] = "Lumi"
data_dir = tempfile.TemporaryDirectory()
os.environ["PLAYSCOPE_DATA_DIR"] = data_dir.name
os.environ["GAME_ARTWORK"] = "false"
sys.path.insert(0, str(Path(__file__).parents[1]))
import server
server.RECORDED_CACHE_TTL = 0  # integration writes directly to InfluxDB between requests

now = int(time.time())
start = now - 3600
match = "minutes=10,stalls=4i,lost_packets=2i,fps_avg={fps},server=\"8.8.8.8:7000\",gpu_driver=\"566.30\",end_unix={end}i {start}"
second = "fps={fps},max_rx_gap_ms=60i,stall=1i,gpu_voltage=1.1,gpu_mem_clock=2400,cpu_clock_eff=4200,cpu_vid_max=1.2,ram_load=40,gpu_memory_temp=65,pm_gpu_wait_ms=0.5,pm_cpu_busy_ms=2.5 {t}"
# The same match second on two tagged PCs and one collector from before PCs had names.
PCS = {"": 240.0, ",pc=Living\\ room": 150.0, ",pc=007": 90.0}
lines = []
match_series = lambda tag: f"hopwatch_match{tag},game=The\\ Finals,region=Test"
for tag, fps in PCS.items():
    lines.append(match_series(tag) + " " + match.format(fps=fps, end=start + 600, start=start))
    for t in (start + 1, start + 2, now - 2):
        lines.append(f"hopwatch_second{tag},game=The\\ Finals,server=8.8.8.8:7000 " + second.format(fps=fps, t=t))
query = urllib.parse.urlencode({"org": server.ORG, "bucket": server.BUCKET, "precision": "s"})
write = lambda rows: urllib.request.urlopen(urllib.request.Request(f"{server.INFLUX}/api/v2/write?{query}", "\n".join(rows).encode(), {"Authorization": f"Token {server.TOKEN}"}))
write(lines)

http = server.ThreadingHTTPServer(("127.0.0.1", 0), server.Handler)
threading.Thread(target=http.serve_forever, daemon=True).start()
get = lambda path: json.load(urllib.request.urlopen(f"http://127.0.0.1:{http.server_port}{path}"))

names = {"Lumi": 240, "Living room": 150, "007": 90}
assert {p["name"] for p in get("/api/pcs")["pcs"]} == set(names)
matches = get("/api/matches")["matches"]
assert {m["pc"]: m["fps_avg"] for m in matches} == names, matches
assert {m["gpu_driver"] for m in matches} == {"566.30"}
assert [m["pc"] for m in get("/api/matches?pc=Living+room")["matches"]] == ["Living room"]
overview = get("/api/overview")
assert len(overview["sessions"]) == len(overview["activity"]) == 3
assert {r["pc"] for r in get("/api/search")} == set(names)
health = get("/api/health")
assert health["database"] == "Connected" and health["retention"] == 0, health
assert {r["name"] for r in health["pcs"]} == set(names)
assert all("display_config" in m for m in get("/api/matches?summary=1&fields=display_config")["matches"])
for m in matches:
    detail = get(f"/api/match/{urllib.parse.quote(str(m['id']))}")
    assert detail["match"]["pc"] == m["pc"]
    assert detail["series"]["fps"] == [m["fps_avg"]] * 2, (m["pc"], detail["series"])  # only this PC's seconds
    assert get(f"/api/session/{urllib.parse.quote(str(m['id']))}")["pc"] == m["pc"]
assert {p["name"]: p["now"]["fps"] for p in get("/api/live")["pcs"]} == names
for name, fps in names.items():
    live = f"/api/live/series?{urllib.parse.urlencode({'pc': name})}"
    live_data = get(live)["series"]
    assert live_data["fps"] == [fps], name  # the match an hour ago is not part of this one
    for metric, value in {"gpu_voltage": 1.1, "gpu_mem_clock": 2400, "cpu_clock_eff": 4200, "cpu_vid_max": 1.2,
                          "ram_load": 40, "gpu_memory_temp": 65, "pm_gpu_wait_ms": 0.5, "pm_cpu_busy_ms": 2.5}.items():
        assert live_data[metric] == [value], (name, metric)
    assert get(f"{live}&since={now - 2}")["series"] == {}, name
assert {r["name"] for r in get("/api/compare?by=pc")["rows"]} == set(names)
network = get("/api/network")
assert network["regions"][0]["count"] == len(network["history"]) == 3
assert get("/api/network?region=Elsewhere")["history"] == []

# A minute on one PC with one lag spike and one moment when the PC itself froze.
began = start - 7200
rows = [f'hopwatch_match,game=The\\ Finals,region=Test minutes=10,stalls=9i,lost_packets=36i,server="9.9.9.9:7000",end_unix={began + 60}i {began}']
for i in range(60):
    rx, frame = {30: (240, 7.5), 40: (240, 230.5)}.get(i, (20, 7.5))
    rows.append(f"hopwatch_second,game=The\\ Finals,server=9.9.9.9:7000 rx_pps=60i,max_rx_gap_ms={rx}i,max_frametime_ms={frame} {began + i}")
write(rows)
m = next(m for m in get("/api/matches")["matches"] if m["start"] == began)
assert (m["spikes"], m["pc_freezes"], m["worst_spike_ms"], m["loss_pct"]) == (1, 1, 240, 0.99), m
detail = get(f"/api/match/{m['id']}")
assert detail["match"]["spikes"] == sum(detail["series"]["spike"]) == 1 and detail["match"]["connection"] == m["connection"]
print("ok: three PCs, one second, no collisions")

# Frame stutter fields survive InfluxDB's typed pivot and remain separate per PC.
for index, (tag, _) in enumerate(PCS.items()):
    count = index * 2
    fields = f"stutter_version=1i,stutter_count={count}i,stutter_gpu={count}i,stutter_cpu=0i,stutter_unclear=0i,stutter_observed_frames=6000i,stutter_observed_seconds=60i,stutter_observed_ms=60000i"
    write([f"{match_series(tag)} {fields} {start}"])
for index, (name, _) in enumerate(names.items()):
    m = next(m for m in get("/api/matches")["matches"] if m["pc"] == name and m["start"] == start)
    assert m["stutters"]["method"] == "per-frame", m
    assert m["stutters"]["count"] == index * 2, m
    assert m["stutters"]["per_hour"] == index * 120, m
    detail = get(f"/api/match/{urllib.parse.quote(str(m['id']))}")["match"]
    assert detail["stutters"] == m["stutters"], detail
rows = get("/api/compare?by=pc")["rows"]
assert {r["name"]: r["stutter_per_hour"] for r in rows} == {name: i * 120 for i, name in enumerate(names)}, rows
assert all(r["stutter_observed_seconds"] == 60 for r in rows), rows
print("ok: measured stutters, measured zero and per-PC comparison coverage")

# Play sessions retain performance data, with no inferred network rating or statistics.
play_start = now - 600
write([f'hopwatch_match,game=Flight,pc=007 session_kind="play",server="offline",minutes=10,fps_avg=80,end_unix={now}i,lost_packets=99i {play_start}',
       f'hopwatch_second,game=Flight,pc=007,server=offline session_kind="play",fps=80,max_frametime_ms=15,lost_packets=99i {now - 1}'])
play = get("/api/matches?kind=play")["matches"]
assert len(play) == 1 and play[0]["game"] == "Flight" and play[0]["fps_avg"] == 80, play
assert "connection" not in play[0] and "lost_packets" not in play[0], play
detail = get(f"/api/match/{urllib.parse.quote(str(play[0]['id']))}")
assert detail["series"]["fps"] == [80] and "lost_packets" not in detail["series"], detail
assert all(m["game"] != "Flight" for m in get("/api/matches?kind=match")["matches"])
network = get("/api/network?game=Flight")
assert network["servers"] == [] and network["regions"] == [], network
live = next(p for p in get("/api/live")["pcs"] if p["name"] == "007")
assert live["now"]["session_kind"] == "play" and "lost_packets" not in live["now"], live
live = get("/api/live/series?pc=007")
assert live["session_kind"] == "play" and live["series"]["fps"] == [80], live
print("ok: play sessions, performance-only detail and live data, recording filter")

# The real Influx field types survive normalisation, including measured off and range coverage.
for tag, width in (("", 2560), (",pc=Living\\ room", 1920)):
    write([match_series(tag) + ' display_version=1i,display_seconds=600i,display_ok_seconds=590i,'
           f'display_dominant_seconds=590i,display_mixed=0i,display_summary_limited={int(bool(tag))}i,display_width={width}i,display_height=1440i,'
           'display_key="1234e567",display_name="2490",'
           'display_refresh_hz=143.973,display_hdr=0i,freesync_status="ok",freesync_source="adlx",'
           'freesync_supported=1i,freesync_enabled=0i,vrr_min_hz=48,vrr_max_hz=144,vrr_range_source="edid_amd_vsdb",'
           'vrr_range_version=1i,vrr_range_inside_ms=1000i,vrr_range_below_ms=500i,vrr_range_above_ms=500i,'
           'vrr_range_observed_ms=2000i,pm_observed_ms=4000i,sync_interval_off_seconds=600i,'
           f'sync_interval_on_seconds=0i,sync_interval_unknown_seconds=0i {start}',
           f'hopwatch_second{tag},game=The\\ Finals,server=8.8.8.8:7000 display_key="1234e567",display_name="2490" {now - 2}'])
rows = get("/api/matches")["matches"]
row = next(m for m in rows if m["pc"] == "Lumi" and m["start"] == start)
d = row["display"]
assert row["display_key"] == "1234e567" and row["display_name"] == "2490", row
assert d["hdr"] is False and d["freesync_enabled"] is False and d["freesync_supported"] is True, d
assert d["active"] is None and d["range"]["in_range_pct"] == 50 and d["range"]["coverage_pct"] == 50, d
detail = get(f"/api/match/{row['id']}")["match"]["display"]
assert detail == d, (detail, d)
raw_detail = get(f"/api/match/{row['id']}")["match"]
assert raw_detail["display_key"] == "1234e567" and raw_detail["display_name"] == "2490", raw_detail
live = next(p for p in get("/api/live")["pcs"] if p["name"] == "Lumi")["now"]
assert live["display_key"] == "1234e567" and live["display_name"] == "2490", live
data = get("/api/compare?by=pc")
key = server.display.config(row)
assert key in data["options"]["display_config"] and "Not recorded" in data["options"]["display_config"], data
assert any("Summary limit reached" in v for v in data["options"]["display_config"]), data
filtered = get("/api/compare?" + urllib.parse.urlencode({"by": "pc", "display_config": key}))["rows"]
assert len(filtered) == 1 and filtered[0]["name"] == "Lumi" and filtered[0]["count"] == 1, filtered
print("ok: display inventory, unknown vs off, frame-range coverage and output settings comparison filter")

# A legacy recording and a tagged PC share a timestamp. A legacy delete
# must never select another PC's samples. A tagged delete stays scoped.
def delete_recording(mid):
    url = f"http://127.0.0.1:{http.server_port}/api/match/{urllib.parse.quote(str(mid))}"
    try:
        with urllib.request.urlopen(urllib.request.Request(url, method="DELETE")) as response:
            return response.status
    except urllib.error.HTTPError as error:
        return error.code

assert delete_recording(start) == 409
assert delete_recording(f"{start}~Living room") == 200
assert {m["pc"] for m in get("/api/matches")["matches"] if m["start"] == start} == {"007", "Lumi"}
assert get(f"/api/match/{start}")["series"]["fps"] == [240, 240]
assert get(f"/api/match/{start}~007")["series"]["fps"] == [90, 90]
assert delete_recording(began) == 200
assert not any(m["start"] == began for m in get("/api/matches")["matches"])
assert not server.flux(f'from(bucket:"{server.BUCKET}") |> range(start:{began},stop:{began+60})')
print("ok: legacy and tagged deletion, no cross-PC data loss")

# The collector escapes spaces and punctuation in tags. Exercise the full
# pinned upload and query against the same database as the other fixtures.
server.WRITE_TOKEN = server.WRITE_TOKEN or server.TOKEN
invite = server.get_store().create_token("Test", "Living room, 2")
body = f'hopwatch_match,pc=Old\\ name,game=The\\ Finals,region=Test minutes=10,fps_avg=170,server="offline",session_kind="play" {start-1800}'
request = urllib.request.Request(f"http://127.0.0.1:{http.server_port}/api/ingest",
                                 body.encode(), {"Authorization": "Token " + invite["token"]})
with urllib.request.urlopen(request) as response:
    assert response.status == 204
pinned = get("/api/matches?pc=Living+room%2C+2")["matches"]
assert len(pinned) == 1 and pinned[0]["game"] == "The Finals" and pinned[0]["fps_avg"] == 170
assert delete_recording(pinned[0]["id"]) == 200
assert not get("/api/matches?pc=Living+room%2C+2")["matches"]
print("ok: per-PC proxy with spaces and commas, including deletion")
# A rapid restart on the same PC, game and server shares the chart margins.
first = now - 18000
second_start = first + 60
for began in (first, second_start):
    write([f'hopwatch_match,game=Restart,pc=Desk minutes=1,server="offline",session_kind="play",end_unix={began+60}i {began}',
           f'hopwatch_second,game=Restart,pc=Desk,server=offline session_start_unix={began}i,fps=70 {began}',
           f'hopwatch_second,game=Restart,pc=Desk,server=offline session_start_unix={began}i,fps=75 {began+59}'])
assert get(f"/api/match/{first}~Desk")["series"]["fps"] == [70, 75]
assert delete_recording(f"{first}~Desk") == 200
assert get(f"/api/match/{second_start}~Desk")["series"]["fps"] == [70, 75]
print("ok: adjacent recordings keep their own samples")
# Attributed scores, stability evidence and game summaries must stay scoped to the same PC.
t0 = now - 27000
for pc in ("Desk","Office"):
    base = 'gpu="Radeon",gpu_driver="25.03",tuning_status="available",tuning_device_id="0075",tuning_voltage_mv="-50",tuning_default_voltage_mv="0"'
    write([f'hopwatch_match,game=Game,pc={pc} {base},minutes=10,server="offline",session_kind="play",fps_avg=123.0,end_unix={t0+600}i,tuning_checks="8" {t0}',
           f'hopwatch_benchmark,test=Nomad,pc={pc} {base},score=7500,attribution="Observed",benchmark_version="2.4" {t0-120}',
           f'playscope_stability,pc={pc} last_unix={t0+600}i,covered=1i,recovered=0i,events="{t0+120},display,12|{t0+121},live141,15" {t0}',
           f'hopwatch_second,game=Game,pc={pc},server=offline session_start_unix={t0}i,fps=91 {t0+119}'])
    report=get(f"/api/tuning?pc={pc}")
    assert len(report["configs"])==1 and len(report["incidents"])==1, report
    c=report["configs"][report["current"]]
    assert c["gpu"]["device_id"]=="0075" and c["counts"]["benchmark"]==1 and c["timeouts"]==1, c
    assert get("/api/tuning?"+urllib.parse.urlencode(dict(pc=pc,incident=report["incidents"][0]["id"])))["samples"][0]["fps"]==91
assert delete_recording(f"{t0}~Desk")==200
assert not get("/api/tuning?pc=Desk")["incidents"]
assert len(get("/api/tuning?pc=Office")["incidents"])==1
print("ok: tuning, benchmark attribution, event correlation and deletion stay scoped to one PC")
http.shutdown()
http.server_close()
server.get_store().close()
data_dir.cleanup()
