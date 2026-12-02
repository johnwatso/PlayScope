#!/usr/bin/env python3
"""Refresh bundled provider locations. Downloads whole public feeds; never sends captured server IPs."""
import argparse
import csv
import io
import ipaddress
import json
from pathlib import Path
import urllib.request

GCP = 'https://www.gstatic.com/ipranges/cloud.json'
VULTR = 'https://geofeed.constant.com/'
# Human-readable names from https://cloud.google.com/compute/docs/regions-zones.
# New scopes without a reviewed name retain their published region code.
NAMES = {
    'africa-south1':'Johannesburg', 'asia-east1':'Taiwan', 'asia-east2':'Hong Kong',
    'asia-northeast1':'Tokyo', 'asia-northeast2':'Osaka', 'asia-northeast3':'Seoul',
    'asia-south1':'Mumbai', 'asia-south2':'Delhi', 'asia-southeast1':'Singapore',
    'asia-southeast2':'Jakarta', 'asia-southeast3':'Bangkok',
    'australia-southeast1':'Sydney', 'australia-southeast2':'Melbourne',
    'europe-central2':'Warsaw', 'europe-north1':'Finland', 'europe-north2':'Stockholm',
    'europe-southwest1':'Madrid', 'europe-west1':'Belgium', 'europe-west2':'London',
    'europe-west3':'Frankfurt', 'europe-west4':'Netherlands', 'europe-west6':'Zurich',
    'europe-west8':'Milan', 'europe-west9':'Paris', 'europe-west10':'Berlin', 'europe-west12':'Turin',
    'me-central1':'Doha', 'me-central2':'Dammam', 'me-west1':'Tel Aviv',
    'northamerica-northeast1':'Montreal', 'northamerica-northeast2':'Toronto',
    'northamerica-south1':'Queretaro', 'southamerica-east1':'Sao Paulo', 'southamerica-west1':'Santiago',
    'us-central1':'Iowa, US', 'us-east1':'South Carolina, US', 'us-east4':'Northern Virginia, US',
    'us-east5':'Columbus, US', 'us-south1':'Dallas, US', 'us-west1':'Oregon, US',
    'us-west2':'Los Angeles, US', 'us-west3':'Salt Lake City, US', 'us-west4':'Las Vegas, US',
}


def fetch(url):
    request = urllib.request.Request(url, headers={'User-Agent':'PlayScope-region-data/1.0 (+https://github.com/johnwatso/PlayScope)'})
    with urllib.request.urlopen(request, timeout=30) as response:
        return response.read().decode('utf-8-sig')


def generate(cloud, geofeed):
    rows = {}
    def add(prefix, label, provider, scope):
        net = ipaddress.ip_network(prefix)
        if any('\t' in v or '\n' in v for v in (label, provider, scope)):
            raise ValueError('Invalid feed text')
        row = (str(net), label, provider, scope)
        if str(net) in rows and rows[str(net)] != row:
            raise ValueError(f'Conflicting provider locations for {net}')
        rows[str(net)] = row
    for p in cloud['prefixes']:
        scope = p.get('scope', '')
        if scope and scope != 'global':
            add(p.get('ipv4Prefix') or p['ipv6Prefix'], NAMES.get(scope, scope), 'Google Cloud', scope)
    for row in csv.reader(io.StringIO(geofeed)):
        if not row or row[0].startswith('#') or len(row) < 4 or not row[3].strip():
            continue
        prefix, country, subdivision, city = (v.strip() for v in row[:4])
        add(prefix, f'{city}, {country}', 'Vultr', subdivision or country)
    if len(rows) < 1000:
        raise ValueError('Provider feeds unexpectedly small; keeping the previous snapshot')
    ordered = sorted(rows.values(), key=lambda r:(ipaddress.ip_network(r[0]).version, -ipaddress.ip_network(r[0]).prefixlen, int(ipaddress.ip_network(r[0]).network_address)))
    header = ['# Provider-declared hosting locations, not official game matchmaking regions.',
              '# Google Cloud: ' + GCP, '# Google Cloud creationTime: ' + cloud.get('creationTime','unknown'),
              '# Vultr: ' + VULTR, '# Prefix\tLocation\tProvider\tProvider region']
    return '\n'.join(header + ['\t'.join(row) for row in ordered]) + '\n'


