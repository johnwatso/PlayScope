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
MAX_FEED_BYTES = 2 * 1024 * 1024
MAX_FEED_ROWS = 20_000
MAX_FIELD_CHARS = 256
MAX_ROW_CHARS = 2048
MAX_CSV_COLUMNS = 8
MAX_JSON_DEPTH = 16
MAX_OUTPUT_BYTES = 4 * 1024 * 1024
MINIMUM_ROWS = 1000
READ_CHUNK = 64 * 1024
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


class FeedLimitError(ValueError):
    """A provider response exceeded a resource budget."""


def fetch(url):
    request = urllib.request.Request(url, headers={
        'User-Agent':'PlayScope-region-data/1.0 (+https://github.com/johnwatso/PlayScope)',
        'Accept-Encoding':'identity',
    })
    with urllib.request.urlopen(request, timeout=30) as response:
        encoding = (response.headers.get('Content-Encoding') or 'identity').strip().lower()
        if encoding != 'identity':
            raise FeedLimitError('Compressed provider feeds are not accepted')
        announced = response.headers.get('Content-Length')
        if announced is not None:
            try:
                announced = int(announced)
            except (TypeError, ValueError) as exc:
                raise FeedLimitError('Invalid provider feed Content-Length') from exc
            if announced < 0 or announced > MAX_FEED_BYTES:
                raise FeedLimitError('Provider feed exceeds the download limit')
        data = bytearray()
        while len(data) <= MAX_FEED_BYTES:
            chunk = response.read(min(READ_CHUNK, MAX_FEED_BYTES + 1 - len(data)))
            if not chunk:
                break
            data.extend(chunk)
        if len(data) > MAX_FEED_BYTES:
            raise FeedLimitError('Provider feed exceeds the download limit')
        return bytes(data).decode('utf-8-sig')


def load_cloud(text):
    if not isinstance(text, str):
        raise ValueError('Invalid Google Cloud feed')
    if len(text) > MAX_FEED_BYTES:
        raise FeedLimitError('Google Cloud feed exceeds the parse limit')
    depth = 0
    quoted = escaped = False
    for char in text:
        if quoted:
            if escaped:
                escaped = False
            elif char == '\\':
                escaped = True
            elif char == '"':
                quoted = False
        elif char == '"':
            quoted = True
        elif char in '[{':
            depth += 1
            if depth > MAX_JSON_DEPTH:
                raise FeedLimitError('Google Cloud feed exceeds the nesting limit')
        elif char in ']}':
            depth -= 1
    cloud = json.loads(text)
    if not isinstance(cloud, dict) or not isinstance(cloud.get('prefixes'), list):
        raise ValueError('Invalid Google Cloud feed')
    if len(cloud['prefixes']) > MAX_FEED_ROWS:
        raise FeedLimitError('Google Cloud feed exceeds the row limit')
    return cloud


def generate(cloud, geofeed):
    if not isinstance(cloud, dict) or not isinstance(cloud.get('prefixes'), list):
        raise ValueError('Invalid Google Cloud feed')
    if len(cloud['prefixes']) > MAX_FEED_ROWS:
        raise FeedLimitError('Google Cloud feed exceeds the row limit')
    if not isinstance(geofeed, str):
        raise ValueError('Invalid Vultr feed')
    if len(geofeed) > MAX_FEED_BYTES:
        raise FeedLimitError('Vultr feed exceeds the parse limit')
    rows = {}
    def add(prefix, label, provider, scope):
        values = (prefix, label, provider, scope)
        if not all(isinstance(v, str) for v in values):
            raise ValueError('Invalid provider feed field')
        if any(len(v) > MAX_FIELD_CHARS for v in values):
            raise FeedLimitError('Provider feed field exceeds the length limit')
        if any('\t' in v or '\r' in v or '\n' in v for v in values):
            raise ValueError('Invalid feed text')
        net = ipaddress.ip_network(prefix)
        row = (str(net), label, provider, scope)
        if str(net) in rows and rows[str(net)] != row:
            raise ValueError(f'Conflicting provider locations for {net}')
        if str(net) not in rows and len(rows) >= MAX_FEED_ROWS:
            raise FeedLimitError('Provider feeds exceed the output row limit')
        rows[str(net)] = row
    for p in cloud['prefixes']:
        if not isinstance(p, dict):
            raise ValueError('Invalid Google Cloud prefix')
        scope = p.get('scope', '')
        if not isinstance(scope, str):
            raise ValueError('Invalid Google Cloud scope')
        if len(scope) > MAX_FIELD_CHARS:
            raise FeedLimitError('Google Cloud scope exceeds the length limit')
        if scope and scope != 'global':
            prefix = p.get('ipv4Prefix') or p.get('ipv6Prefix')
            add(prefix, NAMES.get(scope, scope), 'Google Cloud', scope)
    for line_number, line in enumerate(io.StringIO(geofeed), 1):
        if line_number > MAX_FEED_ROWS:
            raise FeedLimitError('Vultr feed exceeds the row limit')
        if len(line) > MAX_ROW_CHARS:
            raise FeedLimitError('Vultr feed row exceeds the length limit')
        try:
            row = next(csv.reader([line], strict=True))
        except csv.Error as exc:
            raise ValueError('Invalid Vultr CSV') from exc
        if len(row) > MAX_CSV_COLUMNS:
            raise FeedLimitError('Vultr feed row exceeds the column limit')
        if not row or row[0].startswith('#') or len(row) < 4 or not row[3].strip():
            continue
        prefix, country, subdivision, city = (v.strip() for v in row[:4])
        add(prefix, f'{city}, {country}', 'Vultr', subdivision or country)
    if len(rows) < MINIMUM_ROWS:
        raise ValueError('Provider feeds unexpectedly small; keeping the previous snapshot')
    ordered = sorted(rows.values(), key=lambda r:(ipaddress.ip_network(r[0]).version, -ipaddress.ip_network(r[0]).prefixlen, int(ipaddress.ip_network(r[0]).network_address)))
    creation = cloud.get('creationTime', 'unknown')
    if not isinstance(creation, str) or any(c in creation for c in '\r\n'):
        raise ValueError('Invalid Google Cloud creation time')
    if len(creation) > MAX_FIELD_CHARS:
        raise FeedLimitError('Google Cloud creation time exceeds the length limit')
    header = ['# Provider-declared hosting locations, not official game matchmaking regions.',
              '# Google Cloud: ' + GCP, '# Google Cloud creationTime: ' + creation,
              '# Vultr: ' + VULTR, '# Prefix\tLocation\tProvider\tProvider region']
    output = io.StringIO()
    output_bytes = 0
    def write(line):
        nonlocal output_bytes
        output_bytes += len(line.encode('utf-8')) + 1
        if output_bytes > MAX_OUTPUT_BYTES:
            raise FeedLimitError('Generated provider snapshot exceeds the output limit')
        output.write(line + '\n')
    for line in header:
        write(line)
    for row in ordered:
        write('\t'.join(row))
    return output.getvalue()


