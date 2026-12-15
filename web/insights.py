"""Proactive performance, thermal, stutter, and connection insights ("What changed?"). Python stdlib only."""
from __future__ import annotations

import statistics

import display
import recordings

COMPARE = {"driver": "gpu_driver", "profile": "profile", "pc": "pc", "version": "version"}
# What has to be the same for a comparison to be like-for-like, besides the game. A PC brings its own driver and
# tuning, so PCs are matched on what they were asked to do: the output settings, game version and recording type.
CONTEXT = {"driver": ("pc", "profile", "display_config", "version", "kind"),
           "profile": ("pc", "gpu_driver", "display_config", "version", "kind"),
           "version": ("pc", "gpu_driver", "profile", "display_config", "kind"),
           "pc": ("display_config", "version", "kind")}


def _wavg(ms: list[dict], key: str) -> float | None:
    pts = [(float(m[key]), float(m.get("minutes") or 0)) for m in ms if isinstance(m.get(key), (int, float))]
    if len(pts) < 2:
        return None
    w = sum(p[1] for p in pts)
    return sum(v * mw for v, mw in pts) / w if w > 0 else statistics.fmean(p[0] for p in pts)


def _evidence(a, b):
    label = "Small sample" if min(a, b) < 3 else "Repeated measurements"
    return f"{label} · {a} vs {b} readings"


def _stutter_rate(ms: list[dict]) -> tuple[float | None, int]:
    obs, count, measured = 0.0, 0, 0
    for m in ms:
        s = m.get("stutters") or {}
        if s.get("method") == "per-frame" and isinstance(s.get("observed_seconds"), (int, float)) and s["observed_seconds"] > 0:
            measured += 1
            obs += s["observed_seconds"]
            count += s.get("count") or 0
    return (count * 3600 / obs if measured >= 2 and obs >= 180 else None), measured


def _driver_or_version_changes(ms: list[dict], by: str) -> list[dict]:
    """Finds significant like-for-like FPS or stutter shifts between the latest and previous value of `dim`."""
    out = []
    dim = COMPARE[by]
    held = [k for k in CONTEXT[by] if k not in ("pc", "display_config", "kind")]
    buckets: dict[tuple, list[dict]] = {}
    for m in ms:
        val = str(m.get(dim) or "").strip()
        if not val or val.lower() in ("unknown", "not recorded", "unlabelled"):
            continue
        key = (m.get("pc", ""), m.get("game", ""), display.config(m), "play" if recordings.is_play(m) else "match")
        key += tuple(str(m.get(k) or ("Not recorded" if k == "version" else "")) for k in held)
        buckets.setdefault(key, []).append(m)

    for (pc, game, *_), group in buckets.items():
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
                cur_count = sum(isinstance(m.get("fps_avg"), (int, float)) for m in cur_ms)
                prev_count = sum(isinstance(m.get("fps_avg"), (int, float)) for m in prev_ms)
                direction = "higher" if pct > 0 else "lower"
                severity = "good" if pct > 0 else "warn"
                out.append({
                    "kind": f"{dim}_fps",
                    "severity": severity,
                    "game": game,
                    "pc": pc,
                    "title": f"{game}: avg FPS {abs(pct):.0f}% {direction} on {by} {cur_val}",
                    "detail": f"{cur_fps:.0f} FPS across {cur_count} matched recordings vs {prev_fps:.0f} FPS on {by} {prev_val} ({prev_count} matched recordings).",
                    "evidence": _evidence(cur_count, prev_count),
                    "delta_pct": round(pct, 1),
                    "latest": max(m["start"] for m in cur_ms),
                })
        (cur_st, cur_n), (prev_st, prev_n) = _stutter_rate(cur_ms), _stutter_rate(prev_ms)
        if cur_st is not None and prev_st is not None and cur_st >= 12 and cur_st >= max(prev_st * 2.0, prev_st + 10):
            out.append({
                "kind": f"{dim}_stutters",
                "evidence": _evidence(cur_n, prev_n),
                "severity": "warn",
                "game": game,
                "pc": pc,
                "title": f"{game}: stutters jumped on {by} {cur_val}",
                "detail": f"{cur_st:.0f}/hr vs {prev_st:.0f}/hr on {by} {prev_val} (per-frame measured).",
                "latest": max(m["start"] for m in cur_ms),
            })
    return out


def _combined_changes(ms: list[dict]) -> list[dict]:
    """When multiple settings move together, report the observed shift just once."""
    groups = {}
    fields = {"gpu_driver": "driver", "profile": "tuning profile", "version": "game version"}
    for m in ms:
        key = (m.get("pc", ""), m.get("game", ""), display.config(m), recordings.is_play(m))
        values = tuple(str(m.get(k) or "") for k in fields)
        groups.setdefault(key, {}).setdefault(values, []).append(m)
    out = []
    for (pc, game, *_), configs in groups.items():
        if len(configs) < 2:
            continue
        latest = lambda group: max(m["start"] for m in group)
        current, previous = sorted(configs, key=lambda v: latest(configs[v]), reverse=True)[:2]
        unknown = {"", "unknown", "not recorded", "unlabelled"}
        changed = [label for label, a, b in zip(fields.values(), current, previous)
                   if a != b and a.lower() not in unknown and b.lower() not in unknown]
        if len(changed) < 2:
            continue
        a, b = configs[current], configs[previous]
        if min(len(a), len(b)) < 2:
            continue
        now, before = _wavg(a, "fps_avg"), _wavg(b, "fps_avg")
        if not now or not before or abs(now - before) < 0.08 * before:
            continue
        settings = " and ".join([", ".join(changed[:-1]), changed[-1]])
        out.append({"kind": "combined_fps", "severity": "info", "game": game, "pc": pc,
                    "title": f"{game} on {pc} averaged {now:.0f} FPS, previously {before:.0f}",
                    "detail": f"The {settings} changed together. These recordings cannot separate their effects.",
                    "evidence": _evidence(*(sum(isinstance(m.get("fps_avg"), (int, float)) for m in rows)
                                            for rows in (a, b))),
                    "latest": latest(a)})
    return out


def _thermal_alerts(ms: list[dict]) -> list[dict]:
    """Flags recent recordings with high GPU hotspot or CPU temperatures."""
    if not ms:
        return []
    recent = sorted(ms, key=lambda m: -m["start"])[:10]
    out = []
    for key, label, threshold, high, kind in (
        ("gpu_hotspot_max", "GPU hotspot", 95, 102, "thermal_gpu"),
        ("cpu_temp_max", "CPU temperature", 92, 98, "thermal_cpu"),
    ):
        measured = [m for m in recent if isinstance(m.get(key), (int, float))]
        hot = [m for m in measured if m[key] >= threshold]
        if not hot:
            continue
        peak = max(hot, key=lambda m: m[key])
        game, pc = peak.get("game", ""), peak.get("pc", "")
        where = " on ".join(filter(None, [game, pc]))
        out.append({
            "kind": kind, "severity": "bad" if peak[key] >= high else "warn",
            "game": game, "pc": pc, "recording_id": peak.get("id"),
            "title": f"{label} reached {peak[key]:.0f}°C",
            "detail": f"Peak during {where}. {len(hot)} of {len(measured)} recent recordings with readings reached {threshold}°C or more.",
            "evidence": "Single occurrence" if len(hot) == 1 else "Repeated across recordings",
            "latest": peak["start"],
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
            "title": f"{len(rough)} of the last {len(online)} matches had an unstable connection",
            "detail": f"Elevated lag spikes or packet loss{where}. Check the Servers page to see if one server or region stands out.",
            "evidence": "Repeated across rated matches",
            "latest": rough[0]["start"],
        }]
    return []


SEVERITY_ORDER = {"bad": 0, "warn": 1, "good": 2, "info": 3}


def generate(ms: list[dict], limit: int = 5) -> list[dict]:
    """Returns up to `limit` proactive insights ordered by severity and recency."""
    if not ms:
        return []
    items = []
    for by in ("driver", "profile", "version"):
        items.extend(_driver_or_version_changes(ms, by))
    items.extend(_combined_changes(ms))
    items.extend(_thermal_alerts(ms))
    items.extend(_network_alerts(ms))
    items.sort(key=lambda x: (SEVERITY_ORDER.get(x["severity"], 9), -(x.get("latest") or 0)))
    return items[:limit]
