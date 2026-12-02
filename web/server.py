"""PlayScope web: read-only InfluxDB queries, separate tuning labels and a static UI. Python stdlib only.

Data comes from PlayScope (formerly Hopwatch) on Lumi (hopwatch_match = one row per match, hopwatch_second = one row per second).
Env: INFLUX_URL, INFLUX_ORG, INFLUX_BUCKET, INFLUX_TOKEN (read-only), PORT, SESSION_GAP_MIN.
Run locally: INFLUX_URL=http://192.168.1.10:8086 INFLUX_TOKEN=... python3 server.py
"""
from __future__ import annotations

import csv
from contextlib import contextmanager
import io
import hmac
import sqlite3
import unicodedata
import json
import os
import statistics
import sys
import math
import time
import urllib.error
import urllib.request
from http.server import ThreadingHTTPServer, BaseHTTPRequestHandler
from pathlib import Path
from urllib.parse import urlparse, parse_qs
sys.path.insert(0, str(Path(__file__).parent))
import regions

INFLUX = os.environ.get("INFLUX_URL", "http://gamestats-influx:8086").rstrip("/")
ORG = os.environ.get("INFLUX_ORG", "home")
BUCKET = os.environ.get("INFLUX_BUCKET", "hopwatch")
TOKEN = os.environ.get("INFLUX_TOKEN", "")
PORT = int(os.environ.get("PORT", "8080"))
SESSION_GAP = int(os.environ.get("SESSION_GAP_MIN", "45")) * 60  # a longer break between matches starts a new play session
LIVE_WINDOW = int(os.environ.get("LIVE_WINDOW_S", "60"))  # newest row younger than this = a match is on
STATIC = Path(__file__).parent / "static"
LABELS_PATH = Path(os.environ.get("PLAYSCOPE_DATA_DIR", "/data")) / "labels.sqlite3"
EDIT_TOKEN = os.environ.get("PLAYSCOPE_EDIT_TOKEN", "")
TYPES = {".html": "text/html; charset=utf-8", ".js": "text/javascript; charset=utf-8", ".css": "text/css; charset=utf-8",
         ".svg": "image/svg+xml", ".png": "image/png", ".ico": "image/x-icon"}


# ---------- InfluxDB ----------

def flux(query: str) -> list[dict]:
    """Runs a Flux query, returns rows as dicts with numbers converted."""
    body = json.dumps({"query": query, "type": "flux",
                       "dialect": {"header": True, "annotations": [], "delimiter": ","}}).encode()
    req = urllib.request.Request(f"{INFLUX}/api/v2/query?org={ORG}", body, {
        "Authorization": f"Token {TOKEN}", "Content-Type": "application/json", "Accept": "application/csv"})
    with urllib.request.urlopen(req, timeout=30) as r:
        text = r.read().decode()
    rows = []
    for block in text.replace("\r\n", "\n").split("\n\n"):  # each table has its own header
        if not block.strip():
            continue
        for row in csv.DictReader(io.StringIO(block)):
            out = {}
            for k, v in row.items():
                if k in ("", "result", "table", "_start", "_stop", "_measurement") or v == "" or k is None:
                    continue
                out[k] = num(v)
            rows.append(out)
    return rows


def num(v: str):
    try:
        f = float(v)
        return int(f) if f.is_integer() and "." not in v and "e" not in v.lower() else f
    except ValueError:
        return v


def q(s: str) -> str:
    return '"' + str(s).replace("\\", "\\\\").replace('"', '\\"') + '"'


def to_unix(t) -> int:
    # Influx RFC3339 -> unix seconds
    from datetime import datetime
    return int(datetime.fromisoformat(str(t).replace("Z", "+00:00")).timestamp())


# ---------- tuning labels (separate from read-only InfluxDB) ----------

@contextmanager
def labels_db():
    LABELS_PATH.parent.mkdir(parents=True, exist_ok=True)
    db = sqlite3.connect(LABELS_PATH, timeout=5)
    db.execute("CREATE TABLE IF NOT EXISTS overrides (match_id INTEGER PRIMARY KEY, profile TEXT NOT NULL)")
    db.execute("CREATE TABLE IF NOT EXISTS defaults (effective_from INTEGER PRIMARY KEY, profile TEXT)")
    try:
        with db:
            yield db
    finally:
        db.close()


def label_config() -> dict:
    if not LABELS_PATH.exists():
        return {"editing_enabled": bool(EDIT_TOKEN), "profile": None}
    with labels_db() as db:
        row = db.execute("SELECT profile FROM defaults WHERE effective_from <= ? ORDER BY effective_from DESC LIMIT 1", (int(time.time()),)).fetchone()
    return {"editing_enabled": bool(EDIT_TOKEN), "profile": row[0] if row else None}


def apply_labels(ms: list[dict]) -> list[dict]:
    if not LABELS_PATH.exists():
        return ms
    with labels_db() as db:
        overrides = dict(db.execute("SELECT match_id, profile FROM overrides"))
        defaults = list(db.execute("SELECT effective_from, profile FROM defaults ORDER BY effective_from"))
    from bisect import bisect_right
    starts = [row[0] for row in defaults]
    for m in ms:
        recorded = m.get("profile") or "unlabelled"
        m["recorded_profile"] = recorded
        m["profile_source"] = "collector"
        i = bisect_right(starts, m["start"]) - 1
        if i >= 0 and defaults[i][1] is not None:
            m["profile"] = defaults[i][1]
            m["profile_source"] = "web_default"
        if m["id"] in overrides:
            m["profile"] = overrides[m["id"]]
            m["profile_source"] = "match_override"
    return ms


def save_labels(body: dict) -> int:
    if not isinstance(body, dict):
        raise ValueError("Expected a JSON object.")
    profile = body.get("profile")
    if profile is not None:
        if not isinstance(profile, str):
            raise ValueError("Tuning tag must be text.")
        profile = profile.strip()
        if not profile or len(profile) > 128 or any(unicodedata.category(c).startswith("C") for c in profile):
            raise ValueError("Use a tuning tag of 1–128 characters on a single line.")
    scope = body.get("scope")
    ids = body.get("match_ids")
    if scope != "future":
        if scope != "matches" or not isinstance(ids, list) or not 1 <= len(ids) <= 500 or any(type(i) is not int or i <= 0 for i in ids):
            raise ValueError("Choose 1–500 matches to label.")
        known = {m["id"] for m in matches(None)}
        if not set(ids) <= known:
            raise ValueError("One or more matches no longer exist. Reload this page.")
    with labels_db() as db:
        if scope == "future":
            db.execute("INSERT OR REPLACE INTO defaults VALUES (?, ?)", (int(time.time()), profile))
            return 0
        if profile is None:
            db.executemany("DELETE FROM overrides WHERE match_id = ?", [(i,) for i in set(ids)])
        else:
            db.executemany("INSERT OR REPLACE INTO overrides VALUES (?, ?)", [(i, profile) for i in set(ids)])
    return len(set(ids))


# ---------- matches, sessions, groups ----------

def matches(days: float | None = None, game: str | None = None) -> list[dict]:
    rng = f"-{int(days * 86400)}s" if days else "0"
    filt = f' and r.game == {q(game)}' if game else ""
    rows = flux(f'''from(bucket: {q(BUCKET)}) |> range(start: {rng})
      |> filter(fn: (r) => r._measurement == "hopwatch_match"{filt})
      |> pivot(rowKey: ["_time"], columnKey: ["_field"], valueColumn: "_value")
      |> group() |> sort(columns: ["_time"])''')
    for m in rows:
        m["start"] = to_unix(m.pop("_time"))
        m["end"] = int(m.get("end_unix") or m["start"] + round(float(m.get("minutes", 0)) * 60))
        m["id"] = m["start"]
        m.setdefault("region", "")
        m.setdefault("gpu_driver", "unknown")
        m["profile"] = m.get("profile") or "unlabelled"
        regions.enrich(m)
    return apply_labels(rows)


def sessions_of(ms: list[dict]) -> list[dict]:
    out, cur = [], None
    for m in sorted(ms, key=lambda m: m["start"]):
        if cur is None or m["start"] - cur["end"] > SESSION_GAP:
            cur = {"id": m["start"], "start": m["start"], "end": m["end"], "matches": []}
            out.append(cur)
        cur["matches"].append(m)
        cur["end"] = max(cur["end"], m["end"])
    for s in out:
        s.update(summary(s["matches"]))
        s["games"] = sorted({m["game"] for m in s["matches"]})
        s["drivers"] = sorted({str(m["gpu_driver"]) for m in s["matches"]})
        s["profiles"] = sorted({str(m["profile"]) for m in s["matches"]})
    return sorted(out, key=lambda s: -s["start"])


def wavg(ms, key):
    """Average of a per-match value, weighted by match length."""
    pts = [(float(m[key]), float(m.get("minutes") or 0)) for m in ms if isinstance(m.get(key), (int, float))]
    w = sum(p[1] for p in pts)
    if not pts:
        return None
    return sum(v * mw for v, mw in pts) / w if w > 0 else statistics.fmean(p[0] for p in pts)


def summary(ms: list[dict]) -> dict:
    minutes = sum(float(m.get("minutes") or 0) for m in ms)
    lat = [m for m in ms if m.get("pm_display_latency_avg") is not None or m.get("pm_until_displayed_ms_avg") is not None]
    for m in lat:
        m.setdefault("pm_display_latency_avg", m.get("pm_until_displayed_ms_avg"))
    return {
        "count": len(ms),
        "minutes": round(minutes, 1),
        "fps_avg": wavg(ms, "fps_avg"),
        "fps_1pct_low": wavg(ms, "fps_1pct_low"),
        "fps_01pct_low": wavg(ms, "fps_01pct_low"),
        "fps_displayed_avg": wavg(ms, "fps_displayed_avg"),
        "dropped_pct": wavg(ms, "dropped_pct"),
        "gpu_busy_ms": wavg(ms, "pm_gpu_busy_ms_avg"),
        "cpu_busy_ms": wavg(ms, "pm_cpu_busy_ms_avg"),
        "display_latency_ms": wavg(lat, "pm_display_latency_avg"),
        "click_to_photon_ms": wavg(ms, "pm_click_to_photon_latency_ms_avg"),
        "display_latency_count": len(lat),
        "click_to_photon_count": sum(isinstance(m.get("pm_click_to_photon_latency_ms_avg"), (int, float)) for m in ms),
        "cpu_temp_max": max((m["cpu_temp_max"] for m in ms if isinstance(m.get("cpu_temp_max"), (int, float))), default=None),
        "gpu_hotspot_max": max((m["gpu_hotspot_max"] for m in ms if isinstance(m.get("gpu_hotspot_max"), (int, float))), default=None),
        "gpu_power_avg": wavg(ms, "gpu_power_avg"),
        "gpu_hotspot_avg": wavg(ms, "gpu_hotspot_avg"),
        "gpu_temp_max": max((m["gpu_temp_max"] for m in ms if isinstance(m.get("gpu_temp_max"), (int, float))), default=None),
        "gpu_clock_avg": wavg(ms, "gpu_clock_avg"),
        "gpu_voltage_avg": wavg(ms, "gpu_voltage_avg"),
        "gpu_mem_clock_avg": wavg(ms, "gpu_mem_clock_avg"),
        "gpu_fan_rpm_avg": wavg(ms, "gpu_fan_rpm_avg"),
        "cpu_power_avg": wavg(ms, "cpu_power_avg"),
        "cpu_temp_avg": wavg(ms, "cpu_temp_avg"),
        "cpu_clock_eff_avg": wavg(ms, "cpu_clock_eff_avg"),
        "cpu_vid_max_avg": wavg(ms, "cpu_vid_max_avg"),
        "stalls_per_hour": (sum(m.get("stalls", 0) for m in ms) * 60 / minutes) if minutes else None,
        "lost_per_hour": (sum(m.get("lost_packets", 0) for m in ms) * 60 / minutes) if minutes else None,
    }


def grouped(ms: list[dict], *keys: str) -> list[dict]:
    groups: dict[tuple, list] = {}
    for m in ms:
        groups.setdefault(tuple(str(m.get(k, "")) for k in keys), []).append(m)
    out = []
    for k, g in groups.items():
        row = dict(zip(keys, k))
        row.update(summary(g))
        row["first"] = min(m["start"] for m in g)
        row["last"] = max(m["start"] for m in g)
        row["trend"] = [[m["start"], m.get("fps_avg"), m.get("fps_1pct_low"), m["end"]] for m in g]
        out.append(row)
    return sorted(out, key=lambda r: -r["last"])


def comparison_data(ms: list[dict], key: str, params: dict) -> dict:
    # Keep option lists independent of selected filters so a filter is always reversible.
    fields = ("region", "profile") if key == "gpu_driver" else ("region", "gpu_driver")
    options = {field: sorted({str(m.get(field) or "") for m in ms}) for field in fields}
    selected = {field: params.get(field, [""])[0] for field in fields}
    filtered = [m for m in ms if all(not v or str(m.get(k) or "") == v for k, v in selected.items())]
    return {"drivers" if key == "gpu_driver" else "profiles": grouped(filtered, "game", key),
            "games": sorted({m["game"] for m in ms}), "options": options}


def match_detail(mid: int) -> dict | None:
    ms = flux(f'''from(bucket: {q(BUCKET)}) |> range(start: {mid}, stop: {mid + 1})
      |> filter(fn: (r) => r._measurement == "hopwatch_match")
      |> pivot(rowKey: ["_time"], columnKey: ["_field"], valueColumn: "_value") |> group()''')
    if not ms:
        return None
    m = ms[0]
    m["start"] = to_unix(m.pop("_time"))
    m["end"] = int(m.get("end_unix") or m["start"] + round(float(m.get("minutes", 0)) * 60))
    m["id"] = m["start"]
    regions.enrich(m)
    secs = flux(f'''from(bucket: {q(BUCKET)}) |> range(start: {m["start"] - 5}, stop: {m["end"] + 5})
      |> filter(fn: (r) => r._measurement == "hopwatch_second" and r.server == {q(m.get("server", ""))})
      |> pivot(rowKey: ["_time"], columnKey: ["_field"], valueColumn: "_value")
      |> group() |> sort(columns: ["_time"])''')
    cols: list[str] = []
    for s in secs:
        s["t"] = to_unix(s.pop("_time"))
        for k in s:
            if k not in cols:
                cols.append(k)
    # Column-oriented: smaller and what the charts want.
    series = {c: [s.get(c) for s in secs] for c in cols if c not in ("game", "server", "region", "profile")}
    apply_labels([m])
    return {"match": m, "series": series}


def live() -> dict:
    # Lumi's clock can drift from the server's, so "live" allows a generous window.
    rows = flux(f'''from(bucket: {q(BUCKET)}) |> range(start: -{LIVE_WINDOW + 30}s)
      |> filter(fn: (r) => r._measurement == "hopwatch_second")
      |> last() |> pivot(rowKey: ["_time"], columnKey: ["_field"], valueColumn: "_value") |> group()
      |> sort(columns: ["_time"], desc: true) |> limit(n: 1)''')
    if not rows:
        return {"live": False}
    r = rows[0]
    r["t"] = to_unix(r.pop("_time"))
    regions.enrich(r)
    hist = flux(f'''from(bucket: {q(BUCKET)}) |> range(start: -3m)
      |> filter(fn: (r) => r._measurement == "hopwatch_second" and (r._field == "fps" or r._field == "gpu_hotspot" or r._field == "rx_pps"))
      |> pivot(rowKey: ["_time"], columnKey: ["_field"], valueColumn: "_value") |> group() |> sort(columns: ["_time"])''')
    return {"live": time.time() - r["t"] < LIVE_WINDOW, "now": r, "lag_s": round(time.time() - r["t"]),
            "history": [[to_unix(h["_time"]), h.get("fps"), h.get("gpu_hotspot"), h.get("rx_pps")] for h in hist]}


def network_metrics(rows: list[dict]) -> dict:
    """Measured components; missing ping never becomes a penalty."""
    loss_rows = [m for m in rows if loss_measurement(m) is not None]
    ping_rows = [m for m in rows if measured(m, ("ping_samples", "ping_sum_ms")) and m["ping_samples"] > 0]
    loss = (100 * sum(m["lost_packets"] for m in loss_rows) /
            sum(m["rx_packets"] + m["lost_packets"] for m in loss_rows)) if loss_rows else None
    samples = sum(m["ping_samples"] for m in ping_rows)
    attempts = sum(m["ping_attempts"] for m in rows if measured(m, ("ping_attempts",)))
    return {"loss_pct": round(loss, 3) if loss is not None else None,
            "ping_ms": round(sum(m["ping_sum_ms"] for m in ping_rows) / samples, 1) if samples else None,
            "ping_coverage_pct": round(min(100, 100 * samples / attempts), 1) if attempts else None}


def measured(m: dict, keys) -> bool:
    return all(type(m.get(k)) in (int, float) and math.isfinite(m[k]) and m[k] >= 0 for k in keys)


def loss_measurement(m: dict):
    if not measured(m, ("minutes", "rx_packets", "lost_packets")) or m["minutes"] < 3 or m["rx_packets"] <= 0:
        return None
    return 100 * m["lost_packets"] / (m["rx_packets"] + m["lost_packets"])


def server_assessment(rows: list[dict], peers: list[dict], session_ids: dict) -> dict:
    """Conservative advice based on repeat loss and comparable same-session peers.

    Policy v1 is independent of user-configurable diagnostic flags. Legacy loss
    counts can support Watch, but cannot establish a percentage-based block case.
    """
    valid = [m for m in rows if measured(m, ("minutes", "lost_packets")) and m["minutes"] >= 3]
    percent = [m for m in valid if loss_measurement(m) is not None]
    bad = [m for m in percent if loss_measurement(m) >= 1]
    legacy_bad = [m for m in valid if loss_measurement(m) is None and m["lost_packets"] * 60 / m["minutes"] >= 60]
    minutes = sum(m["minutes"] for m in valid)
    sessions = len({session_ids[m["id"]] for m in valid})
    bad_sessions = len({session_ids[m["id"]] for m in bad})
    compared_sessions, better_sessions, broad_sessions, conflicting_sessions = set(), set(), set(), set()
    peer_ids, evidence_ids = set(), set()
    # Pool peers by session rather than treating multiple ports as independent servers.
    for m in bad:
        sid = session_ids[m["id"]]
        nearby = [p for p in peers if p["game"] == m["game"] and
                  regions.server_ip(p.get("server")) is not None and
                  regions.server_ip(p.get("server")) != regions.server_ip(m.get("server")) and
                  session_ids[p["id"]] == sid and abs(p["start"] - m["start"]) <= 90 * 60 and
                  (p.get("profile") or "unlabelled") == (m.get("profile") or "unlabelled") and
                  (p.get("gpu_driver") or "") == (m.get("gpu_driver") or "") and
                  loss_measurement(p) is not None]
        if not nearby:
            continue
        compared_sessions.add(sid)
        loss = 100 * sum(p["lost_packets"] for p in nearby) / sum(p["rx_packets"] + p["lost_packets"] for p in nearby)
        peer_ids.update(p["id"] for p in nearby)
        if loss >= 1:
            broad_sessions.add(sid)
        # Require at least a 0.5 percentage-point gap and 3x the peer loss.
        if loss <= 0.2 and loss_measurement(m) >= max(loss * 3, loss + 0.5):
            better_sessions.add(sid)
            evidence_ids.add(m["id"])
        else:
            conflicting_sessions.add(sid)
    # If peer observations conflict within a session, that session is not clean contrast evidence.
    better_sessions -= conflicting_sessions
    result = {"status":"insufficient", "label":"Insufficient history", "priority":1, "version":1,
              "matches":len(valid), "minutes":round(minutes,1), "sessions":sessions,
              "loss_matches":len(percent), "high_loss_matches":len(bad), "high_loss_sessions":bad_sessions,
              "compared_sessions":len(compared_sessions), "better_peer_sessions":len(better_sessions),
              "broad_issue_sessions":len(broad_sessions), "peer_match_ids":sorted(peer_ids),
              "peer_matches":[{"id":p["id"], "start":p["start"], "server_ip":regions.server_ip(p.get("server")), "loss_pct":round(loss_measurement(p),3)} for p in peers if p["id"] in peer_ids][:10],
              "evidence_match_ids":sorted(evidence_ids), "reasons":[]}
    if len(valid) < 3 or minutes < 15 or sessions < 2:
        result["reasons"].append(f"Measured history: {len(valid)} matches, {sessions} sessions, {minutes:.0f} min; need at least 3 matches, 15 minutes and 2 sessions.")
        return result
    covered_minutes = sum(m["minutes"] for m in percent)
    total_minutes = sum(m["minutes"] for m in rows if measured(m,("minutes",)))
    repeated = len(percent) >= 5 and covered_minutes >= 30 and bad_sessions >= 3 and len(bad) >= math.ceil(len(percent) * 2 / 3)
    contrast = len(better_sessions) >= 2 and len(better_sessions) >= math.ceil(len(compared_sessions) * 2 / 3)
    complete = total_minutes > 0 and covered_minutes / total_minutes >= 0.8
    if repeated and contrast and complete:
        result.update(status="avoid", label="Consider blocking", priority=3)
    elif bad or legacy_bad:
        result.update(status="watch", label="Watch", priority=2)
    elif len(percent) >= 3 and covered_minutes >= 15 and complete:
        result.update(status="clear", label="No repeated issues", priority=0)
    else:
        result["reasons"].append("Received-packet totals are missing for enough captures to assess loss percentage. Use the updated collector.")
    if bad:
        result["reasons"].append(f"Estimated loss reached 1% in {len(bad)} of {len(percent)} measured matches across {bad_sessions} sessions.")
    if legacy_bad:
        result["reasons"].append(f"{len(legacy_bad)} older captures exceeded 60 estimated lost packets/hour; counts alone cannot support a blocking recommendation.")
    if better_sessions:
        result["reasons"].append(f"Other servers had at most 0.2% estimated loss in {len(better_sessions)} comparable sessions, with substantially less loss.")
    if broad_sessions:
        result["reasons"].append(f"Other servers also had at least 1% estimated loss in {len(broad_sessions)} sessions; shared connection issues may explain this.")
    if not complete and bad:
        result["reasons"].append("Percentage-based loss measurements cover less than 80% of recorded time; the evidence is incomplete.")
    if result["status"] == "watch":
        result["reasons"].append("Blocking needs at least 5 percentage-measured matches, 30 minutes, high loss across 3 sessions, and cleaner alternatives in at least 2 sessions and two-thirds of compared sessions.")
    if result["status"] == "clear":
        result["reasons"].append(f"None of {len(percent)} percentage-measured matches reached 1% estimated loss.")
    if not compared_sessions and bad:
        result["reasons"].append("No comparable other-server measurements in the same sessions; a server-specific issue is not established.")
    return result


def server_networks(ms: list[dict], minimum=3, stall_limit=120.0, loss_limit=60.0) -> list[dict]:
    groups = {}
    for m in ms:
        ip = regions.server_ip(m.get("server"))
        if ip is not None:
            groups.setdefault((m["game"], str(ip)), []).append(m)
    session_ids = {m["id"]:s["id"] for s in sessions_of(ms) for m in s["matches"]}
    out = []
    for (game, ip), rows in groups.items():
        s = summary(rows)
        bad_loss = sum((m.get("lost_packets") or 0) * 60 / m["minutes"] >= loss_limit for m in rows if (m.get("minutes") or 0) > 0)
        bad_stalls = sum((m.get("stalls") or 0) * 60 / m["minutes"] >= stall_limit for m in rows if (m.get("minutes") or 0) > 0)
        required = math.ceil(len(rows) * 2 / 3)
        reasons = []
        session_count = len({session_ids[m["id"]] for m in rows})
        if len(rows) >= minimum and s["minutes"] >= 15 and session_count >= 2:
            if bad_loss >= required: reasons.append("Repeated packet loss")
            if bad_stalls >= required: reasons.append("Repeated stalls")
        out.append({**s, "network_metrics":network_metrics(rows), "assessment":server_assessment(rows,ms,session_ids), "game":game, "server_ip":ip, "region":rows[-1].get("region") or "",
                    "region_provider":rows[-1].get("region_provider") or "", "flag_reasons":reasons,
                    "problem_matches":sum(((m.get("lost_packets") or 0)*60/m["minutes"] >= loss_limit or (m.get("stalls") or 0)*60/m["minutes"] >= stall_limit) for m in rows if (m.get("minutes") or 0)>0),
                    "sessions":session_count, "first":min(m["start"] for m in rows), "last":max(m["start"] for m in rows),
                    "worst_gap_ms":max((m.get("worst_stall_ms") or 0 for m in rows), default=0),
                    "match_ids":[m["id"] for m in sorted(rows,key=lambda m:-m["start"])],
                    "recent_matches":[{k:m.get(k) for k in ("id","start","minutes","fps_avg","stalls","lost_packets")} for m in sorted(rows,key=lambda m:-m["start"])[:10]]})
    return sorted(out, key=lambda r:(-r["assessment"]["priority"], -r["count"], -r["last"]))


# ---------- HTTP ----------

def days_param(p) -> float | None:
    d = p.get("days", ["30"])[0]
    return None if d in ("all", "0") else float(d)


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *a):  # quiet; errors are printed below
        pass

    def send(self, code, body: bytes, ctype: str, cache: str = "no-store"):
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", cache)
        self.end_headers()
        self.wfile.write(body)

    def json(self, obj, code=200):
        self.send(code, json.dumps(obj, default=str).encode(), "application/json")

    def do_POST(self):
        if urlparse(self.path).path != "/api/labels":
            self.json({"error": "unknown endpoint"}, 404)
            return
        supplied = self.headers.get("Authorization", "")
        if not EDIT_TOKEN or not hmac.compare_digest(supplied.encode(), ("Bearer " + EDIT_TOKEN).encode()):
            self.json({"error": "Enter a valid editing key to change tuning tags."}, 403)
            return
        try:
            size = int(self.headers.get("Content-Length", "0"))
            if not 0 < size <= 8192 or self.headers.get_content_type() != "application/json":
                raise ValueError("Send a JSON request smaller than 8 KB.")
            body = json.loads(self.rfile.read(size))
            count = save_labels(body)
            self.json({"saved": True, "count": count, **label_config()})
        except (ValueError, UnicodeDecodeError) as e:
            self.json({"error": str(e)}, 400)
        except Exception:
            self.json({"error": "Could not save tuning tags. Check the server data directory."}, 500)

    def do_GET(self):
        u = urlparse(self.path)
        p = parse_qs(u.query)
        try:
            if u.path == "/api/network":
                minimum = max(3, min(100, int(p.get("minimum", ["3"])[0])))
                stalls = max(1.0, min(1000000.0, float(p.get("stalls", ["120"])[0])))
                loss = max(1.0, min(1000000.0, float(p.get("loss", ["60"])[0])))
                ms = matches(days_param(p), p.get("game", [None])[0])
                self.json({"servers":server_networks(ms, minimum, stalls, loss), "region_data":regions.status(),
                           "games":sorted({m["game"] for m in ms}), "rules":{"minimum":minimum,"stalls":stalls,"loss":loss}})
            elif u.path == "/api/labels":
                self.json(label_config())
            elif u.path == "/api/overview":
                ms = matches(days_param(p), p.get("game", [None])[0])
                self.json({"summary": summary(ms), "sessions": sessions_of(ms)[:30],
                           "games": sorted({m["game"] for m in ms}), "session_gap_min": SESSION_GAP // 60})
            elif u.path == "/api/matches":
                ms = matches(days_param(p), p.get("game", [None])[0])
                self.json({"matches": sorted(ms, key=lambda m: -m["start"])})
            elif u.path.startswith("/api/session/"):
                sid = int(u.path.rsplit("/", 1)[1])
                ms = matches(None)
                s = next((s for s in sessions_of(ms) if s["id"] == sid), None)
                self.json(s if s else {"error": "not found"}, 200 if s else 404)
            elif u.path.startswith("/api/match/"):
                d = match_detail(int(u.path.rsplit("/", 1)[1]))
                self.json(d if d else {"error": "not found"}, 200 if d else 404)
            elif u.path == "/api/games":
                self.json({"games": grouped(matches(days_param(p)), "game"), "session_gap_min": SESSION_GAP // 60})
            elif u.path == "/api/drivers":
                ms = matches(days_param(p), p.get("game", [None])[0])
                self.json(comparison_data(ms, "gpu_driver", p))
            elif u.path == "/api/profiles":
                ms = matches(days_param(p), p.get("game", [None])[0])
                self.json(comparison_data(ms, "profile", p))
            elif u.path == "/api/live":
                self.json(live())
            elif u.path.startswith("/api/"):
                self.json({"error": "unknown endpoint"}, 404)
            else:
                f = (STATIC / u.path.lstrip("/")).resolve() if u.path != "/" else STATIC / "index.html"
                if not str(f).startswith(str(STATIC.resolve())) or not f.is_file():
                    f = STATIC / "index.html"  # client-side routes
                cache = "public, max-age=86400" if f.name == "echarts.min.js" else "no-cache"
                self.send(200, f.read_bytes(), TYPES.get(f.suffix, "application/octet-stream"), cache)
        except urllib.error.URLError as e:
            print("influx error:", e, flush=True)
            self.json({"error": f"InfluxDB: {e}"}, 502)
        except Exception as e:  # keep serving; show the cause in the UI
            print("error:", repr(e), flush=True)
            self.json({"error": repr(e)}, 500)


if __name__ == "__main__":
    regions.start_updates()
    print(f"PlayScope web on :{PORT} -> {INFLUX} ({ORG}/{BUCKET})", flush=True)
    ThreadingHTTPServer(("0.0.0.0", PORT), Handler).serve_forever()
