import http.client
import importlib.util
import json
import tempfile
import threading
import unittest
from pathlib import Path
from unittest import mock

WEB = Path(__file__).parents[1]
spec = importlib.util.spec_from_file_location("playscope_server_imp", WEB / "server.py")
server = importlib.util.module_from_spec(spec)
spec.loader.exec_module(server)
server.ICONS.enabled = False


def _start_server():
    httpd = server.ThreadingHTTPServer(("127.0.0.1", 0), server.Handler)
    t = threading.Thread(target=httpd.serve_forever, daemon=True)
    t.start()
    return httpd, httpd.server_address[1]


class StoreAndAuthTests(unittest.TestCase):
    def test_store_persists_quality_meta_and_tokens(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "playscope.sqlite3"
            st = server.store_mod.Store(path)
            st.save_quality({"1000": (1600, {"spikes": 2, "loss_pct": 0.1})})
            st.set_meta("1000", note="DLSS Quality", tags=["UV", "uv", "new router"], hidden=True)
            created = st.create_token("Friend PC", pc="Alex")
            st.close()

            st2 = server.store_mod.Store(path)
            self.assertEqual(st2.load_quality(), {"1000": {"spikes": 2, "loss_pct": 0.1}})
            meta = st2.get_meta("1000")
            self.assertEqual(meta["note"], "DLSS Quality")
            self.assertEqual(meta["tags"], ["UV", "new router"])
            self.assertTrue(meta["hidden"])
            self.assertEqual(st2.verify_token(created["token"])["pc"], "Alex")
            self.assertTrue(st2.revoke_token(created["id"]))
            self.assertIsNone(st2.verify_token(created["token"]))
            st2.close()

    def test_optional_password_auth_protects_dashboard_and_allows_agent(self):
        with tempfile.TemporaryDirectory() as tmp:
            a = server.auth_mod.Auth("s3cret!", Path(tmp))
            self.assertTrue(a.enabled)
            self.assertFalse(a.check_password("wrong"))
            self.assertTrue(a.check_password("s3cret!"))
            tok = a.issue_token(now=1000)
            self.assertTrue(a.verify_token(tok, now=1001))
            self.assertFalse(a.verify_token(tok, now=1000 + server.auth_mod.SESSION_TTL + 1))

            httpd, port = _start_server()
            try:
                with mock.patch.object(server, "AUTH", a), mock.patch.object(server, "DATA", Path(tmp)):
                    c = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
                    c.request("GET", "/api/pcs")
                    self.assertEqual(c.getresponse().status, 401)
                    c.request("GET", "/")
                    r = c.getresponse()
                    self.assertEqual(r.status, 302)
                    self.assertEqual(r.getheader("Location"), "/login")
                    r.read()
                    # Agent heartbeat stays reachable without browser cookie.
                    c.request("GET", "/api/agent?pc=Desk")
                    self.assertEqual(c.getresponse().status, 200)
                    # Login issues session cookie.
                    c.request("POST", "/api/auth/login", body=json.dumps({"password": "s3cret!"}),
                              headers={"Content-Type": "application/json"})
                    r = c.getresponse()
                    self.assertEqual(r.status, 200)
                    cookie = r.getheader("Set-Cookie").split(";", 1)[0]
                    r.read()
                    with mock.patch.object(server, "flux", return_value=[]):
                        c.request("GET", "/api/pcs", headers={"Cookie": cookie})
                        self.assertEqual(c.getresponse().status, 200)
                    c.close()
            finally:
                httpd.shutdown()
                httpd.server_close()


class IngestAndMetaApiTests(unittest.TestCase):
    def test_proxied_ingest_validates_tokens_and_pins_pc(self):
        with tempfile.TemporaryDirectory() as tmp:
            httpd, port = _start_server()
            captured = []
            try:
                with mock.patch.object(server, "DATA", Path(tmp)), \
                     mock.patch.object(server, "WRITE_TOKEN", "server-write-tok"), \
                     mock.patch.object(server.influx, "write_lines", side_effect=lambda *a, **kw: (captured.append(a[4]), 204)[1]):
                    # Create a revocable friend token pinned to pc=Alex.
                    c = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
                    c.request("POST", "/api/tokens", body=json.dumps({"label": "Alex", "pc": "Alex"}),
                              headers={"Content-Type": "application/json"})
                    r = c.getresponse()
                    self.assertEqual(r.status, 201)
                    tok = json.loads(r.read())["token"]

                    # Even if client is treated as a stranger, valid token succeeds on /api/ingest.
                    with mock.patch.object(server, "is_stranger", return_value=True):
                        c.request("POST", "/api/ingest",
                                  body=b'hopwatch_second,pc=Spoofed,game=Finals fps=120 1700000000\n',
                                  headers={"Authorization": f"Token {tok}", "Content-Type": "text/plain"})
                        r = c.getresponse()
                        self.assertEqual(r.status, 204)
                        r.read()
                        self.assertEqual(captured[-1], b'hopwatch_second,game=Finals,pc=Alex fps=120 1700000000\n')

                        # Bad measurement rejected.
                        c.request("POST", "/api/ingest",
                                  body=b'evil_metric,pc=Alex x=1 1700000000\n',
                                  headers={"Authorization": f"Token {tok}", "Content-Type": "text/plain"})
                        self.assertEqual(c.getresponse().status, 400)

                        # Bad token rejected.
                        c.request("POST", "/api/ingest",
                                  body=b'hopwatch_second fps=100 1700000000\n',
                                  headers={"Authorization": "Token nope", "Content-Type": "text/plain"})
                        self.assertEqual(c.getresponse().status, 401)
                    c.close()
            finally:
                httpd.shutdown()
                httpd.server_close()

    def test_match_meta_filter_and_export(self):
        with tempfile.TemporaryDirectory() as tmp:
            httpd, port = _start_server()
            rows = [
                {"_time": "2026-12-01T10:00:00Z", "end_unix": 1796119800, "minutes": 10, "game": "The Finals",
                 "pc": "Desk", "gpu_driver": "26.1", "profile": "Stock", "profile_source": "app", "fps_avg": 210},
                {"_time": "2026-12-01T11:00:00Z", "end_unix": 1796123400, "minutes": 10, "game": "The Finals",
                 "pc": "Desk", "gpu_driver": "26.1", "profile": "UV", "profile_source": "app", "fps_avg": 225},
            ]
            mid1 = f"{server.to_unix(rows[0]['_time'])}~Desk"
            mid2 = f"{server.to_unix(rows[1]['_time'])}~Desk"
            try:
                with mock.patch.object(server, "DATA", Path(tmp)), \
                     mock.patch.object(server, "flux", side_effect=lambda q: [dict(r) for r in rows] if "hopwatch_match" in q else []):
                    c = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
                    # Tag and hide first match; tag second.
                    c.request("POST", f"/api/match/{mid1}/meta", body=json.dumps({"note": "test run", "tags": ["test"], "hidden": True}),
                              headers={"Content-Type": "application/json"})
                    self.assertEqual(c.getresponse().status, 200)
                    c.request("POST", f"/api/match/{mid2}/meta", body=json.dumps({"note": "clean UV", "tags": ["undervolt"]}),
                              headers={"Content-Type": "application/json"})
                    self.assertEqual(c.getresponse().status, 200)

                    # Default listing excludes hidden match and exposes tag choices.
                    c.request("GET", "/api/matches?days=all")
                    body = json.loads(c.getresponse().read())
                    self.assertEqual([m["id"] for m in body["matches"]], [mid2])
                    self.assertEqual(body["tags"], ["undervolt"])

                    # CSV export includes note and tags.
                    c.request("GET", "/api/export?format=csv&days=all")
                    r = c.getresponse()
                    self.assertEqual(r.status, 200)
                    csv_text = r.read().decode("utf-8")
                    self.assertIn("clean UV", csv_text)
                    self.assertIn("undervolt", csv_text)
                    self.assertNotIn("test run", csv_text)
                    c.close()
            finally:
                httpd.shutdown()
                httpd.server_close()


class InsightsTests(unittest.TestCase):
    def test_detects_driver_fps_regression_and_thermal_warning(self):
        ms = [
            {"id": 1, "start": 1000, "end": 1600, "minutes": 10, "pc": "Desk", "game": "The Finals",
             "gpu_driver": "26.1", "profile": "Stock", "fps_avg": 200, "gpu_hotspot_max": 82},
            {"id": 2, "start": 2000, "end": 2600, "minutes": 10, "pc": "Desk", "game": "The Finals",
             "gpu_driver": "26.1", "profile": "Stock", "fps_avg": 204, "gpu_hotspot_max": 83},
            {"id": 3, "start": 3000, "end": 3600, "minutes": 10, "pc": "Desk", "game": "The Finals",
             "gpu_driver": "26.2", "profile": "Stock", "fps_avg": 170, "gpu_hotspot_max": 97},
            {"id": 4, "start": 4000, "end": 4600, "minutes": 10, "pc": "Desk", "game": "The Finals",
             "gpu_driver": "26.2", "profile": "Stock", "fps_avg": 172, "gpu_hotspot_max": 98},
        ]
        found = server.insights_mod.generate(ms)
        kinds = {i["kind"] for i in found}
        self.assertIn("gpu_driver_fps", kinds)
        self.assertIn("thermal_gpu", kinds)


if __name__ == "__main__":
    unittest.main()
