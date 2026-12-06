"""Square Steam library icons stay separate from headers and never trust remote image URLs."""
import io
import tempfile
import threading
import unittest
import urllib.error
import urllib.request
from email.message import Message
from pathlib import Path
from unittest.mock import Mock, patch

from test_server import server
import artwork

JPEG = b"\xff\xd8\xfficon\xff\xd9"
DIGEST = "a" * 40


def page(src, before=""):
    return f'{before}<div class="apphub_AppIcon extra"><img src="{src}"><div class="overlay"></div></div>'


def response(body, mime):
    stream = io.BytesIO(body)
    stream.headers = Message()
    stream.headers["Content-Type"] = mime
    return stream


class IconTests(unittest.TestCase):
    def test_only_the_app_icon_is_used_not_headers_or_avatars(self):
        for origin, base in (("shared.fastly.steamstatic.com", "community_assets"),
                             ("cdn.cloudflare.steamstatic.com", "steamcommunity/public")):
            html = page(f"https://{origin}/{base}/images/apps/730/{DIGEST}.jpg",
                        '<img src="https://example.com/avatar.jpg">')
            self.assertEqual(artwork.icon_hash(html, 730), DIGEST)
        self.assertIsNone(artwork.icon_hash('<img src="https://shared.steamstatic.com/store_item_assets/steam/apps/730/header.jpg">', 730))

    def test_icon_metadata_cannot_choose_a_host_path_or_different_game(self):
        for src in (f"https://evil.example/community_assets/images/apps/730/{DIGEST}.jpg",
                    f"http://shared.steamstatic.com/community_assets/images/apps/730/{DIGEST}.jpg",
                    f"https://shared.steamstatic.com@evil.example/community_assets/images/apps/730/{DIGEST}.jpg",
                    f"https://shared.steamstatic.com/community_assets/images/apps/731/{DIGEST}.jpg",
                    f"https://shared.steamstatic.com/community_assets/images/apps/730/../{DIGEST}.jpg",
                    f"https://shared.steamstatic.com/community_assets/images/apps/730/{'z' * 40}.jpg",
                    f"https://shared.steamstatic.com/community_assets/images/apps/730/{DIGEST}.svg"):
            self.assertIsNone(artwork.icon_hash(page(src), 730), src)
        self.assertIsNone(artwork.icon_hash(page("x"), "../730"))

    def test_app_list_gives_the_icon_for_age_restricted_games(self):
        listing = f'{{"response":{{"apps":[{{"appid":1091500,"name":"Cyberpunk 2077","icon":"{DIGEST.upper()}"}}]}}}}'.encode()
        opener = Mock()
        opener.open.side_effect = [response(listing, "application/json"), response(JPEG, "image/jpeg")]
        with patch.object(artwork.urllib.request, "build_opener", return_value=opener):
            self.assertEqual(artwork.download_icon(1091500), JPEG)
        self.assertIn("ICommunityService/GetApps", opener.open.call_args_list[0].args[0].full_url)
        self.assertEqual(opener.open.call_args_list[1].args[0].full_url, f"https://shared.steamstatic.com/community_assets/images/apps/1091500/{DIGEST}.jpg")
        for body in (b"not json", b'{"response":{"apps":[{"appid":730,"icon":"' + DIGEST.encode() + b'"}]}}',
                     b'{"response":{"apps":[{"appid":1091500,"icon":"../evil"}]}}', b'{"response":{"apps":"x"}}', b"[]"):
            self.assertIsNone(artwork.icon_hash_from_api(body, 1091500), body)

    def test_fetch_reconstructs_a_fixed_cdn_url_and_checks_the_jpeg(self):
        opener = Mock()
        opener.open.side_effect = [response(b'{"response":{"apps":[]}}', "application/json"), response(page(f"https://shared.fastly.steamstatic.com/community_assets/images/apps/730/{DIGEST}.jpg?tracking=ignored").encode(), "text/html"), response(JPEG, "image/jpeg")]
        with patch.object(artwork.urllib.request, "build_opener", return_value=opener):
            self.assertEqual(artwork.download_icon(730), JPEG)
        self.assertEqual(opener.open.call_args_list[1].args[0].full_url, "https://steamcommunity.com/app/730")
        self.assertEqual(opener.open.call_args_list[2].args[0].full_url, f"https://shared.steamstatic.com/community_assets/images/apps/730/{DIGEST}.jpg")
        opener.open.side_effect = [response(b"{}", "application/json"), response(page(f"https://shared.steamstatic.com/community_assets/images/apps/730/{DIGEST}.jpg").encode(), "text/html"), response(b"<svg/>", "image/svg+xml")]
        with patch.object(artwork.urllib.request, "build_opener", return_value=opener), self.assertRaises(ValueError):
            artwork.download_icon(730)

    def test_missing_icon_does_not_fall_back_to_store_banner_or_other_images(self):
        opener = Mock()
        opener.open.return_value = response(b'<img src="https://shared.steamstatic.com/header.jpg">', "text/html")
        with patch.object(artwork.urllib.request, "build_opener", return_value=opener), self.assertRaises(ValueError):
            artwork.download_icon(730)
        self.assertEqual(opener.open.call_count, 2)  # the app list, then the community page

    def test_icon_cache_is_distinct_from_old_headers_and_survives_restart(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "730.jpg").write_bytes(b"old header")
            cache = artwork.Cache(root / "icons", downloader=lambda _: JPEG, url_prefix="/artwork/steam-icons")
            self.assertEqual(cache.url(730), "/artwork/steam-icons/730.jpg")
            cache._queue.join()
            self.assertEqual(cache.read(730), JPEG)
            self.assertEqual((root / "730.jpg").read_bytes(), b"old header")
            other = artwork.Cache(root / "icons", downloader=lambda _: self.fail("No repeat download"), url_prefix="/artwork/steam-icons")
            self.assertEqual(other.url(730), "/artwork/steam-icons/730.jpg")
            self.assertIsNone(other._thread)

    def test_icons_survive_grouping_and_backfill_only_presentation_metadata(self):
        with tempfile.TemporaryDirectory() as folder:
            cache = artwork.Cache(folder, downloader=lambda _: JPEG, url_prefix="/artwork/steam-icons")
            with patch.object(server, "ICONS", cache), patch.object(server.ARTWORK, "enabled", False), patch.dict(server.GAME_APPS, {}, clear=True):
                row = server.normalise({"_time": "2026-12-01T00:00:00Z", "game": "Test", "steam_appid": 730})
                self.assertEqual(row["icon_url"], "/artwork/steam-icons/730.jpg")
                self.assertEqual(server.grouped([row], "game")[0]["icon_url"], row["icon_url"])
                old = {"game": "The Finals", "steam_appid": None, "fps_avg": 241, "minutes": 10}
                server.borrow_artwork(old)
                self.assertEqual(old["icon_url"], "/artwork/steam-icons/2073850.jpg")
                self.assertIsNone(old["steam_appid"])
                self.assertEqual(old["fps_avg"], 241)
                unknown = {"game": "Unknown title", "steam_appid": None}
                server.borrow_artwork(unknown)
                self.assertIsNone(unknown["icon_url"])
                cache.enabled = False
                server.borrow_artwork({"game": "The Finals", "steam_appid": None})
                self.assertIsNone(cache.url(2073850))
            cache._queue.join()

    def test_icon_route_reads_only_cached_files_and_respects_disable(self):
        http = server.ThreadingHTTPServer(("127.0.0.1", 0), server.Handler)
        threading.Thread(target=http.serve_forever, daemon=True).start()
        try:
            with tempfile.TemporaryDirectory() as folder:
                cache = artwork.Cache(folder, downloader=lambda _: self.fail("Route must not fetch"), url_prefix="/artwork/steam-icons")
                with patch.object(server, "ICONS", cache):
                    origin = f"http://127.0.0.1:{http.server_port}/artwork/steam-icons/"
                    with urllib.request.urlopen(origin + "730.jpg") as r:
                        self.assertEqual(r.read(), artwork.PLACEHOLDER)
                    self.assertIsNone(cache._thread)
                    Path(folder, "730.jpg").write_bytes(JPEG)
                    with urllib.request.urlopen(origin + "730.jpg") as r:
                        self.assertEqual(r.read(), JPEG)
                        self.assertEqual(r.headers.get_content_type(), "image/jpeg")
                    for value in ("0.jpg", "../730.jpg", "730.png", "host.jpg"):
                        with self.assertRaises(urllib.error.HTTPError):
                            urllib.request.urlopen(origin + value)
                    cache.enabled = False
                    with self.assertRaises(urllib.error.HTTPError):
                        urllib.request.urlopen(origin + "730.jpg")
        finally:
            http.shutdown()
            http.server_close()
