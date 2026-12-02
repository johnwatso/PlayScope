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

class NetworkTests(unittest.TestCase):
    def rows(self, losses=(100,100,100), starts=(1000,1100,7200)):
        return [{**match(t), 'server':f'34.126.176.219:{7000+i}', 'lost_packets':losses[i], 'stalls':0, 'worst_stall_ms':50} for i,t in enumerate(starts)]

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
        with patch.object(server, 'matches', return_value=self.rows()):
            thread.start()
            try:
                with urllib.request.urlopen(f'http://127.0.0.1:{http.server_port}/api/network?minimum=5&loss=100&stalls=200') as response:
                    result = json.load(response)
                self.assertEqual(result['rules'], {'minimum':5,'stalls':200,'loss':100})
                self.assertEqual(result['servers'][0]['server_ip'], '34.126.176.219')
                self.assertEqual(len(result['servers'][0]['recent_matches']), 3)
                self.assertFalse(result['servers'][0]['flag_reasons'])
                self.assertGreater(result['region_data']['networks'], 1000)
                self.assertEqual(result['servers'][0]['assessment']['status'],'watch')
                self.assertIsNone(result['servers'][0]['network_metrics']['ping_ms'])
            finally:
                http.shutdown(); http.server_close(); thread.join()


class AssessmentTests(unittest.TestCase):
    def rows(self, loss=200, peer_loss=0):
        rows=[]
        for session in range(3):
            base=1000+session*10000
            for offset in (0,700):
                rows.append({**match(base+offset), 'server':'1.1.1.1:1234', 'rx_packets':10000,'lost_packets':loss,'stalls':0})
            rows.append({**match(base+1400), 'server':'8.8.8.8:4321', 'rx_packets':10000,'lost_packets':peer_loss,'stalls':0})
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

    def test_bad_measurements_stalls_and_diagnostic_rules_do_not_create_advice(self):
        rows=self.rows(loss=0)
        for m in rows: m['stalls']=100000
        a=self.assess(rows)
        self.assertEqual(a['status'],'clear')
        b=next(s for s in server.server_networks(rows,minimum=100,stall_limit=100000,loss_limit=100000) if s['server_ip']=='1.1.1.1')['assessment']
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
        self.assertEqual(metrics,{'loss_pct':0.1,'ping_ms':0,'ping_coverage_pct':50})


if __name__ == "__main__":
    unittest.main()
