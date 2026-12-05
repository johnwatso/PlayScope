#!/usr/bin/env python3
"""Runs the dashboard with made-up matches and no database, to check a design or take the README's screenshot.

python3 scripts/preview-dashboard.py              then open http://127.0.0.1:3070
python3 scripts/preview-dashboard.py FILE.png     saves the Overview page, using Google Chrome (or the browser in CHROME)
"""
import datetime
import math
import os
import random
import re
import shutil
import subprocess
import sys
import tempfile
import threading
from pathlib import Path

os.environ["CONNECT_BUTTON"] = "false"
os.environ.setdefault("PLAYSCOPE_DATA_DIR", str(Path(tempfile.gettempdir()) / "playscope-dashboard-preview"))
sys.path.insert(0, str(Path(__file__).parents[1] / "web"))
import server

rnd = random.Random(7)
MATCHES, SECONDS = [], []
PCS = {"Desk": dict(gpu="AMD Radeon RX 9070 XT", cpu="AMD Ryzen 7 9800X3D", speed=1.0, hot=76),
       "Living room": dict(gpu="NVIDIA GeForce RTX 4070", cpu="AMD Ryzen 5 7600", speed=0.72, hot=70)}
GAMES = {"The Finals": 190, "Counter-Strike 2": 310, "Apex Legends": 225, "Microsoft Flight Simulator": 70}
iso = lambda t: datetime.datetime.fromtimestamp(t, datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def play(start: int, pc: str, game: str, rough: bool, old: bool, offline: bool = False) -> int:
    """Adds one match and its seconds. Returns when it ended."""
    spec, length = PCS[pc], rnd.randint(11, 19) * 60
    base = GAMES[game] * spec["speed"] * (0.95 if old else 1) * rnd.uniform(0.87, 1.07)
    server_ip = f"203.0.113.{rnd.randint(2, 250)}:7{rnd.randint(100, 999)}"
    secs = []
    for i in range(length):
        fps = base * (1 + 0.07 * math.sin(i / 47) + 0.04 * math.sin(i / 13) + rnd.gauss(0, 0.025))
        warm = 1 - math.exp(-i / 120)
        secs.append(dict(_time=iso(start + i), pc=pc, game=game, server=server_ip, fps=round(fps, 1), rx_pps=60, lost_packets=0,
                         max_rx_gap_ms=rnd.randint(17, 30), max_frametime_ms=round(1000 / fps * rnd.uniform(1.3, 2.1), 1),
                         pm_between_presents_ms=1000 / fps, pm_gpu_busy_ms=940 / fps, pm_cpu_busy_ms=610 / fps,
                         pm_pc_latency_ms=2600 / fps + 3, pm_until_displayed_ms=1500 / fps + 2,
                         gpu_temp=40 + (spec["hot"] - 54) * warm + rnd.random(), gpu_hotspot=48 + (spec["hot"] - 50) * warm + rnd.random() * 2,
                         cpu_temp=46 + 18 * warm + rnd.random() * 3, gpu_power=270 + rnd.gauss(0, 6), cpu_power=78 + rnd.gauss(0, 4)))
    # New captures have frame-level counts; older ones exercise the slow-second estimate.
    for i, row in enumerate(secs):
        slow = int(i % 173 == 57)
        if slow:
            row["max_frametime_ms"] = 40
        if not old:
            cause = (i // 173) % 3
            row.update(stutter_version=1, stutter_count=slow, stutter_gpu=slow if cause == 0 else 0,
                       stutter_cpu=slow if cause == 1 else 0, stutter_unclear=slow if cause == 2 else 0,
                       stutter_observed_frames=round(row["fps"]), stutter_observed_seconds=1, stutter_observed_ms=1000)
    for i in rnd.sample(range(60, length - 60, 12), rnd.randint(16, 22) if rough else rnd.choice((0, 0, 0, 0, 1, 2))):
        secs[i].update(max_rx_gap_ms=rnd.randint(110, 340), lost_packets=rnd.randint(1, 9))
    mean = lambda k: sum(s[k] for s in secs) / length
    MATCHES.append(dict(_time=iso(start), pc=pc, game=game, server=server_ip, region="Singapore" if rough else "Sydney", minutes=length / 60,
                        end_unix=start + length, fps_avg=mean("fps"), fps_1pct_low=base * rnd.uniform(0.68, 0.79), fps_01pct_low=base * 0.58,
                        lost_packets=sum(s["lost_packets"] for s in secs), gpu=spec["gpu"], cpu=spec["cpu"],
                        gpu_driver="26.10.1" if old else "26.11.1", profile="stock" if old else "undervolt",
                        pm_pc_latency_ms_avg=mean("pm_pc_latency_ms"), pm_until_displayed_ms_avg=mean("pm_until_displayed_ms"),
                        pm_gpu_busy_ms_avg=mean("pm_gpu_busy_ms"), pm_cpu_busy_ms_avg=mean("pm_cpu_busy_ms"),
                        gpu_hotspot_max=max(s["gpu_hotspot"] for s in secs), cpu_temp_max=max(s["cpu_temp"] for s in secs),
                        gpu_power_avg=mean("gpu_power"), gpu_clock_avg=3050 + rnd.gauss(0, 25), gpu_voltage_avg=1.12 if old else 1.06,
                        cpu_power_avg=mean("cpu_power")))
    if not old:
        MATCHES[-1].update(stutter_version=1, **{k: sum(s[k] for s in secs) for k in
            ("stutter_count", "stutter_gpu", "stutter_cpu", "stutter_unclear", "stutter_observed_frames", "stutter_observed_seconds", "stutter_observed_ms")})
    if offline:
        MATCHES[-1].update(session_kind="play", server="offline", region="")
        server.recordings.clean(MATCHES[-1])
        for row in secs:
            row.update(session_kind="play", server="offline", region="")
            server.recordings.clean(row)
    app = {"The Finals": 2073850, "Counter-Strike 2": 730, "Apex Legends": 1172470, "Microsoft Flight Simulator": 1250410}[game]
    MATCHES[-1]["steam_appid"] = app
    for row in secs:
        row["steam_appid"] = app
    SECONDS.extend(secs)
    return start + length


evening = datetime.datetime.now().replace(hour=19, minute=40, second=0, microsecond=0)
for days, pc, games, count in [(21, "Desk", ["Apex Legends"], 4), (18, "Living room", ["The Finals"], 3), (15, "Desk", ["The Finals"], 6),
                               (12, "Desk", ["Counter-Strike 2"], 5), (9, "Living room", ["Apex Legends"], 4), (6, "Desk", ["The Finals", "Apex Legends"], 6),
                               (4, "Desk", ["Counter-Strike 2"], 4), (3, "Desk", ["Microsoft Flight Simulator"], 1), (2, "Living room", ["The Finals"], 5), (1, "Desk", ["The Finals"], 7)]:
    t = int((evening - datetime.timedelta(days=days)).timestamp()) + rnd.randint(0, 50) * 60
    for n in range(count):
        t = play(t, pc, games[n * len(games) // count], rough=rnd.random() < 0.12, old=days > 10, offline=games[n * len(games) // count] == "Microsoft Flight Simulator") + rnd.randint(90, 300)


def flux(query: str) -> list[dict]:
    """Stands in for InfluxDB: only the kind of row and the time range are read from the query."""
    if "last()" in query:
        return []
    rows = MATCHES if '"hopwatch_match"' in query else SECONDS
    if found := re.search(r"range\(start: (\d{6,}), stop: (\d+)\)", query):
        rows = [r for r in rows if iso(int(found[1])) <= r["_time"] < iso(int(found[2]))]
    return [dict(r) for r in rows]


server.flux = flux
http = server.ThreadingHTTPServer(("127.0.0.1", 0 if sys.argv[1:] else 3070), server.Handler)
address = f"http://127.0.0.1:{http.server_port}"
if not sys.argv[1:]:
    print(address, flush=True)
    http.serve_forever()
threading.Thread(target=http.serve_forever, daemon=True).start()
profile = tempfile.mkdtemp()
try:
    subprocess.run([os.environ.get("CHROME", "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"), "--headless=new", "--hide-scrollbars",
                    f"--user-data-dir={profile}", "--no-first-run", "--window-size=1400,900", "--force-device-scale-factor=2",
                    "--virtual-time-budget=8000", f"--screenshot={Path(sys.argv[1]).resolve()}", address],
                   check=True, stderr=subprocess.DEVNULL, timeout=90)
finally:
    shutil.rmtree(profile, ignore_errors=True)
