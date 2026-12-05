"""Frame-level stutter counts and a separate, deliberately coarse legacy estimate."""
import math
import statistics


def number(v):
    return isinstance(v, (int, float)) and not isinstance(v, bool) and math.isfinite(v)


def measured(m):
    """Unknown detector versions and missing coverage are unavailable, never a measured zero."""
    keys = ("count", "gpu", "cpu", "unclear", "observed_frames", "observed_seconds")
    values = {k: m.get(f"stutter_{k}") for k in keys}
    if not number(m.get("stutter_version")) or m["stutter_version"] != 1 or not all(number(v) and v >= 0 and v == int(v) for v in values.values()):
        return None
    if not values["observed_frames"] or not values["observed_seconds"]:
        return None
    if values["gpu"] + values["cpu"] + values["unclear"] != values["count"] or values["count"] > values["observed_frames"]:
        return None
    if "stutter_observed_ms" in m:
        ms = m["stutter_observed_ms"]
        if not (number(ms) and ms > 0 and ms == int(ms)):
            return None
        values["observed_ms"] = ms
        values["observed_seconds"] = ms / 1000
    return {"method": "per-frame", "version": 1, **values,
            "per_hour": values["count"] * 3600 / values["observed_seconds"]}


def for_match(m, secs):
    """Legacy data can identify slow seconds, not individual frames or their cause.

    Use only preceding contiguous seconds, so the spike doesn't lift its own baseline.
    Missing frame telemetry breaks the window. The five-second network-query margins
    must not contribute to either the estimate or its coverage.
    """
    if "stutter_version" in m:
        return measured(m)
    history, previous, observed, count = [], None, 0, 0
    for s in secs:
        if not m["start"] <= s["t"] < m["end"]:
            continue
        if previous is not None and not 0 < s["t"] - previous <= 2:
            history = []
        previous = s["t"]
        mean = s.get("pm_between_presents_ms")
        if not (number(mean) and mean > 0):
            fps = s.get("fps")
            mean = 1000 / fps if number(fps) and fps > 0 else None
        longest = s.get("max_frametime_ms")
        if not (number(mean) and mean > 0 and number(longest) and longest > 0):
            history = []
            continue
        if len(history) >= 3:
            baseline = statistics.median(history)
            slow = int(longest > max(20, baseline * 2.5, baseline + 8))
            s["slow_second_estimate"] = slow
            observed += 1
            count += slow
        history = (history + [mean])[-5:]
    if not observed:
        return None
    return {"method": "estimate", "version": 1, "count": count, "observed_seconds": observed,
            "per_hour": count * 3600 / observed}


def summary(matches):
    """Keep frame counts and slow-second estimates separate, with measured-time denominators."""
    result = {}
    for method, prefix in (("per-frame", "stutter"), ("estimate", "slow_seconds")):
        rows = [m["stutters"] for m in matches if m.get("stutters") and m["stutters"]["method"] == method]
        seconds = sum(r["observed_seconds"] for r in rows)
        count = sum(r["count"] for r in rows)
        result.update({f"{prefix}_count": count if rows else None, f"{prefix}_observed_seconds": seconds,
                       f"{prefix}_matches": len(rows), f"{prefix}_per_hour": count * 3600 / seconds if seconds else None})
    return result


def timeline(secs):
    """Never draw unversioned, unsupported or uncovered counts as measured chart points."""
    for s in secs:
        if not measured(s):
            for key in list(s):
                if key.startswith("stutter_"):
                    del s[key]
    return secs
