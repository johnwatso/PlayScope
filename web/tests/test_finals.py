"""THE FINALS page: finals.id matches, pairing them with recordings, the saved key and arena pictures."""
import io
import json
import os
import stat
import tempfile
import unittest
import urllib.error
from email.message import Message
from pathlib import Path
from unittest.mock import patch
from urllib.parse import parse_qs, urlsplit

from test_server import server
import finals

KEY = "ftk_test_only_key_123456"


def response(body, mime="application/json"):
    stream = io.BytesIO(body if isinstance(body, bytes) else json.dumps(body).encode())
    stream.headers = Message()
    stream.headers["Content-Type"] = mime
    return stream


def api_match(mid, start, rounds, mode="casual", game_mode="QuickCash"):
    return {"matchId": mid, "mode": mode, "gameMode": game_mode, "startedAt": start, "endedAt": rounds[-1][2], "placedAt": 1,
            "kills": 9, "roster": [{"name": "Someone#1"}], "tournament": {"rsDelta": 100},
            "server": {"city": "Sydney", "region": "Oceania", "datacenter": "SYD"},
            "rounds": [{"roundId": f"{mid}-{i}", "map": m, "gameMode": game_mode, "startedAt": s, "endedAt": e,
                        "twists": [{"name": "Moving Platforms"}], "placedAt": 2, "partyMembers": {}} for i, (m, s, e) in enumerate(rounds)]}


class FakeFinalsId:
    """finals.id with two seasons of matches, a page at a time."""

    def __init__(self, pages, older=(), status=None):
        self.pages, self.older, self.status, self.calls = pages, older, status, []

    def open(self, req, timeout):
        url = urlsplit(req.full_url)
        query = {k: v[0] for k, v in parse_qs(url.query).items()}
        self.calls.append((url.path, query, req.get_header("Authorization")))
        if self.status:
            raise urllib.error.HTTPError(req.full_url, self.status, "no", Message(), None)
        if url.path.endswith("/me"):
            return response({"username": "player#1234", "steamId": "123"})
        if query.get("season") == "s11":
            return response({"season": "s11", "results": list(self.older), "nextCursor": None})
        page = int(query.get("cursor", "0"))
        return response({"season": "s12", "results": self.pages[page], "nextCursor": str(page + 1) if page + 1 < len(self.pages) else None})


def recording(start, minutes, **more):
    return {"id": f"{start}~PC", "start": start, "end": start + minutes * 60, "minutes": minutes, "game": "The Finals", "pc": "PC", **more}


class PairingTests(unittest.TestCase):
    def setUp(self):
        self.match = finals.slim(api_match("m1", "2026-12-08T10:00:00Z", [("Kyoto", "2026-12-08T10:00:00Z", "2026-12-08T10:10:00Z"),
                                                                           ("SYS$HORIZON", "2026-12-08T10:11:00Z", "2026-12-08T10:21:00Z")]))
        self.t = self.match["rounds"][0]["start"]

    def test_only_what_the_page_shows_is_kept(self):
        kept = json.dumps(self.match)
        for left_out in ("roster", "rsDelta", "Someone", "partyMembers"):
            self.assertNotIn(left_out, kept)
        self.assertEqual(self.match["placed"], 1)
        self.assertEqual(self.match["kills"], 9)
        self.assertEqual(self.match["rounds"][1]["map"], "SYS$HORIZON")
        self.assertEqual(self.match["rounds"][0]["twists"], ["Moving Platforms"])
        self.assertEqual(self.match["server"]["city"], "Sydney")
        self.assertIsNone(finals.slim({"matchId": "x"}))
        self.assertEqual(finals.slim({"matchId": "x", "startedAt": "2026-12-08T10:00:00Z", "rounds": ["bad", {"startedAt": "nope"}]})["rounds"], [])

    def test_a_recording_gets_the_round_it_covers(self):
        rows = finals.pair([recording(self.t + 30, 9), recording(self.t + 11 * 60 - 20, 10)], [self.match])
        self.assertEqual([r["round"]["map"] for r in rows], ["Kyoto", "SYS$HORIZON"])
        self.assertEqual([r["number"] for r in rows], [1, 2])
        self.assertEqual(rows[0]["match"]["id"], "m1")

    def test_unclear_recordings_are_not_labelled(self):
        rows = finals.pair([recording(self.t + 5 * 60, 11), recording(self.t + 40 * 60, 5)], [self.match])
        self.assertEqual(rows[0]["unclear"], "Only partly overlaps a finals.id round")  # half in each round
        self.assertEqual(rows[1]["unclear"], "No finals.id round at this time")
        self.assertNotIn("round", rows[0])

    def test_a_session_spanning_two_complete_rounds_is_ambiguous(self):
        row = finals.pair([recording(self.t, 21)], [self.match])[0]
        self.assertIn("More than one", row["unclear"])
        self.assertNotIn("round", row)

    def test_arena_names_become_safe_paths(self):
        self.assertEqual(finals.slug("SYS$HORIZON"), "sys-horizon")
        self.assertEqual(finals.slug("NOZOMI/CITADEL"), "nozomi-citadel")
        self.assertEqual(finals.slug("../../etc"), "etc")


class KeyAndSyncTests(unittest.TestCase):
    def setUp(self):
        self.folder = tempfile.TemporaryDirectory()
        self.addCleanup(self.folder.cleanup)
        r = lambda m, h: (m, f"2026-12-0{h}T10:00:00Z", f"2026-12-0{h}T10:09:00Z")
        self.api = FakeFinalsId([[api_match("c", "2026-12-08T10:00:00Z", [r("Kyoto", 8)])], [api_match("b", "2026-12-07T10:00:00Z", [r("Seoul", 7)])]],
                                older=[api_match("a", "2026-10-01T10:00:00Z", [("Monaco", "2026-10-01T10:00:00Z", "2026-10-01T10:09:00Z")])])
        self.finals = finals.Finals(self.folder.name, opener=self.api)
        self.finals.start = lambda: None  # tests run sync() themselves

    def test_bad_keys_are_refused_before_contacting_finals_id(self):
        for key in ("", None, "abc", "ftk_", "ftk_has spaces in it", "ftk_" + "x" * 300, "Bearer ftk_12345678"):
            with self.assertRaises(finals.FinalsError):
                self.finals.connect(key)
        self.assertEqual(self.api.calls, [])

    def test_the_key_is_kept_private_and_never_returned(self):
        info = self.finals.connect(f"  {KEY}\n")
        self.assertEqual(info["player"], "player#1234")
        self.assertNotIn(KEY, json.dumps(info))
        self.assertEqual(self.api.calls[0][2], f"Bearer {KEY}")
        saved = Path(self.folder.name, "settings.json")
        self.assertEqual(stat.S_IMODE(os.stat(saved).st_mode), 0o600)
        self.assertEqual(json.loads(saved.read_text())["key"], KEY)
        self.assertTrue(finals.Finals(self.folder.name).on)  # survives a restart

    def test_a_refused_key_says_so(self):
        self.api.status = 401
        with self.assertRaises(finals.FinalsError) as e:
            self.finals.connect(KEY)
        self.assertIn("didn’t accept", str(e.exception))
        self.assertFalse(self.finals.on)

    def test_sync_reads_every_page_and_the_season_before_once(self):
        self.finals.connect(KEY)
        self.finals.sync()
        self.assertEqual(sorted(m["id"] for m in self.finals.matches()), ["a", "b", "c"])
        self.assertEqual(self.finals.data["seasons_done"], ["s11"])
        self.assertTrue(all(c[1].get("limit") == "100" for c in self.api.calls[1:]))
        self.assertTrue(all(c[0] == "/v1/profiles/player%231234/matches" for c in self.api.calls[1:]))
        self.api.calls.clear()
        self.finals.sync()
        # Later checks only read back to just before the newest match, and leave the finished season alone.
        self.assertEqual([c[1].get("season") for c in self.api.calls], [None, None])
        self.api.pages.append([api_match("z", "2026-11-01T10:00:00Z", [("Bernal", "2026-11-01T10:00:00Z", "2026-11-01T10:09:00Z")])])
        self.api.calls.clear()
        self.finals.sync()
        self.assertEqual(len(self.api.calls), 2)  # stopped once a page went back past the newest match

    def test_a_failed_sync_keeps_what_was_read(self):
        self.finals.connect(KEY)
        self.finals.sync()
        self.api.status = 429
        self.finals.sync()
        self.assertEqual(len(self.finals.matches()), 3)
        self.assertIn("slow down", self.finals.info()["error"])

    def test_removing_the_key_deletes_it_and_the_matches(self):
        self.finals.connect(KEY)
        self.finals.sync()
        info = self.finals.disconnect()
        self.assertFalse(info["on"])
        self.assertEqual(list(Path(self.folder.name).iterdir()), [])
        self.assertEqual(self.finals.matches(), [])


class ArenaArtTests(unittest.TestCase):
    def setUp(self):
        self.folder = tempfile.TemporaryDirectory()
        self.addCleanup(self.folder.cleanup)

    def art(self, *replies):
        class Opener:
            def __init__(self):
                self.urls, self.replies = [], list(replies)

            def open(self, req, timeout):
                self.urls.append(req.full_url)
                return self.replies.pop(0)
        return finals.ArenaArt(self.folder.name, opener=Opener())

    def wiki(self, src):
        return response({"query": {"pages": {"1": {"title": "Kyoto", "thumbnail": {"source": src}}}}})

    def test_pictures_come_only_from_the_wiki(self):
        webp = b"RIFF\x00\x00\x00\x00WEBPVP8 "
        a = self.art(self.wiki("https://www.thefinals.wiki/w/images/thumb/c/c9/Kyoto.png/800px-Kyoto.png.webp"), response(webp, "image/webp"))
        self.assertEqual(a.download("Kyoto"), (webp, "image/webp"))
        self.assertIn("titles=Kyoto", a.opener.urls[0])
        for src in ("http://www.thefinals.wiki/w/images/a.webp", "https://evil.example/w/images/a.webp",
                    "https://www.thefinals.wiki@evil.example/w/images/a.webp", "https://www.thefinals.wiki/w/images/../../a.webp",
                    "https://www.thefinals.wiki/wiki/Kyoto"):
            with self.assertRaises(ValueError, msg=src):
                self.art(self.wiki(src)).download("Kyoto")
        with self.assertRaises(ValueError):
            self.art(self.wiki("https://www.thefinals.wiki/w/images/a.webp"), response(b"<svg/>", "image/svg+xml")).download("Kyoto")

    def test_cached_pictures_are_read_by_name_only(self):
        a = finals.ArenaArt(self.folder.name)
        Path(self.folder.name, "kyoto.webp").write_bytes(b"RIFFdata")
        self.assertEqual(a.read("kyoto"), (b"RIFFdata", "image/webp"))
        for bad in ("../kyoto", "kyoto.webp", "Kyoto", "", "a" * 61):
            self.assertIsNone(a.read(bad), bad)
        off = finals.ArenaArt(self.folder.name, enabled=lambda: False)
        self.assertIsNone(off.read("kyoto"))
        self.assertIsNone(off.url("Kyoto"))


class PageTests(unittest.TestCase):
    def test_the_page_pairs_recordings_and_leaves_other_games_out(self):
        with tempfile.TemporaryDirectory() as folder:
            f = finals.Finals(folder)
            f.settings = {"key": KEY, "player": "player#1234"}
            f.refresh_soon = lambda: None
            m = finals.slim(api_match("m1", "2026-12-08T10:00:00Z", [("Kyoto", "2026-12-08T10:00:00Z", "2026-12-08T10:10:00Z")]))
            f.data["matches"] = {"m1": m}
            rows = [recording(m["start"] + 20, 9, fps_avg=200, display={"width": 1920, "height": 1080}),
                    recording(m["start"] + 3600, 9), {**recording(m["start"], 9), "game": "Other"}]
            with patch.object(server, "FINALS", f), patch.object(server, "selection", lambda p: (rows, {"games": []})), \
                    patch.object(server, "ARENAS", finals.ArenaArt(folder, enabled=lambda: False)):
                page = server.finals_rounds({})
        self.assertNotIn(KEY, json.dumps(page))
        self.assertEqual(len(page["rounds"]), 2)
        first, second = page["rounds"]
        self.assertEqual((first["map"], first["mode"], first["res"], first["round_no"]), ("Kyoto", "QuickCash", "1920×1080", 1))
        self.assertEqual(page["matches"]["m1"]["server"]["city"], "Sydney")
        self.assertEqual(first["round_timing"], {"version": 1, "id": "m1-0", "start": m["start"],
                         "end": m["start"] + 600, "overlap": 1, "match": "m1", "mode": "QuickCash"})
        self.assertNotEqual(first["start"], first["round_timing"]["start"])
        self.assertNotIn("round_timing", second)
        self.assertIn("unclear", second)

    def test_the_windows_app_can_name_a_recording_by_its_round(self):
        with tempfile.TemporaryDirectory() as folder:
            f = finals.Finals(folder)
            f.settings = {"key": KEY, "player": "player#1234"}
            f.refresh_soon = lambda: None
            ranked = finals.slim(api_match("m1", "2026-12-08T10:00:00Z", [("Monaco", "2026-12-08T10:00:00Z", "2026-12-08T10:10:00Z")], mode="ranked", game_mode="Ranked"))
            quick = finals.slim(api_match("m2", "2026-12-08T11:00:00Z", [("Kyoto", "2026-12-08T11:00:00Z", "2026-12-08T11:10:00Z")]))
            f.data["matches"] = {m["id"]: m for m in finals.with_season([ranked, quick], "s12")}
            f.data["synced"] = ranked["start"] + 7200
            with patch.object(server, "FINALS", f):
                got = server.recording_details({"start": [str(ranked["start"] + 30)], "end": [str(ranked["start"] + 500)]})
                self.assertEqual(got["details"], {"map": "Monaco", "mode": "Ranked", "season": "Season 12"})
                got = server.recording_details({"start": [str(quick["start"] + 300)], "end": [str(quick["start"] + 301)]})
                self.assertEqual(got["details"], {"map": "Kyoto", "mode": "Quick Cash", "season": "Season 12"})
                self.assertIsNone(server.recording_details({"start": [str(ranked["start"] - 9000)], "end": [str(ranked["start"] - 8000)]})["details"])
                self.assertNotIn(KEY, json.dumps(got))
        with tempfile.TemporaryDirectory() as folder, patch.object(server, "FINALS", finals.Finals(folder)):
            self.assertEqual(server.recording_details({"start": ["1"], "end": ["2"]})["on"], False)

    def test_seasons_are_named_for_people(self):
        self.assertEqual(finals.season_name("s12"), "Season 12")
        self.assertEqual(finals.season_name("beta"), "beta")
        self.assertIsNone(finals.season_name(None))

    def test_the_page_is_empty_without_a_key(self):
        with tempfile.TemporaryDirectory() as folder, patch.object(server, "FINALS", finals.Finals(folder)):
            self.assertEqual(server.finals_rounds({})["rounds"], [])


if __name__ == "__main__":
    unittest.main()
