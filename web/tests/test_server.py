import importlib.util
import os
import tempfile
import time
import json
import unittest
from datetime import datetime, timezone
from pathlib import Path
from unittest import mock

spec = importlib.util.spec_from_file_location("playscope_server", Path(__file__).parents[1] / "server.py")
server = importlib.util.module_from_spec(spec)
spec.loader.exec_module(server)
server.ICONS.enabled = False  # Icon tests install an isolated cache; other tests never contact Steam.


def match(mid, **overrides):
    return dict(id=mid, start=mid, end=mid + 600, minutes=10, game="The Finals",
                region="Melbourne", gpu_driver="A", profile="stock", fps_avg=200, **overrides)


class ComparisonTests(unittest.TestCase):
    def setUp(self):
        self.matches = [match(1000), match(2000),
                        {**match(3000), "gpu_driver": "B", "profile": "undervolt"},
                        {**match(4000), "gpu_driver": "B", "region": ""}]

    def test_filters_apply_before_aggregation_and_preserve_options(self):
        data = server.comparison_data(self.matches, "driver", {"profile": ["stock"], "region": ["Singapore"]})
        # Region is a network detail, not a performance filter, so it no longer removes driver B's stock match.
        self.assertEqual({r["name"]: r["count"] for r in data["rows"]}, {"A": 2, "B": 1})
        self.assertEqual(data["options"]["profile"], ["stock", "undervolt"])
        self.assertNotIn("region", data["options"])
        self.assertEqual(data["games"], ["The Finals"])

    def test_profile_filter_can_hold_driver_constant(self):
        data = server.comparison_data(self.matches, "profile", {"gpu_driver": ["A"]})
        self.assertEqual([p["profile"] for p in data["rows"]], ["stock"])
        self.assertEqual(data["rows"][0]["count"], 2)

    def test_empty_comparison_still_has_recoverable_filter_options(self):
        data = server.comparison_data(self.matches, "driver", {"profile": ["overclock"]})
        self.assertEqual(data["rows"], [])
        self.assertIn("stock", data["options"]["profile"])

    def test_gpu_busy_is_worked_out_per_match(self):
        ms = [{"minutes": 10, "fps_avg": 100, "pm_gpu_busy_ms_avg": 9, "lost_packets": 3},
              {"minutes": 10, "fps_avg": 300, "pm_gpu_busy_ms_avg": 2, "lost_packets": 4}, {"minutes": 10, "fps_avg": 200}]
        s = server.summary(ms)
        self.assertAlmostEqual(s["gpu_busy_pct"], 75)  # multiplying the averages would say 100
        self.assertEqual(s["lost_packets"], 7)
        self.assertIsNone(server.summary(ms[2:])["gpu_busy_pct"])

    def test_different_latency_measurements_are_never_substituted(self):
        self.matches[0]["pm_until_displayed_ms_avg"] = 4
        self.matches[1]["pm_pc_latency_ms_avg"] = 14
        s = server.summary(self.matches)
        self.assertEqual((s["until_displayed_ms"], s["pc_latency_ms"], s["display_latency_ms"]), (4, 14, None))
        self.assertNotIn("pm_display_latency_avg", self.matches[0])


    def test_trend_includes_end_times_to_distinguish_long_matches_from_breaks(self):
        trend = server.grouped(self.matches, "game")[0]["trend"]
        self.assertEqual(trend[0], [1000, 200, None, 1600, "Not recorded", "Gaming PC"])

    def test_versions_show_the_program_files_version_and_the_steam_build_only_when_needed(self):
        ms = [{**match(1000)}, {**match(2000), "steam_build": 10}, {**match(3000), "game_version": "2.21", "steam_build": 11},
              {**match(4000), "game_version": "2.21", "steam_build": 11}, {**match(5000), "game_version": "2.3", "steam_build": 12},
              {**match(6000), "game_version": "2.3", "steam_build": 13}, {**match(7000), "game": "Other", "game_version": "2.3", "steam_build": 14}]
        server.label_versions(ms)
        self.assertEqual([m["version"] for m in ms], ["Not recorded", "Build 10", "2.21", "2.21", "2.3 (build 12)", "2.3 (build 13)", "2.3"])
        # Static Unreal Engine file versions (e.g. 5.3.2.0 across multiple Steam builds) simplify to Build <id>.
        ue = [{**match(1000), "game_version": "5.3.2.0", "steam_build": 100}, {**match(2000), "game_version": "5.3.2-999+++UE5", "steam_build": 200},
              {**match(3000), "game": "Other", "game_version": "0.0.0.0", "steam_build": 300}]
        server.label_versions(ue)
        self.assertEqual([m["version"] for m in ue], ["Build 100", "Build 200", "Build 300"])
        rows = server.comparison_data(ms, "version", {})["rows"]
        self.assertEqual({r["name"]: r["count"] for r in rows if r["game"] == "The Finals"}["2.21"], 2)
        self.assertEqual({g["game"]: g["versions"] for g in server.grouped(ms, "game")}, {"The Finals": 4, "Other": 1})

    def test_versions_that_look_like_numbers_stay_as_written(self):
        self.assertEqual(server.num("2.20"), 2.2)
        self.assertIn("game_version", server.TEXT)

    def test_each_row_is_split_by_everything_that_must_match(self):
        ms = [{**match(1000), "pc": "Desk"}, {**match(2000), "pc": "Desk", "fps_avg": 100}, {**match(3000), "pc": "Den"},
              {**match(4000), "pc": "Desk", "session_kind": "play"}, {**match(5000), "pc": "Desk", "profile": "UV"}]
        data = server.comparison_data(ms, "driver", {})
        self.assertEqual(data["context"], ["pc", "profile", "display_config", "version", "kind"])
        parts = {tuple(c["key"]): c for c in data["rows"][0]["contexts"]}
        self.assertEqual(set(parts), {("Desk", "stock", "Not recorded", "Not recorded", "match"), ("Den", "stock", "Not recorded", "Not recorded", "match"),
                                      ("Desk", "stock", "Not recorded", "Not recorded", "play"), ("Desk", "UV", "Not recorded", "Not recorded", "match")})
        desk = parts[("Desk", "stock", "Not recorded", "Not recorded", "match")]
        self.assertEqual((desk["count"], desk["fps_avg"]), (2, 150))
        self.assertEqual([p[2] for p in desk["points"]], [200, 100])
        self.assertEqual(server.comparison_data(ms, "pc", {})["context"], ["display_config", "version", "kind"])

    def test_game_version_can_be_held_by_hand(self):
        ms = [{**match(1000), "version": "2.21"}, {**match(2000), "version": "2.3"}]
        data = server.comparison_data(ms, "driver", {"version": ["2.3"]})
        self.assertEqual(data["rows"][0]["count"], 1)
        self.assertEqual(data["options"]["version"], ["2.21", "2.3"])
        self.assertNotIn("version", server.comparison_data(ms, "version", {})["options"])


class StrangerTests(unittest.TestCase):
    def test_public_proxy_requires_authentication(self):
        with self.assertRaisesRegex(RuntimeError, "public proxy is enabled without authentication"):
            server.validate_proxy_security(True, False, False)
        server.validate_proxy_security(True, True, False)
        server.validate_proxy_security(True, False, True)
        server.validate_proxy_security(False, False, False)

    def test_only_private_addresses_are_let_in_unless_allowed(self):
        from unittest.mock import patch
        for home in ("127.0.0.1", "192.168.1.5", "10.0.0.2", "172.18.0.1", "100.100.1.1", "fe80::1%eth0", "fd00::1"):
            self.assertFalse(server.is_stranger(home), home)
        for public in ("8.8.8.8", "2606:4700::1111"):
            self.assertTrue(server.is_stranger(public), public)
            with patch.object(server, "ALLOW_PUBLIC", True):
                self.assertFalse(server.is_stranger(public))

    def test_a_stranger_gets_nothing(self):
        import threading, urllib.request, urllib.error
        from unittest.mock import patch
        http = server.ThreadingHTTPServer(("127.0.0.1", 0), server.Handler)
        threading.Thread(target=http.serve_forever, daemon=True).start()
        try:
            with patch.object(server, "is_stranger", return_value=True):
                for path in ("/", "/api/connect"):
                    with self.assertRaises(urllib.error.HTTPError) as e:
                        urllib.request.urlopen(f"http://127.0.0.1:{http.server_port}{path}")
                    self.assertEqual(e.exception.code, 403)
        finally:
            http.shutdown()
            http.server_close()


class CollectorLabelTests(unittest.TestCase):
    def test_matches_keep_the_windows_app_profile(self):
        from unittest.mock import patch
        rows = [dict(_time="2026-12-01T00:00:00Z", game="Test", profile="OC + UV", profile_source="app", tuning_source="AMD ADLX")]
        with patch.object(server, "flux", return_value=rows):
            result = server.recorded()
        self.assertEqual(result[0]["profile"], "OC + UV")
        self.assertEqual(result[0]["tuning_source"], "AMD ADLX")

    def test_match_detail_retains_uploaded_profile_and_tuning_values(self):
        from unittest.mock import patch
        row = dict(_time="2026-12-01T00:00:00Z", game="Test", profile="Stock", profile_source="app", tuning_voltage_mv="-80")
        with patch.object(server, "flux", side_effect=[[row], []]):
            result = server.match_detail("1000")
        self.assertEqual(result["match"]["profile"], "Stock")
        self.assertEqual(result["match"]["tuning_voltage_mv"], "-80")

    def test_label_is_worked_out_from_recorded_settings(self):
        label = lambda **f: server.tuning_label({"tuning_status": "available", **f})
        for expected, fields in [
            ("Stock", dict(tuning_factory="true", tuning_voltage_mv=-80, tuning_default_voltage_mv=0)),
            ("UV", dict(tuning_auto_uv="true")),
            ("UV", dict(tuning_voltage_mv=1050, tuning_default_voltage_mv=1150)),
            ("OC", dict(tuning_auto_vram_oc="true")),
            ("OC + UV", dict(tuning_factory="false", tuning_voltage_mv=-70, tuning_default_voltage_mv=0,
                                           tuning_vram_max_mhz=2714, tuning_default_vram_max_mhz=2518)),
            ("Preset: rage", dict(tuning_factory="false", tuning_preset="rage")),
            ("OC", dict(tuning_factory="false", tuning_power_limit_pct=10, tuning_default_power_limit_pct=0)),
            ("Custom", dict(tuning_factory="false", tuning_max_frequency_mhz=2500, tuning_default_max_frequency_mhz=2900)),
            (None, dict(tuning_voltage_mv=900)),
            (None, dict(gpu="GeForce", tuning_gpu="Radeon", tuning_auto_oc="true")),
            # NVIDIA: only the power limit is known
            ("Lower power limit", dict(gpu="NVIDIA GeForce RTX 4080", tuning_gpu="NVIDIA GeForce RTX 4080", tuning_power_limit_pct=-20, tuning_default_power_limit_pct=0)),
            (None, dict(gpu="NVIDIA GeForce RTX 4080", tuning_gpu="NVIDIA GeForce RTX 4080", tuning_power_limit_pct=0, tuning_default_power_limit_pct=0)),
        ]:
            self.assertEqual(label(**fields), expected, fields)
        self.assertIsNone(server.tuning_label({"gpu_voltage_avg": 0.7, "tools_running": "MSI Afterburner"}))

    def test_the_windows_app_label_is_used_and_older_labels_are_not(self):
        settings = dict(tuning_status="available", tuning_auto_oc="true")
        profile = lambda **f: server.normalise(dict(_time="2026-12-01T00:00:00Z", game="Test", **f))["profile"]
        self.assertEqual(profile(**settings), "OC")
        self.assertEqual(profile(**settings, profile="OC + UV", profile_source="app"), "OC + UV")
        self.assertEqual(profile(**settings, profile="my UV", tuning_source="manual"), "OC")
        self.assertEqual(profile(profile="undervolt"), "unlabelled")
        self.assertEqual(profile(), "unlabelled")

    def test_label_editing_is_removed(self):
        import threading, urllib.request, urllib.error
        http = server.ThreadingHTTPServer(("127.0.0.1", 0), server.Handler)
        thread = threading.Thread(target=http.serve_forever, daemon=True)
        thread.start()
        url = f"http://127.0.0.1:{http.server_port}/api/labels"
        try:
            for request, code in [(url, 404), (urllib.request.Request(url, b'{}', method="POST"), 405)]:
                with self.assertRaises(urllib.error.HTTPError) as error:
                    urllib.request.urlopen(request)
                self.assertEqual(error.exception.code, code)
                error.exception.close()
        finally:
            http.shutdown()
            http.server_close()
            thread.join()

    def test_pages_and_data_are_compressed_for_browsers_that_ask(self):
        import gzip, threading, urllib.request
        http = server.ThreadingHTTPServer(("127.0.0.1", 0), server.Handler)
        thread = threading.Thread(target=http.serve_forever, daemon=True)
        thread.start()
        origin = f"http://127.0.0.1:{http.server_port}"
        try:
            plain = (server.STATIC / "js" / "core.js").read_bytes()
            for _ in range(2):  # the second answer comes from the server's own copy
                with urllib.request.urlopen(urllib.request.Request(origin + "/js/core.js", headers={"Accept-Encoding": "gzip"})) as r:
                    self.assertEqual(r.headers["Content-Encoding"], "gzip")
                    self.assertEqual(gzip.decompress(r.read()), plain)
            with urllib.request.urlopen(origin + "/js/core.js") as r:
                self.assertIsNone(r.headers["Content-Encoding"])
                self.assertEqual(r.read(), plain)
            with urllib.request.urlopen(urllib.request.Request(origin + "/icon.svg", headers={"Accept-Encoding": "gzip"})) as r:
                self.assertIsNone(r.headers["Content-Encoding"])  # too small to be worth it
        finally:
            http.shutdown()
            http.server_close()
            thread.join()


class PageTests(unittest.TestCase):
    """Headers, caching and errors that every page and file gets."""
    def setUp(self):
        import threading
        self.http = server.ThreadingHTTPServer(("127.0.0.1", 0), server.Handler)
        self.thread = threading.Thread(target=self.http.serve_forever, daemon=True)
        self.thread.start()
        self.origin = f"http://127.0.0.1:{self.http.server_port}"
        self.addCleanup(self.stop)

    def stop(self):
        self.http.shutdown()
        self.http.server_close()
        self.thread.join()

    def get(self, path, headers=None):
        import urllib.error, urllib.request
        try:
            with urllib.request.urlopen(urllib.request.Request(self.origin + path, headers=headers or {})) as r:
                return r.status, r.headers, r.read()
        except urllib.error.HTTPError as e:
            return e.code, e.headers, e.read()

    def test_pages_cannot_be_framed_or_run_other_sites_scripts(self):
        status, headers, _ = self.get("/")
        self.assertEqual(status, 200)
        self.assertIn("frame-ancestors 'none'", headers["Content-Security-Policy"])
        self.assertIn("script-src 'self'", headers["Content-Security-Policy"])
        self.assertEqual(headers["X-Frame-Options"], "DENY")
        self.assertEqual(headers["X-Content-Type-Options"], "nosniff")
        self.assertNotIn("Python", headers["Server"])

    def test_scripts_are_linked_by_hash_kept_for_good_and_checked_otherwise(self):
        import re
        _, _, page = self.get("/")
        links = re.findall(rb'(?:src|href)="(/[\w/.-]+\.(?:js|css))\?v=(\w+)"', page)
        self.assertTrue({b"/js/router.js", b"/app.css", b"/echarts.min.js"} <= {l for l, _ in links})
        path, version = [(l, v) for l, v in links if l == b"/js/router.js"][0]
        _, headers, _ = self.get(f"{path.decode()}?v={version.decode()}")
        self.assertIn("immutable", headers["Cache-Control"])
        status, headers, _ = self.get("/js/router.js")
        self.assertEqual(headers["Cache-Control"], "no-cache")
        status, _, body = self.get("/js/router.js", {"If-None-Match": headers["ETag"]})
        self.assertEqual((status, body), (304, b""))
        _, headers, _ = self.get("/js/router.js?v=old")
        self.assertEqual(headers["Cache-Control"], "no-cache")

    def test_a_bad_link_is_not_found_and_errors_do_not_show_python(self):
        with mock.patch.object(server, "flux", side_effect=AssertionError("no query for a bad id")):
            status, _, body = self.get("/api/match/doesnotexist")
        self.assertEqual(status, 404)
        self.assertEqual(json.loads(body)["error"], "Match not found")
        status, _, body = self.get("/api/live/series?minutes=lots")
        self.assertEqual((status, json.loads(body)["error"]), (400, "minutes must be a number"))
        with mock.patch.object(server, "pcs", side_effect=RuntimeError("secret detail")):
            status, _, body = self.get("/api/pcs")
        self.assertEqual(status, 500)
        self.assertNotIn(b"secret detail", body)

    def test_lists_can_ask_for_only_the_fields_they_show(self):
        rows = [{"id": 1, "game": "A", "fps_avg": 200, "display": {"w": 1}, "cpu": "X", "ok": True}]
        self.assertEqual(server.pick_fields(rows, "game"), [{"id": 1, "game": "A"}])
        self.assertEqual(server.pick_fields(rows, "*numbers,cpu"), [{"id": 1, "fps_avg": 200, "cpu": "X"}])


class AgentTests(unittest.TestCase):
    def setUp(self):
        server.watchers.clear()
        self.addCleanup(server.watchers.clear)

    def test_interest_is_per_pc_and_expires_even_when_a_tab_does_not_close_cleanly(self):
        with mock.patch.object(server.time, "monotonic", return_value=100):
            self.assertEqual(server.agent_info("A")["upload_interval_s"], 15)
            server.live_interest("A", renew=True)
            self.assertEqual(server.agent_info("A")["upload_interval_s"], 2)
            self.assertFalse(server.agent_info("B")["watching"])
        with mock.patch.object(server.time, "monotonic", return_value=109):
            server.live_interest("A", renew=True)  # a second viewer keeps it alive
        with mock.patch.object(server.time, "monotonic", return_value=111):
            self.assertTrue(server.agent_info("A")["watching"])
        with mock.patch.object(server.time, "monotonic", return_value=119):
            self.assertFalse(server.agent_info("A")["watching"])
            self.assertEqual(server.watchers, {})

    def test_all_pc_interest_and_dashboard_update_information(self):
        with mock.patch.object(server, "VERSION", "0.9.3"), mock.patch.object(server, "latest_release", {"version": "0.10.0", "url": "https://example.com/release"}):
            server.live_interest("", renew=True)
            info = server.agent_info("Living room")
            self.assertTrue(info["watching"])
            self.assertEqual(info["version"], "0.9.3")
            self.assertEqual(info["update"]["version"], "0.10.0")
            self.assertEqual(info["protocol"], 1)

    def test_http_watch_validation_and_network_restrictions(self):
        import json
        import threading
        import urllib.request
        import urllib.error
        http = server.ThreadingHTTPServer(("127.0.0.1", 0), server.Handler)
        threading.Thread(target=http.serve_forever, daemon=True).start()
        self.addCleanup(http.server_close)
        self.addCleanup(http.shutdown)
        base = f"http://127.0.0.1:{http.server_port}"

        def request(path, body=None, kind="application/json"):
            req = urllib.request.Request(base + path, body, {"Content-Type": kind})
            try:
                with urllib.request.urlopen(req) as r:
                    return r.status, json.load(r)
            except urllib.error.HTTPError as e:
                with e:
                    return e.code, None

        self.assertEqual(request("/api/live/watch", b'{"pc":"Living room"}')[0], 200)
        code, info = request("/api/agent?pc=Living%20room")
        self.assertEqual(code, 200)
        self.assertTrue(info["watching"])
        self.assertFalse(request("/api/agent?pc=Other")[1]["watching"])
        for body in (b'{}', b'{"pc":3}', b'{"pc":"bad\\nname"}', json.dumps({"pc": "x" * 65}).encode()):
            self.assertEqual(request("/api/live/watch", body)[0], 400)
        self.assertEqual(request("/api/live/watch", b'{"pc":"A"}', "text/plain")[0], 415)
        self.assertEqual(request("/api/agent")[0], 400)
        with mock.patch.object(server, "is_stranger", return_value=True):
            self.assertEqual(request("/api/live/watch", b'{"pc":"A"}')[0], 403)
            self.assertEqual(request("/api/agent?pc=A")[0], 403)

    def test_watch_storage_is_bounded_and_expired_entries_are_reclaimed(self):
        with mock.patch.object(server.time, "monotonic", return_value=100):
            for n in range(512):
                self.assertTrue(server.live_interest(str(n), renew=True))
            self.assertFalse(server.live_interest("extra", renew=True))
            self.assertTrue(server.live_interest("1", renew=True))
        with mock.patch.object(server.time, "monotonic", return_value=110):
            self.assertTrue(server.live_interest("extra", renew=True))
            self.assertEqual(len(server.watchers), 1)


class UpdateSettingsTests(unittest.TestCase):
    def setUp(self):
        import threading
        from unittest.mock import patch
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.data = Path(folder.name)
        data = patch.object(server, "DATA", self.data)
        data.start()
        self.addCleanup(data.stop)
        http = server.ThreadingHTTPServer(("127.0.0.1", 0), server.Handler)
        threading.Thread(target=http.serve_forever, daemon=True).start()
        self.addCleanup(http.server_close)
        self.addCleanup(http.shutdown)
        self.url = f"http://127.0.0.1:{http.server_port}/api/updates"

    def post(self, body, kind="application/json"):
        import urllib.request, urllib.error
        try:
            with urllib.request.urlopen(urllib.request.Request(self.url, body, {"Content-Type": kind})) as r:
                return r.status
        except urllib.error.HTTPError as e:
            with e:
                return e.code

    def test_settings_are_left_for_the_updater(self):
        (self.data / "updater-seen").touch()
        self.assertTrue(server.updater_info()["auto"])
        self.assertEqual(self.post(b'{"auto": false}'), 200)
        self.assertEqual((self.data / "auto-update").read_text(), "off")
        self.assertFalse((self.data / "update-now").exists())
        self.assertEqual(self.post(b'{"now": true}'), 200)
        info = server.updater_info()
        self.assertTrue(info["requested"])
        self.assertFalse(info["auto"])
        self.assertEqual(self.post(b'{"auto": true}'), 200)
        self.assertTrue(server.updater_info()["auto"])

    def test_nothing_is_saved_without_an_updater_or_from_another_site(self):
        self.assertEqual(self.post(b'{"now": true}'), 409)
        (self.data / "updater-seen").touch()
        self.assertEqual(self.post(b'{"now": true}', "text/plain"), 415)
        for bad in (b"", b"no", b"[]", b" " * 2000):
            self.assertEqual(self.post(bad), 400, bad[:9])
        from unittest.mock import patch
        with patch.object(server, "is_stranger", return_value=True):
            self.assertEqual(self.post(b'{"now": true}'), 403)
        self.assertEqual([p.name for p in self.data.iterdir()], ["updater-seen"])

    def test_an_updater_that_went_quiet_is_not_offered_unless_it_is_busy(self):
        seen = self.data / "updater-seen"
        seen.touch()
        os.utime(seen, (time.time() - 600,) * 2)
        self.assertFalse(server.updater_info()["available"])
        (self.data / "updater-status").write_text(f"checking {int(time.time())}\n")
        self.assertTrue(server.updater_info()["available"])

class BorrowedArtworkTests(unittest.TestCase):
    def test_recordings_without_an_id_use_the_newest_one_of_the_same_game(self):
        from unittest.mock import patch
        cache = server.artwork.Cache(tempfile.gettempdir(), downloader=lambda _: b"")
        with patch.object(server, "GAME_APPS", {}), patch.object(server, "ARTWORK", cache), patch.object(cache, "_queue", mock.Mock()):
            old = [{"game": "The Finals", "start": 100, "steam_appid": None, "artwork_url": None},
                   {"game": "Modern Warfare 4", "start": 150, "steam_appid": None, "artwork_url": None}]
            new = [{"game": "The Finals", "start": 200, "steam_appid": 2073850, "artwork_url": "/artwork/steam/2073850.jpg"},
                   {"game": "The Finals", "start": 50, "steam_appid": 1, "artwork_url": "/artwork/steam/1.jpg"}]
            server.learn_apps(new)
            for m in old:
                server.borrow_artwork(m)
            self.assertEqual(old[0]["artwork_url"], "/artwork/steam/2073850.jpg")
            self.assertIsNone(old[0]["steam_appid"])  # the recording itself still says what was sent
            self.assertIsNone(old[1]["artwork_url"])
            cache.enabled = False
            off = {"game": "The Finals", "start": 100, "steam_appid": None, "artwork_url": None}
            server.borrow_artwork(off)
            self.assertIsNone(off["artwork_url"])

class ArtworkSettingTests(unittest.TestCase):
    """The Settings page switches artwork for everyone; GAME_ARTWORK=false on the server keeps it off."""
    def setUp(self):
        import threading
        from unittest.mock import patch
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.data = Path(folder.name)
        for name, value in (("DATA", self.data), ("ARTWORK", server.artwork.Cache(self.data / "artwork", downloader=lambda _: b"")),
                            ("ICONS", server.artwork.Cache(self.data / "icons", downloader=lambda _: b"", url_prefix="/artwork/steam-icons")),
                            ("ARTWORK_ALLOWED", True)):
            p = patch.object(server, name, value)
            p.start()
            self.addCleanup(p.stop)
        http = server.ThreadingHTTPServer(("127.0.0.1", 0), server.Handler)
        threading.Thread(target=http.serve_forever, daemon=True).start()
        self.addCleanup(http.server_close)
        self.addCleanup(http.shutdown)
        self.url = f"http://127.0.0.1:{http.server_port}/api/artwork"

    def post(self, body, kind="application/json"):
        import urllib.request, urllib.error
        try:
            with urllib.request.urlopen(urllib.request.Request(self.url, body, {"Content-Type": kind})) as r:
                return r.status
        except urllib.error.HTTPError as e:
            with e:
                return e.code

    def test_the_choice_is_saved_and_survives_a_restart(self):
        self.assertEqual(server.artwork_info(), {"allowed": True, "on": True})
        self.assertEqual(self.post(b'{"on": false}'), 200)
        self.assertEqual((self.data / "game-artwork").read_text(), "off")
        self.assertIsNone(server.ARTWORK.url(730))
        server.ARTWORK.enabled = True  # as at a restart, before the saved choice is read
        server.load_artwork_setting()
        self.assertFalse(server.ARTWORK.enabled)
        self.assertEqual(self.post(b'{"on": true}'), 200)
        server.load_artwork_setting()
        self.assertTrue(server.artwork_info()["on"])

    def test_the_server_setting_wins_and_bad_requests_change_nothing(self):
        for bad in (b'{"on": "no"}', b'{}', b'[]'):
            self.assertEqual(self.post(bad), 400, bad)
        self.assertEqual(self.post(b'{"on": false}', "text/plain"), 415)
        from unittest.mock import patch
        with patch.object(server, "is_stranger", return_value=True):
            self.assertEqual(self.post(b'{"on": false}'), 403)
        with patch.object(server, "ARTWORK_ALLOWED", False):
            server.ARTWORK.enabled = False
            self.assertEqual(self.post(b'{"on": true}'), 409)
            (self.data / "game-artwork").write_text("on")
            server.load_artwork_setting()
            self.assertEqual(server.artwork_info(), {"allowed": False, "on": False})
            (self.data / "game-artwork").unlink()
        self.assertEqual(list(self.data.iterdir()), [])

class NetworkTests(unittest.TestCase):
    def rows(self, losses=(100,100,100), starts=(1000,1100,7200)):
        return [{**match(t), 'server':f'34.126.176.219:{7000+i}', 'lost_packets':losses[i], 'spikes':0, 'worst_spike_ms':50} for i,t in enumerate(starts)]

    def test_groups_server_ip_across_ports_and_flags_repeated_loss(self):
        data=server.server_networks(self.rows())
        self.assertEqual(len(data),1)
        self.assertEqual(data[0]['count'],3)
        self.assertEqual(data[0]['sessions'],2)
        self.assertIn('Repeated packet loss',data[0]['flag_reasons'])

    def test_flags_require_exposure_sessions_and_a_majority_of_problem_matches(self):
        self.assertFalse(server.server_networks(self.rows(losses=(100,0,0)))[0]['flag_reasons'])
        self.assertFalse(server.server_networks(self.rows(starts=(1000,1100,1200)))[0]['flag_reasons'])
        self.assertFalse(server.server_networks(self.rows()[:2])[0]['flag_reasons'])
        short=[{**m,'minutes':1} for m in self.rows()]
        self.assertFalse(server.server_networks(short)[0]['flag_reasons'])
        self.assertFalse(server.server_networks(self.rows(),loss_limit=1000)[0]['flag_reasons'])

    def test_low_fps_alone_does_not_blame_server(self):
        rows=[{**m,'fps_avg':10} for m in self.rows(losses=(0,0,0))]
        data=server.server_networks(rows)
        self.assertEqual(data[0]['fps_avg'],10)
        self.assertFalse(data[0]['flag_reasons'])

    def test_network_http_endpoint_returns_selected_rules_and_history(self):
        import json, threading, urllib.request
        from unittest.mock import patch
        http = server.ThreadingHTTPServer(('127.0.0.1', 0), server.Handler)
        thread = threading.Thread(target=http.serve_forever, daemon=True)
        with patch.object(server, 'matches', return_value=[{**m, 'ping_samples': 10, 'ping_sum_ms': 220} for m in self.rows()]):
            thread.start()
            try:
                with urllib.request.urlopen(f'http://127.0.0.1:{http.server_port}/api/network?minimum=5&loss=100&spikes=200') as response:
                    result = json.load(response)
                self.assertEqual(result['rules'], {'minimum':5,'spikes':200,'loss':100})
                self.assertEqual(result['servers'][0]['server_ip'], '34.126.176.219')
                self.assertEqual(len(result['servers'][0]['recent_matches']), 3)
                self.assertFalse(result['servers'][0]['flag_reasons'])
                self.assertGreater(result['region_data']['networks'], 1000)
                self.assertEqual(result['servers'][0]['assessment']['status'],'watch')
                self.assertEqual(result['servers'][0]['network_metrics']['ping_ms'], 22)
                self.assertEqual(result['ping_tiers'][0]['ping_ms'], 22)
                self.assertEqual(result['ping_tiers'][0]['count'], 3)
            finally:
                http.shutdown(); http.server_close(); thread.join()


class AssessmentTests(unittest.TestCase):
    def rows(self, loss=200, peer_loss=0):
        rows=[]
        for session in range(3):
            base=1000+session*10000
            for offset in (0,700):
                rows.append({**match(base+offset), 'server':'1.1.1.1:1234', 'rx_packets':10000,'lost_packets':loss,'spikes':0})
            rows.append({**match(base+1400), 'server':'8.8.8.8:4321', 'rx_packets':10000,'lost_packets':peer_loss,'spikes':0})
        return rows

    def assess(self, rows):
        return next(s for s in server.server_networks(rows) if s['server_ip']=='1.1.1.1')['assessment']

    def test_repeated_server_specific_loss_supports_consider_blocking(self):
        a=self.assess(self.rows())
        self.assertEqual(a['status'],'avoid')
        self.assertEqual(a['high_loss_matches'],6)
        self.assertEqual(a['high_loss_sessions'],3)
        self.assertEqual(a['better_peer_sessions'],3)
        self.assertEqual(len(a['peer_matches']),3)

    def test_common_connection_issues_stay_watch(self):
        a=self.assess(self.rows(peer_loss=200))
        self.assertEqual(a['status'],'watch')
        self.assertEqual(a['better_peer_sessions'],0)
        self.assertEqual(a['broad_issue_sessions'],3)

    def test_no_peers_or_ping_is_not_an_automatic_penalty(self):
        rows=self.rows()
        self.assertEqual(self.assess(rows)['status'],'avoid') # no ping fields required
        for m in rows:
            m.update(ping_attempts=100,ping_samples=0,ping_sum_ms=0)
        self.assertEqual(self.assess(rows)['status'],'avoid')
        self.assertEqual(self.assess([m for m in rows if m['server'].startswith('1.')])['status'],'watch')

    def test_sparse_history_and_isolated_bad_match_do_not_recommend_blocking(self):
        rows=self.rows()
        self.assertEqual(self.assess(rows[:2])['status'],'insufficient')
        for m in rows[1:]: m['lost_packets']=0
        self.assertEqual(self.assess(rows)['status'],'watch')
        self.assertEqual(self.assess(self.rows(loss=0))['status'],'clear')

    def test_legacy_counts_can_warn_but_cannot_support_blocking(self):
        rows=self.rows()
        for m in rows: m.pop('rx_packets')
        self.assertEqual(self.assess(rows)['status'],'watch')
        for m in rows: m['lost_packets']=0
        self.assertEqual(self.assess(rows)['status'],'insufficient')

    def test_comparisons_require_same_game_session_profile_driver_and_nearby_time(self):
        for field,value in [('game','Other game'),('profile','undervolt'),('gpu_driver','B'),('start',999999)]:
            rows=self.rows()
            for m in rows:
                if m['server'].startswith('8.'):
                    m[field]=value
                    if field=='start': m['end']=value+600
            self.assertEqual(self.assess(rows)['status'],'watch',field)

    def test_mixed_peer_sessions_and_partial_capture_prevent_block_advice(self):
        rows=self.rows()
        for i,m in enumerate(rows):
            if m['server'].startswith('8.') and i>2: m['lost_packets']=100
        self.assertEqual(self.assess(rows)['status'],'watch')
        rows=self.rows()
        for i in range(8):
            rows.append({**match(1010+i), 'server':'1.1.1.1:1234', 'lost_packets':0})
        self.assertEqual(self.assess(rows)['status'],'watch')

    def test_bad_measurements_spikes_and_diagnostic_rules_do_not_create_advice(self):
        rows=self.rows(loss=0)
        for m in rows: m['spikes']=100000
        a=self.assess(rows)
        self.assertEqual(a['status'],'clear')
        b=next(s for s in server.server_networks(rows,minimum=100,spike_limit=100000,loss_limit=100000) if s['server_ip']=='1.1.1.1')['assessment']
        self.assertEqual(a,b)
        for m in rows: m['lost_packets']=float('nan')
        self.assertEqual(self.assess(rows)['status'],'insufficient')

    def test_conflicting_comparisons_within_sessions_do_not_support_avoidance(self):
        rows=self.rows()
        for session in range(3):
            rows.append({**match(1000+session*10000+7500), 'server':'9.9.9.9:1234', 'rx_packets':10000,'lost_packets':300})
        # Keep the session identifiers fixed to isolate conflicting in-session observations.
        ids={m['id']:(m['id']-1000)//10000 for m in rows}
        # Bring the conflicting matches within 90 minutes of a target observation.
        for m in rows:
            if m['server'].startswith('9.'): m['start']-=2500
        target=[m for m in rows if m['server'].startswith('1.')]
        a=server.server_assessment(target,rows,ids)
        self.assertEqual(a['status'],'watch')
        self.assertEqual(a['better_peer_sessions'],0)

    def test_assessment_copes_with_matches_from_before_and_after_pc_names(self):
        def match(mid, start, ip, lost):
            return {"id": mid, "start": start, "game": "G", "server": f"{ip}:1", "minutes": 10, "lost_packets": lost, "rx_packets": 10000 - lost}
        target = [match(1000, 1000, "1.1.1.1", 300), match("3000~LUMI", 3000, "1.1.1.1", 300)]
        peers = [match("4000~LUMI", 4000, "2.2.2.2", 0), match(2000, 2000, "2.2.2.2", 0)]
        a = server.server_assessment(target, target + peers, {m["id"]: 1 for m in target + peers})
        self.assertEqual(a["evidence_match_ids"], [1000, "3000~LUMI"])
        self.assertEqual(a["peer_match_ids"], [2000, "4000~LUMI"])

    def test_comparison_time_limit_applies_even_with_shared_session_id(self):
        rows=self.rows()
        target=[m for m in rows if m['server'].startswith('1.')]
        peers=[{**m,'start':m['start']+100000} for m in rows if m['server'].startswith('8.')]
        ids={m['id']:(m['id']-1000)//10000 for m in rows}
        a=server.server_assessment(target,target+peers,ids)
        self.assertEqual(a['compared_sessions'],0)
        self.assertEqual(a['status'],'watch')

    def test_metrics_preserve_zero_ping_and_missing_percentage(self):
        self.assertEqual(server.network_metrics([match(1000)])['loss_pct'],None)
        m={**match(1000),'rx_packets':9990,'lost_packets':10,'ping_attempts':10,'ping_samples':5,'ping_sum_ms':0}
        metrics=server.network_metrics([m])
        self.assertEqual(metrics,{'loss_pct':0.1,'ping_ms':0,'ping_coverage_pct':50,'ping_estimated':False})

    def test_estimated_ping_is_used_only_when_no_match_has_a_real_one(self):
        silent={**match(1000),'ping_attempts':20,'ping_samples':0,'ping_sum_ms':0}
        near={**match(1001),'ping_attempts':10,'ping_samples':8,'ping_sum_ms':1240,'ping_estimated':1}
        real={**match(1002),'ping_attempts':10,'ping_samples':10,'ping_sum_ms':300}
        metrics=server.network_metrics([silent,near])
        self.assertEqual((metrics['ping_ms'],metrics['ping_coverage_pct'],metrics['ping_estimated']),(155,80,True))
        metrics=server.network_metrics([silent,near,real])
        self.assertEqual((metrics['ping_ms'],metrics['ping_coverage_pct'],metrics['ping_estimated']),(30,33.3,False))


class PcTests(unittest.TestCase):
    def row(self, **tags):
        return dict(_time="2026-12-01T00:00:00Z", game="Test", minutes=10, stalls=0, **tags)

    def load(self, *rows):
        from unittest.mock import patch
        with patch.object(server, "flux", side_effect=lambda _: [dict(r) for r in rows]), patch.object(server, "DEFAULT_PC", "Lumi"):
            return server.matches(None), server.pcs()

    def test_two_pcs_starting_in_the_same_second_stay_separate(self):
        ms, pcs = self.load(self.row(), self.row(pc="Living room"))
        self.assertEqual([m["id"] for m in ms], [1796083200, "1796083200~Living room"])
        self.assertEqual(server.parse_match_id("1796083200~Living room"), (1796083200, "Living room"))
        self.assertEqual({p["name"] for p in pcs}, {"Lumi", "Living room"})
        self.assertEqual(len(server.sessions_of(ms)), 2)

    def test_untagged_history_joins_the_default_pc_whatever_its_case(self):
        _, pcs = self.load(self.row(), {**self.row(pc="LUMI"), "_time": "2026-12-02T00:00:00Z"})
        self.assertEqual([(p["name"], p["matches"]) for p in pcs], [("Lumi", 2)])

    def test_live_series_is_only_this_pcs_current_match(self):
        from unittest.mock import patch
        rows = [dict(_time=f"2026-12-01T00:{minute:02}:{second:02}Z", server=ip, fps=fps, **tags) for minute, second, ip, fps, tags in [
            (0, 0, "1.1.1.1:1", 1, {}), (5, 0, "2.2.2.2:1", 2, {}), (8, 0, "2.2.2.2:1", 3, {}), (8, 1, "2.2.2.2:1", 99, {"pc": "Other"}), (8, 1, "2.2.2.2:1", 4, {"pc": "LUMI"})]]
        with patch.object(server, "DEFAULT_PC", "Lumi"), patch.object(server, "flux", side_effect=lambda _: [dict(r) for r in rows]), \
                patch.object(server.time, "time", return_value=1796083682):
            self.assertEqual(server.live_series("Lumi", 10, 0), {"server": "2.2.2.2:1", "session_kind": "match", "game": None, "session_start_unix": None, "series": {"fps": [3, 4], "t": [1796083680, 1796083681], "session_kind": ["match", "match"], "spike": [0, 0], "pc_freeze": [0, 0]}})
            self.assertEqual(server.live_series("Lumi", 10, 1796083680)["series"]["fps"], [4])
            self.assertEqual(server.live_series("Nobody", 10, 0), {"server": None, "session_kind": None, "game": None, "session_start_unix": None, "series": {}})

    def test_names_that_look_like_numbers_stay_text(self):
        import io
        from unittest.mock import patch
        csv = b",result,table,pc,gpu_driver,fps_avg\r\n,_result,0,007,566.30,200\r\n\r\n"
        with patch.object(server.urllib.request, "urlopen", return_value=io.BytesIO(csv)):
            self.assertEqual(server.flux("x"), [{"pc": "007", "gpu_driver": "566.30", "fps_avg": 200}])

    def test_csv_export_keeps_telemetry_literal_for_spreadsheets(self):
        import csv
        import io
        dangerous = {**match(1000), "pc": "=PC()", "game": "+GAME()", "region": "-REGION()",
                     "server": "@SERVER()", "gpu_driver": "\tDRIVER", "profile": "\rPROFILE",
                     "version": "\nVERSION", "tags": ["=TAG()", "ordinary"], "note": "  =NOTE()"}
        ordinary = {**match(2000), "pc": "007", "game": "Normal game", "tags": ["one", "two"], "note": "memo"}
        rows = list(csv.DictReader(io.StringIO(server.export_csv([dangerous, ordinary]).decode("utf-8"))))
        self.assertEqual({key: rows[0][key] for key in ("pc", "game", "region", "server", "gpu_driver", "profile",
                                                         "version", "tags", "note")},
                         {"pc": "'=PC()", "game": "'+GAME()", "region": "'-REGION()", "server": "'@SERVER()",
                          "gpu_driver": "'\tDRIVER", "profile": "'\rPROFILE", "version": "'\nVERSION",
                          "tags": "'=TAG(); ordinary", "note": "'  =NOTE()"})
        self.assertEqual({key: rows[1][key] for key in ("pc", "game", "tags", "note", "fps_avg")},
                         {"pc": "007", "game": "Normal game", "tags": "one; two", "note": "memo", "fps_avg": "200"})

    def test_previous_session_must_match_pc_games_driver_and_profile(self):
        ms = [{**match(1000), "pc": "A"}, {**match(50000), "pc": "B"}, {**match(90000), "pc": "A"}]
        self.assertEqual(server.session_detail(ms, "90000")["previous"]["id"], 1000)
        ms[0]["gpu_driver"] = "older"
        self.assertIsNone(server.session_detail(ms, "90000")["previous"])
        self.assertIsNone(server.session_detail(ms, "1"))

    def test_comparison_by_pc_and_the_pcs_behind_each_row(self):
        ms = [{**match(1000), "pc": "A"}, {**match(2000), "pc": "B"}]
        self.assertEqual({r["name"] for r in server.comparison_data(ms, "pc", {})["rows"]}, {"A", "B"})
        self.assertEqual(server.comparison_data(ms, "driver", {})["rows"][0]["pcs"], ["A", "B"])


class ConnectionTests(unittest.TestCase):
    def test_rating_uses_lag_spikes_and_lost_packets(self):
        rate = lambda spikes, loss=0, minutes=10: server.connection({"minutes": minutes, "spikes": spikes, "loss_pct": loss})
        self.assertEqual([rate(4), rate(5), rate(15), rate(0, 0.4), rate(0, 0.5), rate(0, 2)], ["smooth", "some", "rough", "smooth", "some", "rough"])
        self.assertIsNone(rate(5, minutes=2))
        self.assertIsNone(server.connection({"minutes": 10}))  # no per-second rows

    def seconds(self, rates, gaps):
        """One row a second. gaps: {second: (server gap ms, longest frame ms)}."""
        return [{"t": 1000 + i, "rx_pps": r, "max_rx_gap_ms": gaps.get(i, (20, 10))[0], "max_frametime_ms": gaps.get(i, (20, 10))[1]} for i, r in enumerate(rates)]

    def marked(self, rates, gaps, **kw):
        rows = self.seconds(rates, gaps)
        server.mark_gaps(rows, **kw)
        return [i for i, r in enumerate(rows) if r["spike"]], [i for i, r in enumerate(rows) if r["pc_freeze"]]

    def test_only_gaps_that_stand_out_are_spikes(self):
        self.assertEqual(self.marked([60] * 60, {20: (149, 10), 30: (150, 10), 40: (250, 10)}), ([30, 40], []))
        # At 20 updates a second the usual wait is 50 ms, so 4x requires 200 ms to stand out.
        self.assertEqual(self.marked([20] * 60, {20: (180, 10), 30: (200, 10)}), ([30], []))

    def test_loading_rate_changes_and_pc_freezes_are_not_spikes(self):
        self.assertEqual(self.marked([60] * 60, {5: (300, 10), 50: (300, 10)}), ([], []))
        self.assertEqual(self.marked([60] * 30 + [30] * 30, {30: (300, 10)}), ([], []))
        self.assertEqual(self.marked([60] * 60, {30: (300, 290), 35: (300, 100)}), ([35], [30]))

    def test_a_match_in_progress_has_no_end_to_leave_out(self):
        self.assertEqual(self.marked([60] * 60, {5: (300, 10), 59: (300, 10)}, began=False, ended=False), ([5, 59], []))
        self.assertEqual(self.marked([60] * 60, {5: (300, 10), 59: (300, 10)}, ended=False), ([59], []))

    def test_history_is_read_once_and_split_by_pc_and_server(self):
        from unittest.mock import patch
        rows = [{**r, "server": "1.1.1.1:1", "pc": pc} for pc, gap in (("A", 200), ("B", 20)) for r in self.seconds([60] * 60, {30: (gap, 10)})]
        for r in rows:
            r["_time"] = datetime.fromtimestamp(r.pop("t"), timezone.utc).isoformat()
        ms = lambda: [{**match(1000), "id": f"1000~{pc}", "pc": pc, "end": 1060, "server": "1.1.1.1:1", "lost_packets": 36} for pc in "AB"]
        with patch.object(server, "QUALITY", {}), patch.object(server, "flux", side_effect=lambda _: [dict(r) for r in rows]) as flux:
            first, again = server.with_quality(ms()), server.with_quality(ms())
            self.assertEqual(flux.call_count, 1)
        self.assertEqual([(m["spikes"], m["worst_spike_ms"], m["loss_pct"]) for m in first], [(1, 200, 0.99), (0, 0, 0.99)])
        self.assertEqual(first, again)

    def regions(self, singapore):
        ms = []
        for i in range(4):
            start = 1000 + i * 20000
            ms.append({**match(start), "server": "1.1.1.1:1", "region": "Melbourne", "lost_packets": 1, "spikes": 0})
            ms.append({**match(start + 700), "server": "8.8.8.8:1", "region": "Singapore", "lost_packets": singapore[i], "spikes": 30})
        return {r["region"]: r for r in server.region_networks(ms)}

    def test_a_region_that_repeatedly_loses_packets_is_called_out(self):
        r = self.regions([40, 40, 40, 40])
        self.assertEqual(r["Singapore"]["finding"], {"region": "Melbourne", "lost_per_hour": 6, "count": 4, "worst_match_share": 25})
        self.assertIsNone(r["Melbourne"]["finding"])
        self.assertEqual((r["Singapore"]["rough"], r["Singapore"]["rated"]), (4, 4))

    def test_one_bad_match_is_not_a_regional_problem(self):
        self.assertIsNone(self.regions([500, 0, 0, 0])["Singapore"]["finding"])



class VersionTests(unittest.TestCase):
    def update(self, current, latest):
        with mock.patch.object(server, "VERSION", current), mock.patch.object(server, "latest_release", {"version": latest} if latest else {}):
            return server.version_info()["update"]

    def test_only_a_newer_release_is_an_update(self):
        self.assertEqual(self.update("0.9.0", "0.10.0"), {"version": "0.10.0"})
        for current, latest in (("0.10.0", "0.9.0"), ("0.6.0", "0.6.0"), ("", "0.6.0"), ("main", "0.6.0"), ("0.6.0", ""), ("0.6.0", "beta")):
            self.assertFalse(self.update(current, latest), (current, latest))


class ConnectTests(unittest.TestCase):
    def test_a_token_can_come_from_a_file_and_the_variable_wins(self):
        with tempfile.TemporaryDirectory() as d:
            file = Path(d) / "write"
            file.write_text("from-file\n")
            with mock.patch.dict(os.environ, {"T_FILE": str(file), "T": ""}):
                self.assertEqual(server.secret("T"), "from-file")
                os.environ["T"] = "from-env"
                self.assertEqual(server.secret("T"), "from-env")
            with mock.patch.dict(os.environ, {"T_FILE": str(file) + "-missing"}):
                self.assertEqual(server.secret("T"), "")

    def test_browser_connection_info_never_contains_database_tokens(self):
        with mock.patch.object(server, "WRITE_TOKEN", "write"), mock.patch.object(server, "TOKEN", "read"):
            self.assertEqual(server.connect_info(), {"org": "home", "bucket": "hopwatch"})
            self.assertNotIn("token", server.connect_info())

    def test_database_write_token_is_not_an_upload_token(self):
        tokens = mock.Mock()
        tokens.verify_token.return_value = None
        with mock.patch.object(server, "WRITE_TOKEN", "write"), mock.patch.object(server, "get_store", return_value=tokens):
            self.assertIsNone(server.authenticate_ingest("Token write"))
        tokens.verify_token.assert_called_once_with("write")


class BenchmarkTests(unittest.TestCase):
    ROWS = [
        dict(_time="2026-10-29T08:00:00Z", test="Steel Nomad", score=6890.0, gpu="AMD Radeon RX 9070 XT", upgrade_key="secret"),
        dict(_time="2026-11-18T08:00:00Z", test="Steel Nomad", score=7012.0, gpu_driver="26.10.1", tuning_status="available", tuning_factory="true", end_unix=1795000160),
        dict(_time="2026-12-02T08:00:00Z", pc="Living room", test="Steel Nomad", score=4630.0, gpu_driver="566.36"),
        dict(_time="2026-12-05T08:00:00Z", test="Steel Nomad", score=7181.0, gpu_driver="26.11.1", tuning_status="available", tuning_factory="false",
             tuning_voltage_mv=-60, tuning_default_voltage_mv=0),
        dict(_time="2026-12-06T08:00:00Z", test="Port Royal", score=15857.0, graphics_test_1_fps=73.41),
        dict(_time="2026-12-07T08:00:00Z", test="Time Spy"),  # no score: left out
    ]

    def runs(self, params=None):
        with mock.patch.object(server, "flux", return_value=[dict(r) for r in self.ROWS]):
            return server.benchmarks(params or {})

    def test_runs_carry_driver_and_tuning_or_say_they_were_not_recorded(self):
        runs = {r["start"]: r for r in self.runs()["runs"]}
        old, stock, nvidia, undervolt = (runs[server.to_unix(r["_time"])] for r in self.ROWS[:4])
        self.assertEqual((old["gpu_driver"], old["profile"]), ("Not recorded", "Not recorded"))
        self.assertEqual((stock["gpu_driver"], stock["profile"], stock["end"]), ("26.10.1", "Stock", 1795000160))
        self.assertEqual((nvidia["pc"], nvidia["profile"]), ("Living room", "unlabelled"))
        self.assertEqual(undervolt["profile"], "UV")
        self.assertNotIn("upgrade_key", old)
        self.assertEqual(len(runs), 5)

    def test_summary_is_per_test_newest_first_with_setups(self):
        d = self.runs()
        self.assertEqual(d["tests"], ["Port Royal", "Steel Nomad"])
        port, nomad = d["summary"]
        self.assertEqual((port["test"], nomad["test"]), ("Port Royal", "Steel Nomad"))
        self.assertEqual((nomad["runs"], nomad["latest"]["score"], nomad["best"]["score"]), (4, 7181.0, 7181.0))
        self.assertEqual([s["gpu_driver"] for s in nomad["setups"]], ["26.11.1", "566.36", "26.10.1", "Not recorded"])

    def test_filters_by_pc_and_test(self):
        d = self.runs({"pc": ["Living room"]})
        self.assertEqual([r["score"] for r in d["runs"]], [4630.0])
        d = self.runs({"test": ["Port Royal"]})
        self.assertEqual(d["tests"], ["Port Royal", "Steel Nomad"])
        self.assertEqual([r["test"] for r in d["runs"]], ["Port Royal"])


class PingTierTests(unittest.TestCase):
    def test_ping_tiers_computes_network_metrics_without_key_error(self):
        matches = [
            {"id": "m1", "session_kind": "match", "minutes": 12.0, "fps_avg": 190.0, "fps_1pct_low": 140.0,
             "pm_pc_latency_ms_avg": 14.0, "spikes": 1, "ping_samples": 10, "ping_sum_ms": 220.0,
             "ping_estimated": False, "rx_packets": 999, "lost_packets": 1, "connection": "smooth"},
            {"id": "m2", "session_kind": "match", "minutes": 10.0, "fps_avg": 175.0, "fps_1pct_low": 120.0,
             "pm_pc_latency_ms_avg": 18.0, "spikes": 8, "ping_samples": 10, "ping_sum_ms": 920.0,
             "ping_estimated": True, "rx_packets": 980, "lost_packets": 20, "connection": "rough"},
            {"id": "p1", "session_kind": "play", "minutes": 30.0, "fps_avg": 200.0,
             "ping_samples": 10, "ping_sum_ms": 150.0},
        ]
        tiers = server.ping_tiers(matches)
        self.assertEqual([t["tier"] for t in tiers], ["low", "high"])
        low, high = tiers
        self.assertAlmostEqual(low["ping_ms"], 22.0)
        self.assertFalse(low["ping_estimated"])
        self.assertAlmostEqual(low["loss_pct"], 0.1)
        self.assertEqual((low["rough"], low["rated"]), (0, 1))
        self.assertAlmostEqual(high["ping_ms"], 92.0)
        self.assertTrue(high["ping_estimated"])
        self.assertAlmostEqual(high["loss_pct"], 2.0)
        self.assertEqual((high["rough"], high["rated"]), (1, 1))


if __name__ == "__main__":
    unittest.main()
