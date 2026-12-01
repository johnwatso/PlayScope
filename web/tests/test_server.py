import importlib.util
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location("playscope_server", Path(__file__).parents[1] / "server.py")
server = importlib.util.module_from_spec(spec)
spec.loader.exec_module(server)


def match(mid, **overrides):
    return dict(id=mid, start=mid, end=mid + 600, minutes=10, game="The Finals",
                region="Melbourne", gpu_driver="A", profile="stock", fps_avg=200, **overrides)


class ComparisonTests(unittest.TestCase):
    def setUp(self):
        self.matches = [match(1000), match(2000),
                        {**match(3000), "gpu_driver": "B", "profile": "undervolt"},
                        {**match(4000), "gpu_driver": "B", "region": ""}]

    def test_filters_apply_before_aggregation_and_preserve_options(self):
        data = server.comparison_data(self.matches, "gpu_driver", {"profile": ["stock"], "region": ["Melbourne"]})
        self.assertEqual(len(data["drivers"]), 1)
        self.assertEqual(data["drivers"][0]["count"], 2)
        self.assertEqual(data["options"]["profile"], ["stock", "undervolt"])
        self.assertIn("", data["options"]["region"])
        self.assertEqual(data["games"], ["The Finals"])

    def test_profile_filter_can_hold_driver_constant(self):
        data = server.comparison_data(self.matches, "profile", {"gpu_driver": ["A"]})
        self.assertEqual([p["profile"] for p in data["profiles"]], ["stock"])
        self.assertEqual(data["profiles"][0]["count"], 2)

    def test_empty_comparison_still_has_recoverable_filter_options(self):
        data = server.comparison_data(self.matches, "gpu_driver", {"region": ["Singapore"]})
        self.assertEqual(data["drivers"], [])
        self.assertIn("Melbourne", data["options"]["region"])

    def test_summary_reports_missing_latency_coverage(self):
        self.matches[0]["pm_display_latency_avg"] = 4
        self.matches[1]["pm_until_displayed_ms_avg"] = 6
        self.matches[1]["pm_click_to_photon_latency_ms_avg"] = 0
        summary = server.summary(self.matches)
        self.assertEqual(summary["display_latency_count"], 2)
        self.assertEqual(summary["click_to_photon_count"], 1)
        self.assertEqual(summary["display_latency_ms"], 5)
        self.assertEqual(summary["click_to_photon_ms"], 0)

    def test_trend_includes_end_times_to_distinguish_long_matches_from_breaks(self):
        trend = server.grouped(self.matches, "game")[0]["trend"]
        self.assertEqual(trend[0], [1000, 200, None, 1600])


if __name__ == "__main__":
    unittest.main()
