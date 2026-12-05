import unittest
from datetime import datetime, timezone
from unittest.mock import patch

from test_server import server, match
import stutters


def measured(count=2, seconds=10, **extra):
    return {"stutter_version": 1, "stutter_count": count, "stutter_gpu": count,
            "stutter_cpu": 0, "stutter_unclear": 0,
            "stutter_observed_frames": 100, "stutter_observed_seconds": seconds, **extra}


def seconds():
    return [dict(t=1000 + i, fps=200, max_frametime_ms=50 if i == 5 else 6,
                 pm_gpu_busy_ms=100) for i in range(10)]


class StutterTests(unittest.TestCase):
    def test_precise_capture_time_wins_over_rounded_batch_seconds(self):
        result = stutters.measured(measured(2, 1, stutter_observed_ms=250))
        self.assertEqual(result["observed_seconds"], .25)
        self.assertEqual(result["per_hour"], 28800)
        for ms in (0, -1, float("nan"), True, .5):
            self.assertIsNone(stutters.measured(measured(stutter_observed_ms=ms)))

    def test_measured_zero_needs_coverage_and_a_known_version(self):
        self.assertEqual(stutters.measured(measured(0))["per_hour"], 0)
        for values in ({}, measured(seconds=0), measured(stutter_version=2),
                       measured(stutter_observed_frames=0), measured(stutter_gpu=-1),
                       measured(stutter_cpu=1), measured(stutter_count=float("nan")),
                       measured(stutter_count=True), measured(stutter_observed_seconds=float("inf"))):
            self.assertIsNone(stutters.measured(values), values)

    def test_legacy_estimate_counts_seconds_without_guessing_a_cause(self):
        rows = seconds()
        result = stutters.for_match(match(1000), rows)
        self.assertEqual(result["method"], "estimate")
        self.assertEqual(result["count"], 1)
        self.assertEqual(result["observed_seconds"], 7)
        self.assertEqual(rows[5]["slow_second_estimate"], 1)
        self.assertNotIn("gpu", result)
        self.assertNotIn("slow_second_estimate", rows[0])

    def test_capture_gaps_and_invalid_frames_restart_estimate_warmup(self):
        for key, value in (("fps", None), ("max_frametime_ms", 0), ("fps", float("inf"))):
            rows = seconds()
            rows[4][key] = value
            result = stutters.for_match(match(1000), rows)
            self.assertEqual(result["count"], 0)
            self.assertEqual(result["observed_seconds"], 3)
        rows = seconds()
        for r in rows[4:]:
            r["t"] += 10
        self.assertEqual(stutters.for_match(match(1000), rows)["count"], 0)

    def test_estimates_exclude_network_query_margins_and_prefer_frame_times(self):
        rows = seconds()
        rows = [{"t": 995 + i, "fps": 200, "max_frametime_ms": 50} for i in range(5)] + rows
        rows += [{"t": 1010, "fps": 200, "max_frametime_ms": 50}]
        m = {**match(1000), "end": 1010}
        self.assertEqual(stutters.for_match(m, rows)["count"], 1)
        for r in rows:
            r["pm_between_presents_ms"] = 30
        self.assertEqual(stutters.for_match(m, rows)["count"], 0)

    def test_unknown_detector_version_is_not_reinterpreted_as_legacy(self):
        self.assertIsNone(stutters.for_match({**match(1000), "stutter_version": 2}, seconds()))
        self.assertIsNone(stutters.for_match(match(1000), seconds()[:3]))
        exact = stutters.for_match({**match(1000), **measured(0)}, seconds())
        self.assertEqual((exact["method"], exact["count"]), ("per-frame", 0))

    def test_timeline_keeps_measured_zero_and_leaves_unknown_capture_as_gaps(self):
        rows = [{"t": 1, **measured(0)}, {"t": 2, **measured(stutter_version=2)},
                {"t": 3, **measured(stutter_observed_frames=0)}, {"t": 4, "slow_second_estimate": 1}]
        stutters.timeline(rows)
        self.assertEqual(rows[0]["stutter_count"], 0)
        self.assertEqual(rows[1], {"t": 2})
        self.assertEqual(rows[2], {"t": 3})
        self.assertEqual(rows[3]["slow_second_estimate"], 1)

    def test_comparison_keeps_methods_and_unmeasured_time_separate(self):
        ms = [match(1000), match(2000), match(3000), match(4000)]
        ms[0]["stutters"] = stutters.measured(measured(2, 10))
        ms[1]["stutters"] = stutters.measured(measured(0, 30))
        ms[2]["stutters"] = stutters.for_match(match(1000), seconds())
        summary = server.comparison_data(ms, "driver", {})["rows"][0]
        self.assertEqual(summary["stutter_count"], 2)
        self.assertEqual(summary["stutter_per_hour"], 180)
        self.assertEqual(summary["stutter_observed_seconds"], 40)
        self.assertEqual(summary["stutter_matches"], 2)
        self.assertEqual(summary["slow_seconds_count"], 1)
        self.assertEqual(summary["slow_seconds_observed_seconds"], 7)
        self.assertIsNone(server.summary([ms[-1]])["stutter_per_hour"])

    def test_legacy_estimates_flow_through_cached_match_lists(self):
        rows = [{"_time": datetime.fromtimestamp(r["t"], timezone.utc).isoformat(),
                 "pc": "A", "server": "host", **{k: v for k, v in r.items() if k != "t"}} for r in seconds()]
        m = {**match(1000), "pc": "A", "server": "host"}
        with patch.object(server, "QUALITY", {}), patch.object(server, "flux", return_value=rows) as query:
            result = server.with_quality([dict(m)])[0]
            self.assertEqual(result["stutters"]["count"], 1)
            # Uploaded frame counts must supersede any cached legacy estimate.
            updated = server.with_quality([{**m, **measured(0)}])[0]
            self.assertEqual(updated["stutters"]["method"], "per-frame")
            self.assertEqual(updated["stutters"]["count"], 0)
            self.assertIn('r._field == "fps"', query.call_args[0][0])


if __name__ == "__main__":
    unittest.main()
