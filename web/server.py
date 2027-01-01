"""PlayScope web: read-only InfluxDB queries and a static UI. Tuning labels come from the collector. Python stdlib only.

Data comes from the PlayScope Windows app on each gaming PC (hopwatch_match = one row per match, hopwatch_second = one row per second).
Each PC tags its rows with pc=<name>. Rows from collectors that predate the tag are shown as DEFAULT_PC_NAME.
Env: INFLUX_URL, INFLUX_ORG, INFLUX_BUCKET, INFLUX_TOKEN (read-only), INFLUX_WRITE_TOKEN (server-side writes),
PUBLIC_PROXY, PROXY_AUTHENTICATED, UPDATE_CHECK, PORT, SESSION_GAP_MIN, LIVE_WINDOW_S, DEFAULT_PC_NAME. Either token can come from a file named by <NAME>_FILE.
Run locally: INFLUX_URL=http://localhost:8086 INFLUX_TOKEN=... python3 server.py
"""
from __future__ import annotations

import csv
import gzip
import hashlib
import io
import re
import ipaddress
import json
import os
import statistics
import sys
import math
import threading
import time
import urllib.error
import urllib.request
from datetime import datetime, timezone
from http.server import ThreadingHTTPServer as _ThreadingHTTPServer, BaseHTTPRequestHandler
from pathlib import Path
from urllib.parse import urlparse, parse_qs, unquote, urlencode
sys.path.insert(0, str(Path(__file__).parent))
import regions
import stutters
import tuning
import stability
import recordings
import artwork
import display
import finals
import influx
import store as store_mod
import auth as auth_mod
import insights as insights_mod
import enrichment as enrichment_mod


def secret(name: str) -> str:
    """An environment variable, or the contents of the file that <name>_FILE points to."""
    value = os.environ.get(name, "").strip()
    file = os.environ.get(f"{name}_FILE", "")
    return value or (Path(file).read_text().strip() if file and Path(file).is_file() else "")


def validate_proxy_security(proxy_enabled: bool, password_enabled: bool, upstream_authenticated: bool) -> None:
    """Require authentication before serving traffic through a public proxy."""
    if proxy_enabled and not (password_enabled or upstream_authenticated):
        raise RuntimeError("A public proxy is enabled without authentication. Set DASHBOARD_PASSWORD, "
                           "DASHBOARD_PASSWORD_FILE, or PROXY_AUTHENTICATED=true for an authenticated upstream proxy.")


INFLUX = os.environ.get("INFLUX_URL", "http://gamestats-influx:8086").rstrip("/")
ORG = os.environ.get("INFLUX_ORG", "home")
BUCKET = os.environ.get("INFLUX_BUCKET", "hopwatch")
TOKEN = secret("INFLUX_TOKEN")
WRITE_TOKEN = secret("INFLUX_WRITE_TOKEN")
VERSION = os.environ.get("PLAYSCOPE_VERSION", "")  # set in released images only
ALLOW_PUBLIC = os.environ.get("ALLOW_PUBLIC", "false").lower() in ("true", "1", "yes")
PROXY_ENABLED = any(os.environ.get(name, "").lower() in ("true", "1", "yes")
                    for name in ("PUBLIC_PROXY", "CLOUDFLARE_TUNNEL_ENABLED"))
PROXY_AUTHENTICATED = os.environ.get("PROXY_AUTHENTICATED", "false").lower() in ("true", "1", "yes")
UPDATE_CHECK = os.environ.get("UPDATE_CHECK", "true").lower() not in ("false", "0", "no")
PORT = int(os.environ.get("PORT", "8080"))
SESSION_GAP = int(os.environ.get("SESSION_GAP_MIN", "45")) * 60  # a longer break between matches starts a new play session
LIVE_WINDOW = int(os.environ.get("LIVE_WINDOW_S", "60"))  # newest row younger than this = a match is on
DEFAULT_PC = os.environ.get("DEFAULT_PC_NAME", "").strip() or "Gaming PC"  # name for rows uploaded before PCs were tagged
STATIC = Path(__file__).parent / "static"
DATA = Path(os.environ.get("PLAYSCOPE_DATA_DIR", "/data"))
# GAME_ARTWORK=false in .env turns artwork off for good; otherwise the dashboard's Settings page decides.
ARTWORK_ALLOWED = os.environ.get("GAME_ARTWORK", "true").lower() not in ("false", "0", "no")
ARTWORK = artwork.Cache(DATA / "artwork", enabled=ARTWORK_ALLOWED)
ICONS = artwork.Cache(DATA / "artwork" / "icons", enabled=ARTWORK_ALLOWED, downloader=artwork.download_icon, url_prefix="/artwork/steam-icons")
# THE FINALS page: matches from finals.id once a key is saved on the Settings page, and arena pictures when artwork is on.
FINALS = finals.Finals(DATA / "finals")
ARENAS = finals.ArenaArt(DATA / "artwork" / "arenas", enabled=lambda: ARTWORK.enabled)
ENRICHMENT = enrichment_mod.Registry()
ENRICHMENT.register(enrichment_mod.Provider(
    slug="the-finals",
    name="THE FINALS",
    matcher=finals.is_finals,
    info_fn=FINALS.info,
    recording_details_fn=lambda start, end: _finals_recording_details(start, end),
))
AUTH = auth_mod.Auth(secret("DASHBOARD_PASSWORD"), DATA)
validate_proxy_security(PROXY_ENABLED, AUTH.enabled, PROXY_AUTHENTICATED)
COMPRESSIBLE = ("application/json", "text/", "image/svg+xml")
GZIPPED: dict[tuple[str, float], bytes] = {}  # static files, compressed once
CACHE_LOCK = threading.RLock()
RECORDED_CACHE: dict[object, tuple[float, list[dict]]] = {}
RECORDED_CACHE_TTL = float(os.environ.get("RECORDED_CACHE_TTL", "5"))
LIVE_COND = threading.Condition()
_LIVE_SEQ = 0
_STORE: store_mod.Store | None = None
_STORE_DIR: Path | None = None


def get_store() -> store_mod.Store:
    """Returns the SQLite store for the current DATA directory, reopening if DATA changed (e.g. in tests)."""
    global _STORE, _STORE_DIR
    with CACHE_LOCK:
        if _STORE is None or _STORE_DIR != DATA:
            if _STORE is not None:
                _STORE.close()
            _STORE = store_mod.Store(DATA / "playscope.sqlite3")
            _STORE_DIR = DATA
        return _STORE


def invalidate_caches(live_updated: bool = False) -> None:
    global _LIVE_SEQ
    with CACHE_LOCK:
        RECORDED_CACHE.clear()
    if live_updated:
        with LIVE_COND:
            _LIVE_SEQ += 1
            LIVE_COND.notify_all()


def gzipped_file(path: Path, body: bytes) -> bytes:
    key = (str(path), path.stat().st_mtime)
    with CACHE_LOCK:
        if key not in GZIPPED:
            if len(GZIPPED) > 64:
                GZIPPED.clear()
            GZIPPED[key] = gzip.compress(body, 9, mtime=0)
        return GZIPPED[key]


# Only this dashboard's own files run in its pages, and no other site can show them in a frame. Inline style attributes are
# allowed because the pages set bar widths and colours that way.
CSP = ("default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; "
       "object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'")
ASSET = re.compile(rb'(<(?:script|link)\b[^>]*?(?:src|href)=")/([\w./-]+\.(?:js|css))(")')
STATIC_INFO: dict[tuple[str, float], str] = {}  # file -> content hash


def file_hash(path: Path) -> str:
    """A short hash of a static file, as its ETag and in versioned links to it."""
    key = (str(path), path.stat().st_mtime)
    with CACHE_LOCK:
        if key not in STATIC_INFO:
            if len(STATIC_INFO) > 256:
                STATIC_INFO.clear()
            STATIC_INFO[key] = hashlib.sha256(path.read_bytes()).hexdigest()[:16]
        return STATIC_INFO[key]


def versioned_page(body: bytes) -> bytes:
    """index.html with ?v=<hash> on each script and stylesheet, so browsers keep those for good and fetch a new
    copy only when the file changes."""
    def link(m: re.Match) -> bytes:
        f = (STATIC / m.group(2).decode()).resolve()
        return m.group(0) if not f.is_relative_to(STATIC.resolve()) or not f.is_file() else m.group(1) + b"/" + m.group(2) + b"?v=" + file_hash(f).encode() + m.group(3)
    return ASSET.sub(link, body)


def pick_fields(rows: list[dict], wanted: str) -> list[dict]:
    """Only the named fields of each row, to keep big lists small. "*numbers" keeps every number."""
    names = {f for f in wanted.split(",") if f}
    numbers = "*numbers" in names
    keep = lambda k, v: k in names or (numbers and isinstance(v, (int, float)) and not isinstance(v, bool))
    return [{k: v for k, v in r.items() if k == "id" or keep(k, v)} for r in rows]


TYPES = {".html": "text/html; charset=utf-8", ".js": "text/javascript; charset=utf-8", ".css": "text/css; charset=utf-8",
         ".svg": "image/svg+xml", ".png": "image/png", ".ico": "image/x-icon", ".webmanifest": "application/manifest+json"}


# ---------- InfluxDB ----------

def _default_flux(query: str) -> list[dict]:
    """Runs a Flux query via the keep-alive pool, returns rows as dicts with numbers converted."""
    return influx.query_flux(INFLUX, ORG, TOKEN, query)


flux = _default_flux
TEXT = influx.TEXT
num = influx.num
q = influx.q
to_unix = influx.to_unix


# ---------- PCs ----------

def pc_name(tag) -> str:
    """Display name for a pc tag. The default name also claims a tag that differs only by case, so a PC that
    starts tagging its uploads as its Windows name (LUMI) stays joined to its older, untagged history (Lumi)."""
    tag = str(tag or "").strip()
    return DEFAULT_PC if not tag or tag.casefold() == DEFAULT_PC.casefold() else tag


def match_id(start: int, tag) -> str | int:
    # Two PCs can start a match in the same second, so the tag is part of the identity. Untagged ids keep their old links.
    return f"{start}~{tag}" if tag not in (None, "") else start


def parse_match_id(mid: str) -> tuple[int, str]:
    start, _, tag = mid.partition("~")
    return int(start), tag


def known_match_id(mid: str) -> bool:
    start, _, _ = mid.partition("~")
    return start.isdigit() and len(start) <= 12


def match_order(mid) -> tuple[int, str]:
    """Sort key for ids: untagged ones are numbers and tagged ones are text, which Python won't compare."""
    return parse_match_id(str(mid))


def pc_filter(tag) -> str:
    return f'r.pc == {q(tag)}' if tag not in (None, "") else 'not exists r.pc'


def pcs() -> list[dict]:
    """Every PC that has recorded a match, most recently played first."""
    out: dict[str, dict] = {}
    for m in recorded(None):  # oldest first, so the latest hardware wins
        p = out.setdefault(m["pc"], {"name": m["pc"], "matches": 0, "last": 0, "gpu": None, "cpu": None})
        p["matches"] += 1
        p["last"] = max(p["last"], m["end"])
        for k in ("gpu", "cpu"):
            p[k] = m.get(k) or p[k]
    return sorted(out.values(), key=lambda p: -p["last"])


# ---------- matches, sessions, groups ----------

def tuning_label(m: dict) -> str | None:
    """Stock, OC, UV or OC + UV, from the GPU settings the app recorded, for recordings from Windows apps that didn't
    label them. The same rules as the app's perf::tuning_label. None if it recorded none.
    Only driver settings count: live voltage moves by itself, and an installed tool may be doing nothing."""
    if m.get("tuning_status") != "available":
        return None
    if m.get("gpu") and m.get("tuning_gpu") and str(m["gpu"]).casefold() != str(m["tuning_gpu"]).casefold():
        return None
    flag = lambda k: str(m.get(k)).lower() == "true"
    # Factory settings win: the driver can still report saved values that aren't in use.
    if flag("tuning_factory"):
        return "Stock"

    def change(k: str) -> float:
        now, default = m.get(f"tuning_{k}"), m.get(f"tuning_default_{k}")
        return now - default if isinstance(now, (int, float)) and isinstance(default, (int, float)) else 0

    uv = flag("tuning_auto_uv") or change("voltage_mv") < 0
    oc = (flag("tuning_auto_oc") or flag("tuning_auto_vram_oc") or change("max_frequency_mhz") > 0 or change("vram_max_mhz") > 0
          or change("power_limit_pct") > 0)
    if oc or uv:
        return " + ".join(["OC"] * oc + ["UV"] * uv)
    if m.get("tuning_preset"):
        return f"Preset: {m['tuning_preset']}"
    if change("power_limit_pct") < 0:
        return "Lower power limit"
    return "Custom" if str(m.get("tuning_factory")).lower() == "false" else None


def profile_of(m: dict) -> str:
    """The label the Windows app chose (0.13.0 on), else one worked out the same way. Labels typed or sent by older
    versions are not used: they weren't read from the card."""
    if m.get("profile_source") == "app" and m.get("profile"):
        return str(m["profile"])
    return tuning_label(m) or "unlabelled"


def normalise(m: dict) -> dict:
    tag = m.get("pc")
    m["start"] = to_unix(m.pop("_time"))
    m["end"] = int(m.get("end_unix") or m["start"] + round(float(m.get("minutes", 0)) * 60))
    m["id"] = match_id(m["start"], tag)
    m["pc"] = pc_name(tag)
    m.setdefault("region", "")
    m["gpu_driver"] = str(m.get("gpu_driver") or "unknown")
    m["profile"] = profile_of(m)
    regions.enrich(m)
    m["steam_appid"] = artwork.app_id(m.get("steam_appid"))
    m["artwork_url"] = ARTWORK.url(m["steam_appid"])
    m["icon_url"] = ICONS.url(m["steam_appid"])
    m["display"] = display.for_match(m)
    return recordings.clean(m)


# Game name -> (start, Steam app ID) of its newest recording that has one. Recordings from Windows apps before 0.9.0
# have no ID, so they show the artwork of a later recording of the same game.
GAME_APPS: dict[str, tuple[int, int]] = {}


def learn_apps(ms: list[dict]) -> None:
    with CACHE_LOCK:
        for m in ms:
            if m.get("steam_appid") and m.get("game") and m["start"] >= GAME_APPS.get(m["game"], (0, 0))[0]:
                GAME_APPS[m["game"]] = (m["start"], m["steam_appid"])


def borrow_artwork(m: dict) -> None:
    """Resolve display images for legacy recordings without changing their recorded Steam ID."""
    with CACHE_LOCK:
        known = GAME_APPS.get(m.get("game"))
    if not m.get("artwork_url") and not m.get("steam_appid") and known:
        m["artwork_url"] = ARTWORK.url(known[1])
    if not m.get("icon_url") and not m.get("steam_appid"):
        # Only presentation metadata is backfilled; the original recording keeps its missing ID.
        app = (known[1] if known else None) or artwork.LEGACY_ICON_APPS.get(m.get("game"))
        m["icon_url"] = ICONS.url(app)


def _attach_meta(ms: list[dict]) -> None:
    meta = get_store().all_meta()
    if not meta:
        return
    for m in ms:
        info = meta.get(str(m["id"]))
        if info:
            if info["note"]:
                m["note"] = info["note"]
            if info["tags"]:
                m["tags"] = info["tags"]
            if info["hidden"]:
                m["hidden"] = True


def recorded(days: float | None = None) -> list[dict]:
    use_cache = flux is _default_flux and RECORDED_CACHE_TTL > 0
    if use_cache:
        with CACHE_LOCK:
            hit = RECORDED_CACHE.get(days)
            if hit and time.monotonic() - hit[0] < RECORDED_CACHE_TTL:
                ms = [dict(m) for m in hit[1]]
                _attach_meta(ms)
                return ms
    rng = f"-{int(days * 86400)}s" if days else "0"
    rows = flux(f'''from(bucket: {q(BUCKET)}) |> range(start: {rng})
      |> filter(fn: (r) => r._measurement == "hopwatch_match")
      |> pivot(rowKey: ["_time"], columnKey: ["_field"], valueColumn: "_value")
      |> group() |> sort(columns: ["_time"])''')
    ms = [normalise(m) for m in rows]
    label_versions(ms)
    learn_apps(ms)
    for m in ms:
        borrow_artwork(m)
    if use_cache:
        with CACHE_LOCK:
            RECORDED_CACHE[days] = (time.monotonic(), [dict(m) for m in ms])
    _attach_meta(ms)
    return ms


NO_VERSION = "Not recorded"


_DUMMY_VERSIONS = {"0", "0.0", "0.0.0", "0.0.0.0", "1.0.0.0"}


def _clean_version(raw: str) -> str:
    """Strips Unreal/build suffixes, redundant .0 padding, and placeholder 0.0.0.0/1.0.0.0 values."""
    v = re.sub(r"[-+].*$", "", raw.strip()).strip()
    if not v or v in _DUMMY_VERSIONS:
        return ""
    if re.fullmatch(r"\d+(?:\.\d+)+", v):
        parts = v.split(".")
        while len(parts) > 2 and parts[-1] == "0":
            parts.pop()
        v = ".".join(parts)
        if v in _DUMMY_VERSIONS:
            return ""
    return v


def label_versions(ms: list[dict]) -> None:
    """Each recording's game version as shown: the cleaned version from the game's program file.
    When an engine's file version never changes across Steam patches (e.g. Unreal Engine's 5.3.2.0),
    show the Steam build directly instead of repeating the static engine version."""
    game_versions: dict[str, set[str]] = {}
    builds: dict[tuple, set] = {}
    for m in ms:
        v = _clean_version(str(m.get("game_version") or ""))
        if v:
            game_versions.setdefault(m.get("game") or "", set()).add(v)
            if m.get("steam_build"):
                builds.setdefault((m.get("game"), v), set()).add(m["steam_build"])
    for m in ms:
        version, build = _clean_version(str(m.get("game_version") or "")), m.get("steam_build")
        if version:
            multi_build = bool(build) and len(builds.get((m.get("game"), version), ())) > 1
            static_exe = multi_build and len(game_versions.get(m.get("game") or "", ())) == 1
            m["version"] = f"Build {build}" if static_exe else (f"{version} (build {build})" if multi_build else version)
        else:
            m["version"] = f"Build {build}" if build else NO_VERSION


def matches(days: float | None = None) -> list[dict]:
    return with_quality(recorded(days))


def rate(count, minutes):
    """Events per hour, or None without a usable duration."""
    return count * 60 / minutes if minutes else None


# ---------- connection quality, worked out from the per-second rows ----------
# The collector's own "stall" counts any 150 ms gap, which can include loading
# screens and moments when the PC itself froze. These rules look at the seconds around a gap to leave those out.
SPIKE_MS = 150       # shorter gaps are absorbed by client interpolation or routine server ticks
SPIKE_INTERVALS = 4  # and the gap must be this many times the server's usual interval
EDGE_S = 15          # joining and leaving a match pauses updates
RATE_CHANGE = 1.3    # the server changed how often it sends (round end, killcam), rather than going quiet
# Ratings: spikes an hour, and the percentage of updates estimated missing.
ROUGH_SPIKES, SOME_SPIKES = 90.0, 30.0
ROUGH_LOSS_PCT, SOME_LOSS_PCT = 2.0, 0.5
FINDING_LOSS = 60.0  # lost packets an hour before a region is worth pointing out
QUALITY_VERSION = 3  # bump when spike/rating rules change so persisted SQLite cache recomputes


def mark_gaps(secs: list[dict], began=True, ended=True) -> None:
    """Sets spike and pc_freeze (0 or 1) on each row of one match, oldest first.

    began / ended: whether the rows reach the real start / end of the match. The Live page has neither."""
    for i, r in enumerate(secs):
        r["spike"] = r["pc_freeze"] = 0
        gap = r.get("max_rx_gap_ms") or 0
        if gap < SPIKE_MS or (began and r["t"] - secs[0]["t"] < EDGE_S) or (ended and secs[-1]["t"] - r["t"] < EDGE_S):
            continue
        # A frame that hung in the same second points at the PC. A pause in what the PC sends does not: games can wait
        # for the server before sending, so that gap also appears when the server is the one that went quiet.
        if (r.get("max_frametime_ms") or 0) >= gap / 2:
            r["pc_freeze"] = 1
            continue
        # A gap can spill into the next second, so that one isn't used to judge the usual rate.
        around = [[x["rx_pps"] for x in part if x.get("rx_pps")] for part in (secs[max(0, i - 4):i], secs[i + 2:i + 6])]
        rates = [statistics.median(x) for x in around if x]
        if around[0] and gap >= SPIKE_INTERVALS * 1000 / max(rates) and max(rates) <= RATE_CHANGE * min(rates):
            r["spike"] = 1


def quality(m: dict, secs: list[dict]) -> dict:
    """Spikes, PC freezes and packet loss for one match. Empty when its per-second rows are missing."""
    if recordings.is_play(m) or not any(isinstance(r.get("max_rx_gap_ms"), (int, float)) for r in secs):
        return {}
    mark_gaps(secs)
    packets, lost = sum(r.get("rx_pps") or 0 for r in secs), m.get("lost_packets") or 0
    return {"spikes": sum(r["spike"] for r in secs), "pc_freezes": sum(r["pc_freeze"] for r in secs),
            "worst_spike_ms": max((r["max_rx_gap_ms"] for r in secs if r["spike"]), default=0),
            "loss_pct": round(100 * lost / (packets + lost), 3) if packets else None}


QUALITY: dict = {}  # match id -> quality(), for matches that can no longer change


def load_persisted_quality() -> None:
    """Loads previously computed match quality from SQLite so restarts don't re-scan InfluxDB."""
    saved = get_store().load_quality()
    if saved:
        with CACHE_LOCK:
            for mid, payload in saved.items():
                if payload.get("quality_version") != QUALITY_VERSION:
                    continue
                key = int(mid) if mid.isdigit() else mid
                QUALITY.setdefault(key, payload)


def with_quality(ms: list[dict]) -> list[dict]:
    """Adds quality() and the rating. Per-second rows are read once per match, a play session at a time."""
    with CACHE_LOCK:
        todo = [m for m in ms if not recordings.is_play(m) and m["id"] not in QUALITY]
    spans = []
    for m in sorted(todo, key=lambda m: m["start"]):
        if spans and m["start"] - spans[-1][-1]["end"] < 3600:
            spans[-1].append(m)
        else:
            spans.append([m])
    to_persist: dict[str, tuple[int, dict]] = {}
    for span in spans:
        rows: dict[tuple, list] = {}
        for r in flux(f'''from(bucket: {q(BUCKET)}) |> range(start: {span[0]["start"] - 5}, stop: {max(m["end"] for m in span) + 5})
          |> filter(fn: (r) => r._measurement == "hopwatch_second" and (r._field == "rx_pps" or r._field == "max_rx_gap_ms" or r._field == "max_frametime_ms" or r._field == "fps" or r._field == "pm_between_presents_ms" or r._field == "session_start_unix"))
          |> pivot(rowKey: ["_time"], columnKey: ["_field"], valueColumn: "_value")
          |> group() |> sort(columns: ["_time"])'''):
            r["t"] = to_unix(r.pop("_time"))
            rows.setdefault((pc_name(r.get("pc")), r.get("server")), []).append(r)
        with CACHE_LOCK:
            for m in span:
                seconds = [dict(r) for r in rows.get((m["pc"], m.get("server")), []) if m["start"] - 5 <= r["t"] < m["end"] + 5
                           and r.get("game", m["game"]) == m["game"] and r.get("session_start_unix", m["start"]) == m["start"]]
                found = {**quality(m, seconds), "stutters": stutters.for_match(m, seconds), "quality_version": QUALITY_VERSION}
                if time.time() - m["end"] > 600:  # a PC that was offline can still be uploading a recent match
                    QUALITY[m["id"]] = found
                    if flux is _default_flux:
                        to_persist[str(m["id"])] = (m["end"], found)
                m.update(found)
    if to_persist:
        get_store().save_quality(to_persist)
    with CACHE_LOCK:
        for m in ms:
            m.update(QUALITY.get(m["id"], {}))
            if "stutter_version" in m:
                m["stutters"] = stutters.measured(m)
            m["connection"] = connection(m)
            recordings.clean(m)
    return ms


def warm_up() -> None:
    """Reads the history once in the background, so the first visitor doesn't wait for it."""
    try:
        matches(None)
    except Exception as e:  # the database may still be starting; pages load what they need themselves
        print("history not loaded yet:", repr(e), flush=True)


def connection(m: dict) -> str | None:
    """smooth / some / rough. None when there is too little to judge."""
    if recordings.is_play(m):
        return None
    minutes = m.get("minutes")
    if not isinstance(minutes, (int, float)) or minutes < 3 or m.get("spikes") is None:
        return None
    spikes, loss = rate(m["spikes"], minutes), m.get("loss_pct") or 0
    return ("rough" if spikes >= ROUGH_SPIKES or loss >= ROUGH_LOSS_PCT else
            "some" if spikes >= SOME_SPIKES or loss >= SOME_LOSS_PCT else "smooth")


def sessions_of(ms: list[dict], visible: set | None = None, anchor: str = "") -> list[dict]:
    """Play sessions, kept separate per PC: two people playing at once are two sessions."""
    out, current = [], {}
    for m in sorted(ms, key=lambda m: m["start"]):
        pc = m.get("pc", DEFAULT_PC)
        cur = current.get(pc)
        if cur is None or m["start"] - cur["end"] > SESSION_GAP:
            cur = current[pc] = {"id": m["id"], "pc": pc, "start": m["start"], "end": m["end"], "matches": []}
            out.append(cur)
        cur["matches"].append(m)
        cur["end"] = max(cur["end"], m["end"])
    result = []
    for s in out:
        # A game switch or hidden recording must not move the session boundary.
        # A date range may start partway through an evening. Keep the original
        # first in-range ID when resolving a link against the complete history.
        if anchor:
            for i, m in enumerate(s["matches"]):
                if str(m["id"]) == anchor:
                    s["id"] = m["id"]
                    s["matches"] = s["matches"][i:]
                    break
        if visible is not None:
            s["matches"] = [m for m in s["matches"] if m["id"] in visible]
            if not s["matches"]:
                continue
            s["start"] = s["matches"][0]["start"]
            s["end"] = max(m["end"] for m in s["matches"])
        result.append(s)
        s.update(summary(s["matches"]))
        s["games"] = sorted({m["game"] for m in s["matches"]})
        s["kinds"] = sorted({m.get("session_kind", "match") for m in s["matches"]})
        s["drivers"] = sorted({str(m["gpu_driver"]) for m in s["matches"]})
        s["profiles"] = sorted({str(m["profile"]) for m in s["matches"]})
    return sorted(result, key=lambda s: -s["start"])


def latest_recording(ms: list[dict]) -> dict | None:
    """An overlapping session on another PC may have started later but finished first."""
    if not ms:
        return None
    m = max(ms, key=lambda r: (r["end"], r["start"], str(r["id"])))
    fields = ("id", "pc", "game", "icon_url", "session_kind", "start", "end", "minutes", "fps_avg", "gpu_hotspot_max", "cpu_temp_max",
              "fps_1pct_low", "stutters", "spikes", "worst_spike_ms", "pc_freezes", "connection")
    return {k: m[k] for k in fields if k in m}


def session_detail(ms: list[dict], sid: str, params: dict | None = None) -> dict | None:
    """A session, plus the last earlier one on the same PC with the same games, drivers and profiles."""
    selected, _ = selection(params or {}, ms)
    every = sessions_of(ms, {m["id"] for m in selected}, sid)
    s = next((s for s in every if str(s["id"]) == sid), None)
    if s is None:
        return None
    like = lambda x: (x["pc"], x["games"], x["drivers"], x["profiles"], x["kinds"])
    prev = next((p for p in every if p["start"] < s["start"] and like(p) == like(s)), None)
    return {**s, "previous": {k: v for k, v in prev.items() if k != "matches"} if prev else None}


def wavg(ms, key):
    """Average of a per-match value, weighted by match length."""
    pts = [(float(m[key]), float(m.get("minutes") or 0)) for m in ms if isinstance(m.get(key), (int, float))]
    w = sum(p[1] for p in pts)
    if not pts:
        return None
    return sum(v * mw for v, mw in pts) / w if w > 0 else statistics.fmean(p[0] for p in pts)


def gpu_busy_pct(m: dict) -> float | None:
    """How much of a match the GPU was working for. Worked out per match, because averages of different games can't be multiplied."""
    fps, busy = m.get("fps_avg"), m.get("pm_gpu_busy_ms_avg")
    return min(100.0, fps * busy / 10) if isinstance(fps, (int, float)) and isinstance(busy, (int, float)) else None


def summary(ms: list[dict]) -> dict:
    minutes = sum(float(m.get("minutes") or 0) for m in ms)
    online = [m for m in ms if not recordings.is_play(m)]
    network_minutes = sum(float(m.get("minutes") or 0) for m in online)
    timed = [m for m in online if m.get("spikes") is not None]
    return {
        **stutters.summary(ms),
        **display.summary(ms),
        "count": len(ms),
        "match_count": len(online), "play_count": len(ms) - len(online),
        "minutes": round(minutes, 1),
        "fps_avg": wavg(ms, "fps_avg"),
        "fps_1pct_low": wavg(ms, "fps_1pct_low"),
        "fps_01pct_low": wavg(ms, "fps_01pct_low"),
        "fps_displayed_avg": wavg(ms, "fps_displayed_avg"),
        "dropped_pct": wavg(ms, "dropped_pct"),
        "gpu_busy_ms": wavg(ms, "pm_gpu_busy_ms_avg"),
        "gpu_busy_pct": wavg([{"minutes": m.get("minutes"), "pct": gpu_busy_pct(m)} for m in ms], "pct"),
        "cpu_busy_ms": wavg(ms, "pm_cpu_busy_ms_avg"),
        # Three different PresentMon measurements. Never substitute one for another.
        "pc_latency_ms": wavg(ms, "pm_pc_latency_ms_avg"),
        "display_latency_ms": wavg(ms, "pm_display_latency_avg"),
        "until_displayed_ms": wavg(ms, "pm_until_displayed_ms_avg"),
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
        "spikes_per_hour": rate(sum(m["spikes"] for m in timed), sum(float(m.get("minutes") or 0) for m in timed)),
        "pc_freezes": sum(m.get("pc_freezes") or 0 for m in timed),
        "lost_packets": sum(m.get("lost_packets") or 0 for m in online) if online else None,
        "lost_per_hour": rate(sum(m.get("lost_packets") or 0 for m in online), network_minutes),
        "worst_gap_ms": max((m.get("worst_spike_ms") or 0 for m in timed), default=0),
    }


def grouped(ms: list[dict], *keys: str) -> list[dict]:
    groups: dict[tuple, list] = {}
    for m in ms:
        groups.setdefault(tuple(str(m.get(k, "")) for k in keys), []).append(m)
    out = []
    for k, g in groups.items():
        row = dict(zip(keys, k))
        row.update(summary(g))
        art = next((m for m in sorted(g, key=lambda m: -m["start"]) if m.get("artwork_url")), {})
        row["artwork_url"] = art.get("artwork_url")
        row["icon_url"] = next((m["icon_url"] for m in sorted(g, key=lambda m: -m["start"]) if m.get("icon_url")), None)
        row["first"] = min(m["start"] for m in g)
        row["last"] = max(m["start"] for m in g)
        row["trend"] = [[m["start"], m.get("fps_avg"), m.get("fps_1pct_low"), m["end"], m.get("version") or NO_VERSION, m.get("pc", DEFAULT_PC)] for m in g]
        row["versions"] = len({m.get("version") for m in g if m.get("version") not in (None, NO_VERSION)})
        out.append(row)
    return sorted(out, key=lambda r: -r["last"])


COMPARE = insights_mod.COMPARE
CONTEXT = insights_mod.CONTEXT
# Filters a person can still set by hand, for the dimensions that are not the one compared.
HELD = ("profile", "gpu_driver", "display_config", "version")
CONTEXT_METRICS = ("fps_avg", "fps_1pct_low", "fps_01pct_low", "pc_latency_ms", "stutter_per_hour", "stutter_observed_seconds",
                   "slow_seconds_per_hour", "slow_seconds_observed_seconds", "gpu_clock_avg", "gpu_voltage_avg", "gpu_power_avg",
                   "gpu_hotspot_avg", "gpu_fan_rpm_avg", "cpu_power_avg")


def context_value(m: dict, field: str) -> str:
    if field == "kind":
        return "play" if recordings.is_play(m) else "match"
    if field == "pc":
        return m.get("pc", DEFAULT_PC)
    if field == "version":
        return m.get("version") or NO_VERSION
    return str(m.get(field) or "")


def contexts(ms: list[dict], by: str) -> list[dict]:
    """A row's recordings split by everything that must match, each part summarised on its own.
    The page pairs up parts that two rows share, so a difference is never down to a different PC or output.
    Points are each recording's own values, oldest first, to measure run-to-run variation:
    [start, minutes, avg FPS, 1% low, 0.1% low, PC latency, measured stutters per hour]."""
    groups: dict[tuple, list] = {}
    for m in ms:
        groups.setdefault(tuple(context_value(m, f) for f in CONTEXT[by]), []).append(m)
    out = []
    for key, g in groups.items():
        s = summary(g)
        frames = lambda m: m["stutters"]["per_hour"] if (m.get("stutters") or {}).get("method") == "per-frame" else None
        out.append({"key": list(key), "count": len(g), "minutes": s["minutes"], **{k: s[k] for k in CONTEXT_METRICS},
                    "points": [[m["start"], float(m.get("minutes") or 0), m.get("fps_avg"), m.get("fps_1pct_low"), m.get("fps_01pct_low"),
                                m.get("pm_pc_latency_ms_avg"), frames(m)] for m in sorted(g, key=lambda m: m["start"])]})
    return sorted(out, key=lambda c: (-c["minutes"], c["key"]))


def comparison_data(ms: list[dict], by: str, params: dict) -> dict:
    """Matches grouped by driver, tuning profile, PC or game version, each split into like-for-like parts."""
    key = COMPARE[by]
    finals_meta: dict = {}
    if FINALS.info().get("on"):
        finals_ms = [m for m in ms if finals.is_finals(m)]
        if finals_ms:
            for row in finals.pair(finals_ms, FINALS.matches()):
                if row.get("round"):
                    r, fm = row["round"], row["match"]
                    finals_meta[row["recording"]["id"]] = (r["map"], r["mode"] or fm["mode"])
    ms = [{**m, "display_config": display.config(m), "version": m.get("version") or NO_VERSION,
           **({"arena": finals_meta[m["id"]][0], "mode": finals_meta[m["id"]][1]} if m.get("id") in finals_meta else {})} for m in ms]
    fields = [f for f in HELD if f != key]
    for extra in ("arena", "mode"):
        if any(m.get(extra) for m in ms):
            fields.append(extra)
    # Keep option lists independent of selected filters so a filter is always reversible.
    options = {field: sorted({str(m.get(field) or "") for m in ms}) for field in fields}
    selected = {field: params.get(field, [""])[0] for field in fields}
    filtered = [m for m in ms if all(not v or str(m.get(k) or "") == v for k, v in selected.items())]
    rows = grouped(filtered, "game", key)
    for r in rows:
        mine = [m for m in filtered if m["game"] == r["game"] and str(m.get(key, "")) == r[key]]
        r["name"] = r[key]
        r["pcs"] = sorted({m.get("pc", DEFAULT_PC) for m in mine})
        r["contexts"] = contexts(mine, by)
    # Option labels for the output filter, drawn from the same readings as each option's text.
    displays = {m["display_config"]: display.describe(m) for m in ms}
    return {"by": by, "rows": rows, "games": sorted({m["game"] for m in ms}), "options": options, "displays": displays,
            "context": list(CONTEXT[by])}


def columns(secs: list[dict]) -> dict[str, list]:
    """Per-second rows turned into one list per metric: smaller, and what the charts want."""
    for s in secs:
        if "_time" in s:
            s["t"] = to_unix(s.pop("_time"))
    names = dict.fromkeys(k for s in secs for k in s if k not in ("game", "server", "region", "profile", "pc"))
    return {c: [s.get(c) for s in secs] for c in names}


def match_detail(mid: str) -> dict | None:
    if not known_match_id(mid):
        return None
    start, tag = parse_match_id(mid)
    ms = flux(f'''from(bucket: {q(BUCKET)}) |> range(start: {start}, stop: {start + 1})
      |> filter(fn: (r) => r._measurement == "hopwatch_match" and {pc_filter(tag)})
      |> pivot(rowKey: ["_time"], columnKey: ["_field"], valueColumn: "_value") |> group()''')
    if not ms:
        return None
    m = normalise(ms[0])
    label_versions([m])
    borrow_artwork(m)
    secs = flux(f'''from(bucket: {q(BUCKET)}) |> range(start: {m["start"] - 5}, stop: {m["end"] + 5})
      |> filter(fn: (r) => r._measurement == "hopwatch_second" and r.server == {q(m.get("server", ""))} and r.game == {q(m["game"])} and {pc_filter(tag)})
      |> pivot(rowKey: ["_time"], columnKey: ["_field"], valueColumn: "_value")
      |> group() |> sort(columns: ["_time"])''')
    secs = [r for r in secs if r.get("session_start_unix", start) == start]
    for r in secs:
        r["t"] = to_unix(r.pop("_time"))
        if recordings.is_play(m):
            r["session_kind"] = "play"
        recordings.clean(r)
    m.update(quality(m, secs))
    m["stutters"] = stutters.for_match(m, secs)
    m["connection"] = connection(m)
    meta = get_store().get_meta(str(m["id"]))
    m["note"] = meta["note"]
    m["tags"] = meta["tags"]
    m["hidden"] = meta["hidden"]
    if finals.is_finals(m) and FINALS.info().get("on"):
        paired = finals.pair([m], FINALS.matches())
        if paired and paired[0].get("round"):
            r, fm = paired[0]["round"], paired[0]["match"]
            m["arena"] = r["map"]
            m["mode"] = r["mode"] or fm["mode"]
    recordings.clean(m)
    return {"match": m, "series": columns(stutters.timeline(secs))}


def _influx_delete(start_unix: int, stop_unix: int, predicate: str) -> None:
    token = WRITE_TOKEN or TOKEN
    if not token:
        raise RuntimeError("No InfluxDB write token is configured.")
    query = urlencode({"org": ORG, "bucket": BUCKET})
    start_iso = datetime.fromtimestamp(start_unix, timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    # Flux ranges exclude stop, but InfluxDB's delete includes it. Keep
    # the first sample of a new recording starting on the next second.
    stop_iso = datetime.fromtimestamp(stop_unix - 1, timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.999999999Z")
    body = json.dumps({"start": start_iso, "stop": stop_iso, "predicate": predicate}).encode()
    req = urllib.request.Request(f"{INFLUX}/api/v2/delete?{query}", body, {"Authorization": f"Token {token}", "Content-Type": "application/json"}, method="POST")
    with urllib.request.urlopen(req, timeout=15) as r:
        r.read()


def _pred_escape(value: str) -> str:
    return value.replace("\\", "\\\\").replace('"', '\\"')


def delete_match(mid: str) -> tuple[int, dict]:
    """Permanently deletes one recording (its match row, per-second rows, and cached metadata)."""
    if not known_match_id(mid):
        return 404, {"error": "Match not found"}
    start, tag = parse_match_id(mid)
    ms = flux(f'''from(bucket: {q(BUCKET)}) |> range(start: {start}, stop: {start + 1})
      |> filter(fn: (r) => r._measurement == "hopwatch_match" and {pc_filter(tag)})
      |> pivot(rowKey: ["_time"], columnKey: ["_field"], valueColumn: "_value") |> group()''')
    if not ms:
        return 404, {"error": "Match not found"}
    if len(ms) != 1 or str(match_id(start, ms[0].get("pc"))) != mid:
        return 409, {"error": "Cannot identify a unique recording to delete."}
    m = normalise(ms[0])
    game = m["game"]
    scope = f' AND game="{_pred_escape(game)}"'
    if tag:
        scope += f' AND pc="{_pred_escape(tag)}"'
    seconds = '_measurement="hopwatch_second"' + scope
    server_filter = ""
    if m.get("server"):
        seconds += f' AND server="{_pred_escape(m["server"])}"'
        server_filter = f' and r.server == {q(m["server"])}'
    # Influx cannot express a missing tag in a delete predicate. Never issue a
    # broader legacy delete if a tagged series could also be selected.
    if not tag and flux(f'''from(bucket: {q(BUCKET)}) |> range(start: {start - 5}, stop: {m["end"] + 5})
      |> filter(fn: (r) => exists r.pc and r.game == {q(game)} and
          ((r._measurement == "hopwatch_match" and r._time == time(v: {start * 10**9})) or
           (r._measurement == "hopwatch_second"{server_filter})))
      |> limit(n: 1)'''):
        return 409, {"error": "Another PC overlaps this legacy recording. Hide it instead to preserve both PCs’ data."}
    # Only include the edge seconds when the collector identifies their
    # recording. Adjacent matches can reuse the same game and server.
    rows = flux(f'''from(bucket: {q(BUCKET)}) |> range(start: {start - 5}, stop: {m["end"] + 5})
      |> filter(fn: (r) => r._measurement == "hopwatch_second" and r.game == {q(game)}{server_filter} and {pc_filter(tag)})
      |> pivot(rowKey: ["_time"], columnKey: ["_field"], valueColumn: "_value") |> group()''')
    spans = []
    for row in sorted(rows, key=lambda r: r["_time"]):
        t = to_unix(row["_time"])
        if row.get("session_start_unix", start if start <= t < m["end"] else None) != start:
            continue
        if spans and t == spans[-1][1]:
            spans[-1][1] += 1
        else:
            spans.append([t, t + 1])
    try:
        # Keep the summary available for a retry until all seconds are gone.
        for first, stop in spans:
            _influx_delete(first, stop, seconds)
        if tag and "tuning_checks" in m:
            _influx_delete(start, start + 1, f'_measurement="playscope_stability" AND pc="{_pred_escape(tag)}"')
        _influx_delete(start, start + 1, '_measurement="hopwatch_match"' + scope)
    except (OSError, RuntimeError) as e:
        return 502, {"error": f"Could not finish deleting this recording. Check the database and retry. {e}"}
    with CACHE_LOCK:
        QUALITY.pop(m["id"], None)
        QUALITY.pop(str(m["id"]), None)
    get_store().delete_match(str(m["id"]))
    invalidate_caches(live_updated=False)
    return 200, {"deleted": True, "id": m["id"]}


def live() -> dict:
    """PCs that are in a match right now. Each gaming PC's clock can drift from the server's, so the window is generous."""
    rows = flux(f'''from(bucket: {q(BUCKET)}) |> range(start: -{LIVE_WINDOW + 30}s)
      |> filter(fn: (r) => r._measurement == "hopwatch_second")
      |> last() |> pivot(rowKey: ["_time"], columnKey: ["_field"], valueColumn: "_value") |> group()''')
    newest: dict[str, dict] = {}
    for r in rows:
        r["t"] = to_unix(r.pop("_time"))
        r["pc"] = pc_name(r.get("pc"))
        if time.time() - r["t"] < LIVE_WINDOW and r["t"] >= newest.get(r["pc"], r)["t"]:
            newest[r["pc"]] = r
    if not newest:
        return {"pcs": []}
    history: dict[str, list] = {}
    for h in flux(f'''from(bucket: {q(BUCKET)}) |> range(start: -3m)
      |> filter(fn: (r) => r._measurement == "hopwatch_second" and r._field == "fps")
      |> pivot(rowKey: ["_time"], columnKey: ["_field"], valueColumn: "_value") |> group() |> sort(columns: ["_time"])'''):
        pc = pc_name(h.get("pc"))
        current = newest.get(pc)
        if current and h.get("game") == current.get("game") and h.get("server") == current.get("server") and to_unix(h["_time"]) >= (current.get("session_start_unix") or 0):
            history.setdefault(pc, []).append([to_unix(h["_time"]), h.get("fps")])
    for r in newest.values():
        regions.enrich(r)
        recordings.clean(r)
        r["steam_appid"] = artwork.app_id(r.get("steam_appid"))
        r["artwork_url"] = ARTWORK.url(r["steam_appid"])
        r["icon_url"] = ICONS.url(r["steam_appid"])
        borrow_artwork(r)
    return {"pcs": [{"name": name, "now": r, "history": history.get(name, [])} for name, r in sorted(newest.items())]}


# What the Live page draws. Asking for these alone keeps a page that refreshes every two seconds cheap.
LIVE_FIELDS = ("session_start_unix", "session_kind", "steam_appid", "fps", "max_frametime_ms", "max_rx_gap_ms", "rx_pps", "lost_packets", "ping_ms", "ping_estimated", "gpu_temp", "gpu_hotspot", "cpu_temp",
               "gpu_power", "cpu_power", "gpu_load", "cpu_load", "pm_between_presents_ms", "pm_gpu_busy_ms", "pm_cpu_busy_ms",
               "pm_pc_latency_ms", "pm_display_latency", "pm_until_displayed_ms", "pm_render_present_latency_ms", "pm_gpu_latency_ms",
               "stutter_version", "stutter_count", "stutter_gpu", "stutter_cpu", "stutter_unclear", "stutter_observed_frames", "stutter_observed_seconds", "stutter_observed_ms")
LIVE_FIELDS += ("gpu_clock", "gpu_mem_clock", "gpu_voltage", "gpu_vram_mb", "gpu_fan_rpm", "gpu_fan_pct", "gpu_memory_temp",
                "cpu_clock", "cpu_clock_eff", "cpu_vid_max", "ram_load", "fps_displayed",
                *(f"fan_{i}_rpm" for i in range(1, 9)))


def live_series(pc: str, minutes: int, since: int) -> dict:
    """One PC's current match, second by second: the last few minutes, or only what is newer than `since`."""
    start = max(int(time.time()) - minutes * 60, since + 1)
    context = start - 2 * EDGE_S  # judging a gap needs the seconds before it
    fields = " or ".join(f"r._field == {q(f)}" for f in LIVE_FIELDS)
    secs = [r for r in flux(f'''from(bucket: {q(BUCKET)}) |> range(start: {context})
      |> filter(fn: (r) => r._measurement == "hopwatch_second" and ({fields} or r._field =~ /^pm_(gpu|cpu)_/))
      |> pivot(rowKey: ["_time"], columnKey: ["_field"], valueColumn: "_value")
      |> group() |> sort(columns: ["_time"])''') if pc_name(r.get("pc")) == pc]
    for s in secs:
        s["t"] = to_unix(s.pop("_time"))
        recordings.clean(s)
    # A different server or a pause means an earlier match, which has its own page.
    first = len(secs) - 1
    while first > 0 and all(secs[first - 1].get(k) == secs[first].get(k) for k in ("server", "game", "session_kind", "session_start_unix")) and secs[first]["t"] - secs[first - 1]["t"] <= LIVE_WINDOW:
        first -= 1
    secs = secs[max(first, 0):]
    # Rows that don't reach back to the start of the window mean the match began inside it.
    if secs and not recordings.is_play(secs[-1]):
        mark_gaps(secs, began=secs[0]["t"] > context + 5, ended=False)
    secs = [s for s in secs if s["t"] >= start]
    return {"server": secs[-1].get("server") if secs else None, "session_kind": secs[-1].get("session_kind") if secs else None, "game": secs[-1].get("game") if secs else None,
            "session_start_unix": secs[-1].get("session_start_unix") if secs else None, "series": columns(stutters.timeline(secs))}


def region_networks(ms: list[dict]) -> list[dict]:
    """Connection quality by game and server region. Games rarely reuse a server IP, so this is where patterns show."""
    ms = [m for m in ms if not recordings.is_play(m)]
    groups: dict[tuple, list] = {}
    for m in ms:
        if regions.server_ip(m.get("server")) is not None:
            groups.setdefault((m["game"], m.get("region") or ""), []).append(m)
    session_ids = {m["id"]: s["id"] for s in sessions_of(ms) for m in s["matches"]}
    out = []
    for (game, region), rows in groups.items():
        rated = [m for m in rows if connection(m)]
        out.append({**summary(rows), "game": game, "region": region, "network_metrics": network_metrics(rows),
                    "servers": len({regions.server_ip(m["server"]) for m in rows}),
                    "sessions": len({session_ids[m["id"]] for m in rows}), "last": max(m["start"] for m in rows),
                    "rated": len(rated), "rough": sum(connection(m) == "rough" for m in rated),
                    "finding": None, "_rows": rows})
    for r in out:
        r["finding"] = region_finding(r, [p for p in out if p["game"] == r["game"] and p is not r])
    for r in out:
        del r["_rows"]
    return sorted(out, key=lambda r: (r["game"], -(r["lost_per_hour"] or 0), -(r["spikes_per_hour"] or 0)))


def region_finding(region: dict, others: list[dict]) -> dict | None:
    """Says a region loses more packets than another, only if that survives dropping its single worst match."""
    enough = lambda r: r["count"] >= 3 and r["minutes"] >= 30 and r["sessions"] >= 2
    others = [o for o in others if enough(o) and o["region"]]
    if not region["region"] or not enough(region) or not others:
        return None
    best = min(others, key=lambda o: o["lost_per_hour"])
    rows = region["_rows"]
    worst = max(rows, key=lambda m: m.get("lost_packets") or 0)
    rest = [m for m in rows if m is not worst]
    without = rate(sum(m.get("lost_packets") or 0 for m in rest), sum(m.get("minutes") or 0 for m in rest))
    if without is None or without < FINDING_LOSS or without < 3 * best["lost_per_hour"]:
        return None
    total = sum(m.get("lost_packets") or 0 for m in rows)
    return {"region": best["region"], "lost_per_hour": best["lost_per_hour"], "count": best["count"],
            "worst_match_share": round(100 * (worst.get("lost_packets") or 0) / total)}


def network_metrics(rows: list[dict]) -> dict:
    """Measured components; missing ping never becomes a penalty.

    Matches where the server never answered ping carry pings to the last router before it (ping_estimated).
    Those are used only when no match has a real ping, and are never averaged with real ones."""
    rows = [m for m in rows if not recordings.is_play(m)]
    loss_rows = [m for m in rows if loss_measurement(m) is not None]
    ping_rows = [m for m in rows if measured(m, ("ping_samples", "ping_sum_ms")) and m["ping_samples"] > 0]
    estimated = bool(ping_rows) and all(m.get("ping_estimated") for m in ping_rows)
    ping_rows = [m for m in ping_rows if bool(m.get("ping_estimated")) == estimated]
    loss = (100 * sum(m["lost_packets"] for m in loss_rows) /
            sum(m["rx_packets"] + m["lost_packets"] for m in loss_rows)) if loss_rows else None
    samples = sum(m["ping_samples"] for m in ping_rows)
    attempts = sum(m["ping_attempts"] for m in rows if measured(m, ("ping_attempts",)) and bool(m.get("ping_estimated")) == estimated)
    return {"loss_pct": round(loss, 3) if loss is not None else None,
            "ping_ms": round(sum(m["ping_sum_ms"] for m in ping_rows) / samples, 1) if samples else None,
            "ping_coverage_pct": round(min(100, 100 * samples / attempts), 1) if attempts else None,
            "ping_estimated": estimated}


def measured(m: dict, keys) -> bool:
    return all(type(m.get(k)) in (int, float) and math.isfinite(m[k]) and m[k] >= 0 for k in keys)


def loss_measurement(m: dict):
    if not measured(m, ("minutes", "rx_packets", "lost_packets")) or m["minutes"] < 3 or m["rx_packets"] <= 0:
        return None
    return 100 * m["lost_packets"] / (m["rx_packets"] + m["lost_packets"])


def server_assessment(rows: list[dict], peers: list[dict], session_ids: dict) -> dict:
    """Conservative advice based on repeat loss and comparable same-session peers.

    Policy v1 is independent of user-configurable diagnostic flags. Legacy loss
    counts can support monitoring, but cannot establish percentage-based advice.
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
    result = {"status":"insufficient", "label":"Collecting data", "priority":1, "version":1,
              "matches":len(valid), "minutes":round(minutes,1), "sessions":sessions,
              "loss_matches":len(percent), "high_loss_matches":len(bad), "high_loss_sessions":bad_sessions,
              "compared_sessions":len(compared_sessions), "better_peer_sessions":len(better_sessions),
              "broad_issue_sessions":len(broad_sessions), "peer_match_ids":sorted(peer_ids, key=match_order),
              "peer_matches":[{"id":p["id"], "start":p["start"], "server_ip":regions.server_ip(p.get("server")), "loss_pct":round(loss_measurement(p),3)} for p in peers if p["id"] in peer_ids][:10],
              "evidence_match_ids":sorted(evidence_ids, key=match_order), "reasons":[]}
    if len(valid) < 3 or minutes < 15 or sessions < 2:
        result["reasons"].append(f"Measured history: {len(valid)} matches, {sessions} sessions, {minutes:.0f} min; need at least 3 matches, 15 minutes and 2 sessions.")
        return result
    covered_minutes = sum(m["minutes"] for m in percent)
    total_minutes = sum(m["minutes"] for m in rows if measured(m,("minutes",)))
    repeated = len(percent) >= 5 and covered_minutes >= 30 and bad_sessions >= 3 and len(bad) >= math.ceil(len(percent) * 2 / 3)
    contrast = len(better_sessions) >= 2 and len(better_sessions) >= math.ceil(len(compared_sessions) * 2 / 3)
    complete = total_minutes > 0 and covered_minutes / total_minutes >= 0.8
    if repeated and contrast and complete:
        result.update(status="avoid", label="Explore alternatives", priority=3)
    elif bad or legacy_bad:
        result.update(status="watch", label="Worth monitoring", priority=2)
    elif len(percent) >= 3 and covered_minutes >= 15 and complete:
        result.update(status="clear", label="No repeated issues", priority=0)
    else:
        result["reasons"].append("Received-packet totals are missing for enough captures to assess loss percentage. Use the updated collector.")
    if bad:
        result["reasons"].append(f"Estimated loss reached 1% in {len(bad)} of {len(percent)} measured matches across {bad_sessions} sessions.")
    if legacy_bad:
        result["reasons"].append(f"{len(legacy_bad)} older captures reached 60 estimated lost packets per hour. Counts alone give limited evidence.")
    if better_sessions:
        result["reasons"].append(f"Other servers had at most 0.2% estimated loss in {len(better_sessions)} comparable sessions, with substantially less loss.")
    if broad_sessions:
        result["reasons"].append(f"Other servers also had at least 1% estimated loss in {len(broad_sessions)} sessions; shared connection issues may explain this.")
    if not complete and bad:
        result["reasons"].append("Percentage-based loss measurements cover less than 80% of recorded time; the evidence is incomplete.")
    if result["status"] == "watch":
        result["reasons"].append("“Explore alternatives” requires at least 5 matches with loss percentages, 30 minutes, high loss across 3 sessions, and cleaner alternatives in at least 2 sessions and two-thirds of compared sessions.")
    if result["status"] == "clear":
        result["reasons"].append(f"None of {len(percent)} percentage-measured matches reached 1% estimated loss.")
    if not compared_sessions and bad:
        result["reasons"].append("No comparable other-server measurements in the same sessions; a server-specific issue is not established.")
    return result


def ping_tiers(ms: list[dict]) -> list[dict]:
    """Groups online matches with measured ping into Low (<35 ms), Mid (35–75 ms), and High (>75 ms) buckets."""
    buckets: dict[str, list[dict]] = {"low": [], "mid": [], "high": []}
    for m in ms:
        if recordings.is_play(m) or not measured(m, ("ping_samples", "ping_sum_ms")) or m["ping_samples"] <= 0:
            continue
        avg = m["ping_sum_ms"] / m["ping_samples"]
        key = "low" if avg < 35 else "mid" if avg <= 75 else "high"
        buckets[key].append(m)
    labels = {"low": "Low ping (< 35 ms)", "mid": "Mid ping (35–75 ms)", "high": "High ping (> 75 ms)"}
    out = []
    for key in ("low", "mid", "high"):
        rows = buckets[key]
        if not rows:
            continue
        s = summary(rows)
        nm = network_metrics(rows)
        rated = [m for m in rows if m.get("connection")]
        rough = sum(m["connection"] == "rough" for m in rated)
        out.append({"tier": key, "label": labels[key], "count": len(rows), "minutes": s["minutes"],
                    "ping_ms": nm["ping_ms"], "ping_estimated": nm["ping_estimated"],
                    "fps_avg": s["fps_avg"], "fps_1pct_low": s["fps_1pct_low"], "pc_latency_ms": s["pc_latency_ms"],
                    "spikes_per_hour": s["spikes_per_hour"], "loss_pct": nm["loss_pct"],
                    "rough": rough, "rated": len(rated),
                    "estimates": sum(bool(r.get("ping_estimated")) for r in rows),
                    "timed": sum(measured(r, ("spikes",)) and (r.get("minutes") or 0) > 0 for r in rows),
                    "latency_count": sum(isinstance(r.get("pm_pc_latency_ms_avg"), (float, int)) for r in rows)})
    return out


def server_networks(ms: list[dict], minimum=3, spike_limit=ROUGH_SPIKES, loss_limit=60.0) -> list[dict]:
    ms = [m for m in ms if not recordings.is_play(m)]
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
        bad_spikes = sum((m.get("spikes") or 0) * 60 / m["minutes"] >= spike_limit for m in rows if (m.get("minutes") or 0) > 0)
        required = math.ceil(len(rows) * 2 / 3)
        reasons = []
        session_count = len({session_ids[m["id"]] for m in rows})
        if len(rows) >= minimum and s["minutes"] >= 15 and session_count >= 2:
            if bad_loss >= required: reasons.append("Repeated packet loss")
            if bad_spikes >= required: reasons.append("Repeated lag spikes")
        out.append({**s, "network_metrics":network_metrics(rows), "assessment":server_assessment(rows,ms,session_ids), "game":game, "server_ip":ip, "region":rows[-1].get("region") or "",
                    "region_provider":rows[-1].get("region_provider") or "", "flag_reasons":reasons,
                    "problem_matches":sum(((m.get("lost_packets") or 0)*60/m["minutes"] >= loss_limit or (m.get("spikes") or 0)*60/m["minutes"] >= spike_limit) for m in rows if (m.get("minutes") or 0)>0),
                    "sessions":session_count, "first":min(m["start"] for m in rows), "last":max(m["start"] for m in rows),
                    "match_ids":[m["id"] for m in sorted(rows,key=lambda m:-m["start"])],
                    "recent_matches":[{k:m.get(k) for k in ("id","pc","start","minutes","fps_avg","spikes","lost_packets","connection")} for m in sorted(rows,key=lambda m:-m["start"])[:10]]})
    return sorted(out, key=lambda r:(-r["assessment"]["priority"], -r["count"], -r["last"]))


# ---------- HTTP ----------

def days_param(p) -> float | None:
    d = p.get("days", ["30"])[0]
    return None if d in ("all", "0") else float(d)


def selection(p, ms=None) -> tuple[list[dict], dict]:
    """Matches for the selected range, PC and game, with the choices that stay available whatever is selected."""
    if ms is None:
        ms = matches(days_param(p))
    show_hidden = p.get("hidden", ["0"])[0] in ("1", "true", "yes")
    if not show_hidden:
        ms = [m for m in ms if not m.get("hidden")]
    pc, game = p.get("pc", [""])[0], p.get("game", [""])[0]
    if pc:
        ms = [m for m in ms if m.get("pc", DEFAULT_PC) == pc]
    games = sorted({m["game"] for m in ms})
    tags = sorted({t for m in ms for t in (m.get("tags") or [])})
    kind = p.get("kind", [""])[0]
    if kind in ("match", "play"):
        ms = [m for m in ms if ("play" if recordings.is_play(m) else "match") == kind]
    tag = p.get("tag", [""])[0].strip()
    if tag:
        low = tag.casefold()
        ms = [m for m in ms if any(t.casefold() == low for t in (m.get("tags") or []))]
    return [m for m in ms if not game or m["game"] == game], {"games": games, "tags": tags, "session_gap_min": SESSION_GAP // 60}


# ---------- 3DMark ----------

NO_DETAILS = "Not recorded"
BENCHMARK_FIELDS = ("id", "start", "end", "pc", "test", "score", "graphics_score", "cpu_score", "graphics_test_1_fps", "graphics_test_2_fps",
                    "graphics_test_3_fps", "graphics_test_4_fps", "cpu_test_fps", "gpu", "gpu_driver", "profile", "benchmark_version")


def benchmark_runs(days: float | None = None, *, include_settings=False) -> list[dict]:
    """3DMark results the Windows app found on each PC (hopwatch_benchmark: one row per run), oldest first."""
    rng = f"-{int(days * 86400)}s" if days else "0"
    rows = flux(f'''from(bucket: {q(BUCKET)}) |> range(start: {rng})
      |> filter(fn: (r) => r._measurement == "hopwatch_benchmark")
      |> pivot(rowKey: ["_time"], columnKey: ["_field"], valueColumn: "_value")
      |> group() |> sort(columns: ["_time"])''')
    out = []
    for r in rows:
        if not isinstance(r.get("score"), (int, float)) or not r.get("test"):
            continue
        tag = r.get("pc")
        r["start"] = to_unix(r.pop("_time"))
        r["end"] = int(r["end_unix"]) if isinstance(r.get("end_unix"), (int, float)) else r["start"]
        r["id"] = match_id(r["start"], tag)
        r["pc"] = pc_name(tag)
        # Runs saved before the Windows app looked for them have no driver or tuning.
        has_details = bool(r.get("gpu_driver")) or any(k.startswith("tuning_") for k in r)
        r["gpu_driver"] = str(r.get("gpu_driver") or NO_DETAILS)
        r["profile"] = profile_of(r) if has_details else NO_DETAILS
        out.append(r if include_settings else {k: r[k] for k in BENCHMARK_FIELDS if r.get(k) not in (None, "")})
    return out



def tuning_report(params):
    rows = recorded()
    snapshots = flux(f'''from(bucket: {q(BUCKET)}) |> range(start: 0)
      |> filter(fn: (r) => r._measurement == "playscope_stability")
      |> pivot(rowKey: ["_time"], columnKey: ["_field"], valueColumn: "_value")''')
    for r in snapshots:
        r.update(start=to_unix(r["_time"]), tag=r.get("pc"), pc=pc_name(r.get("pc")))
    stability.merge(rows, snapshots, match_id)
    data = tuning.report(get_store(), rows + benchmark_runs(include_settings=True), params)
    incident = next((i for i in data["incidents"] if i["id"] == params.get("incident")), None)
    if incident:
        end = min(incident["time"], incident["end"])
        start, tag = parse_match_id(incident["recording"].split("/", 1)[1])
        match = next((r for r in rows if r["pc"] == data["pc"] and r["start"] == start), None)
        if match and match.get("recovered"):
            data["samples"] = [s for s in match["samples"] if end-90 < s["t"] <= end]
        elif match:
            seconds = flux(f'''from(bucket: {q(BUCKET)}) |> range(start: {max(start,end-89)}, stop: {end+1})
              |> filter(fn: (r) => r._measurement == "hopwatch_second" and {pc_filter(tag)})
              |> pivot(rowKey: ["_time"], columnKey: ["_field"], valueColumn: "_value")
              |> group() |> sort(columns: ["_time"])''')
            data["samples"] = [dict(t=to_unix(r["_time"]), **{k: tuning.number(r.get(k)) for k in stability.SENSORS})
                               for r in seconds if r.get("session_start_unix") == start][-90:]
    return data


def benchmark_summary(runs: list[dict]) -> list[dict]:
    """Each test's runs, newest result and best result, and its runs grouped by driver and tuning, newest test first."""
    tests: dict[str, list[dict]] = {}
    for r in runs:
        tests.setdefault(r["test"], []).append(r)
    out = []
    for name, rs in tests.items():
        rs = sorted(rs, key=lambda r: r["start"])
        latest, best = rs[-1], max(rs, key=lambda r: r["score"])
        groups: dict[tuple, list[dict]] = {}
        for r in rs:
            groups.setdefault((r["gpu_driver"], r["profile"]), []).append(r)
        setups = [{"gpu_driver": d, "profile": p, "runs": len(g), "score_avg": round(sum(r["score"] for r in g) / len(g)),
                   "score_best": max(r["score"] for r in g), "last": max(r["start"] for r in g)} for (d, p), g in groups.items()]
        out.append({"test": name, "runs": len(rs), "latest": latest, "best": best,
                    "setups": sorted(setups, key=lambda s: -s["last"]),
                    "trend": [[r["start"], r["score"], r.get("graphics_score"), r.get("cpu_score"), r["gpu_driver"], r["profile"], r["pc"]] for r in rs]})
    return sorted(out, key=lambda t: -t["latest"]["start"])


def benchmarks(p) -> dict:
    runs = benchmark_runs(days_param(p))
    pc, test = p.get("pc", [""])[0], p.get("test", [""])[0]
    if pc:
        runs = [r for r in runs if r["pc"] == pc]
    tests = sorted({r["test"] for r in runs})
    runs = [r for r in runs if not test or r["test"] == test]
    return {"tests": tests, "summary": benchmark_summary(runs), "runs": sorted(runs, key=lambda r: -r["start"])}


def influx_error(e: urllib.error.URLError) -> str:
    """What to fix, for someone who has just deployed this."""
    code = getattr(e, "code", None)
    if code in (401, 403):
        return "InfluxDB rejected the dashboard's token. If you set INFLUX_READ_TOKEN in .env, check it, then recreate the web container."
    if code == 404:
        return f"InfluxDB has no bucket \"{BUCKET}\" in organization \"{ORG}\", or the token can't read it. Check INFLUX_ORG, INFLUX_BUCKET and INFLUX_READ_TOKEN."
    return f"Can't query InfluxDB at {INFLUX} ({e}). Check that the database container is running."


RELEASES = "https://api.github.com/repos/johnwatso/PlayScope/releases/latest"
latest_release: dict = {}


def version_key(v: str) -> tuple[int, ...]:
    """Sortable form of 1.2.3; empty for anything else, such as a local build."""
    parts = v.removeprefix("v").split(".")
    return tuple(int(p) for p in parts) if all(p.isdigit() for p in parts) else ()


def version_info() -> dict:
    newer = version_key(VERSION) and version_key(latest_release.get("version", "")) > version_key(VERSION)
    return {"version": VERSION, "update": latest_release if newer else None}


# A visible Live page renews interest in one PC (or all PCs with an empty name).
# Expiry handles closed tabs and lost connections without one viewer cancelling another.
WATCH_TTL = 10
watchers: dict[str, float] = {}
watch_lock = threading.Lock()


def live_interest(pc: str, renew: bool = False) -> bool:
    now = time.monotonic()
    with watch_lock:
        for name in list(watchers):
            if watchers[name] <= now:
                del watchers[name]
        if renew:
            if pc not in watchers and len(watchers) >= 512:
                return False
            watchers[pc] = now + WATCH_TTL
        return "" in watchers or pc in watchers


# Heartbeats are self-reported, expire and never confer access. Keep the public
# heartbeat endpoint separate from the authenticated health view.
BOOT = time.monotonic()
HEARTBEATS = {}


def remember_agent(pc, params):
    def count(key):
        value = params.get(key, [""])[0]
        return int(value) if re.fullmatch(r"[0-9]{1,11}", value) else None
    version = params.get("collector", [""])[0]
    report = {"seen": int(time.time()), "collector": version if re.fullmatch(r"[0-9]+(?:\.[0-9]+){2}", version) else None,
              "queued": count("queued"), "uploaded": count("uploaded")}
    with watch_lock:
        HEARTBEATS.pop(pc, None)
        HEARTBEATS[pc] = report
        if len(HEARTBEATS) > 256:
            del HEARTBEATS[next(iter(HEARTBEATS))]


def connected_pcs():
    """Recent check-ins, including idle collectors. Use the server clock for both times."""
    with watch_lock:
        now = time.time()
        return sorted(pc for pc, report in HEARTBEATS.items() if 0 <= now - report["seen"] < 30)


def size_report(name):
    try:
        at, kib = map(int, (DATA / name).read_text().split())
        return {"at": at, "bytes": kib * 1024} if at > 0 and kib >= 0 else None
    except (ValueError, OSError):
        return None


def health_info():
    preview = flux is not _default_flux
    result = {"uptime": int(time.monotonic() - BOOT), **version_info(), "updater": updater_info(),
              "backup": size_report("last-backup"), "storage": size_report("db-size"),
              "database": "Preview" if preview else "Unavailable", "retention": None}
    with watch_lock:
        hosts = {pc: dict(info) for pc, info in HEARTBEATS.items() if time.time() - info["seen"] < 86400}
    try:
        if not preview:
            probe = f'from(bucket: {q(BUCKET)}) |> range(start: -1m) |> filter(fn: (r) => r._measurement == "hopwatch_match" and r._field == "minutes") |> limit(n: 1)'
            influx.query_flux(INFLUX, ORG, TOKEN, probe, timeout=4)
            result["database"] = "Connected"
        for m in recorded(None):
            if m.get("hidden"):
                continue
            pc = hosts.setdefault(m["pc"], {})
            if m["end"] < pc.get("recorded", 0):
                continue
            pc.update(recorded=m["end"], id=m["id"], game=m["game"], version=m.get("collector_version"),
                      sensors={name: m.get(key) is not None for name, key in
                               (("Frame rate", "fps_avg"),
                                ("GPU power", "gpu_power_avg"), ("CPU power", "cpu_power_avg"),
                                ("GPU hotspot", "gpu_hotspot_max"), ("CPU temperature", "cpu_temp_max"))})
            pc["sensors"]["Frame timing"] = stutters.measured(m) is not None
    except (OSError, RuntimeError, ValueError, urllib.error.URLError):
        result["history_unavailable"] = True
    if result["database"] == "Connected":
        try:
            request = urllib.request.Request(INFLUX + "/api/v2/buckets?" + urlencode({"org": ORG, "name": BUCKET}),
                                             headers={"Authorization": "Token " + TOKEN})
            with urllib.request.urlopen(request, timeout=3) as response:
                bucket = next(b for b in json.load(response)["buckets"] if b["name"] == BUCKET)
            result["retention"] = next((r["everySeconds"] for r in bucket["retentionRules"] if r["type"] == "expire"), 0)
        except (OSError, ValueError, KeyError, StopIteration, TypeError):
            pass  # A bucket reader may be unable to list retention policies.
    result["pcs"] = [{"name": name, **value} for name, value in sorted(hosts.items())]
    return result


def agent_info(pc: str, server: str = "") -> dict:
    """The Windows app also names the server it is playing on when it can't place it, and gets its location back."""
    watching = live_interest(pc)
    location = regions.locate(server) if server and len(server) <= 64 else None
    return {"protocol": 1, "watching": watching, "upload_interval_s": 2 if watching else 15, **version_info(), "location": location}


def updater_info() -> dict:
    """What the updater container last did, and whether it installs new versions by itself. It shares only this folder with the dashboard."""
    def read(name):
        try:
            return (DATA / name).read_text().strip()
        except OSError:
            return ""
    state, _, at = read("updater-status").partition(" ")
    at = int(at) if at.isdigit() else None
    try:
        seen = time.time() - (DATA / "updater-seen").stat().st_mtime
    except OSError:
        seen = math.inf
    # It doesn't report in while it is downloading and starting a version.
    return {"available": seen < (1800 if state == "checking" else 120), "auto": read("auto-update") != "off",
            "requested": (DATA / "update-now").exists(), "state": state, "at": at}


def change_updates(wanted: dict) -> None:
    """Leaves a note for the updater. The dashboard can't choose what is installed."""
    def write(name, text):
        new = DATA / f"{name}.new"
        new.write_text(text)
        new.replace(DATA / name)
    if isinstance(wanted.get("auto"), bool):
        write("auto-update", "on" if wanted["auto"] else "off")
    if wanted.get("now") is True:
        write("update-now", "")


def artwork_info() -> dict:
    return {"allowed": ARTWORK_ALLOWED, "on": ARTWORK.enabled}


def load_artwork_setting() -> None:
    """Takes up the choice saved on the Settings page."""
    try:
        saved = (DATA / "game-artwork").read_text().strip()
    except OSError:
        saved = ""
    ARTWORK.enabled = ICONS.enabled = ARTWORK_ALLOWED and saved != "off"


def change_artwork(on: bool) -> None:
    new = DATA / "game-artwork.new"
    new.write_text("on" if on else "off")
    new.replace(DATA / "game-artwork")
    ARTWORK.enabled = ICONS.enabled = on


def finals_rounds(p) -> dict:
    """THE FINALS recordings in the selected range, each with the arena, mode and match finals.id has for it."""
    info = FINALS.info()
    if not info["on"]:
        return {**info, "rounds": [], "matches": {}}
    FINALS.refresh_soon()
    ms, choices = selection({**p, "kind": ["match"], "game": [""]})
    rows, used = [], {}
    for row in finals.pair([m for m in ms if finals.is_finals(m)], FINALS.matches()):
        m, d = row["recording"], row["recording"].get("display") or {}
        out = {"id": m["id"], "start": m["start"], "end": m["end"], "minutes": m.get("minutes"), "pc": m["pc"],
               "fps": m.get("fps_avg"), "low": m.get("fps_1pct_low"), "latency": m.get("pm_pc_latency_ms_avg"),
               "hotspot": m.get("gpu_hotspot_max"), "spikes": m.get("spikes"), "lost": m.get("lost_packets"),
               "connection": m.get("connection"), "region": m.get("region"), "driver": m.get("gpu_driver"), "profile": m.get("profile"),
               "ping": round(m["ping_sum_ms"] / m["ping_samples"], 1) if measured(m, ("ping_samples", "ping_sum_ms")) and m["ping_samples"] > 0 else None,
               "ping_estimated": bool(m.get("ping_estimated")),
               "res": f"{d['width']}×{d['height']}" if d.get("width") and d.get("height") else None}
        r, fm = row.get("round"), row.get("match")
        if r and r["id"]:
            # The PC session and the provider round have independent clocks.
            out["round_timing"] = {"version": 1, "id": r["id"], "start": r["start"], "end": r["end"],
                                   "overlap": row["overlap"], "match": fm["id"],
                                   "mode": "Ranked" if (fm.get("kind") or "").lower() == "ranked" else fm["mode"]}
        if r and r["map"]:
            out.update(match=fm["id"], map=r["map"], arena=finals.slug(r["map"]), art=ARENAS.url(r["map"]), mode=r["mode"] or fm["mode"],
                       twist=(r["twists"] or [None])[0], round_no=row["number"])
            used[fm["id"]] = {"kind": fm["kind"], "mode": fm["mode"], "rounds": len(fm["rounds"]), "server": fm["server"],
                              **({"placed": fm["placed"]} if "placed" in fm else {}),
                              **({"kills": fm["kills"]} if "kills" in fm else {}),
                              **({"deaths": fm["deaths"]} if "deaths" in fm else {})}
        else:
            out["unclear"] = row.get("unclear") or "finals.id has no arena for this round"
        rows.append(out)
    return {**choices, **info, "rounds": rows, "matches": used}


def _finals_recording_details(start: int, end: int) -> dict:
    info = FINALS.info()
    if not info["on"] or not start:
        return {"on": info["on"], "details": None, "synced": info.get("synced")}
    if not info["syncing"] and (info.get("synced") or 0) < end + 300:
        FINALS.refresh_soon()
    return {"on": True, "details": finals.recording_details(FINALS.matches(), start, max(start, end)), "synced": info.get("synced")}


def recording_details(p) -> dict:
    """What the Windows app's Recording Manager names a recording by (arena, mode, season).
    Only timing and PC identity are asked about; the videos themselves never come here."""
    start, end = number(p, "start", "0", 0, 4102444800), number(p, "end", "0", 0, 4102444800)
    game_slug = p.get("game", [""])[0].strip()
    return ENRICHMENT.recording_details(start, max(start, end), game_slug=game_slug)


def check_for_updates() -> None:
    """Asks GitHub once a day. It is sent nothing but the request, and nothing is installed."""
    while True:
        try:
            req = urllib.request.Request(RELEASES, headers={"Accept": "application/vnd.github+json", "User-Agent": "PlayScope"})
            with urllib.request.urlopen(req, timeout=15) as r:
                found = json.load(r)
            latest_release.update(version=found["tag_name"].removeprefix("v"), url=found["html_url"])
        except Exception as e:  # offline or rate limited: try again tomorrow
            print("update check:", e, flush=True)
        time.sleep(86400)


def connect_info() -> dict:
    """Non-secret metadata used to build scoped proxy enrollment links."""
    return {"org": ORG, "bucket": BUCKET}


MAX_INGEST_BYTES = 16 << 20  # trusted server-token batches keep the historical limit
MAX_SCOPED_INGEST_BYTES = 8 << 20
MAX_SCOPED_INGEST_POINTS = 5000  # the Windows collector's native batch size
MAX_SCOPED_DAILY_BYTES = 64 << 20
MAX_SCOPED_DAILY_POINTS = 250_000
MAX_SCOPED_DAILY_SERIES = 256
MAX_SCOPED_DAILY_FIELDS = 256
MAX_SCOPED_LINE_BYTES = 64 << 10
MAX_SCOPED_FIELDS = 128
MAX_SCOPED_PAST_SECONDS = 366 * 86400
MAX_SCOPED_FUTURE_SECONDS = 10 * 60
ALLOWED_MEASUREMENTS = ("playscope_stability", "hopwatch_match", "hopwatch_second", "hopwatch_benchmark", "playscope_connection_check")
INGEST_TAGS = {
    "playscope_stability": {"pc"},
    "hopwatch_match": {"pc", "game", "region"},
    "hopwatch_second": {"pc", "game", "server", "region"},
    "hopwatch_benchmark": {"pc", "test"},
    "playscope_connection_check": {"pc"},
}
INGEST_TAG_LENGTHS = {"pc": 128, "game": 256, "server": 128, "region": 128, "test": 128}

_SENSOR_FIELDS = {
    "cpu_temp", "cpu_power", "cpu_load", "gpu_temp", "gpu_hotspot", "gpu_power", "gpu_clock", "gpu_load", "gpu_vram_mb",
    "gpu_voltage", "gpu_mem_clock", "gpu_fan_rpm", "cpu_clock", "cpu_clock_eff", "cpu_vid_max", "gpu_fan_pct",
    "gpu_memory_temp", "ram_load", "sensor_poll_ms", "fan_1_rpm", "fan_2_rpm", "fan_3_rpm", "fan_4_rpm", "fan_5_rpm",
    "fan_6_rpm", "fan_7_rpm", "fan_8_rpm",
}
_STUTTER_FIELDS = {
    "stutter_version", "stutter_count", "stutter_gpu", "stutter_cpu", "stutter_unclear", "stutter_observed_frames",
    "stutter_observed_seconds", "stutter_observed_ms",
}
_DISPLAY_FIELDS = {
    "display_source", "display_key", "display_name", "display_width", "display_height", "display_refresh_hz",
    "display_hdr_supported", "display_hdr", "display_advanced_color_supported", "display_advanced_color_enabled",
    "game_window_width", "game_window_height", "game_window_fills_display", "display_capture_status", "sync_interval",
    "freesync_status", "freesync_source", "freesync_supported", "freesync_enabled", "vrr_min_hz", "vrr_max_hz",
    "vrr_range_source", "vrr_range_inside_ms", "vrr_range_below_ms", "vrr_range_above_ms", "vrr_range_observed_ms",
    "display_version", "display_seconds", "display_ok_seconds", "display_dominant_seconds", "display_mixed",
    "display_summary_limited", "vrr_active_status", "vrr_range_version", "sync_interval_mode", "sync_interval_off_seconds",
    "sync_interval_on_seconds", "sync_interval_unknown_seconds", "pm_observed_ms",
}
_DIAGNOSTIC_FIELDS = {
    "cpu", "cpu_cores", "cpu_threads", "ram_gb", "windows", "power_plan", "tools_installed", "tools_running",
    "tuning_status", "tuning_gpu", "tuning_factory", "tuning_auto_uv", "tuning_auto_oc", "tuning_auto_vram_oc",
    "tuning_preset", "tuning_voltage_mv", "tuning_default_voltage_mv", "tuning_max_frequency_mhz",
    "tuning_default_max_frequency_mhz", "tuning_min_frequency_mhz", "tuning_vram_max_mhz",
    "tuning_default_vram_max_mhz", "tuning_memory_timing", "tuning_power_limit_pct", "tuning_default_power_limit_pct",
    "tuning_device_id", "tuning_subsystem_id", "tuning_default_min_frequency_mhz", "tuning_zero_rpm", "tuning_fan_curve",
    "tuning_target_fan", "tuning_min_fan", "tuning_acoustic_limit", "tuning_power_limit_mw", "tuning_default_power_limit_mw",
    "tuning_mixed", "tuning_incomplete", "tuning_checks",
    "diagnostics_status", "sensors_status", "sensors_error", "nvml_status", "fan_1_name", "fan_2_name", "fan_3_name",
    "fan_4_name", "fan_5_name", "fan_6_name", "fan_7_name", "fan_8_name",
}
_SECOND_FIELDS = {
    "fps", "max_frametime_ms", "session_kind", "steam_appid", "session_start_unix", "rx_pps", "tx_pps", "max_rx_gap_ms",
    "max_tx_gap_ms", "stall", "lost_packets", "ping_attempt", "ping_ms", "ping_estimated", "fps_displayed", "pm_frames",
    "pm_dropped",
} | _SENSOR_FIELDS | _STUTTER_FIELDS | _DISPLAY_FIELDS
_MATCH_FIELDS = {
    "aligned_seconds", "aligned_fps_sum", "aligned_watts_sum", "frame_sd_ms",
    "server", "minutes", "session_kind", "steam_appid", "game_version", "steam_build", "fps_avg", "fps_1pct_low",
    "fps_01pct_low", "cpu_temp_max", "gpu_temp_max", "gpu_hotspot_max", "profile", "profile_source", "gpu_power_avg",
    "gpu_driver", "gpu", "fps_displayed_avg", "pm_frames", "pm_dropped", "dropped_pct", "end_unix", "collector_version",
    "stalls", "worst_stall_ms", "loss_events", "lost_packets", "rx_packets", "ping_attempts", "ping_samples", "ping_sum_ms",
    "ping_estimated", "network_health_samples", "network_healthy_samples", "network_health_version",
} | _STUTTER_FIELDS | _DISPLAY_FIELDS | _DIAGNOSTIC_FIELDS | {
    f"{name}_{suffix}" for name in _SENSOR_FIELDS for suffix in ("avg", "max")
}
_STABILITY_FIELDS = {
    "last_unix", "recovered", "covered", "events", "samples", "game", "gpu", "gpu_driver",
} | {name for name in _DIAGNOSTIC_FIELDS if name.startswith("tuning_")}
_BENCHMARK_FIELDS = {
    "attribution", "gpu_power_avg", "gpu_power_max", "gpu_temp_avg", "gpu_hotspot_max", "gpu_clock_avg", "gpu_load_avg",
    "score", "graphics_score", "cpu_score", "gpu", "benchmark_version", "run_id", "end_unix", "gpu_driver", "profile",
    "profile_source", "collector_version", "cpu_test_fps",
} | _DIAGNOSTIC_FIELDS
_FIELD_NAME = re.compile(r"[a-z][a-z0-9_]{0,63}")
_PM_FIELD = re.compile(r"pm_[a-z0-9_]{1,56}")
_GRAPHICS_TEST_FIELD = re.compile(r"graphics_test_[1-4]_fps")
_LP_STRING = re.compile(r'"(?:[^"\\]|\\["\\])*"')


class _IngestGate:
    """A small per-token token bucket plus a one-request concurrency slot."""
    RATE = 0.5  # one request every two seconds, matching the collector's fastest normal interval
    BURST = 12.0  # enough for the collector to drain its bounded offline queue in large batches

    def __init__(self) -> None:
        self._lock = threading.Lock()
        self._tokens: dict[str, list[float | bool]] = {}

    def begin(self, token_id: str, now: float | None = None) -> int:
        now = time.monotonic() if now is None else float(now)
        with self._lock:
            state = self._tokens.setdefault(token_id, [self.BURST, now, False, now])
            state[0] = min(self.BURST, float(state[0]) + max(0.0, now - float(state[1])) * self.RATE)
            state[1] = state[3] = now
            if bool(state[2]):
                return 2
            if float(state[0]) < 1.0:
                return max(1, math.ceil((1.0 - float(state[0])) / self.RATE))
            state[0] = float(state[0]) - 1.0
            state[2] = True
            if len(self._tokens) > 1024:
                stale = [item for item in self._tokens.items() if item[0] != token_id and not bool(item[1][2])]
                if stale:
                    del self._tokens[min(stale, key=lambda item: float(item[1][3]))[0]]
            return 0

    def end(self, token_id: str) -> None:
        with self._lock:
            if token_id in self._tokens:
                self._tokens[token_id][2] = False


INGEST_GATE = _IngestGate()


def _extract_bearer(header: str) -> str:
    h = (header or "").strip()
    for prefix in ("Token ", "Bearer "):
        if h.startswith(prefix):
            return h[len(prefix):].strip()
    return ""


def _esc_lp_tag(s: str) -> str:
    return s.replace("\\", "\\\\").replace(",", "\\,").replace("=", "\\=").replace(" ", "\\ ")


def _pin_pc(line: str, pc: str) -> str:
    """Split only at unescaped tag separators, leaving the field set untouched."""
    kept, start, escaped = [], 0, False
    for i, char in enumerate(line):
        if escaped:
            escaped = False
        elif char == "\\":
            escaped = True
        elif char in ", ":
            part = line[start:i]
            if not part.startswith("pc="):
                kept.append(part)
            if char == " ":
                return ",".join(kept) + ",pc=" + _esc_lp_tag(pc) + line[i:]
            start = i + 1
    raise BadRequest("Malformed line protocol")


def _lp_split(value: str, delimiter: str, *, quotes: bool) -> list[str]:
    out, start, escaped, quoted = [], 0, False, False
    for i, char in enumerate(value):
        if escaped:
            escaped = False
        elif char == "\\":
            escaped = True
        elif quotes and char == '"':
            quoted = not quoted
        elif char == delimiter and not quoted:
            out.append(value[start:i])
            start = i + 1
    if escaped or quoted:
        raise BadRequest("Malformed line protocol")
    out.append(value[start:])
    return out


def _lp_sections(line: str) -> tuple[str, str, str]:
    parts, start, escaped, quoted = [], 0, False, False
    for i, char in enumerate(line):
        if escaped:
            escaped = False
        elif char == "\\":
            escaped = True
        elif parts and char == '"':
            quoted = not quoted
        elif char == " " and not quoted and len(parts) < 2:
            if i == start:
                raise BadRequest("Malformed line protocol")
            parts.append(line[start:i])
            start = i + 1
    if escaped or quoted or len(parts) != 2 or start >= len(line):
        raise BadRequest("Malformed line protocol")
    return parts[0], parts[1], line[start:]


def _valid_tag_value(value: str, limit: int) -> bool:
    if not value or len(value.encode("utf-8")) > limit:
        return False
    escaped = False
    for char in value:
        if escaped:
            if char not in "\\,= ":
                return False
            escaped = False
        elif char == "\\":
            escaped = True
        elif char in ",= " or ord(char) < 32 or ord(char) == 127:
            return False
    return not escaped


def _valid_field_value(value: str) -> bool:
    if value.startswith('"'):
        return (len(value.encode("utf-8")) <= 4096
                and not any(ord(char) < 32 or ord(char) == 127 for char in value)
                and _LP_STRING.fullmatch(value) is not None)
    if len(value) > 96:
        return False
    if value in ("true", "false", "t", "f", "T", "F"):
        return True
    if re.fullmatch(r"(?:-?\d+i|\d+u)", value):
        return True
    if re.fullmatch(r"[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?", value) is None:
        return False
    try:
        return math.isfinite(float(value))
    except ValueError:
        return False


def _allowed_field(measurement: str, name: str) -> bool:
    if _FIELD_NAME.fullmatch(name) is None:
        return False
    if measurement == "playscope_stability":
        return name in _STABILITY_FIELDS
    if measurement == "hopwatch_second":
        return name in _SECOND_FIELDS or _PM_FIELD.fullmatch(name) is not None
    if measurement == "hopwatch_match":
        return name in _MATCH_FIELDS or (_PM_FIELD.fullmatch(name) is not None and name.endswith(("_avg", "_mode")))
    if measurement == "hopwatch_benchmark":
        return name in _BENCHMARK_FIELDS or _GRAPHICS_TEST_FIELD.fullmatch(name) is not None
    return measurement == "playscope_connection_check" and name == "value"


def _valid_scoped_value(measurement: str, name: str, value: str) -> bool:
    # A recovered window can exceed the generic string limit. Only permit the
    # bounded numeric sample format, never arbitrary longer text.
    if measurement == "playscope_stability" and name == "samples":
        return (len(value) <= 32770 and re.fullmatch(r'"[0-9.,|\-]*"', value) is not None
                and value.count("|") < 90 and all(row.count(",") == len(stability.SENSORS) for row in value.split("|")))
    if measurement == "playscope_stability" and name == "events":
        return len(value) <= 8194 and re.fullmatch(r'"[a-z0-9,|]*"', value) is not None and value.count("|") < 128
    return _valid_field_value(value)


def _validate_scoped_line(line: str, precision: str, now: int) -> tuple[str, set[str]]:
    head, field_set, timestamp = _lp_sections(line)
    head_parts = _lp_split(head, ",", quotes=False)
    measurement = head_parts[0]
    allowed_tags = INGEST_TAGS[measurement]
    tags: dict[str, str] = {}
    for part in head_parts[1:]:
        key, separator, value = part.partition("=")
        if not separator or key not in allowed_tags or key in tags or not _valid_tag_value(value, INGEST_TAG_LENGTHS[key]):
            raise BadRequest(f"Unsupported tag schema for {measurement}")
        tags[key] = value
    fields = _lp_split(field_set, ",", quotes=True)
    if not fields or len(fields) > MAX_SCOPED_FIELDS:
        raise BadRequest("Too many fields in ingest point")
    names = set()
    for part in fields:
        name, separator, value = part.partition("=")
        if not separator or name in names or not _allowed_field(measurement, name) or not _valid_scoped_value(measurement, name, value):
            raise BadRequest(f"Unsupported field schema for {measurement}")
        names.add(name)
    if precision != "s" or re.fullmatch(r"-?\d+", timestamp) is None:
        raise BadRequest("Scoped uploads require Unix-second timestamps")
    stamp = int(timestamp)
    if stamp < now - MAX_SCOPED_PAST_SECONDS or stamp > now + MAX_SCOPED_FUTURE_SECONDS:
        raise BadRequest("Ingest timestamp is outside the accepted window")
    identity = json.dumps([measurement, sorted(tags.items())], separators=(",", ":"), ensure_ascii=False).encode("utf-8")
    field_hashes = {hashlib.sha256(f"{measurement}\0{name}".encode("utf-8")).hexdigest() for name in names}
    return hashlib.sha256(identity).hexdigest(), field_hashes


def _validated_ingest(payload: bytes, locked_pc: str = "", *, scoped: bool = False,
                      precision: str = "s", now: int | None = None) -> tuple[bytes, int, set[str], set[str]]:
    """Returns normalized line protocol plus point, series, and field identities used for scoped quotas."""
    try:
        text = payload.decode("utf-8")
    except UnicodeDecodeError:
        raise BadRequest("Ingest body must be UTF-8") from None
    checked_at = int(time.time()) if now is None else int(now)
    out, series, field_keys = [], set(), set()
    for raw in text.splitlines():
        line = raw.strip()
        if not line:
            continue
        head = line.split(" ", 1)[0]
        measurement = head.split(",", 1)[0]
        if measurement not in ALLOWED_MEASUREMENTS:
            raise BadRequest(f"Unsupported measurement: {measurement}")
        line = _pin_pc(line, locked_pc) if locked_pc else line
        if scoped:
            if len(line.encode("utf-8")) > MAX_SCOPED_LINE_BYTES:
                raise BadRequest("Ingest line is too large")
            series_hash, line_fields = _validate_scoped_line(line, precision, checked_at)
            series.add(series_hash)
            field_keys.update(line_fields)
            if len(out) >= MAX_SCOPED_INGEST_POINTS:
                raise BadRequest("Too many points in ingest batch")
        out.append(line)
    if not out:
        raise BadRequest("Empty ingest payload")
    normalized = ("\n".join(out) + "\n").encode("utf-8")
    return normalized, len(out), series, field_keys


def _validate_and_scope_lines(payload: bytes, locked_pc: str = "") -> bytes:
    """Compatibility wrapper for trusted callers and focused line-scoping tests."""
    return _validated_ingest(payload, locked_pc)[0]


def authenticate_ingest(auth_header: str) -> dict | None:
    """Authenticates an ingest request via a revocable per-PC/friend token."""
    tok = _extract_bearer(auth_header)
    if not tok:
        return None
    return get_store().verify_token(tok)


def _csv_cell(value):
    """Keep text cells literal when a CSV is opened by formula-evaluating spreadsheet software."""
    if not isinstance(value, str) or not value:
        return value
    normalized = value.lstrip()
    leading_whitespace = value[:len(value) - len(normalized)]
    if any(char in leading_whitespace for char in "\t\r\n") or (normalized and normalized[0] in "=+-@"):
        return "'" + value
    return value


def export_csv(ms: list[dict]) -> bytes:
    cols = ["id", "pc", "game", "session_kind", "start", "end", "minutes", "region", "server", "gpu_driver",
            "profile", "version", "fps_avg", "fps_1pct_low", "fps_01pct_low", "pm_pc_latency_ms_avg",
            "gpu_hotspot_max", "cpu_temp_max", "spikes", "lost_packets", "connection", "tags", "note"]
    buf = io.StringIO()
    w = csv.DictWriter(buf, fieldnames=cols, extrasaction="ignore")
    w.writeheader()
    for m in ms:
        row = {c: m.get(c, "") for c in cols}
        if isinstance(row.get("tags"), list):
            row["tags"] = "; ".join(row["tags"])
        w.writerow({key: _csv_cell(value) for key, value in row.items()})
    return buf.getvalue().encode("utf-8")


def is_stranger(address: str) -> bool:
    """Whether a visitor comes straight from the internet. There is no login, so they are turned away. Home networks,
    VPNs and a reverse proxy on the same network have private addresses. Only a safety net: Docker Desktop and Docker's
    IPv6 proxy replace the visitor's address with a private one."""
    return not ALLOW_PUBLIC and ipaddress.ip_address(address.partition("%")[0]).is_global


class BadRequest(ValueError):
    """A query value the dashboard can't use, answered with 400."""


def number(p, name: str, default: str, low: float, high: float, kind=int):
    try:
        return max(low, min(high, kind(p.get(name, [default])[0])))
    except (TypeError, ValueError):
        raise BadRequest(f"{name} must be a number") from None


class ThreadingHTTPServer(_ThreadingHTTPServer):
    # Leave room for a browser's concurrent cold-cache asset requests.
    request_queue_size = 64


class Handler(BaseHTTPRequestHandler):
    def version_string(self):  # no Python version in the Server header
        return "PlayScope"

    def log_message(self, *a):  # quiet; errors are printed below
        pass

    def send(self, code, body: bytes, ctype: str, cache: str = "no-store", static: Path | None = None, etag: str = "", extra_headers: dict[str, str] | None = None):
        if etag and etag in [t.strip() for t in self.headers.get("If-None-Match", "").split(",")]:
            self.send_response(304)
            self.send_header("ETag", etag)
            self.send_header("Cache-Control", cache)
            self.end_headers()
            return
        # Recordings and the chart library shrink to a tenth, which matters most over Wi-Fi.
        packed = len(body) > 1400 and ctype.startswith(COMPRESSIBLE) and "gzip" in self.headers.get("Accept-Encoding", "")
        if packed:
            body = gzipped_file(static, body) if static else gzip.compress(body, 4, mtime=0)
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        if packed:
            self.send_header("Content-Encoding", "gzip")
        if ctype.startswith(COMPRESSIBLE):
            self.send_header("Vary", "Accept-Encoding")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", cache)
        if etag:
            self.send_header("ETag", etag)
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("Referrer-Policy", "same-origin")
        if ctype.startswith("text/html"):
            self.send_header("Content-Security-Policy", CSP)
            self.send_header("X-Frame-Options", "DENY")
        for hk, hv in (extra_headers or {}).items():
            self.send_header(hk, hv)
        self.end_headers()
        self.wfile.write(body)

    def json(self, obj, code=200, extra_headers: dict[str, str] | None = None):
        self.send(code, json.dumps(obj, default=str).encode(), "application/json", extra_headers=extra_headers)

    def _require_auth(self, api: bool = True) -> bool:
        if AUTH.is_authenticated(self.headers.get("Cookie", "")):
            return True
        if api:
            self.json({"error": "Authentication required"}, 401)
        else:
            self.send_response(302)
            self.send_header("Location", "/login")
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
        return False

    def _require_recording_auth(self, p) -> bool:
        """Allows a dashboard session or an upload credential scoped to the requesting PC."""
        if AUTH.enabled and AUTH.is_authenticated(self.headers.get("Cookie", "")):
            return True
        pc = p.get("pc", [""])[0]
        if not pc or len(pc) > 64 or any(ord(c) < 32 or ord(c) == 127 for c in pc):
            self.json({"error": "Not a valid PC name"}, 400)
            return False
        ident = authenticate_ingest(self.headers.get("Authorization", ""))
        if not ident:
            self.json({"error": "Invalid or revoked upload token."}, 401)
            return False
        if ident.get("pc") and ident["pc"] != pc:
            self.json({"error": "Upload token is not authorized for this PC."}, 403)
            return False
        return True

    def _handle_ingest(self):
        """Proxies InfluxDB line protocol from gaming PCs after verifying a revocable per-PC token."""
        if not WRITE_TOKEN:
            return self.json({"error": "Ingestion is not configured on this server."}, 503)
        ident = authenticate_ingest(self.headers.get("Authorization", ""))
        if not ident:
            return self.json({"error": "Invalid or revoked upload token."}, 401)
        try:
            length = int(self.headers.get("Content-Length", "0"))
        except ValueError:
            return self.json({"error": "Invalid Content-Length"}, 400)
        scoped = True  # Only revocable upload tokens reach this endpoint.
        size_limit = MAX_SCOPED_INGEST_BYTES if scoped else MAX_INGEST_BYTES
        if length <= 0 or length > size_limit:
            return self.json({"error": "Payload empty or too large"}, 400 if length <= 0 else 413)
        p = parse_qs(urlparse(self.path).query)
        precision = p.get("precision", ["s"])[0]
        if precision not in ("s", "ms", "us", "ns"):
            if scoped:
                return self.json({"error": "Unsupported timestamp precision"}, 400)
            precision = "s"
        token_id = str(ident.get("id", "")) if scoped else ""
        if scoped:
            retry_after = INGEST_GATE.begin(token_id)
            if retry_after:
                return self.json({"error": "Upload rate limit exceeded"}, 429,
                                 extra_headers={"Retry-After": str(retry_after)})
        reserved = persisted = False
        payload_size = points = 0
        try:
            raw = self.rfile.read(length)
            try:
                payload, points, series, field_keys = _validated_ingest(
                    raw, locked_pc=ident.get("pc", ""), scoped=scoped, precision=precision
                )
                payload_size = len(payload)
            except BadRequest as e:
                return self.json({"error": str(e)}, 400)
            if scoped:
                reservation = get_store().reserve_ingest(
                    token_id, payload_size, points, series, field_keys,
                    max_bytes=MAX_SCOPED_DAILY_BYTES, max_points=MAX_SCOPED_DAILY_POINTS,
                    max_series=MAX_SCOPED_DAILY_SERIES, max_fields=MAX_SCOPED_DAILY_FIELDS,
                )
                if reservation is None:
                    return self.json({"error": "Upload quota is temporarily unavailable"}, 503)
                if not reservation["allowed"]:
                    return self.json({"error": "Daily upload quota exceeded"}, 429,
                                     extra_headers={"Retry-After": str(reservation["retry_after"])})
                reserved = True
            try:
                status = influx.write_lines(INFLUX, ORG, BUCKET, WRITE_TOKEN, payload, precision=precision)
            except urllib.error.HTTPError as e:
                return self.json({"error": f"InfluxDB rejected batch ({e.code})"}, e.code if e.code in (400, 413, 422, 429) else 502)
            except urllib.error.URLError as e:
                print("ingest error:", e, flush=True)
                return self.json({"error": "Could not reach InfluxDB"}, 502)
            persisted = True
            invalidate_caches(live_updated=True)
            self.send(204 if status == 204 else 200, b"", "text/plain")
        finally:
            if scoped:
                if reserved and not persisted:
                    get_store().release_ingest(token_id, payload_size, points)
                INGEST_GATE.end(token_id)

    def _stream_live(self, pc: str, minutes: int, since: int):
        """Server-Sent Events stream for a PC's live telemetry."""
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Cache-Control", "no-cache")
        self.send_header("Connection", "keep-alive")
        self.send_header("X-Accel-Buffering", "no")
        self.end_headers()
        last_t = since
        last_seq = _LIVE_SEQ
        try:
            for _ in range(180):  # ~6 minutes max per connection; EventSource reconnects seamlessly
                live_interest(pc, renew=True)
                data = live_series(pc, minutes, last_t)
                ts = data.get("series", {}).get("t") or []
                if ts:
                    last_t = ts[-1]
                    msg = f"event: series\ndata: {json.dumps(data, default=str)}\n\n".encode("utf-8")
                else:
                    msg = b": keepalive\n\n"
                self.wfile.write(msg)
                self.wfile.flush()
                with LIVE_COND:
                    if _LIVE_SEQ == last_seq:
                        LIVE_COND.wait(timeout=2.0)
                    last_seq = _LIVE_SEQ
        except (BrokenPipeError, ConnectionResetError, OSError):
            return

    def do_DELETE(self):
        if is_stranger(self.client_address[0]):
            return self.json({"error": "This dashboard only answers its own network."}, 403)
        if not self._require_auth(api=True):
            return
        path = urlparse(self.path).path
        if path.startswith("/api/tokens/"):
            tid = unquote(path.removeprefix("/api/tokens/")).strip()
            if not tid or not get_store().revoke_token(tid):
                return self.json({"error": "Token not found"}, 404)
            return self.json({"revoked": True, "id": tid})
        if path.startswith("/api/match/"):
            mid = unquote(path.removeprefix("/api/match/")).strip()
            try:
                code, payload = delete_match(mid)
            except urllib.error.URLError as e:
                return self.json({"error": influx_error(e)}, 502)
            return self.json(payload, code)
        return self.json({"error": "The dashboard is read-only."}, 405)

    def do_POST(self):
        """Dashboard settings, proxied ingest, auth, tokens, and match metadata."""
        path = urlparse(self.path).path
        # Proxied ingest uses its own token auth so remote friends can upload even when LAN-only.
        if path == "/api/ingest":
            return self._handle_ingest()
        if is_stranger(self.client_address[0]):
            return self.json({"error": "This dashboard only answers its own network."}, 403)
        is_meta = path.startswith("/api/match/") and path.endswith("/meta")
        allowed = ("/api/tuning", "/api/updates", "/api/artwork", "/api/live/watch", "/api/finals", "/api/auth/login", "/api/auth/logout", "/api/tokens")
        if path not in allowed and not is_meta:
            return self.json({"error": "The dashboard is read-only."}, 405)
        if path not in ("/api/auth/login", "/api/auth/logout") and not self._require_auth(api=True):
            return
        # Other websites can't send this type without asking first, and they are never told yes.
        if self.headers.get("Content-Type", "").partition(";")[0].strip() != "application/json":
            return self.json({"error": "Send JSON"}, 415)
        try:
            length = int(self.headers.get("Content-Length", "0"))
            wanted = json.loads(self.rfile.read(length)) if 0 < length <= 4096 else None
        except ValueError:
            wanted = None
        if not isinstance(wanted, dict):
            return self.json({"error": "Not a valid request"}, 400)
        if path == "/api/auth/login":
            if not AUTH.enabled:
                return self.json({"enabled": False, "authenticated": True})
            if not AUTH.check_password(wanted.get("password", "")):
                return self.json({"error": "Incorrect password"}, 401)
            tok = AUTH.issue_token()
            secure = self.headers.get("X-Forwarded-Proto", "").lower() == "https"
            return self.json({"enabled": True, "authenticated": True}, extra_headers={"Set-Cookie": AUTH.cookie_header(tok, secure=secure)})
        if path == "/api/auth/logout":
            secure = self.headers.get("X-Forwarded-Proto", "").lower() == "https"
            return self.json({"enabled": AUTH.enabled, "authenticated": not AUTH.enabled}, extra_headers={"Set-Cookie": AUTH.clear_cookie_header(secure=secure)})
        if path == "/api/tuning":
            try:
                params = {k: tuning.clean(wanted.get(k)) for k in ("pc", "gpu", "selected", "workload")}
                if not params["pc"] or not params["gpu"]:
                    raise ValueError("Choose a PC and GPU")
                tuning.change(get_store(), tuning_report(params), wanted)
                return self.json({"saved": True})
            except ValueError as e:
                return self.json({"error": str(e)}, 400)
            except urllib.error.URLError as e:
                return self.json({"error": influx_error(e)}, 503)
        if path == "/api/tokens":
            try:
                created = get_store().create_token(wanted.get("label", ""), wanted.get("pc", ""))
            except ValueError as e:
                return self.json({"error": str(e)}, 400)
            return self.json(created, 201)
        if is_meta:
            mid = unquote(path[len("/api/match/"):-len("/meta")])
            if not known_match_id(mid):
                return self.json({"error": "Match not found"}, 404)
            meta = get_store().set_meta(
                mid,
                note=wanted["note"] if "note" in wanted else None,
                tags=wanted["tags"] if "tags" in wanted else None,
                hidden=wanted["hidden"] if "hidden" in wanted else None,
            )
            invalidate_caches(live_updated=False)
            return self.json({"id": mid, **meta})
        if path == "/api/live/watch":
            pc = wanted.get("pc")
            if not isinstance(pc, str) or len(pc) > 64 or any(ord(c) < 32 or ord(c) == 127 for c in pc):
                return self.json({"error": "Not a valid PC name"}, 400)
            if not live_interest(pc, renew=True):
                return self.json({"error": "Too many live viewers"}, 503)
            return self.json({"watching": True, "expires_in_s": WATCH_TTL})
        if path == "/api/finals":
            try:
                if wanted.get("forget") is True:
                    return self.json(FINALS.disconnect())
                return self.json(FINALS.connect(wanted.get("key")))
            except finals.FinalsError as e:
                return self.json({"error": str(e)}, 400)
            except OSError as e:
                print("finals.id setting:", e, flush=True)
                return self.json({"error": "The key couldn’t be saved. Check that the dashboard can write to its data folder."}, 500)
        if path == "/api/artwork":
            if not isinstance(wanted.get("on"), bool):
                return self.json({"error": "Not a valid request"}, 400)
            if not ARTWORK_ALLOWED:
                return self.json({"error": "Game artwork is turned off on the server with GAME_ARTWORK=false."}, 409)
            try:
                change_artwork(wanted["on"])
            except OSError as e:
                print("artwork setting:", e, flush=True)
                return self.json({"error": "The setting couldn't be saved. Check that the dashboard can write to its data folder."}, 500)
            return self.json(artwork_info())
        if not updater_info()["available"]:
            return self.json({"error": "The updater isn't running."}, 409)
        try:
            change_updates(wanted)
        except OSError as e:
            print("update settings:", e, flush=True)
            return self.json({"error": "The setting couldn't be saved. Check that the dashboard can write to its data folder."}, 500)
        self.json(updater_info())

    def do_GET(self):
        if is_stranger(self.client_address[0]):
            return self.send(403, b"This PlayScope dashboard only answers its own network. See ALLOW_PUBLIC in its settings.\n", "text/plain")
        u = urlparse(self.path)
        p = parse_qs(u.query)
        try:
            if u.path == "/login":
                if not AUTH.enabled or AUTH.is_authenticated(self.headers.get("Cookie", "")):
                    self.send_response(302)
                    self.send_header("Location", "/")
                    self.end_headers()
                    return
                return self.send(200, auth_mod.LOGIN_HTML, "text/html; charset=utf-8")
            if u.path == "/api/auth/status":
                return self.json({"enabled": AUTH.enabled, "authenticated": AUTH.is_authenticated(self.headers.get("Cookie", ""))})
            # Static assets needed by the login page and agent heartbeats bypass dashboard cookie auth.
            public_get = u.path in ("/api/agent", "/app.css", "/appearance.js", "/icon.svg", "/manifest.webmanifest")
            if u.path == "/api/recording-details":
                if not self._require_recording_auth(p):
                    return
            elif not public_get and not self._require_auth(api=u.path.startswith("/api/")):
                return
            if u.path.startswith("/artwork/finals/"):
                found = ARENAS.read(u.path.removeprefix("/artwork/finals/"))
                return self.send(200, found[0] if found else artwork.PLACEHOLDER, found[1] if found else "image/svg+xml",
                                 "private, max-age=86400" if found else "private, max-age=5")
            if u.path.startswith(("/artwork/steam/", "/artwork/steam-icons/")):
                icons = u.path.startswith("/artwork/steam-icons/")
                cache = ICONS if icons else ARTWORK
                prefix = "/artwork/steam-icons/" if icons else "/artwork/steam/"
                value = u.path.removeprefix(prefix)
                app = artwork.app_id(value[:-4]) if value.endswith(".jpg") else None
                if app is None or not cache.enabled:
                    return self.send(404, b"Artwork not available", "text/plain")
                data = cache.read(app)
                return self.send(200, data or artwork.PLACEHOLDER, "image/jpeg" if data else "image/svg+xml", "private, max-age=86400" if data else "private, max-age=5")
            elif u.path == "/api/network":
                minimum = number(p, "minimum", "3", 3, 100)
                spikes = number(p, "spikes", str(ROUGH_SPIKES), 1.0, 1000000.0, float)
                loss = number(p, "loss", "60", 1.0, 1000000.0, float)
                ms, choices = selection({**p, "kind": ["match"]})
                choices["locations"] = sorted({m.get("region") or "Unknown" for m in ms if regions.server_ip(m.get("server"))})
                region = p.get("region", [""])[0]
                # Keep comparable peers from other regions when evaluating server advice.
                servers = server_networks(ms, minimum, spikes, loss)
                if region:
                    servers = [s for s in servers if (s["region"] or "Unknown") == region]
                    ms = [m for m in ms if (m.get("region") or "Unknown") == region]
                self.json({**choices, "regions": region_networks(ms), "servers": servers,
                           "ping_tiers": ping_tiers(ms),
                           "history": [{**network_metrics([m]), "id": m["id"], "start": m["start"], "game": m["game"],
                                        "server": str(regions.server_ip(m.get("server")) or ""), "region": m.get("region"), "spikes": m.get("spikes")}
                                       for m in sorted(ms, key=lambda r: r["start"])],
                           "region_data": regions.status(), "rules": {"minimum": minimum, "spikes": spikes, "loss": loss}})
            elif u.path == "/api/search":
                self.json([{**{k: m[k] for k in ("id", "start", "game", "pc")}, "region": m.get("region"),
                            "ip": str(regions.server_ip(m.get("server")) or "") if not recordings.is_play(m) else None}
                           for m in reversed(recorded(None)) if not m.get("hidden")])
            elif u.path == "/api/health":
                self.json(health_info())
            elif u.path == "/api/pcs":
                self.json({"pcs": pcs(), "connected": connected_pcs()})
            elif u.path == "/api/tokens":
                self.json({"tokens": get_store().list_tokens()})
            elif u.path == "/api/version":
                self.json(version_info())
            elif u.path == "/api/agent":
                pc = p.get("pc", [""])[0]
                if not pc or len(pc) > 64 or any(ord(c) < 32 or ord(c) == 127 for c in pc):
                    return self.json({"error": "Not a valid PC name"}, 400)
                remember_agent(pc_name(pc), p)
                self.json(agent_info(pc, p.get("server", [""])[0]))
            elif u.path == "/api/updates":
                self.json({**version_info(), **updater_info()})
            elif u.path == "/api/artwork":
                self.json(artwork_info())
            elif u.path == "/api/finals/settings":
                self.json(FINALS.info())
            elif u.path == "/api/finals":
                self.json(finals_rounds(p))
            elif u.path == "/api/recording-details":
                self.json(recording_details(p))
            elif u.path == "/api/connect":
                self.json(connect_info())
            elif u.path in ("/api/overview", "/api/sessions"):
                history = matches(days_param(p))
                ms, choices = selection(p, history)
                every = sessions_of(history, {m["id"] for m in ms})
                offset, limit = 0, 30
                if u.path == "/api/overview":
                    choices.update(summary=summary(ms), insights=insights_mod.generate(ms), latest=latest_recording(ms),
                                   activity=pick_fields(ms, "game,start,minutes,fps_avg,fps_1pct_low,pc"))
                else:
                    offset = number(p, "offset", "0", 0, 1000000)
                    limit = number(p, "limit", "20", 1, 100)
                self.json({**choices, "sessions": every[offset:offset + limit], "session_total": len(every)})
            elif u.path == "/api/export":
                fmt = p.get("format", ["csv"])[0].lower()
                ms, _ = selection(p)
                ms = sorted(ms, key=lambda m: -m["start"])
                if fmt == "json":
                    self.send(200, json.dumps(ms, default=str, indent=2).encode("utf-8"), "application/json",
                              extra_headers={"Content-Disposition": 'attachment; filename="playscope-matches.json"'})
                else:
                    self.send(200, export_csv(ms), "text/csv; charset=utf-8",
                              extra_headers={"Content-Disposition": 'attachment; filename="playscope-matches.csv"'})
            elif u.path == "/api/matches":
                # Before/after uses summary fields only. Avoid loading per-second quality data for all time.
                history = recorded(days_param(p)) if p.get("summary") == ["1"] else None
                ms, choices = selection(p, history)
                ms = sorted(ms, key=lambda m: -m["start"])
                if "limit" in p:
                    ms = ms[:number(p, "limit", "1", 1, 100000)]
                fields_param = p.get("fields", [""])[0]
                want_arena = not fields_param or "arena" in fields_param.split(",")
                if want_arena and FINALS.info().get("on"):
                    finals_ms = [m for m in ms if finals.is_finals(m)]
                    if finals_ms:
                        paired = {}
                        for row in finals.pair(finals_ms, FINALS.matches()):
                            if row.get("round"):
                                r, fm = row["round"], row["match"]
                                paired[row["recording"]["id"]] = (r["map"], r["mode"] or fm["mode"])
                        if paired:
                            ms = [{**m, "arena": paired[m["id"]][0], "mode": paired[m["id"]][1]} if m.get("id") in paired else m for m in ms]
                if fields_param:
                    if "display_config" in fields_param.split(","):
                        ms = [dict(m, display_config=display.config(m)) for m in ms]
                    ms = pick_fields(ms, fields_param)
                self.json({**choices, "matches": ms})
            elif u.path.startswith("/api/session/"):
                s = session_detail(matches(None), unquote(u.path.rsplit("/", 1)[1]), p)
                self.json(s if s else {"error": "Session not found"}, 200 if s else 404)
            elif u.path.startswith("/api/match/"):
                d = match_detail(unquote(u.path.rsplit("/", 1)[1]))
                self.json(d if d else {"error": "Match not found"}, 200 if d else 404)
            elif u.path == "/api/tuning":
                self.json(tuning_report({k: v[0] for k, v in p.items()}))
            elif u.path == "/api/benchmarks":
                self.json(benchmarks(p))
            elif u.path == "/api/games":
                ms, choices = selection(p)
                self.json({**choices, "games": grouped(ms, "game")})
            elif u.path == "/api/compare":
                by = p.get("by", ["driver"])[0]
                if by not in COMPARE:
                    return self.json({"error": "Compare by driver, profile, pc or version"}, 400)
                ms, _ = selection({**p, "pc": [""]} if by == "pc" else p)
                self.json(comparison_data(ms, by, p))
            elif u.path == "/api/live":
                self.json({**live(), "connected": connected_pcs()})
            elif u.path == "/api/live/series":
                minutes = number(p, "minutes", "10", 1, 30)
                self.json(live_series(p.get("pc", [DEFAULT_PC])[0], minutes, number(p, "since", "0", 0, 10**12)))
            elif u.path == "/api/live/stream":
                minutes = number(p, "minutes", "10", 1, 30)
                self._stream_live(p.get("pc", [DEFAULT_PC])[0], minutes, number(p, "since", "0", 0, 10**12))
                return
            elif u.path.startswith("/api/"):
                self.json({"error": "unknown endpoint"}, 404)
            else:
                f = (STATIC / u.path.lstrip("/")).resolve() if u.path != "/" else STATIC / "index.html"
                if not f.is_relative_to(STATIC.resolve()) or not f.is_file():
                    f = STATIC / "index.html"  # client-side routes
                body, tag = f.read_bytes(), file_hash(f)
                if f.name == "index.html":
                    body = versioned_page(body)
                    tag = hashlib.sha256(body).hexdigest()[:16]
                # A link with the file's current hash never changes, so browsers keep it. Anything else is checked each time.
                cache = "public, max-age=31536000, immutable" if p.get("v", [""])[0] == tag else "no-cache"
                self.send(200, body, TYPES.get(f.suffix, "application/octet-stream"), cache, static=f if f.name != "index.html" else None, etag=f'W/"{tag}"')
        except urllib.error.URLError as e:
            print("influx error:", e, flush=True)
            self.json({"error": influx_error(e)}, 502)
        except BadRequest as e:
            self.json({"error": str(e)}, 400)
        except Exception as e:  # keep serving; the details go to the log
            print("error:", repr(e), flush=True)
            self.json({"error": "Something went wrong on the dashboard server. Its log has the details."}, 500)


if __name__ == "__main__":
    load_persisted_quality()
    regions.start_updates()
    load_artwork_setting()
    FINALS.start()
    threading.Thread(target=warm_up, daemon=True).start()
    if UPDATE_CHECK and version_key(VERSION):
        threading.Thread(target=check_for_updates, daemon=True).start()
    print(f"PlayScope web on :{PORT} -> {INFLUX} ({ORG}/{BUCKET})", flush=True)
    ThreadingHTTPServer(("0.0.0.0", PORT), Handler).serve_forever()
