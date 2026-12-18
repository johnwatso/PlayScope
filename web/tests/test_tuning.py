import tempfile
import unittest
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import store
import tuning as t


def run(i, voltage=0, **kwargs):
    return dict(
        dict(
            id=i,
            start=1000 * i,
            end=1000 * i + 600,
            pc="Desk",
            game="Game",
            version="3",
            gpu_driver="24.2",
            gpu="Radeon RX 9070 XT",
            tuning_status="available",
            tuning_voltage_mv=voltage,
            tuning_default_voltage_mv=0,
            tuning_factory=voltage == 0,
            minutes=10,
            fps_avg=200,
            display=dict(width=1920, height=1080, mixed=False),
        ),
        **kwargs,
    )


class Tuning(unittest.TestCase):
    def setUp(self):
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        self.db = store.Store(Path(d.name) / "test.sqlite")
        self.addCleanup(self.db.close)

    def test_identity(self):
        key = lambda r: t.digest(t.configuration(r))
        a = run(1, -50)
        self.assertEqual(key(a), key(run(2, "-50.0", gpu_driver="25", gpu_clock_avg=2200, gpu_voltage_avg=1)))
        self.assertNotEqual(key(a), key(run(1, -51)))
        self.assertNotEqual(key(a), key(dict(a, tuning_vram_max_mhz=2714)))
        self.assertNotEqual(key(a), key(dict(a, tuning_device_id="0x77")))
        self.assertNotEqual(key(a), key(dict(a, tuning_zero_rpm=False)))
        self.assertEqual(t.describe(t.configuration(run(1)))[0], "Stock")
        self.assertIsNone(t.configuration(dict(a, tuning_mixed="true")))
        self.assertIsNone(t.configuration(dict(a, tuning_gpu="Other")))
        self.assertIsNone(t.configuration(dict(a, tuning_status="unknown", profile="Stock")))
        self.assertIsNone(t.configuration(dict(gpu="Intel", tuning_status="available", tuning_auto_uv=False)))
        self.assertIsNone(t.configuration(dict(gpu="GeForce", tuning_status="available", gpu_clock_avg=2400)))

    def test_metadata_and_legacy(self):
        rows = [run(1), run(2, pc="Box"), run(3, tuning_status="unknown")]
        d = t.report(self.db, rows, {"pc": "Desk"})
        self.assertEqual(len(d["configs"]), 1)
        self.assertFalse(d["current"])
        fid = next(iter(d["configs"]))
        t.change(self.db, d, dict(action="baseline", id=fid))
        t.change(self.db, d, dict(action="edit", id=fid, name="Factory", favourite=True))
        t.change(self.db, d, dict(action="manual", id="game/3", voltage_offset_mv="-50"))
        self.db.close()
        d = t.report(self.db, rows, {"pc": "Desk"})
        self.assertEqual(d["configs"][fid]["name"], "Factory")
        self.assertEqual(d["configs"][d["current"]]["manual"], {"voltage_offset_mv": -50})
        self.assertEqual(d["baseline"], fid)
        self.assertFalse(t.report(self.db, rows, {"pc": "Box"})["baseline"])

    def test_matching(self):
        rows = [
            run(1),
            run(2, -70),
            run(3, gpu_driver="other"),
            run(4, version="4"),
            run(5, session_kind="play"),
            run(6, graphics_settings="ultra"),
            run(7, tuning_mixed="true"),
        ]
        d = t.report(self.db, rows, {})
        self.assertEqual(len(d["groups"]), 5)
        self.assertIn("changed", d["records"][0]["reason"])
        self.assertEqual(sum(not r["reason"] for r in d["records"]), 1)

    def test_effects(self):
        samples = lambda values: [dict(metrics={"fps": n}) for n in values]
        a = samples([200, 202, 203, 204])
        effect = lambda b: t.compare(a, samples(b))["fps"]["direction"]
        self.assertEqual(effect([150]), 0)
        self.assertEqual(effect([150, 155, 160, 161]), -1)
        self.assertEqual(effect([170, 201, 202, 205]), 0)
        self.assertEqual(effect([205] * 4), 0)
        self.assertEqual(effect([210] * 4), 1)
        r = run(1, gpu_power_avg=200, aligned_seconds=500, aligned_fps_sum=100000, aligned_watts_sum=125000)
        self.assertEqual(t.metrics(r)["efficiency"], 0.8)
        self.assertEqual(t.metrics(r)["energy"], 1.25)
        self.assertNotIn("energy", t.metrics(dict(r, aligned_seconds=40)))

    def test_stability(self):
        import stability

        rows = [run(1), run(2, -50)]
        windows = [
            dict(
                start=1000,
                pc="Desk",
                recovered=0,
                last_unix=1600,
                covered=1,
                events="1300,display,80|1302,live141,81|1302,live141,81|1800,display,200",
            ),
            dict(run(3), recovered=1, last_unix=3400, covered=1, events="3500,power,10|3520,shutdown,11"),
        ]
        stability.merge(rows, windows, lambda start, tag: start)
        d = t.report(self.db, rows, {})
        self.assertEqual(len(d["incidents"]), 2)
        i = d["incidents"][0]
        self.assertTrue(i["context"])
        self.assertEqual(len(i["events"]), 2)
        self.assertEqual(d["configs"][i["config"]]["timeouts"], 1)
        self.assertEqual(d["configs"][i["config"]]["covered"], 10)
        self.assertEqual(d["records"][0]["reason"], "Interrupted recording")
        t.change(self.db, d, dict(action="annotate", id=i["id"], annotation="Power outage"))
        after = t.report(self.db, rows, {})["incidents"][0]
        self.assertEqual(after["events"], i["events"])
        self.assertEqual(after["annotation"], "Power outage")
        self.assertEqual(stability.events(dict(events="3390,sleep,19"), 3000, 3400, True), ([], False))
        self.assertEqual(stability.events(dict(events="3390,unknown,19"), 3000, 3400, False), ([], False))
        self.assertEqual(stability.samples("invalid|2,3", 0, 10), [])

    def test_cross_language_and_attribution(self):
        # Same vector in app/tuning/src/lib.rs.
        self.assertEqual(
            t.digest(t.configuration(dict(gpu="Radeon", tuning_status="available", tuning_voltage_mv=-50))),
            "097c3ce312e550cfde18d6ede8dc127fb619ea3e5657f354d64a620ad23bd6be",
        )
        old = run(1, test="Time Spy", benchmark_version="2.4", score=10000)
        recent = dict(old, id=2, start=3000, attribution="Observed", graphics_score=12800, gpu_power_avg=320)
        d = t.report(self.db, [old, recent, dict(recent, id=3, benchmark_preset="Custom")], {})
        self.assertEqual(len(d["groups"]), 2)
        self.assertFalse(d["records"][-1]["config"])
        self.assertEqual(d["records"][0]["metrics"]["score_per_watt"], 40)
        self.assertEqual(d["configs"][d["selected"]]["counts"]["benchmark"], 2)
        self.assertEqual(d["configs"][d["selected"]]["minutes"], 0)
        self.assertEqual(d["configs"][d["selected"]]["status"], "Benchmark tested")

    def test_session_lifecycle(self):
        from unittest.mock import patch

        rows = [run(i) for i in range(1, 5)]
        report = lambda: t.report(self.db, rows, {"pc": "Desk"})
        base = report()["current"]

        def act(action, key, at=4900, **extra):
            with patch("time.time", return_value=at):
                t.change(self.db, report(), dict(action=action, id=key, **extra))

        act("baseline", base)
        act("start", base, objective="performance")
        with self.assertRaises(ValueError):
            act("start", base, objective="balanced")
        sid = str(report()["sessions"][0]["id"])
        act("pause", sid, 5100)
        rows.extend(run(i, -70, fps_avg=155) for i in range(5, 11))
        self.assertEqual(report()["sessions"][0]["trials"], 0)
        act("resume", sid, 6900)
        act("rename", sid, 8000, name="A vs B")
        self.db.close()
        d = report()
        session = d["sessions"][0]
        self.assertEqual((session["name"], session["state"], session["reference"], session["trials"]), ("A vs B", "active", 4, 4))
        self.assertEqual(session["comparison"]["fps"]["direction"], -1)
        self.assertIn("lower", session["advice"]["title"])
        self.assertEqual(d["leaders"]["Best performance"], base)
        act("ack", d["advice"]["signature"])
        self.assertTrue(report()["advice"]["acknowledged"])
        act("finish", sid, 10900)
        rows.append(run(11, -70, fps_avg=200))
        self.assertFalse(report()["advice"]["acknowledged"])
        self.assertEqual(report()["sessions"][0]["trials"], 4)
        act("archive", sid, 12000)
        with self.assertRaises(ValueError):
            act("resume", sid)
        box = t.report(self.db, [run(1, pc="Box")], {})
        self.assertFalse(box["sessions"])
        with self.assertRaises(ValueError):
            t.change(self.db, box, dict(action="rename", id=sid, name="Other"))

    def test_unsupported_and_manual(self):
        r = run(1, gpu="Intel Arc", tuning_status="unavailable")
        d = t.report(self.db, [r], {})
        self.assertFalse(d["configs"])
        for value in ("nan", float("inf"), True, 999999, {}, []):
            with self.assertRaises(ValueError):
                t.change(self.db, d, dict(action="manual", id="game/1", power_limit_pct=value))
        t.change(self.db, d, dict(action="manual", id="game/1", power_limit_pct="-5"))
        after = t.report(self.db, [r], {})
        self.assertEqual(after["configs"][after["current"]]["detected"], {})
        self.assertIn("Manual settings are unverified.", after["advice"]["limitations"])
        for action in ["apply", "control", "restore", "enable", "automate"]:
            with self.assertRaises(ValueError):
                t.change(self.db, after, dict(action=action, id=after["selected"]))

    def test_limits_and_stutter(self):
        rows = [run(i, 0 if i < 5 else -70, fps_avg=200 if i < 5 else 221, gpu_load_avg=62) for i in range(1, 9)]
        d = t.report(self.db, rows, {})
        t.change(self.db, d, dict(action="baseline", id=d["records"][-1]["config"]))
        d = t.report(self.db, rows, {})
        self.assertEqual(d["advice"]["title"], "Workload limitations")
        self.assertNotIn("Best performance", d["leaders"])
        self.assertFalse(t.configuration(run(1, tuning_incomplete=True)))
