import http.client
import importlib.util
import json
import tempfile
import threading
import time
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

    def test_scoped_ingest_budget_is_atomic_and_survives_reopen(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "playscope.sqlite3"
            st = server.store_mod.Store(path)
            accepted = st.reserve_ingest("friend", 8, 1, {"series-a"}, {"field-a"},
                                         max_bytes=10, max_points=2, max_series=2, max_fields=2, now=172801)
            self.assertEqual(accepted, {"allowed": True, "retry_after": 0})
            st.release_ingest("friend", 8, 1, now=172801)
            self.assertTrue(st.reserve_ingest(
                "friend", 10, 1, {"series-a"}, {"field-a"},
                max_bytes=10, max_points=2, max_series=2, max_fields=2, now=172802
            )["allowed"])
            denied = st.reserve_ingest("friend", 1, 1, {"series-b"}, {"field-b"},
                                       max_bytes=10, max_points=2, max_series=2, max_fields=2, now=172802)
            self.assertFalse(denied["allowed"])
            st.close()

            reopened = server.store_mod.Store(path)
            self.assertFalse(reopened.reserve_ingest(
                "friend", 1, 1, {"series-a"}, {"field-a"},
                max_bytes=10, max_points=2, max_series=2, max_fields=2, now=172803
            )["allowed"])
            self.assertTrue(reopened.reserve_ingest(
                "friend", 8, 1, {"series-a"}, {"field-a"},
                max_bytes=10, max_points=2, max_series=2, max_fields=2, now=259201
            )["allowed"])
            reopened.close()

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
                    for path in ("/api/pcs", "/api/search", "/api/health", "/api/connect"):
                        c.request("GET", path)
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

    def test_recording_details_requires_scoped_agent_or_dashboard_auth(self):
        with tempfile.TemporaryDirectory() as tmp:
            data = Path(tmp)
            auth = server.auth_mod.Auth("s3cret!", data)
            httpd, port = _start_server()
            try:
                with mock.patch.object(server, "AUTH", auth), mock.patch.object(server, "DATA", data), \
                     mock.patch.object(server, "WRITE_TOKEN", "server-write-token"), \
                     mock.patch.object(server, "recording_details", return_value={"on": True, "details": {"map": "Monaco"}, "synced": 123}) as details:
                    store = server.get_store()
                    created = store.create_token("Desk", pc="Desk")
                    token = created["token"]
                    c = http.client.HTTPConnection("127.0.0.1", port, timeout=5)

                    def get(path, headers=None):
                        c.request("GET", path, headers=headers or {})
                        response = c.getresponse()
                        return response.status, json.loads(response.read())

                    path = "/api/recording-details?start=100&end=200&pc=Desk"
                    self.assertEqual(get(path)[0], 401)
                    self.assertEqual(get(path, {"Authorization": "Token wrong"})[0], 401)
                    self.assertEqual(get(path.replace("pc=Desk", "pc=Other"), {"Authorization": f"Token {token}"})[0], 403)
                    self.assertEqual(get("/api/recording-details?start=100&end=200", {"Authorization": f"Token {token}"})[0], 400)
                    details.assert_not_called()

                    code, body = get(path, {"Authorization": f"Token {token}"})
                    self.assertEqual((code, body["details"]["map"]), (200, "Monaco"))
                    self.assertEqual(get(path.replace("pc=Desk", "pc=Other"), {"Authorization": "Token server-write-token"})[0], 401)
                    cookie = auth.cookie_header(auth.issue_token()).split(";", 1)[0]
                    self.assertEqual(get("/api/recording-details?start=100&end=200", {"Cookie": cookie})[0], 200)

                    self.assertTrue(store.revoke_token(created["id"]))
                    self.assertEqual(get(path, {"Authorization": f"Token {token}"})[0], 401)
                    self.assertEqual(details.call_count, 2)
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
                    now = int(time.time())

                    # Even if client is treated as a stranger, valid token succeeds on /api/ingest.
                    with mock.patch.object(server, "is_stranger", return_value=True):
                        c.request("POST", "/api/ingest",
                                  body=f'hopwatch_second,pc=Spoofed,game=Finals fps=120 {now}\n'.encode(),
                                  headers={"Authorization": f"Token {tok}", "Content-Type": "text/plain"})
                        r = c.getresponse()
                        self.assertEqual(r.status, 204)
                        r.read()
                        self.assertEqual(captured[-1], f'hopwatch_second,game=Finals,pc=Alex fps=120 {now}\n'.encode())

                        # Bad measurement rejected.
                        c.request("POST", "/api/ingest",
                                  body=f'evil_metric,pc=Alex x=1 {now}\n'.encode(),
                                  headers={"Authorization": f"Token {tok}", "Content-Type": "text/plain"})
                        self.assertEqual(c.getresponse().status, 400)

                        # Bad token rejected.
                        c.request("POST", "/api/ingest",
                                  body=f'hopwatch_second fps=100 {now}\n'.encode(),
                                  headers={"Authorization": "Token nope", "Content-Type": "text/plain"})
                        self.assertEqual(c.getresponse().status, 401)
                    c.close()
            finally:
                httpd.shutdown()
                httpd.server_close()

    def test_scoped_ingest_rejects_schema_timestamp_and_precision_bypasses(self):
        now = 1_800_000_000
        valid = f'hopwatch_second,pc=Spoofed,game=Finals,server=offline fps=120,pm_frames=1i {now}'.encode()
        payload, points, series, field_keys = server._validated_ingest(valid, "Alex", scoped=True, now=now)
        self.assertEqual(points, 1)
        self.assertEqual(len(series), 1)
        self.assertEqual(len(field_keys), 2)
        self.assertIn(b",pc=Alex ", payload)

        bad = [
            f'hopwatch_second,game=Finals,attacker=value fps=120 {now}',
            f'hopwatch_second,game=Finals arbitrary_field=1i {now}',
            f'hopwatch_second,game=Finals fps=120 {now - server.MAX_SCOPED_PAST_SECONDS - 1}',
        ]
        for line in bad:
            with self.assertRaises(server.BadRequest):
                server._validated_ingest(line.encode(), "Alex", scoped=True, now=now)
        with self.assertRaises(server.BadRequest):
            server._validated_ingest(valid, "Alex", scoped=True, precision="ns", now=now)

    def test_scoped_tuning_and_rolling_samples(self):
        now = 1_800_000_000
        samples = "|".join(str(now-i) + ",12.123" * len(server.stability.SENSORS) for i in reversed(range(90)))
        rows = [
            f'hopwatch_match,game=Game tuning_checks="2",tuning_device_id="7550",frame_sd_ms=2,aligned_seconds=60i {now}',
            f'hopwatch_benchmark,test=Nomad attribution="Observed",score=7421,gpu_load_avg=95,gpu_power_avg=280 {now}',
            f'playscope_stability,pc=Spoofed samples="{samples}",events="{now},display,2",recovered=1i,last_unix={now}i {now}',
        ]
        payload, points, _, _ = server._validated_ingest("\n".join(rows).encode(), "Desk", scoped=True, now=now)
        self.assertEqual(points, 3)
        self.assertEqual(payload.count(b"pc=Desk"), 3)
        for line in (rows[-1].replace("samples=", "private="), rows[-1].replace(samples, samples + "|1,2"),
                     rows[-1].replace("12.123", "secret"), rows[1].replace("score=", "write_gpu=")):
            with self.assertRaises(server.BadRequest):
                server._validated_ingest(line.encode(), "Desk", scoped=True, now=now)

    def test_scoped_ingest_gate_limits_rate_and_concurrency(self):
        gate = server._IngestGate()
        self.assertEqual(gate.begin("friend", now=0), 0)
        self.assertEqual(gate.begin("friend", now=0), 2)
        gate.end("friend")
        for _ in range(11):
            self.assertEqual(gate.begin("friend", now=0), 0)
            gate.end("friend")
        self.assertEqual(gate.begin("friend", now=0), 2)
        self.assertEqual(gate.begin("friend", now=2), 0)
        gate.end("friend")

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


class ReliabilityTests(unittest.TestCase):
    def test_latest_recording_uses_end_time_after_filtering_and_hiding(self):
        rows = [
            dict(id="1~A", start=1, end=80, game="Solo", pc="A", session_kind="play", note="private"),
            dict(id="2~B", start=2, end=60, game="Arena", pc="B", spikes=0),
            dict(id="3~B", start=3, end=90, game="Arena", pc="B", hidden=True),
        ]
        def latest(**filters):
            selected, _ = server.selection({k: [v] for k, v in filters.items()}, rows)
            return server.latest_recording(selected)

        self.assertEqual(latest()["id"], "1~A")
        self.assertNotIn("note", latest())
        self.assertEqual(latest(kind="match")["spikes"], 0)
        self.assertEqual(latest(pc="B", game="Arena")["id"], "2~B")
        self.assertIsNone(latest(game="Absent"))

    def test_pc_pin_preserves_escaped_names_and_quoted_fields(self):
        line = rb'hopwatch_match,pc=Living\ room,game=The\ Finals,region=A\,B\=C gpu="Two, words",fps=144 123'
        self.assertEqual(server._validate_and_scope_lines(line, "Alex, PC"),
                         rb'hopwatch_match,game=The\ Finals,region=A\,B\=C,pc=Alex\,\ PC gpu="Two, words",fps=144 123' + b"\n")
        self.assertEqual(server._validate_and_scope_lines(line), line + b"\n")
        with self.assertRaises(server.BadRequest):
            server._validate_and_scope_lines(rb'hopwatch_match,game=The\ Finals', "Alex")

    def test_filtered_session_stays_together_across_hidden_and_other_games(self):
        def match(t, game, **extra):
            return dict(id=t, start=t, end=t+600, minutes=10, pc="Desk", game=game,
                        gpu_driver="A", profile="Stock", **extra)
        ms = [match(1000, "Other", hidden=True), match(2000, "Apex"), match(4000, "Other"),
              match(6000, "Apex"), match(7000, "Apex", session_kind="play")]
        params = {"game": ["Apex"], "kind": ["match"]}
        selected, _ = server.selection(params, ms)
        sessions = server.sessions_of(ms, {m["id"] for m in selected})
        self.assertEqual(len(sessions), 1)
        self.assertEqual((sessions[0]["id"], sessions[0]["start"], sessions[0]["end"]), (1000, 2000, 6600))
        detail = server.session_detail(ms, "1000", params)
        self.assertEqual(detail["matches"], selected)
        self.assertEqual(server.session_detail(ms, "1000")["count"], 4)
        self.assertEqual(server.session_detail(ms, "6000", params)["count"], 1)

    def test_delete_retries_after_seconds_and_preserves_adjacent_recordings(self):
        summary = dict(_time="2026-12-01T00:00:00Z", pc="Desk", game="The Finals",
                       minutes=1, server="offline", session_kind="play")
        start = server.to_unix(summary["_time"])
        mid = f"{start}~Desk"
        seconds = [dict(_time=f"2026-12-01T00:01:0{i}Z", session_start_unix=t)
                   for i, t in enumerate([start, start, start + 62])]
        def query(q):
            return [dict(summary)] if "hopwatch_match" in q else seconds
        with tempfile.TemporaryDirectory() as tmp, mock.patch.object(server, "DATA", Path(tmp)), \
             mock.patch.object(server, "flux", side_effect=query), \
             mock.patch.object(server, "_influx_delete", side_effect=[None, OSError("offline"), None]) as delete:
            server.get_store().set_meta(mid, note="keep until complete")
            self.assertEqual(server.delete_match(mid)[0], 502)
            self.assertEqual(server.get_store().get_meta(mid)["note"], "keep until complete")
            self.assertEqual(delete.call_args_list[0].args[:2], (start + 60, start + 62))
            self.assertIn('pc="Desk"', delete.call_args_list[0].args[2])
            self.assertIn('hopwatch_match', delete.call_args_list[1].args[2])
            seconds.clear()
            self.assertEqual(server.delete_match(mid)[0], 200)
            self.assertFalse(server.get_store().get_meta(mid)["note"])
            server.get_store().close()

    def test_real_delete_request_uses_utc_and_the_write_token(self):
        with mock.patch.object(server, "WRITE_TOKEN", "test-write"), \
             mock.patch.object(server.urllib.request, "urlopen") as send:
            server._influx_delete(1000, 1001, '_measurement="hopwatch_match"')
            request = send.call_args.args[0]
            self.assertIn("/api/v2/delete?", request.full_url)
            self.assertEqual(request.get_header("Authorization"), "Token test-write")
            self.assertEqual(json.loads(request.data)["stop"], "1970-01-01T00:16:40.999999999Z")


class HealthTests(unittest.TestCase):
    def test_idle_check_ins_expire_without_creating_live_recordings(self):
        with mock.patch.object(server, "HEARTBEATS", {}), mock.patch.object(server, "flux", return_value=[]), \
             mock.patch.object(server.time, "time", return_value=1000) as now:
            server.remember_agent("Desk", {})
            now.return_value += 29
            server.remember_agent("Laptop", {})
            self.assertEqual(server.connected_pcs(), ["Desk", "Laptop"])
            self.assertEqual(server.live()["pcs"], [])
            now.return_value += 1
            self.assertEqual(server.connected_pcs(), ["Laptop"])
            now.return_value += 30
            self.assertEqual(server.connected_pcs(), [])

    def test_visible_history_and_bounded_heartbeats(self):
        rows = [{"pc":"Desk", "id":1, "end":10, "game":"A", "fps_avg":120},
                {"pc":"Desk", "id":2, "end":12, "game":"Hidden", "hidden":True}]
        with mock.patch.object(server, "HEARTBEATS", {}), mock.patch.object(server, "recorded", return_value=rows), \
             mock.patch.object(server, "flux", return_value=[]):
            for n in range(260):
                server.remember_agent(str(n), {})
            self.assertEqual(len(server.HEARTBEATS), 256)
            for info in server.HEARTBEATS.values():
                info["seen"] -= 86401
            server.remember_agent("Desk", {"collector":["0.16.0"], "queued":["0"], "uploaded":["123"]})
            pc, = server.health_info()["pcs"]
            self.assertEqual((pc["id"], pc["collector"], pc["queued"], pc["uploaded"]), (1, "0.16.0", 0, 123))
            self.assertTrue(pc["sensors"]["Frame rate"])
            self.assertFalse(pc["sensors"]["Frame timing"])
            server.remember_agent("Desk", {"collector":["<invalid>"], "queued":["-1"], "uploaded":["9"*15]})
            pc, = server.health_info()["pcs"]
            for key in ("collector", "queued", "uploaded"):
                self.assertIsNone(pc[key])

    def test_unavailable_database_keeps_installation_reports(self):
        with tempfile.TemporaryDirectory() as tmp, mock.patch.object(server, "DATA", Path(tmp)), \
             mock.patch.object(server.influx, "query_flux", side_effect=OSError("offline")):
            (Path(tmp) / "last-backup").write_text("12345 120")
            (Path(tmp) / "db-size").write_text("bad input")
            health = server.health_info()
            self.assertTrue(health["history_unavailable"])
            self.assertEqual(health["database"], "Unavailable")
            self.assertEqual(health["backup"], {"at":12345, "bytes":120*1024})
            self.assertIsNone(health["storage"])
            self.assertIsNone(health["retention"])

    def test_ping_tiers_keep_sample_counts_separate(self):
        row = dict(ping_samples=2, ping_sum_ms=20, minutes=10)
        tier, = server.ping_tiers([dict(row, spikes=0), dict(row, ping_estimated=True, pm_pc_latency_ms_avg=9)])
        self.assertEqual((tier["count"],tier["timed"],tier["latency_count"],tier["estimates"]), (2,1,1,1))
        self.assertFalse(tier["ping_estimated"])


class InsightsTests(unittest.TestCase):
    def test_multiple_changes_are_reported_once(self):
        rows = [dict(start=i, pc="Desk", game="Apex", minutes=10, version="1.0",
                     gpu_driver="A" if i < 3 else "B", profile="Stock" if i < 3 else "UV",
                     fps_avg=100 if i < 3 else 120) for i in range(6)]
        found = server.insights_mod.generate(rows)
        self.assertEqual([i["kind"] for i in found], ["combined_fps"])
        self.assertIn("driver and tuning profile", found[0]["detail"])
        self.assertIn("3 vs 3", found[0]["evidence"])
        rows[0]["fps_avg"] = None
        self.assertIn("Small sample · 3 vs 2", server.insights_mod.generate(rows)[0]["evidence"])
        for row in rows:
            row.update(profile="Stock", version=row["gpu_driver"])
        self.assertEqual([i["kind"] for i in server.insights_mod.generate(rows)], ["combined_fps"])

    def test_peak_identifies_the_hottest_recording_for_each_sensor(self):
        rows = [dict(id=1, start=10, pc="Desk", game="Apex", gpu_hotspot_max=105, cpu_temp_max=94),
                dict(id=2, start=20, pc="Den", game="Other", gpu_hotspot_max=96, cpu_temp_max=99)]
        alerts = {a["kind"]: (a["pc"], a["game"], a["recording_id"], a["latest"])
                  for a in server.insights_mod.generate(rows)}
        self.assertEqual(alerts["thermal_gpu"], ("Desk", "Apex", 1, 10))
        self.assertEqual(alerts["thermal_cpu"], ("Den", "Other", 2, 20))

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
