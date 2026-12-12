"""Pluggable game-specific match enrichment registry. Python stdlib only.

Games like THE FINALS (via finals.id) can register an adapter here so the server and Recording Manager
don't have to hard-code every game's metadata source.
"""
from __future__ import annotations

from typing import Callable


class Provider:
    """One game-specific metadata source (arena, mode, season, etc.)."""

    def __init__(
        self,
        slug: str,
        name: str,
        matcher: Callable[[dict], bool],
        info_fn: Callable[[], dict],
        recording_details_fn: Callable[[int, int], dict],
    ) -> None:
        self.slug = slug
        self.name = name
        self.matches_game = matcher
        self.info = info_fn
        self.recording_details = recording_details_fn


class Registry:
    def __init__(self) -> None:
        self._providers: dict[str, Provider] = {}

    def register(self, provider: Provider) -> None:
        self._providers[provider.slug] = provider

    def get(self, slug: str) -> Provider | None:
        return self._providers.get(slug)

    def all(self) -> list[Provider]:
        return list(self._providers.values())

    def for_recording(self, rec: dict) -> Provider | None:
        for p in self._providers.values():
            if p.matches_game(rec):
                return p
        return None

    def recording_details(self, start: int, end: int, game_slug: str = "") -> dict:
        if game_slug:
            p = self.get(game_slug)
            return p.recording_details(start, end) if p else {"on": False, "details": None, "synced": None}
        for p in self._providers.values():
            res = p.recording_details(start, end)
            if res.get("details"):
                return res
        # Fall back to first provider's status so existing callers see {"on": ..., "details": None, "synced": ...}
        first = next(iter(self._providers.values()), None)
        return first.recording_details(start, end) if first else {"on": False, "details": None, "synced": None}
