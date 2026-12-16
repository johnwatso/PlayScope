"""Cached provider-location lookup. Full feeds refresh off-thread; captured IPs never leave the server."""
import ipaddress
import os
from functools import lru_cache
from pathlib import Path
import threading
import time
from region_data import fetch, generate, load_cloud, GCP, VULTR
import geoip

BUNDLED = Path(__file__).with_name('regions.tsv')
CACHE = Path(os.environ.get('PLAYSCOPE_DATA_DIR', '/data'))/'regions.tsv'
_lock = threading.RLock()
_networks = None
_updated = 0
_revision = 0
_refreshing = False
_error = ''
_tried = 0
REFRESH_INTERVAL = 86400


def parse(text):
    rows = []
    for line in text.splitlines():
        if not line or line.startswith('#'): continue
        prefix, label, provider, scope = line.split('\t')
        rows.append((ipaddress.ip_network(prefix), label, provider, scope))
    if len(rows) < 1000: raise ValueError('Incomplete location snapshot')
    return tuple(sorted(rows, key=lambda r:r[0].prefixlen, reverse=True))


def _load():
    global _networks, _updated
    with _lock:
        if _networks is not None: return
        for path in (CACHE, BUNDLED):
            try:
                _networks = parse(path.read_text(encoding='utf-8'))
                _updated = path.stat().st_mtime
                return
            except (OSError, ValueError): continue
        _networks = ()


def server_ip(server):
    text = str(server or '').strip()
    try: ip = ipaddress.ip_address(text)
    except ValueError:
        try:
            if text.startswith('['):
                end = text.index(']')
                if text[end+1:] and not (text[end+1] == ':' and text[end+2:].isdigit()): return None
                ip = ipaddress.ip_address(text[1:end])
            else:
                host, port = text.rsplit(':', 1)
                if not port.isdigit() or not 0 < int(port) <= 65535: return None
                ip = ipaddress.ip_address(host)
        except (ValueError, IndexError): return None
    return ip.ipv4_mapped if isinstance(ip, ipaddress.IPv6Address) and ip.ipv4_mapped else ip


@lru_cache(maxsize=8192)
def _lookup(ip, revision):
    with _lock: networks = _networks
    for net, label, provider, scope in networks:
        if net.version == ip.version and ip in net:
            return label, provider, scope
    return None


def lookup(server):
    _load()
    ip = server_ip(server)
    return _lookup(ip, _revision) if ip and ip.is_global else None


def estimate(server):
    """DB-IP's city for a server no provider list covers, or None."""
    return geoip.lookup(server_ip(server))


def locate(server):
    """The best location label for a server: its provider's, else DB-IP's estimate."""
    found = lookup(server)
    return found[0] if found else estimate(server)


def enrich(match):
    found = lookup(match.get('server'))
    match['recorded_region'] = match.get('region') or ''
    match['region_source'] = 'collector' if match['recorded_region'] else 'unknown'
    if found:
        match['region'], match['region_provider'], match['region_code'] = found
        match['region_source'] = 'provider'
    elif not match['recorded_region'] and (guess := estimate(match.get('server'))):
        match['region'], match['region_provider'], match['region_code'] = guess, 'Estimated by DB-IP', ''
        match['region_source'] = 'estimate'
    return match


def status():
    _load()
    with _lock:
        return {'networks':len(_networks), 'updated':int(_updated), 'refreshing':_refreshing,
                'refresh_error':_error, 'refresh_interval_hours':REFRESH_INTERVAL//3600, 'estimates':geoip.status()}


def refresh():
    global _networks, _updated, _revision, _refreshing, _error, _tried
    with _lock:
        if _refreshing: return False
        _refreshing = True
        _tried = time.time()
    try:
        text = generate(load_cloud(fetch(GCP)), fetch(VULTR))
        networks = parse(text)
        CACHE.parent.mkdir(parents=True, exist_ok=True)
        temporary = CACHE.with_suffix('.tmp')
        temporary.write_text(text, encoding='utf-8')
        temporary.replace(CACHE)
        with _lock:
            _networks, _updated = networks, time.time()
            _revision += 1
            _lookup.cache_clear()
            _error = ''
        return True
    except Exception:
        with _lock: _error = 'Refresh failed; the last valid provider data remains in use.'
        return False
    finally:
        with _lock: _refreshing = False


def _refresh_due(valid_cache, now):
    with _lock:
        updated, tried = _updated, _tried
    return (not valid_cache or now - updated >= REFRESH_INTERVAL) and now - tried >= REFRESH_INTERVAL


def start_updates():
    def run():
        _load()
        try: parse(CACHE.read_text(encoding='utf-8')); valid_cache = True
        except (OSError,ValueError): valid_cache = False
        while True:
            if _refresh_due(valid_cache, time.time()):
                valid_cache = refresh() or valid_cache
            time.sleep(3600)
    threading.Thread(target=run, name='provider-region-refresh', daemon=True).start()
    geoip.start_updates()
