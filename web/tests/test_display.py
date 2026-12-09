import unittest
import io
import json
from unittest.mock import patch

from test_server import server, match
import display


def capture(**overrides):
    row = dict(display_version=1, display_seconds=100, display_ok_seconds=90, display_dominant_seconds=80,
                display_mixed=1, display_width=2560, display_height=1440, display_refresh_hz=143.973,
                display_hdr=0, freesync_status="ok", freesync_source="adlx", freesync_supported=1,
                freesync_enabled=0, vrr_min_hz=48, vrr_max_hz=144, vrr_range_source="edid_amd_vsdb",
                sync_interval_off_seconds=90, sync_interval_on_seconds=0, sync_interval_unknown_seconds=10)
    return {**row, **overrides}


class DisplayTests(unittest.TestCase):
    def test_unknown_is_distinct_from_off(self):
        self.assertIs(display.flag(False), False)
        self.assertIs(display.flag("false"), False)
        self.assertIs(display.flag("true"), True)
        self.assertIs(display.flag(0), False)
        self.assertIs(display.flag(1), True)
        for value in (None, "unknown", "mixed", 0.0, 1.0, "0", "1", [], {}):
            self.assertIsNone(display.flag(value), value)

    def test_inventory_numbers_are_finite_and_bounded(self):
        self.assertEqual(display.number("143.98", 1, 1000), 143.98)
        self.assertEqual(display.number("2560", 1, 32768, integer=True), 2560)
        for value in (True, False, float("nan"), float("inf"), "nan", "inf", "1e99", -1, {}, []):
            self.assertIsNone(display.number(value), value)
        self.assertIsNone(display.number("2560.5", integer=True))
        self.assertIsNone(display.number(32769, 1, 32768))

    def test_versioned_snapshot_requires_valid_coverage(self):
        d = display.for_match(capture())
        self.assertEqual((d["width"], d["refresh_hz"], d["mixed"]), (2560, 143.973, True))
        self.assertIs(d["hdr"], False)
        self.assertIs(d["freesync_supported"], True)
        self.assertIs(d["freesync_enabled"], False)
        self.assertIsNone(d["active"])
        for extra in ({"display_version": 2}, {"display_version": True}, {"display_version": None}):
            self.assertIsNone(display.for_match({**capture(), **extra}))
        for extra in ({"display_ok_seconds": 0}, {"display_dominant_seconds": 91},
                      {"display_seconds": 0}, {"display_ok_seconds": 101}):
            d = display.for_match({**capture(), **extra})
            self.assertNotIn("width", d)
            self.assertNotIn("freesync_enabled", d)

    def test_ambiguous_vendor_reading_and_generic_edid_range_stay_unknown(self):
        d = display.for_match({**capture(), "freesync_status": "ambiguous", "vrr_range_source": "edid_range_limits"})
        self.assertNotIn("freesync_supported", d)
        self.assertNotIn("vrr_min_hz", d)
        self.assertIn("ambiguous", d["freesync_status"])
        self.assertEqual(display.for_match(capture(vrr_range_source="edid_range_limits"))["vrr_min_hz"], 48)
        for extra in ({"vrr_min_hz": 144}, {"vrr_max_hz": 0}, {"vrr_range_source": "guess"}):
            self.assertNotIn("vrr_min_hz", display.for_match({**capture(), **extra}))

    def test_advanced_color_is_not_used_as_hdr_evidence(self):
        row = capture()
        del row["display_hdr"]
        row["display_advanced_color_enabled"] = 1
        d = display.for_match(row)
        self.assertIsNone(d["hdr"])
        self.assertIs(d["advanced_color_enabled"], True)

    def test_range_uses_only_checked_frame_time_and_keeps_zero(self):
        row = dict(vrr_range_version=1, vrr_range_inside_ms=0, vrr_range_below_ms=1000,
                   vrr_range_above_ms=3000, vrr_range_observed_ms=4000, pm_observed_ms=8000)
        d = display.range_time(row)
        self.assertEqual((d["in_range_pct"], d["observed_seconds"], d["coverage_pct"]), (0, 4, 50))
        self.assertEqual((d["below_pct"], d["above_pct"]), (25, 75))
        for extra in ({"vrr_range_version": 2}, {"vrr_range_inside_ms": 1}, {"vrr_range_below_ms": -1},
                      {"pm_observed_ms": 3999}, {"pm_observed_ms": 0}, {"vrr_range_observed_ms": True},
                      {"vrr_range_above_ms": float("nan")}):
            self.assertIsNone(display.range_time({**row, **extra}), extra)
        self.assertIsNone(display.range_time({"fps_avg": 100, "vrr_min_hz": 48, "vrr_max_hz": 144}))

    def test_vsync_request_never_uses_average_or_guesses_a_cap(self):
        self.assertIsNone(display.sync_request({"pm_sync_interval_avg": 0.5, "fps_avg": 60}))
        self.assertIn("Off requested", display.sync_request(capture()))
        self.assertIn("some requests unknown", display.sync_request(capture()))
        row = {**capture(), "sync_interval_on_seconds": 1}
        self.assertIn("Mixed", display.sync_request(row))
        d = display.for_match(capture())
        self.assertNotIn("frame_limit", d)
        self.assertIsNone(d["active"])

    def test_comparison_filters_before_averaging_and_can_recover_options(self):
        first = {**match(1000), "display": {"width": 2560, "height": 1440, "refresh_hz": 144,
                                          "hdr": False, "freesync_enabled": True}}
        second = {**match(2000), "display": {**first["display"], "refresh_hz": 240}, "fps_avg": 100}
        unknown = match(3000)
        selected = display.config(first)
        data = server.comparison_data([first, second, unknown], "driver", {"display_config": [selected]})
        self.assertEqual(data["rows"][0]["count"], 1)
        self.assertEqual(data["rows"][0]["fps_avg"], 200)
        self.assertEqual(data["rows"][0]["display_configs"], [selected])
        self.assertEqual(len(data["options"]["display_config"]), 3)
        self.assertIn("Not recorded", data["options"]["display_config"])
        self.assertIn("HDR off", selected)
        self.assertIn("FreeSync on", selected)

    def test_unknown_settings_never_become_off_in_comparisons(self):
        self.assertEqual(display.config({}), "Not recorded")
        self.assertIn("HDR unknown", display.config({"display": {"width": 1920}}))
        self.assertIn("FreeSync unknown", display.config({"display": {"hdr": False}}))

    def test_limited_summaries_are_not_labelled_as_globally_dominant(self):
        d = display.for_match(capture(display_summary_limited=1))
        self.assertTrue(d["limited"])
        self.assertIn("tracked", d["scope"])
        self.assertIn("Summary limit reached", display.config({"display": d}))

    def test_normalisation_attaches_validated_display_to_recordings(self):
        row = {"_time": "2026-12-05T00:00:00Z", "game": "Test", **capture()}
        m = server.normalise(row)
        self.assertIs(m["display"]["hdr"], False)
        self.assertIs(m["display"]["active"], None)

    def test_display_identifiers_stay_text_and_cannot_break_json(self):
        csv = b',result,table,display_key,display_name,display_version,other\n,_result,0,1234e567,2490,1,Infinity\n,_result,0,00001234,007,1,NaN\n\n'
        with patch.object(server.urllib.request, "urlopen", return_value=io.BytesIO(csv)):
            rows = server.flux("test")
        self.assertEqual([r["display_key"] for r in rows], ["1234e567", "00001234"])
        self.assertEqual([r["display_name"] for r in rows], ["2490", "007"])
        self.assertEqual(rows[0]["display_version"], 1)
        json.dumps(rows, allow_nan=False)


if __name__ == "__main__":
    unittest.main()


class DescribeTests(unittest.TestCase):
    def test_readings_for_badges_keep_unknown_and_the_sync_request_separate(self):
        self.assertEqual(display.describe({}), {"recorded": False})
        d = display.describe({"display": {"width": 3440, "height": 1440, "hdr": None, "vsync_request": "Off requested (interval 0); some requests unknown"}})
        self.assertEqual((d["width"], d["height"], d["vsync"], d["vsync_partial"]), (3440, 1440, "off", True))
        self.assertIsNone(d["hdr"])
        self.assertIsNone(d["freesync_enabled"])
        for text, code in (("Mixed on/off requests", "mixed"), ("On requested (interval ≥1)", "on"), ("Unknown to PresentMon", "unknown"), (None, None)):
            self.assertEqual(display.describe({"display": {"vsync_request": text}})["vsync"], code)

    def test_summary_lists_each_configuration_once_longest_played_first(self):
        long = {"display": {"width": 2560, "height": 1440, "refresh_hz": 240}, "minutes": 30}
        short = {"display": {"width": 1920, "height": 1080, "refresh_hz": 144}, "minutes": 5}
        s = display.summary([short, long, {**long, "minutes": 10}, {"minutes": 1}])
        self.assertEqual([(d.get("width"), d["count"], d["minutes"]) for d in s["displays"]], [(2560, 2, 40), (1920, 1, 5), (None, 1, 1)])
        self.assertFalse(s["displays"][-1]["recorded"])
        self.assertEqual(sorted(d["key"] for d in s["displays"]), s["display_configs"])

    def test_comparison_sends_a_reading_for_each_output_option(self):
        first = {**match(1000), "display": {"width": 2560, "height": 1440, "refresh_hz": 144, "hdr": False}}
        data = server.comparison_data([first, match(2000)], "driver", {})
        self.assertEqual(set(data["displays"]), set(data["options"]["display_config"]))
        self.assertEqual(data["displays"]["Not recorded"], {"recorded": False})
