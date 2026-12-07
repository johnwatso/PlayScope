"""City estimates for servers the provider lists don't cover, from DB-IP's free database (CC BY 4.0, https://db-ip.com).

The whole database is downloaded once a month and kept as a compact file in the data folder, so looking up
a server never sends its address anywhere. Estimates are only used when no provider list places the server.
"""
import csv
import datetime
import gzip
import io
import ipaddress
import mmap
import os
from functools import lru_cache
from pathlib import Path
import re
import struct
import threading
import time
import urllib.request

SOURCE = 'DB-IP'
URL = 'https://download.db-ip.com/free/dbip-city-lite-{month}.csv.gz'
FILE = Path(os.environ.get('PLAYSCOPE_DATA_DIR', '/data'))/'geoip.bin'
MAGIC = b'PSGEO1\0\0'
HEAD = struct.Struct('>8s7sIII')  # magic, month (YYYY-MM), IPv4 rows, IPv6 rows, label bytes
V4, V6 = struct.Struct('>II'), struct.Struct('>16sI')
MINIMUM_ROWS = 100_000
_lock = threading.RLock()
_table = None
_revision = 0
_refreshing = False
_error = ''
_tried = 0


class Table:
    """Sorted range starts with a label each; label 0 means no estimate. Read straight from the mapped file."""
    def __init__(self, path):
        with open(path, 'rb') as f:
            self.map = mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_READ)
        magic, month, self.n4, self.n6, size = HEAD.unpack_from(self.map, 0)
        self.v4 = HEAD.size
        self.v6 = self.v4 + self.n4*V4.size
        start = self.v6 + self.n6*V6.size
        if magic != MAGIC or start + size != len(self.map) or self.n4 + self.n6 < MINIMUM_ROWS:
            self.map.close()
            raise ValueError('Not a complete location estimate file')
        self.month = month.decode('ascii')
        self.labels = [''] + self.map[start:].decode('utf-8').split('\n')

    def lookup(self, ip):
        if ip.version == 4: base, count, row, key = self.v4, self.n4, V4, int(ip).to_bytes(4, 'big')
        else: base, count, row, key = self.v6, self.n6, V6, ip.packed
        width = len(key)
        lo, hi = 0, count
        while lo < hi:  # first row starting after the address
            mid = (lo + hi)//2
            at = base + mid*row.size
            if self.map[at:at + width] <= key: lo = mid + 1
            else: hi = mid
        if not lo: return None
        label = int.from_bytes(self.map[base + (lo - 1)*row.size + width:base + lo*row.size], 'big')
        return self.labels[label] if 0 < label < len(self.labels) else None

    def close(self): self.map.close()


def label(row):
    """'Los Angeles, US' from a DB-IP row, the same form the Vultr list uses. Blank when there's no place or country."""
    country = row[3].strip().upper()
    place = re.sub(r'\s*\([^()]*\)$', '', row[5]).strip() or row[4].strip()
    if not re.fullmatch(r'[A-Z]{2}', country) or country == 'ZZ' or not place: return ''
    text = re.sub(r'\s+', ' ', f'{place}, {country}')
    return text if len(text) <= 80 else ''


def build(lines, path, month):
    """Writes a compact table from DB-IP's CSV rows. Neighbouring ranges in one place become one row."""
    labels, names = {'': 0}, []
    def index(text):
        if text not in labels:
            labels[text] = len(labels)
            names.append(text)
        return labels[text]
    tables = {4: bytearray(), 6: io.BytesIO()}
    last = {4: None, 6: None}  # (end, label) of the previous row of each kind
    for row in csv.reader(lines):
        if len(row) < 6: continue
        first, end = ipaddress.ip_address(row[0]), ipaddress.ip_address(row[1])
        version = first.version
        if end.version != version or end < first: raise ValueError('Unexpected range in the location database')
        previous = last[version]
        if previous and int(first) <= previous[0]: raise ValueError('Location database is not in order')
        place = index(label(row))
        out = tables[version]
        if previous and int(first) > previous[0] + 1 and previous[1]:
            gap = previous[0] + 1  # an address nobody listed has no estimate
            out.write(V6.pack(gap.to_bytes(16, 'big'), 0)) if version == 6 else out.extend(V4.pack(gap, 0))
            previous = (previous[0], 0)
        if not previous or previous[1] != place or int(first) != previous[0] + 1:
            out.write(V6.pack(first.packed, place)) if version == 6 else out.extend(V4.pack(int(first), place))
        last[version] = (int(end), place)
    for version, top in ((4, 2**32 - 1), (6, 2**128 - 1)):  # close the last range, so later addresses aren't put there
        if last[version] and last[version][1] and last[version][0] < top:
            gap = last[version][0] + 1
            tables[version].write(V6.pack(gap.to_bytes(16, 'big'), 0)) if version == 6 else tables[version].extend(V4.pack(gap, 0))
    v4, v6 = bytes(tables[4]), tables[6].getvalue()
    text = '\n'.join(names).encode('utf-8')
    rows = (len(v4)//V4.size, len(v6)//V6.size)
    if sum(rows) < MINIMUM_ROWS: raise ValueError('Location database unexpectedly small')
    temporary = path.with_suffix('.tmp')
    temporary.parent.mkdir(parents=True, exist_ok=True)
    with open(temporary, 'wb') as f:
        f.write(HEAD.pack(MAGIC, month.encode('ascii'), *rows, len(text)))
        f.write(v4); f.write(v6); f.write(text)
    temporary.replace(path)
    return rows


def months(today=None):
    """This month's database, then last month's, since a new one appears some time in the month."""
    today = today or datetime.date.today()
    last = (today.replace(day=1) - datetime.timedelta(days=1))
    return [today.strftime('%Y-%m'), last.strftime('%Y-%m')]


def _download(month):
    request = urllib.request.Request(URL.format(month=month), headers={'User-Agent':'PlayScope-region-data/1.0 (+https://github.com/johnwatso/PlayScope)'})
    with urllib.request.urlopen(request, timeout=60) as response:
        with gzip.open(response, 'rt', encoding='utf-8', newline='') as lines:
            build(lines, FILE, month)


def _load():
    global _table
    with _lock:
        if _table is not None: return
        try: _table = Table(FILE)
        except (OSError, ValueError): _table = False


@lru_cache(maxsize=8192)
def _lookup(ip, revision):
    with _lock: table = _table
    return table.lookup(ip) if table else None


def lookup(ip):
    """A city estimate such as 'Los Angeles, US' for a public address, or None."""
    _load()
    return _lookup(ip, _revision) if ip is not None and ip.is_global else None


def refresh(today=None):
    """Fetches the newest database unless the one kept is already this month's. True when one is in use."""
    global _table, _revision, _refreshing, _error, _tried
    _load()
    wanted = months(today)
    with _lock:
        if _refreshing: return False
        if _table and _table.month == wanted[0]: return True
        _refreshing, _tried = True, time.time()
    try:
        for month in wanted:
            if _table and _table.month >= month: return True
            try: _download(month)
            except Exception: continue
            table = Table(FILE)
            with _lock:
                old, _table = _table, table
                _revision += 1
                _lookup.cache_clear()
                _error = ''
            if old: old.close()
            return True
        with _lock: _error = 'Download failed; the last location estimates remain in use.' if _table else 'Download failed; estimates will be tried again tomorrow.'
        return bool(_table)
    finally:
        with _lock: _refreshing = False


def status():
    _load()
    with _lock:
        return {'source':SOURCE, 'month':_table.month if _table else None, 'refreshing':_refreshing, 'refresh_error':_error}


def start_updates():
    def run():
        while True:
            if time.time() - _tried >= 86400: refresh()
            time.sleep(3600)
    threading.Thread(target=run, name='location-estimate-refresh', daemon=True).start()
