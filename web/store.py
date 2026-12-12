"""Persistent SQLite metadata, quality cache, and revocable ingest tokens. Python stdlib only."""
from __future__ import annotations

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
            """
        )
        conn.commit()
        self._conn = conn
        return conn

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
