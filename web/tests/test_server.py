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

class LabelTests(unittest.TestCase):
    def setUp(self):
        import tempfile
        from unittest.mock import patch
        self.temp = tempfile.TemporaryDirectory()
        self.path = Path(self.temp.name) / 'labels.sqlite3'
        self.path_patch = patch.object(server, 'LABELS_PATH', self.path)
        self.path_patch.start()
        self.rows = [match(1000), match(2000)]
        self.matches_patch = patch.object(server, 'matches', return_value=[m.copy() for m in self.rows])
        self.matches_patch.start()

    def tearDown(self):
        self.matches_patch.stop()
        self.path_patch.stop()
        self.temp.cleanup()

    def test_future_tags_use_match_start_and_reset_does_not_relabel_history(self):
        from unittest.mock import patch
        with patch.object(server.time, 'time', return_value=1500):
            server.save_labels({'scope': 'future', 'profile': 'undervolt'})
        with patch.object(server.time, 'time', return_value=2500):
            server.save_labels({'scope': 'future', 'profile': None})
        rows = server.apply_labels([*map(dict, self.rows), match(3000)])
        self.assertEqual([r['profile'] for r in rows], ['stock', 'undervolt', 'stock'])
        self.assertEqual(rows[1]['recorded_profile'], 'stock')

    def test_match_override_is_reversible_and_used_in_comparisons(self):
        server.save_labels({'scope': 'matches', 'match_ids': [1000, 2000], 'profile': 'overclock + undervolt'})
        rows = server.apply_labels(list(map(dict, self.rows)))
        self.assertEqual(rows[0]['profile_source'], 'match_override')
        self.assertEqual(server.comparison_data(rows, 'profile', {})['profiles'][0]['profile'], 'overclock + undervolt')
        server.save_labels({'scope': 'matches', 'match_ids': [1000], 'profile': None})
        self.assertEqual(server.apply_labels([dict(self.rows[0])])[0]['profile'], 'stock')

    def test_invalid_payloads_do_not_write(self):
        for body in [[], {}, {'scope':'future','profile':'a\nb'}, {'scope':'future','profile':'a'*129},
                     {'scope':'matches','profile':'stock','match_ids':[True]},
                     {'scope':'matches','profile':'stock','match_ids':[9999]}]:
            with self.assertRaises(ValueError):
                server.save_labels(body)
        self.assertFalse(self.path.exists())

    def test_editing_endpoint_requires_key_and_persists_across_requests(self):
        import json, threading, urllib.request, urllib.error
        from unittest.mock import patch
        http = server.ThreadingHTTPServer(('127.0.0.1', 0), server.Handler)
        thread = threading.Thread(target=http.serve_forever, daemon=True)
        with patch.object(server, 'EDIT_TOKEN', 'fixture-key'):
            thread.start()
            url = f'http://127.0.0.1:{http.server_port}/api/labels'
            def request(key):
                return urllib.request.Request(url, json.dumps({'scope':'matches','match_ids':[1000],'profile':'undervolt'}).encode(),
                                              {'Content-Type':'application/json','Authorization':'Bearer '+key})
            try:
                with self.assertRaises(urllib.error.HTTPError) as error:
                    urllib.request.urlopen(request('wrong'))
                self.assertEqual(error.exception.code, 403)
                self.assertFalse(self.path.exists())
                with urllib.request.urlopen(request('fixture-key')) as response:
                    self.assertTrue(json.load(response)['saved'])
                self.assertEqual(server.apply_labels([dict(self.rows[0])])[0]['profile'], 'undervolt')
            finally:
                http.shutdown()
                http.server_close()
                thread.join()


if __name__ == "__main__":
    unittest.main()
