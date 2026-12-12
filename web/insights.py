"""Proactive performance, thermal, stutter, and connection insights ("What changed?"). Python stdlib only."""
from __future__ import annotations

import statistics

import display
import recordings


def _wavg(ms: list[dict], key: str) -> float | None:
    pts = [(float(m[key]), float(m.get("minutes") or 0)) for m in ms if isinstance(m.get(key), (int, float))]
    if not pts:
        return None
    w = sum(p[1] for p in pts)
    return sum(v * mw for v, mw in pts) / w if w > 0 else statistics.fmean(p[0] for p in pts)


def _stutter_rate(ms: list[dict]) -> float | None:
    obs, count = 0.0, 0
    for m in ms:
        s = m.get("stutters") or {}
        if s.get("method") == "per-frame" and isinstance(s.get("observed_seconds"), (int, float)) and s["observed_seconds"] > 0:
            obs += s["observed_seconds"]
            count += s.get("count") or 0
    return count * 3600 / obs if obs >= 180 else None


def _driver_or_version_changes(ms: list[dict], dim: str, label_prefix: str) -> list[dict]:
    """Finds significant like-for-like FPS or stutter shifts between the latest and previous value of `dim`."""
    out = []
    # Group by (pc, game, display_config, kind) so comparisons stay fair.
    buckets: dict[tuple, list[dict]] = {}
    for m in ms:
        val = str(m.get(dim) or "").strip()
        if not val or val.lower() in ("unknown", "not recorded", "unlabelled"):
            continue
        key = (m.get("pc", ""), m.get("game", ""), display.config(m), "play" if recordings.is_play(m) else "match")
        buckets.setdefault(key, []).append(m)

    for (pc, game, _disp, _kind), group in buckets.items():
        by_val: dict[str, list[dict]] = {}
        for m in group:
            by_val.setdefault(str(m[dim]), []).append(m)
        if len(by_val) < 2:
            continue
        # Order values by their most recent match.
        ordered = sorted(by_val.items(), key=lambda kv: max(m["start"] for m in kv[1]), reverse=True)
        (cur_val, cur_ms), (prev_val, prev_ms) = ordered[0], ordered[1]
        if len(cur_ms) < 2 or len(prev_ms) < 2:
            continue
        cur_fps, prev_fps = _wavg(cur_ms, "fps_avg"), _wavg(prev_ms, "fps_avg")
        if cur_fps and prev_fps and prev_fps > 0:
            pct = (cur_fps - prev_fps) / prev_fps * 100
            if abs(pct) >= 8.0:
                direction = "higher" if pct > 0 else "lower"
                severity = "good" if pct > 0 else "warn"
                out.append({
                    "kind": f"{dim}_fps",
                    "severity": severity,
                    "game": game,
                    "pc": pc,
                    "title": f"{game}: avg FPS {abs(pct):.0f}% {direction} on {label_prefix} {cur_val}",
                    "detail": f"{cur_fps:.0f} FPS across {len(cur_ms)} recordings vs {prev_fps:.0f} FPS on {label_prefix} {prev_val} ({len(prev_ms)} recordings, same display settings).",
                    "delta_pct": round(pct, 1),
                    "latest": max(m["start"] for m in cur_ms),
                })
        cur_st, prev_st = _stutter_rate(cur_ms), _stutter_rate(prev_ms)
        if cur_st is not None and prev_st is not None and cur_st >= 12 and cur_st >= max(prev_st * 2.0, prev_st + 10):
            out.append({
                "kind": f"{dim}_stutters",
                "severity": "warn",
                "game": game,
                "pc": pc,
                "title": f"{game}: stutters jumped on {label_prefix} {cur_val}",
                "detail": f"{cur_st:.0f}/hr vs {prev_st:.0f}/hr on {label_prefix} {prev_val} (per-frame measured).",
                "latest": max(m["start"] for m in cur_ms),
            })
    return out


def _thermal_alerts(ms: list[dict]) -> list[dict]:
    """Flags recent recordings with high GPU hotspot or CPU temperatures."""
    if not ms:
        return []
    recent = sorted(ms, key=lambda m: -m["start"])[:10]
    out = []
    hot_gpu = [m for m in recent if isinstance(m.get("gpu_hotspot_max"), (int, float)) and m["gpu_hotspot_max"] >= 95]
    if hot_gpu:
        peak = max(m["gpu_hotspot_max"] for m in hot_gpu)
        out.append({
            "kind": "thermal_gpu",
            "severity": "bad" if peak >= 102 else "warn",
            "game": hot_gpu[0].get("game", ""),
            "pc": hot_gpu[0].get("pc", ""),
            "title": f"GPU hotspot reached {peak:.0f}°C",
            "detail": f"Seen in {len(hot_gpu)} of the last {len(recent)} recordings (highest in {hot_gpu[0].get('game', 'a match')}). Check fan curves or airflow.",
            "latest": hot_gpu[0]["start"],
        })
    hot_cpu = [m for m in recent if isinstance(m.get("cpu_temp_max"), (int, float)) and m["cpu_temp_max"] >= 92]
    if hot_cpu:
        peak = max(m["cpu_temp_max"] for m in hot_cpu)
        out.append({
            "kind": "thermal_cpu",
            "severity": "bad" if peak >= 98 else "warn",
            "game": hot_cpu[0].get("game", ""),
            "pc": hot_cpu[0].get("pc", ""),
            "title": f"CPU temperature reached {peak:.0f}°C",
            "detail": f"Seen in {len(hot_cpu)} of the last {len(recent)} recordings (highest in {hot_cpu[0].get('game', 'a match')}).",
            "latest": hot_cpu[0]["start"],
        })
    return out


def _network_alerts(ms: list[dict]) -> list[dict]:
    online = [m for m in sorted(ms, key=lambda m: -m["start"]) if not recordings.is_play(m) and m.get("connection")][:10]
    rough = [m for m in online if m.get("connection") == "rough"]
    if len(rough) >= 3:
        regions = sorted({m.get("region") for m in rough if m.get("region")})
        where = f" ({', '.join(regions[:3])})" if regions else ""
        return [{
            "kind": "network_rough",
            "severity": "warn",
            "game": rough[0].get("game", ""),
            "pc": rough[0].get("pc", ""),
            "title": f"{len(rough)} of the last {len(online)} matches had a rough connection",
            "detail": f"Elevated lag spikes or packet loss{where}. Check the Network page to see if one server or region stands out.",
            "latest": rough[0]["start"],
        }]
    return []


SEVERITY_ORDER = {"bad": 0, "warn": 1, "good": 2, "info": 3}


def generate(ms: list[dict], limit: int = 5) -> list[dict]:
    """Returns up to `limit` proactive insights ordered by severity and recency."""
    if not ms:
        return []
    items = []
    items.extend(_driver_or_version_changes(ms, "gpu_driver", "driver"))
    items.extend(_driver_or_version_changes(ms, "profile", "profile"))
    items.extend(_driver_or_version_changes(ms, "version", "version"))
    items.extend(_thermal_alerts(ms))
    items.extend(_network_alerts(ms))
    items.sort(key=lambda x: (SEVERITY_ORDER.get(x["severity"], 9), -(x.get("latest") or 0)))
    return items[:limit]
