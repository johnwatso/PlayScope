"""Optional Steam image caches. Only the server contacts Steam; browsers use local URLs."""
import json
import math
import re
from html.parser import HTMLParser
from urllib.parse import urlsplit
from pathlib import Path
import queue
import threading
import time
import urllib.request
import urllib.error

MAX_IMAGE = 2 * 1024 * 1024
MAX_CACHE = 64 * 1024 * 1024
FRESH = 30 * 86400
RETRY = 86400
RETRY_SOON = 900  # after Steam asked us to slow down, or the server was offline
# These are the same explicit game aliases used by app/src/steam.rs. Early collectors sent no ID.
LEGACY_ICON_APPS = {"The Finals": 2073850, "Modern Warfare 4": 1938090}
# A transparent local image leaves the game's initials visible while loading or unavailable.
PLACEHOLDER = b'<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"/>'


def app_id(value):
    if isinstance(value, bool):
        return None
    if isinstance(value, str):
        if not value.isascii() or not value.isdigit() or len(value) > 10:
            return None
        value = int(value)
    if isinstance(value, (int, float)) and 0 < value <= 4294967295 and math.isfinite(value) and int(value) == value:
        return int(value)
    return None


class NoRedirects(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args, **kwargs):
        return None


def jpeg_from(url, opener):
    request = urllib.request.Request(url, headers={"User-Agent": "PlayScope", "Accept": "image/jpeg"})
    with opener.open(request, timeout=8) as response:
        if response.headers.get_content_type() != "image/jpeg":
            raise ValueError("Not a JPEG")
        data = response.read(MAX_IMAGE + 1)
    if len(data) > MAX_IMAGE or not (data.startswith(b"\xff\xd8\xff") and data.endswith(b"\xff\xd9")):
        raise ValueError("Invalid or oversized artwork")
    return data


def download(app):
    # Retained for existing header-art URLs and clients.
    return jpeg_from(f"https://shared.steamstatic.com/store_item_assets/steam/apps/{app}/header.jpg",
                     urllib.request.build_opener(NoRedirects))


def icon_hash(page, app):
    """Read only Steam's App Icon, never a store banner, user avatar or arbitrary URL."""
    app = app_id(app)
    if app is None:
        return None
    hosts = {"shared.steamstatic.com", "shared.fastly.steamstatic.com", "shared.akamai.steamstatic.com",
             "cdn.cloudflare.steamstatic.com", "cdn.akamai.steamstatic.com"}

    class Parser(HTMLParser):
        depth = 0
        found = None

        def handle_starttag(self, tag, attrs):
            attrs = dict(attrs)
            if tag == "div":
                if self.depth:
                    self.depth += 1
                elif "apphub_AppIcon" in (attrs.get("class") or "").split():
                    self.depth = 1
            if tag == "img" and self.depth and self.found is None:
                try:
                    url = urlsplit(attrs.get("src") or "")
                    if url.scheme != "https" or url.netloc not in hosts:
                        return
                    match = re.fullmatch(rf"/(?:community_assets|steamcommunity/public)/images/apps/{app}/([a-fA-F0-9]{{40}})\.jpg", url.path)
                    if match:
                        self.found = match[1].lower()
                except ValueError:
                    pass

        def handle_endtag(self, tag):
            if tag == "div" and self.depth:
                self.depth -= 1

    parser = Parser(convert_charrefs=True)
    parser.feed(page)
    return parser.found


def icon_hash_from_api(data, app):
    """The App Icon's name from Steam's public app list, which also has age-restricted games."""
    try:
        apps = json.loads(data)["response"]["apps"]
    except (ValueError, KeyError, TypeError):
        return None
    for entry in apps if isinstance(apps, list) else []:
        icon = entry.get("icon") if isinstance(entry, dict) else None
        if entry.get("appid") == app and isinstance(icon, str) and re.fullmatch(r"[0-9a-fA-F]{40}", icon):
            return icon.lower()
    return None


def icon_hash_lookup(app, opener):
    request = urllib.request.Request(f"https://api.steampowered.com/ICommunityService/GetApps/v1/?appids%5B0%5D={app}",
                                     headers={"User-Agent": "PlayScope", "Accept": "application/json"})
    with opener.open(request, timeout=8) as response:
        if response.headers.get_content_type() != "application/json":
            raise ValueError("Not a Steam app list")
        return icon_hash_from_api(response.read(64 * 1024), app)


def download_icon(app):
    """Square App Icon used by Steam's compact library list. No API key or PC upload needed."""
    app = app_id(app)
    if app is None:
        raise ValueError("Invalid Steam app ID")
    opener = urllib.request.build_opener(NoRedirects)
    try:
        digest = icon_hash_lookup(app, opener)
    except (OSError, ValueError):
        digest = None
    if digest:
        return jpeg_from(f"https://shared.steamstatic.com/community_assets/images/apps/{app}/{digest}.jpg", opener)
    # The community page has the same icon for games the app list leaves out.
    request = urllib.request.Request(f"https://steamcommunity.com/app/{app}", headers={"User-Agent": "PlayScope", "Accept": "text/html"})
    with opener.open(request, timeout=8) as response:
        if response.headers.get_content_type() != "text/html":
            raise ValueError("Not a Steam app page")
        # The app header is near the start. Ignore the community's potentially large discussion feed.
        page = response.read(256 * 1024).decode("utf-8", errors="replace")
    digest = icon_hash(page, app)
    if digest is None:
        raise ValueError("Steam app icon unavailable")
    # Reconstruct a fixed CDN URL; metadata never chooses a destination host or path.
    return jpeg_from(f"https://shared.steamstatic.com/community_assets/images/apps/{app}/{digest}.jpg", opener)


class Cache:
    def __init__(self, folder, enabled=True, downloader=download, url_prefix="/artwork/steam"):
        self.folder = Path(folder)
        self.enabled = enabled
        self.downloader = downloader
        self.url_prefix = url_prefix
        self._queue = queue.Queue(maxsize=64)
        self._lock = threading.Lock()
        self._known, self._pending, self._retry = set(), set(), {}
        self._thread = None

    def _path(self, app):
        return self.folder / f"{app}.jpg"

    def url(self, value):
        app = app_id(value)
        if not self.enabled or app is None:
            return None
        with self._lock:
            if app not in self._known and len(self._known) >= 2048:
                return None
            self._known.add(app)
            try:
                fresh = time.time() - self._path(app).stat().st_mtime < FRESH
            except OSError:
                fresh = False
            if not fresh and app not in self._pending and time.time() >= self._retry.get(app, 0):
                try:
                    self._queue.put_nowait(app)
                    self._pending.add(app)
                except queue.Full:
                    pass  # a later page visit can retry; never hold up database queries
            if self._thread is None and not self._queue.empty():
                self._thread = threading.Thread(target=self._work, daemon=True, name="game-artwork")
                self._thread.start()
        return f"{self.url_prefix}/{app}.jpg"

    def read(self, value):
        app = app_id(value)
        if not self.enabled or app is None:
            return None
        # Reading an arbitrary URL cannot trigger network requests.
        try:
            with self._path(app).open("rb") as file:
                data = file.read(MAX_IMAGE + 1)
            return data if len(data) <= MAX_IMAGE and (data.startswith(b"\xff\xd8\xff") and data.endswith(b"\xff\xd9")) else None
        except OSError:
            return None

    def _work(self):
        while True:
            app = self._queue.get()
            temp = self.folder / f"{app}.tmp"
            wait = RETRY
            try:
                data = self.downloader(app)
                if len(data) > MAX_IMAGE or not (data.startswith(b"\xff\xd8\xff") and data.endswith(b"\xff\xd9")):
                    raise ValueError("Invalid artwork")
                self.folder.mkdir(parents=True, exist_ok=True)
                temp.write_bytes(data)
                temp.replace(self._path(app))
                self._prune()
            except Exception as e:
                # Offline servers and games without art keep their placeholder or old cached image.
                if isinstance(e, urllib.error.URLError) and getattr(e, "code", 500) in (429, 500, 502, 503, 504) or isinstance(e, (TimeoutError, ConnectionError)):
                    wait = RETRY_SOON
            finally:
                try:
                    temp.unlink(missing_ok=True)
                except OSError:
                    pass
                with self._lock:
                    self._pending.discard(app)
                    self._retry[app] = time.time() + wait
                self._queue.task_done()

    def _prune(self):
        files = sorted(self.folder.glob("*.jpg"), key=lambda p: p.stat().st_mtime)
        total = sum(p.stat().st_size for p in files)
        for path in files:
            if total <= MAX_CACHE:
                break
            size = path.stat().st_size
            path.unlink()
            total -= size
