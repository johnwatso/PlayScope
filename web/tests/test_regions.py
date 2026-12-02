import importlib.util
import ipaddress
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch
sys.path.insert(0,str(Path(__file__).parents[1]))
import regions


class RegionTests(unittest.TestCase):
    def test_missing_captures_and_specific_prefixes(self):
        for ip in ['34.126.176.219:7132','34.124.131.205:7395','34.142.198.52:7076','34.21.233.214:7138']:
            self.assertEqual(regions.lookup(ip)[0],'Singapore')
        self.assertEqual(regions.lookup('34.126.206.155:7491')[0],'Melbourne')
        self.assertEqual(regions.lookup('34.81.88.3:7569')[0],'Taiwan')
        self.assertEqual(regions.lookup('149.28.165.198:44998')[0],'Alexandria, AU')

    def test_ipv6_and_safe_unknowns(self):
        self.assertEqual(regions.lookup('[::ffff:34.126.176.219]:7132')[0],'Singapore')
        for value in ['127.0.0.1:80','2001:db8::1','not-an-ip:1234','203.0.113.1:1234']:
            self.assertIsNone(regions.lookup(value))
        rows=regions.parse(regions.BUNDLED.read_text())
        net,label,_,_=next(row for row in rows if row[0].version==6)
        self.assertEqual(regions.lookup(f'[{net.network_address}]:7000')[0],label)

    def test_provider_enrichment_retains_recorded_value(self):
        m=regions.enrich({'server':'34.126.176.219:7132','region':'old label'})
        self.assertEqual(m['region'],'Singapore')
        self.assertEqual(m['recorded_region'],'old label')
        self.assertEqual(m['region_source'],'provider')

    def test_refresh_updates_cached_lookups_and_failure_keeps_last_valid_data(self):
        text=regions.BUNDLED.read_text().replace('Singapore\tGoogle Cloud','Updated Singapore\tGoogle Cloud')
        with tempfile.TemporaryDirectory() as temp, patch.object(regions,'CACHE',Path(temp)/'regions.tsv'), patch.object(regions,'_networks',None), patch.object(regions,'_revision',0), patch.object(regions,'_error',''), patch.object(regions,'_updated',0):
            regions._lookup.cache_clear()
            self.assertEqual(regions.lookup('34.126.176.219')[0],'Singapore')
            with patch.object(regions,'fetch',side_effect=['{}','feed']),patch.object(regions,'generate',return_value=text):
                self.assertTrue(regions.refresh())
            self.assertEqual(regions.lookup('34.126.176.219')[0],'Updated Singapore')
            saved=regions.CACHE.read_text()
            with patch.object(regions,'fetch',side_effect=OSError('offline')):
                self.assertFalse(regions.refresh())
            self.assertEqual(regions.CACHE.read_text(),saved)
            self.assertEqual(regions.lookup('34.126.176.219')[0],'Updated Singapore')
        regions._lookup.cache_clear()
