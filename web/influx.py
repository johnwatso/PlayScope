"""Pooled InfluxDB 2 HTTP client and Flux query/write helpers. Python stdlib only."""
from __future__ import annotations

import csv
import http.client
import io
import json
import math
import threading
import urllib.error
import urllib.parse
import urllib.request
from datetime import datetime

_ORIG_URLOPEN = urllib.request.urlopen

# Names that can look like numbers: a PC called 007, or NVIDIA driver 566.30.
TEXT = {
    "pc", "game", "server", "region", "profile", "gpu_driver", "gpu", "cpu",
    "collector_version", "game_version", "display_key", "display_name", "test",
    "tuning_device_id", "tuning_subsystem_id", "run_id", "benchmark_version", "display_source", "display_capture_status",
    "freesync_status", "freesync_source", "vrr_range_source", "vrr_active_status",
}


def num(v: str):
    try:
        f = float(v)
        if not math.isfinite(f):
            return v
        return int(f) if f.is_integer() and "." not in v and "e" not in v.lower() else f
    except ValueError:
        return v


def q(s: str) -> str:
    return '"' + str(s).replace("\\", "\\\\").replace('"', '\\"') + '"'


def to_unix(t) -> int:
    """Influx RFC3339 -> unix seconds."""
    return int(datetime.fromisoformat(str(t).replace("Z", "+00:00")).timestamp())


def parse_flux_csv(text: str) -> list[dict]:
    rows = []
    for block in text.replace("\r\n", "\n").split("\n\n"):  # each table has its own header
        if not block.strip():
            continue
        for row in csv.DictReader(io.StringIO(block)):
            out = {}
            for k, v in row.items():
                if k in ("", "result", "table", "_start", "_stop", "_measurement") or v == "" or k is None:
                    continue
                out[k] = v if k in TEXT else num(v)
            rows.append(out)
    return rows


class Pool:
    """Thread-local keep-alive HTTP/HTTPS connection pool for InfluxDB."""

    def __init__(self) -> None:
        self._local = threading.local()

    def _connect(self, parsed: urllib.parse.ParseResult, timeout: float) -> http.client.HTTPConnection:
        cls = http.client.HTTPSConnection if parsed.scheme == "https" else http.client.HTTPConnection
        port = parsed.port or (443 if parsed.scheme == "https" else 80)
        return cls(parsed.hostname or "127.0.0.1", port, timeout=timeout)

    def _get_conn(self, url: str, timeout: float) -> tuple[http.client.HTTPConnection, str]:
        parsed = urllib.parse.urlparse(url)
        key = (parsed.scheme, parsed.hostname, parsed.port)
        conns: dict = getattr(self._local, "conns", None)
        if conns is None:
            conns = self._local.conns = {}
        conn = conns.get(key)
        if conn is None:
            conn = self._connect(parsed, timeout)
            conns[key] = conn
        else:
            conn.timeout = timeout
        path = parsed.path or "/"
        if parsed.query:
            path = f"{path}?{parsed.query}"
        return conn, path

    def _drop_conn(self, url: str) -> None:
        parsed = urllib.parse.urlparse(url)
        key = (parsed.scheme, parsed.hostname, parsed.port)
        conns: dict = getattr(self._local, "conns", None) or {}
        conn = conns.pop(key, None)
        if conn is not None:
            try:
                conn.close()
            except Exception:
                pass

    def request(self, method: str, url: str, body: bytes, headers: dict[str, str], timeout: float = 30.0) -> tuple[int, bytes]:
        """Sends an HTTP request, reusing a keep-alive connection with one transparent reconnect on stale sockets."""
        for attempt in range(2):
            conn, path = self._get_conn(url, timeout)
            try:
                conn.request(method, path, body=body, headers=headers)
                resp = conn.getresponse()
                data = resp.read()
                status = resp.status
                if resp.will_close:
                    self._drop_conn(url)
                if status >= 400:
                    raise urllib.error.HTTPError(url, status, resp.reason, resp.headers, io.BytesIO(data))
                return status, data
            except urllib.error.HTTPError:
                raise
            except (http.client.HTTPException, OSError) as e:
                self._drop_conn(url)
                if attempt == 1:
                    raise urllib.error.URLError(e) from e
        raise urllib.error.URLError("InfluxDB connection failed")


POOL = Pool()


def query_flux(influx_url: str, org: str, token: str, query: str, timeout: float = 30.0) -> list[dict]:
    """Runs a Flux query via the keep-alive pool and returns rows as dicts."""
    body = json.dumps({
        "query": query,
        "type": "flux",
        "dialect": {"header": True, "annotations": [], "delimiter": ","},
    }).encode()
    qs = urllib.parse.urlencode({"org": org})
    url = f"{influx_url.rstrip('/')}/api/v2/query?{qs}"
    headers = {
        "Authorization": f"Token {token}",
        "Content-Type": "application/json",
        "Accept": "application/csv",
        "Connection": "keep-alive",
    }
    if urllib.request.urlopen is not _ORIG_URLOPEN:
        req = urllib.request.Request(url, body, headers)
        with urllib.request.urlopen(req, timeout=timeout) as r:
            return parse_flux_csv(r.read().decode())
    _, data = POOL.request("POST", url, body, headers, timeout=timeout)
    return parse_flux_csv(data.decode())


def write_lines(influx_url: str, org: str, bucket: str, token: str, payload: bytes, precision: str = "s", timeout: float = 15.0) -> int:
    """Forwards InfluxDB line protocol to /api/v2/write."""
    qs = urllib.parse.urlencode({"org": org, "bucket": bucket, "precision": precision})
    url = f"{influx_url.rstrip('/')}/api/v2/write?{qs}"
    headers = {
        "Authorization": f"Token {token}",
        "Content-Type": "text/plain; charset=utf-8",
        "Connection": "keep-alive",
    }
    status, _ = POOL.request("POST", url, payload, headers, timeout=timeout)
    return status
