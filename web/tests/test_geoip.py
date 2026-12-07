import datetime
import ipaddress
import io
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch
sys.path.insert(0, str(Path(__file__).parents[1]))
import geoip
import regions
import server

# DB-IP's layout: first, last, continent, country, region, city, latitude, longitude.
SAMPLE = '''0.0.0.0,0.255.255.255,ZZ,ZZ,,,0,0
1.0.0.0,1.0.0.255,OC,AU,"New South Wales",Sydney,0,0
1.0.1.0,1.0.1.255,OC,AU,"New South Wales",Sydney,0,0
1.0.2.0,1.0.2.255,OC,AU,Victoria,,0,0
5.0.0.0,5.0.0.255,EU,SE,Stockholm,"Stockholm (Norrmalm)",0,0
95.175.141.0,95.175.141.255,NA,US,California,"Los Angeles (Downtown Los Angeles)",0,0
2001:4860::,2001:4860:ffff:ffff:ffff:ffff:ffff:ffff,NA,CA,Quebec,Montreal,0,0
'''


class GeoipTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.path = Path(self.temp.name)/'geoip.bin'
        for name, value in [('FILE', self.path), ('MINIMUM_ROWS', 1), ('_table', None), ('_revision', 0), ('_error', ''), ('_tried', 0)]:
            p = patch.object(geoip, name, value); p.start(); self.addCleanup(p.stop)
        geoip._lookup.cache_clear()
        self.addCleanup(geoip._lookup.cache_clear)
        self.addCleanup(self.temp.cleanup)
        self.addCleanup(lambda: geoip._table and geoip._table.close())

    def lookup(self, ip): return geoip.lookup(ipaddress.ip_address(ip))

    def test_places_by_city_and_leaves_gaps_unknown(self):
        rows = geoip.build(io.StringIO(SAMPLE), self.path, '2026-12')
        self.assertEqual(rows, (8, 2))  # the two Sydney ranges are one row; unlisted stretches get a row each
        self.assertEqual(self.lookup('95.175.141.147'), 'Los Angeles, US')
        self.assertEqual(self.lookup('1.0.1.9'), 'Sydney, AU')
        self.assertEqual(self.lookup('1.0.2.9'), 'Victoria, AU')  # no city: the state
        self.assertEqual(self.lookup('5.0.0.1'), 'Stockholm, SE')
        self.assertEqual(self.lookup('2001:4860::8888'), 'Montreal, CA')
        for nowhere in ['3.0.0.1', '95.175.142.1', '2a00::1', '10.0.0.1', '127.0.0.1']:
            self.assertIsNone(self.lookup(nowhere), nowhere)
        self.assertIsNone(geoip.lookup(None))
        self.assertEqual(geoip.status()['month'], '2026-12')

    def test_a_broken_or_short_database_never_replaces_the_one_kept(self):
        geoip.build(io.StringIO(SAMPLE), self.path, '2026-11')
        kept = self.path.read_bytes()
        with patch.object(geoip, 'MINIMUM_ROWS', 100):
            self.assertRaises(ValueError, geoip.build, io.StringIO(SAMPLE), self.path, '2026-12')
        self.assertRaises(ValueError, geoip.build, io.StringIO('2.0.0.0,2.0.0.255,EU,SE,,X,0,0\n1.0.0.0,1.0.0.255,EU,SE,,Y,0,0\n'), self.path, '2026-12')
        self.assertEqual(self.path.read_bytes(), kept)
        self.path.write_bytes(kept[:-3])
        self.assertRaises(ValueError, geoip.Table, self.path)

    def test_refresh_falls_back_to_last_month_and_keeps_what_it_has(self):
        def download(month):
            if month == '2026-12': raise OSError('not out yet')
            geoip.build(io.StringIO(SAMPLE), geoip.FILE, month)
        with patch.object(geoip, '_download', side_effect=download) as fetched:
            self.assertTrue(geoip.refresh(datetime.date(2026, 12, 1)))
            self.assertEqual([c.args[0] for c in fetched.call_args_list], ['2026-12', '2026-11'])
            self.assertEqual(self.lookup('95.175.141.1'), 'Los Angeles, US')
            fetched.reset_mock(side_effect=True); fetched.side_effect = OSError('offline')
            self.assertTrue(geoip.refresh(datetime.date(2026, 12, 2)))  # last month's stays in use
            self.assertEqual(geoip.status()['month'], '2026-11')
            self.assertEqual(self.lookup('95.175.141.1'), 'Los Angeles, US')
        self.assertEqual(geoip.months(datetime.date(2027, 1, 15)), ['2027-01', '2026-12'])

    def test_matches_and_the_windows_app_get_estimates_only_where_providers_say_nothing(self):
        geoip.build(io.StringIO(SAMPLE), self.path, '2026-12')
        m = regions.enrich({'server': '95.175.141.147:7780', 'region': ''})
        self.assertEqual((m['region'], m['region_source'], m['region_provider']), ('Los Angeles, US', 'estimate', 'Estimated by DB-IP'))
        kept = regions.enrich({'server': '95.175.141.147:7780', 'region': 'US West'})
        self.assertEqual((kept['region'], kept['region_source']), ('US West', 'collector'))
        self.assertEqual(regions.enrich({'server': '34.126.176.219:7132', 'region': ''})['region'], 'Singapore')
        self.assertEqual(regions.locate('95.175.141.147:7780'), 'Los Angeles, US')
        self.assertEqual(regions.locate('34.126.176.219'), 'Singapore')
        with patch.object(server, 'live_interest', return_value=False):
            self.assertEqual(server.agent_info('PC', '95.175.141.147')['location'], 'Los Angeles, US')
            for nothing in ['', '192.168.1.5', 'nonsense', '1' * 100]:
                self.assertIsNone(server.agent_info('PC', nothing)['location'], nothing)
            self.assertIsNone(server.agent_info('PC')['location'])


if __name__ == '__main__':
    unittest.main()
