import tempfile
import threading
import unittest
import urllib.error
import urllib.request
from pathlib import Path
from unittest.mock import patch

from test_server import server
import artwork

JPEG = b"\xff\xd8\xfftest\xff\xd9"


class ArtworkTests(unittest.TestCase):
    def test_recorded_ids_become_local_urls_and_survive_grouping(self):
        with tempfile.TemporaryDirectory() as folder:
            cache = artwork.Cache(folder, downloader=lambda _: JPEG)
            with patch.object(server, "ARTWORK", cache):
                row = server.normalise({"_time": "2026-12-01T00:00:00Z", "game": "Test", "steam_appid": 730})
                self.assertEqual(row["artwork_url"], "/artwork/steam/730.jpg")
                self.assertEqual(server.grouped([row], "game")[0]["artwork_url"], row["artwork_url"])
                bad = server.normalise({"_time": "2026-12-01T00:00:00Z", "game": "Test", "steam_appid": "../730"})
                self.assertIsNone(bad["steam_appid"])
                self.assertIsNone(bad["artwork_url"])
            cache._queue.join()

    def test_only_positive_steam_ids_can_become_paths(self):
        for value in (None, True, 0, -1, 1.5, float("nan"), float("inf"), "../730", "730.jpg", "http://host/1", 2**64, 10**1000):
            self.assertIsNone(artwork.app_id(value), str(value)[:30])
        self.assertEqual(artwork.app_id("730"), 730)
        self.assertEqual(artwork.app_id(730.0), 730)

    def test_cache_downloads_once_and_survives_a_restart(self):
        calls = []
        with tempfile.TemporaryDirectory() as folder:
            cache = artwork.Cache(folder, downloader=lambda app: calls.append(app) or JPEG)
            self.assertEqual(cache.url(730), "/artwork/steam/730.jpg")
            cache._queue.join()
            self.assertEqual(cache.read(730), JPEG)
            cache.url(730)
            cache._queue.join()
            self.assertEqual(calls, [730])
            restarted = artwork.Cache(folder, downloader=lambda _: self.fail("Fresh cached art must not download"))
            restarted.url(730)
            self.assertEqual(restarted.read(730), JPEG)
            self.assertIsNone(restarted._thread)

    def test_disabled_artwork_never_downloads_or_reads_cached_images(self):
        with tempfile.TemporaryDirectory() as folder:
            Path(folder, "730.jpg").write_bytes(JPEG)
            cache = artwork.Cache(folder, enabled=False, downloader=lambda _: self.fail("Disabled"))
            self.assertIsNone(cache.url(730))
            self.assertIsNone(cache.read(730))
            self.assertIsNone(cache._thread)

    def test_failed_or_invalid_downloads_are_throttled_and_worker_recovers(self):
        for bad in (b"<svg/>", b"\xff\xd8\xfftruncated", b"\xff\xd8\xff" + b"x" * artwork.MAX_IMAGE + b"\xff\xd9", RuntimeError("network failed")):
            calls = []
            def fetch(app):
                calls.append(app)
                if app == 731:
                    return JPEG
                if isinstance(bad, Exception):
                    raise bad
                return bad
            with tempfile.TemporaryDirectory() as folder:
                cache = artwork.Cache(folder, downloader=fetch)
                cache.url(730)
                cache._queue.join()
                self.assertIsNone(cache.read(730))
                cache.url(730)
                cache.url(731)
                cache._queue.join()
                self.assertEqual(calls, [730, 731])
                self.assertEqual(cache.read(731), JPEG)

    def test_cache_size_is_bounded(self):
        with tempfile.TemporaryDirectory() as folder, patch.object(artwork, "MAX_CACHE", len(JPEG)):
            cache = artwork.Cache(folder, downloader=lambda _: JPEG)
            for app in (730, 731):
                cache.url(app)
                cache._queue.join()
            self.assertEqual(len(list(Path(folder).glob("*.jpg"))), 1)

    def test_local_route_never_downloads_arbitrary_ids_or_redirects(self):
        http = server.ThreadingHTTPServer(("127.0.0.1", 0), server.Handler)
        threading.Thread(target=http.serve_forever, daemon=True).start()
        with tempfile.TemporaryDirectory() as folder:
            cache = artwork.Cache(folder, downloader=lambda _: self.fail("Route must not fetch"))
            with patch.object(server, "ARTWORK", cache):
                try:
                    origin = f"http://127.0.0.1:{http.server_port}"
                    with urllib.request.urlopen(origin + "/artwork/steam/730.jpg") as r:
                        self.assertEqual(r.read(), artwork.PLACEHOLDER)
                        self.assertEqual(r.headers.get_content_type(), "image/svg+xml")
                    self.assertIsNone(cache._thread)
                    Path(folder, "730.jpg").write_bytes(JPEG)
                    with urllib.request.urlopen(origin + "/artwork/steam/730.jpg") as r:
                        self.assertEqual(r.read(), JPEG)
                        self.assertEqual(r.headers.get_content_type(), "image/jpeg")
                    for name in ("0.jpg", "-1.jpg", "730.png", "host.jpg"):
                        with self.assertRaises(urllib.error.HTTPError):
                            urllib.request.urlopen(origin + "/artwork/steam/" + name)
                finally:
                    http.shutdown()
                    http.server_close()
        self.assertIsNone(artwork.NoRedirects().redirect_request(None, None, None, None, None, None))
