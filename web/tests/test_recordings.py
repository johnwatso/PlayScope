import unittest
from datetime import datetime, timezone
from unittest.mock import patch

from test_server import server, match
import recordings


class PlaySessionTests(unittest.TestCase):
    def test_play_metrics_are_performance_only_even_if_network_fields_arrive(self):
        row = {**match(1000), "session_kind": "play", "server": "offline", "spikes": 50,
               "lost_packets": 99, "rx_packets": 1000, "ping_ms": 80, "network_health_samples": 9}
        self.assertIsNone(server.connection(row))
        self.assertEqual(server.quality(row, []), {})
        recordings.clean(row)
        self.assertEqual(row["fps_avg"], 200)
        self.assertFalse(recordings.NETWORK_FIELDS.intersection(row))
        self.assertEqual(row["region"], "")
        self.assertEqual(server.region_networks([row]), [])
        self.assertEqual(server.server_networks([row]), [])

    def test_play_time_never_dilutes_connection_rates(self):
        online = {**match(1000), "lost_packets": 10, "spikes": 1}
        play = {**match(2000), "session_kind": "play", "minutes": 90, "lost_packets": 999, "spikes": 999}
        summary = server.summary([online, play])
        self.assertEqual((summary["match_count"], summary["play_count"]), (1, 1))
        self.assertEqual(summary["lost_per_hour"], 60)
        self.assertEqual(summary["spikes_per_hour"], 6)
        self.assertIsNone(server.summary([play])["lost_per_hour"])
        self.assertIsNone(server.summary([play])["spikes_per_hour"])
        self.assertEqual(server.summary([play])["fps_avg"], 200)

    def test_play_list_uses_uploaded_stutters_without_querying_network_history(self):
        row = {**match(1000), "session_kind": "play", "server": "offline", "pc": "Desk"}
        with patch.object(server, "QUALITY", {}), patch.object(server, "flux") as flux:
            result = server.with_quality([row])[0]
        flux.assert_not_called()
        self.assertNotIn("connection", result)

    def test_live_play_has_no_network_series_and_does_not_merge_other_games(self):
        now = 1796083681
        rows = [{"_time": datetime.fromtimestamp(now - 2 + i, timezone.utc).isoformat(), "pc": "Desk",
                 "session_kind": "play", "server": "offline", "game": "A" if i == 0 else "B",
                 "fps": 100 + i, "lost_packets": 20} for i in range(3)]
        with patch.object(server.time, "time", return_value=now), patch.object(server, "flux", return_value=rows):
            result = server.live_series("Desk", 10, 0)
        self.assertEqual(result["session_kind"], "play")
        self.assertEqual(result["series"]["fps"], [101, 102])
        self.assertFalse(recordings.NETWORK_FIELDS.intersection(result["series"]))

    def test_recording_filter_is_reversible(self):
        rows = [match(1000), {**match(2000), "game": "Flight Simulator", "session_kind": "play"}]
        with patch.object(server, "matches", return_value=rows):
            selected, choices = server.selection({"kind": ["play"]})
        self.assertEqual(len(selected), 1)
        self.assertEqual(selected[0]["game"], "Flight Simulator")
        self.assertEqual(choices["games"], ["Flight Simulator", "The Finals"])

    def test_live_quick_restart_of_same_game_starts_a_fresh_chart(self):
        now = 1796083681
        rows = [{"_time": datetime.fromtimestamp(now - 1 + i, timezone.utc).isoformat(), "pc": "Desk",
                 "session_kind": "play", "server": "offline", "game": "Flight",
                 "session_start_unix": now - 60 if i == 0 else now, "fps": 100 + i} for i in range(2)]
        with patch.object(server.time, "time", return_value=now), patch.object(server, "flux", return_value=rows):
            result = server.live_series("Desk", 10, 0)
        self.assertEqual(result["series"]["fps"], [101])
        self.assertEqual(result["session_start_unix"], now)
        self.assertEqual(result["game"], "Flight")
