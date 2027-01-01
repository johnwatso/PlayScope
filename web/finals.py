"""THE FINALS arenas and game modes from finals.id, paired with recordings by time.

Only this server contacts finals.id and THE FINALS Wiki, and only once someone has saved a finals.id key on the Settings
page. Browsers use this dashboard's own URLs. The key is kept in the data folder, readable by this server only, and is
never sent back to a browser. Python stdlib only.
"""
from __future__ import annotations

import bisect
import json
import os
import queue
import re
import threading
import time
import urllib.error
import urllib.request
from datetime import datetime
from pathlib import Path
from urllib.parse import quote, urlencode, urlsplit

API = "https://api.finals.id/v1"
WIKI = "https://www.thefinals.wiki/w/api.php"
GAME = "The Finals"
STEAM_APP = 2073850
KEY = re.compile(r"ftk_[A-Za-z0-9_-]{8,200}")
SYNC_EVERY = 900          # seconds between automatic checks for new matches
SYNC_ON_VISIT = 120       # opening the page checks again once the last check is this old
RECENT = 6 * 3600         # each check reads back this far, so matches still being played are updated
MAX_PAGES = 40            # of 100 matches, per season and check
MIN_OVERLAP = 0.8         # share of the shorter of recording and round that must overlap
MAX_BODY = 8 * 1024 * 1024
MAX_IMAGE = 2 * 1024 * 1024
IMAGE_TYPES = {"image/webp": (b"RIFF", ".webp"), "image/png": (b"\x89PNG", ".png"), "image/jpeg": (b"\xff\xd8\xff", ".jpg")}
ROUND_MODES = {"QuickCash": "Quick Cash", "Ranked": "Ranked", "PointBreak": "Point Break", "BankIt": "Bank It",
               "PowerShift": "Power Shift", "WorldTour": "World Tour", "TeamDeathmatch": "Team Deathmatch"}


class FinalsError(Exception):
    """Something to show on the Settings page."""


class NoRedirects(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args, **kwargs):  # the key must never follow a redirect to another host
        return None


def is_finals(m: dict) -> bool:
    return m.get("steam_appid") == STEAM_APP or m.get("game") == GAME


def slug(name: str) -> str:
    """"SYS$HORIZON" -> "sys-horizon": the arena's name in image URLs."""
    return re.sub(r"[^a-z0-9]+", "-", name.lower()).strip("-")[:60]


def text(value, limit=80) -> str | None:
    if not isinstance(value, str):
        return None
    value = "".join(c for c in value if c.isprintable()).strip()
    return value[:limit] or None


def unix(value) -> int | None:
    try:
        return int(datetime.fromisoformat(value.replace("Z", "+00:00")).timestamp())
    except (AttributeError, ValueError):
        return None


def _opt_int(value, minimum: int = 0) -> int | None:
    return int(value) if isinstance(value, (int, float)) and not isinstance(value, bool) and value >= minimum else None


def slim(m: dict) -> dict | None:
    """The parts of a finals.id match the dashboard shows: arena, mode, and the player's own result (no other players)."""
    start, end, mid = unix(m.get("startedAt")), unix(m.get("endedAt")), text(m.get("matchId"), 40)
    if not mid or not start:
        return None
    rounds = []
    for r in m.get("rounds") if isinstance(m.get("rounds"), list) else []:
        if not isinstance(r, dict):
            continue
        rs, re_ = unix(r.get("startedAt")), unix(r.get("endedAt"))
        if not rs or not re_ or re_ <= rs:
            continue
        twists = [text(t.get("name")) for t in r.get("twists") or [] if isinstance(t, dict)]
        r_placed = _opt_int(r.get("placedAt"), 1)
        rounds.append({"id": text(r.get("roundId"), 40), "map": text(r.get("map")), "mode": text(r.get("gameMode"), 40),
                       "start": rs, "end": re_, "twists": [t for t in twists if t][:4],
                       **({"placed": r_placed} if r_placed is not None else {})})
    rounds.sort(key=lambda r: r["start"])
    server = m.get("server") if isinstance(m.get("server"), dict) else {}
    placed, kills, deaths = _opt_int(m.get("placedAt"), 1), _opt_int(m.get("kills"), 0), _opt_int(m.get("deaths"), 0)
    return {"id": mid, "kind": text(m.get("mode"), 20), "mode": text(m.get("gameMode"), 40) or (rounds[0]["mode"] if rounds else None),
            "start": start, "end": end, "rounds": rounds,
            "server": {k: text(server.get(k)) for k in ("city", "region", "datacenter") if text(server.get(k))},
            **({"placed": placed} if placed is not None else {}),
            **({"kills": kills} if kills is not None else {}),
            **({"deaths": deaths} if deaths is not None else {})}


def season_name(season: str | None) -> str | None:
    """"s12" -> "Season 12", as finals.id names the season a match was read from."""
    number = re.fullmatch(r"s(\d+)", season or "")
    return f"Season {int(number[1])}" if number else text(season, 20)


def with_season(found: list[dict], season: str | None) -> list[dict]:
    for m in found:
        m["season"] = season_name(season)
    return found


def recording_details(matches: list[dict], start: int, end: int) -> dict | None:
    """The arena, mode and season of the round a recording made from `start` to `end` covers, for the Windows app's
    Recording Manager to name it by. None unless one round clearly matches, as on the page."""
    row = pair([{"start": start, "end": max(end, start + 1)}], matches)[0]
    r, m = row.get("round"), row.get("match")
    if not r or not r["map"]:
        return None
    mode = r["mode"] or m["mode"]
    kind = "Ranked" if (m.get("kind") or "").lower() == "ranked" else None
    return {"map": r["map"], "mode": kind or ROUND_MODES.get(mode or "", mode), "season": m.get("season")}


def pair(recordings: list[dict], matches: list[dict]) -> list[dict]:
    """Each recording with the finals.id round it covers. The Windows app starts a new recording for each game server,
    which is one round. A recording is labelled only when one round covers most of it, or it covers most of the round."""
    rounds = sorted(((r, m) for m in matches for r in m["rounds"]), key=lambda x: x[0]["start"])
    starts = [r["start"] for r, _ in rounds]
    out = []
    for rec in recordings:
        lo = bisect.bisect_left(starts, rec["start"] - 4 * 3600)
        hi = bisect.bisect_left(starts, rec["end"])
        best, share, qualified = None, 0.0, 0
        for r, m in rounds[lo:hi]:
            overlap = min(rec["end"], r["end"]) - max(rec["start"], r["start"])
            if overlap > 0:
                s = overlap / max(1, min(rec["end"] - rec["start"], r["end"] - r["start"]))
                if s >= MIN_OVERLAP:
                    qualified += 1
                if s > share:
                    best, share = (r, m), s
        row = {"recording": rec}
        if qualified > 1:
            row["unclear"] = "More than one finals.id round overlaps this recording"
        elif best and share >= MIN_OVERLAP:
            r, m = best
            row.update(round=r, match=m, number=m["rounds"].index(r) + 1, overlap=round(min(share, 1), 2))
        else:
            row["unclear"] = "Only partly overlaps a finals.id round" if best else "No finals.id round at this time"
        out.append(row)
    return out


class ArenaArt:
    """Arena pictures from THE FINALS Wiki, kept in the data folder like Steam icons."""

    FRESH, RETRY = 30 * 86400, 86400

    def __init__(self, folder, enabled=lambda: True, opener=None):
        self.folder, self.enabled = Path(folder), enabled
        self.opener = opener or urllib.request.build_opener(NoRedirects)
        self._names: dict[str, str] = {}
        self._retry: dict[str, float] = {}
        self._pending: set[str] = set()
        self._queue: queue.Queue = queue.Queue(maxsize=64)
        self._lock = threading.Lock()
        self._thread = None

    def _file(self, key):
        for ctype, (_, ext) in IMAGE_TYPES.items():
            path = self.folder / f"{key}{ext}"
            if path.is_file():
                return path, ctype
        return None, None

    def url(self, name: str | None) -> str | None:
        key = slug(name or "")
        if not key or not self.enabled():
            return None
        with self._lock:
            if key not in self._names and len(self._names) >= 256:
                return None
            self._names[key] = name
            path, _ = self._file(key)
            fresh = path is not None and time.time() - path.stat().st_mtime < self.FRESH
            if not fresh and key not in self._pending and time.time() >= self._retry.get(key, 0):
                try:
                    self._queue.put_nowait(key)
                    self._pending.add(key)
                except queue.Full:
                    pass
            if self._thread is None and not self._queue.empty():
                self._thread = threading.Thread(target=self._work, daemon=True, name="arena-artwork")
                self._thread.start()
        return f"/artwork/finals/{key}"

    def read(self, key: str) -> tuple[bytes, str] | None:
        if not re.fullmatch(r"[a-z0-9-]{1,60}", key) or not self.enabled():
            return None
        path, ctype = self._file(key)
        try:
            data = path.read_bytes() if path else b""
        except OSError:
            return None
        return (data, ctype) if data and len(data) <= MAX_IMAGE and data.startswith(IMAGE_TYPES[ctype][0]) else None

    def download(self, name: str) -> tuple[bytes, str]:
        """The wiki's lead picture for the arena’s page, 800 pixels wide."""
        query = urlencode({"action": "query", "format": "json", "prop": "pageimages", "piprop": "thumbnail", "pithumbsize": 800,
                           "redirects": 1, "titles": name})
        req = urllib.request.Request(f"{WIKI}?{query}", headers={"User-Agent": "PlayScope", "Accept": "application/json"})
        with self.opener.open(req, timeout=10) as r:
            pages = json.loads(r.read(256 * 1024))["query"]["pages"]
        source = next((p["thumbnail"]["source"] for p in pages.values() if isinstance(p, dict) and "thumbnail" in p), "")
        url = urlsplit(source)
        if url.scheme != "https" or url.netloc != "www.thefinals.wiki" or not url.path.startswith("/w/images/") or ".." in url.path:
            raise ValueError("No arena picture on the wiki")
        req = urllib.request.Request(source, headers={"User-Agent": "PlayScope", "Accept": ", ".join(IMAGE_TYPES)})
        with self.opener.open(req, timeout=10) as r:
            ctype = r.headers.get_content_type()
            data = r.read(MAX_IMAGE + 1)
        if ctype not in IMAGE_TYPES or len(data) > MAX_IMAGE or not data.startswith(IMAGE_TYPES[ctype][0]):
            raise ValueError("Not a picture")
        return data, ctype

    def _work(self):
        while True:
            key = self._queue.get()
            wait = self.RETRY
            try:
                data, ctype = self.download(self._names[key])
                self.folder.mkdir(parents=True, exist_ok=True)
                temp = self.folder / f"{key}.tmp"
                temp.write_bytes(data)
                for other, (_, ext) in IMAGE_TYPES.items():
                    if other != ctype:
                        (self.folder / f"{key}{ext}").unlink(missing_ok=True)
                temp.replace(self.folder / f"{key}{IMAGE_TYPES[ctype][1]}")
            except Exception as e:  # offline, or a new arena the wiki has no picture for yet
                if isinstance(e, urllib.error.HTTPError) and e.code in (429, 500, 502, 503, 504) or isinstance(e, (TimeoutError, ConnectionError)):
                    wait = 900
            finally:
                with self._lock:
                    self._pending.discard(key)
                    self._retry[key] = time.time() + wait
                self._queue.task_done()


class Finals:
    """The saved key, the matches read from finals.id, and a background thread that keeps them current."""

    def __init__(self, folder, opener=None):
        self.folder = Path(folder)
        self.opener = opener or urllib.request.build_opener(NoRedirects)
        self.lock = threading.Lock()
        self.wake = threading.Event()
        self.thread = None
        self.syncing, self.error, self.last_try = False, "", 0.0
        self.settings = self._load("settings.json")
        self.data = self._load("matches.json")
        self.data.setdefault("matches", {})
        self.data.setdefault("seasons_done", [])

    # ---------- storage ----------
    def _load(self, name) -> dict:
        try:
            found = json.loads((self.folder / name).read_text())
            return found if isinstance(found, dict) else {}
        except (OSError, ValueError):
            return {}

    def _save(self, name, obj) -> None:
        self.folder.mkdir(parents=True, exist_ok=True)
        new = self.folder / f"{name}.new"
        # Only this server's user can read the key.
        fd = os.open(new, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
        with os.fdopen(fd, "w") as f:
            json.dump(obj, f)
        new.replace(self.folder / name)

    @property
    def on(self) -> bool:
        return bool(self.settings.get("key") and self.settings.get("player"))

    def info(self) -> dict:
        with self.lock:
            return {"on": self.on, "player": self.settings.get("player") if self.on else None, "synced": self.data.get("synced"),
                    "syncing": self.syncing, "error": self.error, "matches": len(self.data["matches"]) if self.on else 0}

    # ---------- finals.id ----------
    def _get(self, path: str, key: str, params: dict | None = None) -> dict:
        url = f"{API}{path}" + (f"?{urlencode({k: v for k, v in params.items() if v is not None})}" if params else "")
        req = urllib.request.Request(url, headers={"Authorization": f"Bearer {key}", "Accept": "application/json", "User-Agent": "PlayScope"})
        try:
            with self.opener.open(req, timeout=15) as r:
                body = r.read(MAX_BODY + 1)
        except urllib.error.HTTPError as e:
            if e.code in (401, 403):
                raise FinalsError("finals.id didn’t accept the key. It may have been deleted: make a new one at finals.id and save it here.") from None
            if e.code == 429:
                raise FinalsError("finals.id asked PlayScope to slow down. It will try again later.") from None
            raise FinalsError(f"finals.id answered with an error ({e.code}). PlayScope will try again later.") from None
        except (urllib.error.URLError, TimeoutError, ConnectionError):
            raise FinalsError("Can’t reach finals.id. Check the server’s internet connection.") from None
        if len(body) > MAX_BODY:
            raise FinalsError("finals.id sent more than expected.")
        try:
            found = json.loads(body)
        except ValueError:
            raise FinalsError("finals.id sent something PlayScope couldn’t read.") from None
        if not isinstance(found, dict):
            raise FinalsError("finals.id sent something PlayScope couldn’t read.")
        return found

    def connect(self, key: str) -> dict:
        """Checks the key with finals.id, then keeps it."""
        key = key.strip() if isinstance(key, str) else ""
        if not KEY.fullmatch(key):
            raise FinalsError("That doesn’t look like a finals.id key. Keys start with ftk_.")
        player = text(self._get("/me", key).get("username"))
        if not player:
            raise FinalsError("finals.id didn’t say whose key this is. Check that it is a personal key.")
        with self.lock:
            if player != self.settings.get("player"):
                self.data = {"matches": {}, "seasons_done": []}
                self._save("matches.json", self.data)
            self.settings = {"key": key, "player": player}
            self._save("settings.json", self.settings)
            self.error = ""
        self.start()
        self.wake.set()
        return self.info()

    def disconnect(self) -> dict:
        with self.lock:
            self.settings, self.data, self.error = {}, {"matches": {}, "seasons_done": []}, ""
            for name in ("settings.json", "matches.json"):
                (self.folder / name).unlink(missing_ok=True)
        return self.info()

    def _season(self, key: str, player: str, season: str | None, since: int) -> tuple[str | None, list[dict], bool]:
        """Matches of one season, newest first, until `since` (0 = all). Returns the season, matches and whether it was read to the end."""
        found, cursor, name = [], None, season
        for _ in range(MAX_PAGES):
            page = self._get(f"/profiles/{quote(player, safe='')}/matches", key, {"limit": 100, "season": season, "cursor": cursor})
            name = name or text(page.get("season"), 12)
            results = page.get("results") if isinstance(page.get("results"), list) else []
            found += [m for m in map(slim, (r for r in results if isinstance(r, dict))) if m]
            cursor = text(page.get("nextCursor"), 400)
            if not cursor or not results:
                return name, with_season(found, name), True
            if since and min((unix(r.get("startedAt")) or 0) for r in results if isinstance(r, dict)) < since:
                return name, with_season(found, name), False
        return name, with_season(found, name), False

    def sync(self) -> None:
        with self.lock:
            if not self.on:
                return
            key, player = self.settings["key"], self.settings["player"]
            newest = max((m["start"] for m in self.data["matches"].values()), default=0)
            done = list(self.data["seasons_done"])
            self.syncing, self.last_try = True, time.time()
        try:
            season, found, _ = self._season(key, player, None, newest - RECENT if newest else 0)
            # The season before this one is read once, for recordings made before it ended.
            number = re.fullmatch(r"s(\d+)", season or "")
            earlier = f"s{int(number[1]) - 1}" if number and int(number[1]) > 1 else None
            if earlier and earlier not in done:
                _, old, complete = self._season(key, player, earlier, 0)
                found += old
                if complete:
                    done.append(earlier)
            with self.lock:
                if self.settings.get("player") == player:
                    self.data["matches"].update({m["id"]: m for m in found})
                    self.data.update(seasons_done=done, synced=int(time.time()))
                    self._save("matches.json", self.data)
                    self.error = ""
        except FinalsError as e:
            with self.lock:
                self.error = str(e)
        except OSError as e:
            print("finals.id:", e, flush=True)
            with self.lock:
                self.error = "The matches couldn’t be saved. Check that the dashboard can write to its data folder."
        finally:
            with self.lock:
                self.syncing = False

    def refresh_soon(self) -> None:
        """Opening the page checks for new matches, at most every couple of minutes."""
        if self.on and not self.syncing and time.time() - self.last_try > SYNC_ON_VISIT:
            self.start()
            self.wake.set()

    def start(self) -> None:
        with self.lock:
            if self.thread is None and self.on:
                self.thread = threading.Thread(target=self._loop, daemon=True, name="finals-id")
                self.thread.start()

    def _loop(self) -> None:
        while True:
            if self.on:
                self.sync()
            self.wake.wait(SYNC_EVERY)
            self.wake.clear()

    def matches(self) -> list[dict]:
        with self.lock:
            return list(self.data["matches"].values()) if self.on else []
