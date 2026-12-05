"""Optional Steam header cache. Only the server contacts Steam; browsers use local URLs."""
import math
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


def download(app):
    # Fixed HTTPS origin and filename: uploaded data can select an ID, never a host or path.
    url = f"https://shared.steamstatic.com/store_item_assets/steam/apps/{app}/header.jpg"
    request = urllib.request.Request(url, headers={"User-Agent": "PlayScope", "Accept": "image/jpeg"})
    with urllib.request.build_opener(NoRedirects).open(request, timeout=8) as response:
        if response.headers.get_content_type() != "image/jpeg":
            raise ValueError("Not a JPEG")
        data = response.read(MAX_IMAGE + 1)
    if len(data) > MAX_IMAGE or not (data.startswith(b"\xff\xd8\xff") and data.endswith(b"\xff\xd9")):
        raise ValueError("Invalid or oversized artwork")
    return data


class Cache:
    def __init__(self, folder, enabled=True, downloader=download):
        self.folder = Path(folder)
        self.enabled = enabled
        self.downloader = downloader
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
        return f"/artwork/steam/{app}.jpg"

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
            try:
                data = self.downloader(app)
                if len(data) > MAX_IMAGE or not (data.startswith(b"\xff\xd8\xff") and data.endswith(b"\xff\xd9")):
                    raise ValueError("Invalid artwork")
                self.folder.mkdir(parents=True, exist_ok=True)
                temp.write_bytes(data)
                temp.replace(self._path(app))
                self._prune()
            except Exception:
                # Offline servers and games without art keep their placeholder or old cached image.
                pass
            finally:
                try:
                    temp.unlink(missing_ok=True)
                except OSError:
                    pass
                with self._lock:
                    self._pending.discard(app)
                    self._retry[app] = time.time() + RETRY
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
