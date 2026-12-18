"""Persistent SQLite metadata, quality cache, and revocable ingest tokens. Python stdlib only."""
from __future__ import annotations

from contextlib import contextmanager
import hashlib
import hmac
import json
import secrets
import sqlite3
import threading
import time
from pathlib import Path

TOKEN_PREFIX = "ps_"
MAX_NOTE_LEN = 500
MAX_TAGS = 12
MAX_TAG_LEN = 32


def _hash_token(raw: str) -> str:
    return hashlib.sha256(raw.encode("utf-8")).hexdigest()


def clean_tags(tags) -> list[str]:
    if not isinstance(tags, list):
        return []
    out, seen = [], set()
    for t in tags:
        if not isinstance(t, str):
            continue
        s = " ".join(t.strip().split())
        if not s or len(s) > MAX_TAG_LEN:
            continue
        key = s.casefold()
        if key not in seen:
            seen.add(key)
            out.append(s)
        if len(out) >= MAX_TAGS:
            break
    return out


def clean_note(note) -> str:
    if not isinstance(note, str):
        return ""
    return note.strip()[:MAX_NOTE_LEN]


class Store:
    """Thread-safe SQLite store backed by a single file in the dashboard data directory."""

    def __init__(self, path: Path) -> None:
        self._path = Path(path)
        self._lock = threading.RLock()
        self._conn: sqlite3.Connection | None = None

    @property
    def path(self) -> Path:
        return self._path

    def close(self) -> None:
        with self._lock:
            if self._conn is not None:
                try:
                    self._conn.close()
                except Exception:
                    pass
                self._conn = None

    def _db(self) -> sqlite3.Connection:
        if self._conn is not None:
            return self._conn
        self._path.parent.mkdir(parents=True, exist_ok=True)
        conn = sqlite3.connect(str(self._path), check_same_thread=False, timeout=10.0)
        conn.row_factory = sqlite3.Row
        conn.execute("PRAGMA journal_mode=WAL")
        conn.execute("PRAGMA synchronous=NORMAL")
        conn.executescript(
            """
            CREATE TABLE IF NOT EXISTS tuning_config (
                pc TEXT NOT NULL, gpu TEXT NOT NULL, fingerprint TEXT NOT NULL, canonical TEXT NOT NULL,
                name TEXT NOT NULL DEFAULT '', note TEXT NOT NULL DEFAULT '', favourite INTEGER NOT NULL DEFAULT 0,
                baseline INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(pc,gpu,fingerprint)
            );
            CREATE UNIQUE INDEX IF NOT EXISTS tuning_baseline ON tuning_config(pc,gpu) WHERE baseline=1;
            CREATE TABLE IF NOT EXISTS tuning_incident (
                pc TEXT NOT NULL, gpu TEXT NOT NULL, incident TEXT NOT NULL, recording TEXT NOT NULL,
                reported INTEGER NOT NULL, annotation TEXT NOT NULL, note TEXT NOT NULL, PRIMARY KEY(pc,gpu,incident)
            );
            CREATE TABLE IF NOT EXISTS tuning_session (
                id INTEGER PRIMARY KEY, pc TEXT NOT NULL, gpu TEXT NOT NULL, name TEXT NOT NULL,
                objective TEXT NOT NULL, baseline TEXT NOT NULL, workload TEXT NOT NULL,
                state TEXT NOT NULL, windows TEXT NOT NULL, created INTEGER NOT NULL
            );
            CREATE UNIQUE INDEX IF NOT EXISTS tuning_active ON tuning_session(pc,gpu) WHERE state='active';
            CREATE TABLE IF NOT EXISTS tuning_ack (
                pc TEXT NOT NULL, gpu TEXT NOT NULL, signature TEXT NOT NULL, PRIMARY KEY(pc,gpu,signature)
            );
            CREATE TABLE IF NOT EXISTS tuning_manual (
                pc TEXT NOT NULL, gpu TEXT NOT NULL, recording TEXT NOT NULL, settings TEXT NOT NULL,
                PRIMARY KEY(pc,gpu,recording)
            );
            CREATE TABLE IF NOT EXISTS quality_cache (
                match_id TEXT PRIMARY KEY,
                end_ts INTEGER NOT NULL,
                payload TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS match_meta (
                match_id TEXT PRIMARY KEY,
                note TEXT NOT NULL DEFAULT '',
                tags TEXT NOT NULL DEFAULT '[]',
                hidden INTEGER NOT NULL DEFAULT 0,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS ingest_tokens (
                id TEXT PRIMARY KEY,
                label TEXT NOT NULL,
                pc TEXT NOT NULL DEFAULT '',
                token_hash TEXT NOT NULL UNIQUE,
                created_at INTEGER NOT NULL,
                last_used_at INTEGER,
                revoked_at INTEGER
            );
            CREATE TABLE IF NOT EXISTS ingest_usage (
                token_id TEXT NOT NULL,
                day INTEGER NOT NULL,
                bytes INTEGER NOT NULL DEFAULT 0,
                points INTEGER NOT NULL DEFAULT 0,
                suspended_until INTEGER,
                PRIMARY KEY (token_id, day)
            );
            CREATE TABLE IF NOT EXISTS ingest_series (
                token_id TEXT NOT NULL,
                day INTEGER NOT NULL,
                series_hash TEXT NOT NULL,
                PRIMARY KEY (token_id, day, series_hash)
            );
            CREATE TABLE IF NOT EXISTS ingest_fields (
                token_id TEXT NOT NULL,
                day INTEGER NOT NULL,
                field_hash TEXT NOT NULL,
                PRIMARY KEY (token_id, day, field_hash)
            );
            """
        )
        conn.commit()
        self._conn = conn
        return conn

    @contextmanager
    def transaction(self):
        with self._lock, self._db() as db:
            yield db

    # ---------- Quality cache ----------

    def load_quality(self) -> dict[str, dict]:
        with self._lock:
            try:
                rows = self._db().execute("SELECT match_id, payload FROM quality_cache").fetchall()
            except (sqlite3.Error, OSError):
                return {}
            out: dict[str, dict] = {}
            for r in rows:
                try:
                    out[r["match_id"]] = json.loads(r["payload"])
                except ValueError:
                    continue
            return out

    def save_quality(self, items: dict[str, tuple[int, dict]]) -> None:
        if not items:
            return
        now = int(time.time())
        with self._lock:
            try:
                db = self._db()
                db.executemany(
                    "INSERT OR REPLACE INTO quality_cache (match_id, end_ts, payload, updated_at) VALUES (?, ?, ?, ?)",
                    [(str(mid), int(end_ts), json.dumps(payload), now) for mid, (end_ts, payload) in items.items()],
                )
                db.commit()
            except (sqlite3.Error, OSError):
                pass

    def delete_match(self, match_id: str) -> None:
        with self._lock:
            try:
                db = self._db()
                db.execute("DELETE FROM quality_cache WHERE match_id = ?", (str(match_id),))
                db.execute("DELETE FROM match_meta WHERE match_id = ?", (str(match_id),))
                db.execute("DELETE FROM tuning_incident WHERE recording = ?", ("game/" + str(match_id),))
                db.execute("DELETE FROM tuning_manual WHERE recording = ?", ("game/" + str(match_id),))
                db.commit()
            except (sqlite3.Error, OSError):
                pass

    # ---------- Match metadata (notes, tags, hidden) ----------

    def all_meta(self) -> dict[str, dict]:
        with self._lock:
            try:
                rows = self._db().execute("SELECT match_id, note, tags, hidden, updated_at FROM match_meta").fetchall()
            except (sqlite3.Error, OSError):
                return {}
            out = {}
            for r in rows:
                try:
                    tags = json.loads(r["tags"]) if r["tags"] else []
                except ValueError:
                    tags = []
                out[r["match_id"]] = {
                    "note": r["note"] or "",
                    "tags": tags if isinstance(tags, list) else [],
                    "hidden": bool(r["hidden"]),
                    "updated_at": r["updated_at"],
                }
            return out

    def get_meta(self, match_id: str) -> dict:
        with self._lock:
            try:
                r = self._db().execute(
                    "SELECT note, tags, hidden, updated_at FROM match_meta WHERE match_id = ?", (str(match_id),)
                ).fetchone()
            except (sqlite3.Error, OSError):
                return {"note": "", "tags": [], "hidden": False}
            if not r:
                return {"note": "", "tags": [], "hidden": False}
            try:
                tags = json.loads(r["tags"]) if r["tags"] else []
            except ValueError:
                tags = []
            return {"note": r["note"] or "", "tags": tags, "hidden": bool(r["hidden"]), "updated_at": r["updated_at"]}

    def set_meta(self, match_id: str, *, note=None, tags=None, hidden=None) -> dict:
        mid = str(match_id)
        with self._lock:
            cur = self.get_meta(mid)
            new_note = cur["note"] if note is None else clean_note(note)
            new_tags = cur["tags"] if tags is None else clean_tags(tags)
            new_hidden = cur["hidden"] if hidden is None else bool(hidden)
            now = int(time.time())
            db = self._db()
            if not new_note and not new_tags and not new_hidden:
                db.execute("DELETE FROM match_meta WHERE match_id = ?", (mid,))
            else:
                db.execute(
                    "INSERT OR REPLACE INTO match_meta (match_id, note, tags, hidden, updated_at) VALUES (?, ?, ?, ?, ?)",
                    (mid, new_note, json.dumps(new_tags), int(new_hidden), now),
                )
            db.commit()
            return {"note": new_note, "tags": new_tags, "hidden": new_hidden, "updated_at": now}

    # ---------- Ingest tokens ----------

    def create_token(self, label: str, pc: str = "") -> dict:
        label = " ".join(str(label or "").strip().split())[:64]
        if not label:
            raise ValueError("Token label is required")
        pc = " ".join(str(pc or "").strip().split())[:64]
        raw = TOKEN_PREFIX + secrets.token_urlsafe(24)
        tid = secrets.token_hex(8)
        now = int(time.time())
        with self._lock:
            db = self._db()
            db.execute(
                "INSERT INTO ingest_tokens (id, label, pc, token_hash, created_at) VALUES (?, ?, ?, ?, ?)",
                (tid, label, pc, _hash_token(raw), now),
            )
            db.commit()
        return {"id": tid, "label": label, "pc": pc, "token": raw, "created_at": now, "last_used_at": None, "revoked_at": None}

    def list_tokens(self) -> list[dict]:
        with self._lock:
            try:
                rows = self._db().execute(
                    "SELECT id, label, pc, created_at, last_used_at, revoked_at FROM ingest_tokens ORDER BY created_at DESC"
                ).fetchall()
            except (sqlite3.Error, OSError):
                return []
            return [dict(r) for r in rows]

    def revoke_token(self, token_id: str) -> bool:
        with self._lock:
            db = self._db()
            cur = db.execute(
                "UPDATE ingest_tokens SET revoked_at = ? WHERE id = ? AND revoked_at IS NULL",
                (int(time.time()), str(token_id)),
            )
            db.commit()
            return cur.rowcount > 0

    def verify_token(self, raw: str) -> dict | None:
        """Returns token metadata if raw matches an active revocable token, else None."""
        if not raw or len(raw) > 256:
            return None
        digest = _hash_token(raw)
        with self._lock:
            try:
                r = self._db().execute(
                    "SELECT id, label, pc, token_hash, created_at, last_used_at, revoked_at FROM ingest_tokens WHERE token_hash = ?",
                    (digest,),
                ).fetchone()
            except (sqlite3.Error, OSError):
                return None
            if not r or r["revoked_at"] is not None:
                return None
            if not hmac.compare_digest(r["token_hash"], digest):
                return None
            now = int(time.time())
            try:
                self._db().execute("UPDATE ingest_tokens SET last_used_at = ? WHERE id = ?", (now, r["id"]))
                self._db().commit()
            except (sqlite3.Error, OSError):
                pass
            return {"id": r["id"], "label": r["label"], "pc": r["pc"]}

    def reserve_ingest(self, token_id: str, byte_count: int, point_count: int, series_hashes: set[str], field_hashes: set[str], *,
                       max_bytes: int, max_points: int, max_series: int, max_fields: int, now: int | None = None) -> dict | None:
        """Atomically reserves a scoped token's daily write budget, or suspends it until the next UTC day."""
        now = int(time.time()) if now is None else int(now)
        day = now - now % 86400
        until = day + 86400
        with self._lock:
            db = self._db()
            try:
                db.execute("BEGIN IMMEDIATE")
                usage = db.execute(
                    "SELECT bytes, points, suspended_until FROM ingest_usage WHERE token_id = ? AND day = ?",
                    (str(token_id), day),
                ).fetchone()
                if usage and (usage["suspended_until"] or 0) > now:
                    db.commit()
                    return {"allowed": False, "retry_after": usage["suspended_until"] - now}
                existing = {
                    r["series_hash"] for r in db.execute(
                        "SELECT series_hash FROM ingest_series WHERE token_id = ? AND day = ?",
                        (str(token_id), day),
                    )
                }
                existing_fields = {
                    r["field_hash"] for r in db.execute(
                        "SELECT field_hash FROM ingest_fields WHERE token_id = ? AND day = ?",
                        (str(token_id), day),
                    )
                }
                used_bytes = usage["bytes"] if usage else 0
                used_points = usage["points"] if usage else 0
                exceeds = (byte_count < 0 or point_count < 0 or used_bytes + byte_count > max_bytes
                           or used_points + point_count > max_points
                           or len(existing | set(series_hashes)) > max_series
                           or len(existing_fields | set(field_hashes)) > max_fields)
                if exceeds:
                    db.execute(
                        """INSERT INTO ingest_usage (token_id, day, bytes, points, suspended_until)
                           VALUES (?, ?, ?, ?, ?)
                           ON CONFLICT(token_id, day) DO UPDATE SET suspended_until = excluded.suspended_until""",
                        (str(token_id), day, used_bytes, used_points, until),
                    )
                    db.commit()
                    return {"allowed": False, "retry_after": until - now}
                db.execute(
                    """INSERT INTO ingest_usage (token_id, day, bytes, points)
                       VALUES (?, ?, ?, ?)
                       ON CONFLICT(token_id, day) DO UPDATE SET
                           bytes = bytes + excluded.bytes,
                           points = points + excluded.points""",
                    (str(token_id), day, int(byte_count), int(point_count)),
                )
                db.executemany(
                    "INSERT OR IGNORE INTO ingest_series (token_id, day, series_hash) VALUES (?, ?, ?)",
                    ((str(token_id), day, value) for value in series_hashes),
                )
                db.executemany(
                    "INSERT OR IGNORE INTO ingest_fields (token_id, day, field_hash) VALUES (?, ?, ?)",
                    ((str(token_id), day, value) for value in field_hashes),
                )
                # These rows are accounting state, not telemetry history; only the active and previous day are useful.
                db.execute("DELETE FROM ingest_usage WHERE day < ?", (day - 86400,))
                db.execute("DELETE FROM ingest_series WHERE day < ?", (day - 86400,))
                db.execute("DELETE FROM ingest_fields WHERE day < ?", (day - 86400,))
                db.commit()
                return {"allowed": True, "retry_after": 0}
            except (sqlite3.Error, OSError):
                try:
                    db.rollback()
                except sqlite3.Error:
                    pass
                return None

    def release_ingest(self, token_id: str, byte_count: int, point_count: int, *, now: int | None = None) -> None:
        """Returns byte and point budget when the already-reserved backend write did not persist."""
        now = int(time.time()) if now is None else int(now)
        day = now - now % 86400
        with self._lock:
            try:
                self._db().execute(
                    """UPDATE ingest_usage SET bytes = MAX(0, bytes - ?), points = MAX(0, points - ?)
                       WHERE token_id = ? AND day = ?""",
                    (max(0, int(byte_count)), max(0, int(point_count)), str(token_id), day),
                )
                self._db().commit()
            except (sqlite3.Error, OSError):
                pass
