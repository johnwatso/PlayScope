"""Read-only output settings, with unknown values kept separate from off/unsupported.

Settings are snapshots. Neither an enabled setting nor frame times inside a display's
range establish that adaptive sync was active on the physical panel.
"""
import math
import re


def number(value, minimum=0, maximum=100000, integer=False):
    # Inventory is sent as strings; frame counters use numeric Influx fields.
    if isinstance(value, str) and re.fullmatch(r"[0-9]+(?:\.[0-9]+)?", value):
        try:
            value = float(value)
        except ValueError:
            return None
    if isinstance(value, bool) or not isinstance(value, (int, float)) or not math.isfinite(value):
        return None
    if not minimum <= value <= maximum or (integer and value != int(value)):
        return None
    return int(value) if integer else value


def flag(value):
    if value is True or value == "true" or type(value) is int and value == 1:
        return True
    if value is False or value == "false" or type(value) is int and value == 0:
        return False
    return None


def range_time(m):
    """Frame-time counters only: do not estimate coverage from second-average FPS."""
    if number(m.get("vrr_range_version"), 1, 1, integer=True) != 1:
        return None
    values = {k: number(m.get(f"vrr_range_{k}_ms"), 0, 10**12, integer=True)
              for k in ("inside", "below", "above", "observed")}
    captured = number(m.get("pm_observed_ms"), 1, 10**12, integer=True)
    if any(v is None for v in values.values()) or not values["observed"] or captured is None:
        return None
    if sum(values[k] for k in ("inside", "below", "above")) != values["observed"] or values["observed"] > captured:
        return None
    return {"in_range_pct": 100 * values["inside"] / values["observed"],
            "below_pct": 100 * values["below"] / values["observed"],
            "above_pct": 100 * values["above"] / values["observed"],
            "observed_seconds": values["observed"] / 1000,
            "captured_seconds": captured / 1000,
            "coverage_pct": 100 * values["observed"] / captured}


def sync_request(m):
    counts = [number(m.get(f"sync_interval_{k}_seconds"), 0, 10**9, integer=True) for k in ("off", "on", "unknown")]
    if any(v is None for v in counts) or not sum(counts):
        return None
    off, on, unknown = counts
    if off and on:
        result = "Mixed on/off requests"
    elif off:
        result = "Off requested (interval 0)"
    elif on:
        result = "On requested (interval ≥1)"
    else:
        return "Unknown to PresentMon"
    return result + ("; some requests unknown" if unknown else "")


def for_match(m):
    if number(m.get("display_version"), 1, 1, integer=True) != 1:
        return None
    total, ok, dominant = (number(m.get(k), 0, 10**9, integer=True) for k in
                           ("display_seconds", "display_ok_seconds", "display_dominant_seconds"))
    valid = total is not None and ok is not None and dominant is not None and 0 < dominant <= ok <= total
    limited = flag(m.get("display_summary_limited")) is True
    d = {"scope": "Most frequently tracked output settings (summary limit reached)" if limited else "Most frequently sampled output settings",
         "status": f"{ok} of {total} display probes usable; {dominant} with these settings" if valid else "No usable display snapshot",
         "mixed": flag(m.get("display_mixed")),
         "limited": limited,
         "vsync_request": sync_request(m), "range": range_time(m), "active": None}
    if not valid:
        return d
    for field, minimum, maximum, integer in (("width", 1, 32768, True), ("height", 1, 32768, True),
                                            ("refresh_hz", 1, 4096, False)):
        d[field] = number(m.get(f"display_{field}"), minimum, maximum, integer=integer)
    for key in ("hdr", "hdr_supported", "advanced_color_supported", "advanced_color_enabled"):
        d[key] = flag(m.get(f"display_{key}"))
    for key in ("width", "height"):
        d[f"game_window_{key}"] = number(m.get(f"game_window_{key}"), 1, 32768, integer=True)
    statuses = {"ok": "AMD driver queried at recording start", "no_helper": "AMD helper not installed",
                "adlx_unavailable": "AMD display API unavailable", "not_amd_display": "No AMD display matched",
                "ambiguous": "Display match ambiguous", "timed_out": "AMD query timed out",
                "pending": "AMD query still pending", "display_unidentified": "Monitor identity unavailable"}
    status = m.get("freesync_status")
    d["freesync_status"] = statuses.get(status, "Not recorded")
    if status == "ok" and m.get("freesync_source") == "adlx":
        d["freesync_supported"] = flag(m.get("freesync_supported"))
        d["freesync_enabled"] = flag(m.get("freesync_enabled"))
        if d["freesync_supported"] is False and d["freesync_enabled"] is True:
            d["freesync_enabled"] = None
    source = m.get("vrr_range_source")
    low, high = (number(m.get(f"vrr_{k}_hz"), 1, 4096) for k in ("min", "max"))
    if source in ("edid_amd_vsdb", "edid_range_limits") and low and high and low < high:
        if source != "edid_range_limits" or d.get("freesync_supported") is True:
            d.update(vrr_min_hz=low, vrr_max_hz=high, range_source="Monitor-advertised range")
    return d


def config(m):
    """Human-readable filter key; incomplete readings remain visibly incomplete."""
    d = m.get("display")
    if not d:
        return "Not recorded"
    parts = [f'{d["width"]} × {d["height"]}' if d.get("width") and d.get("height") else "Resolution unknown",
             f'{d["refresh_hz"]:g} Hz' if d.get("refresh_hz") else "Refresh unknown"]
    for label, key in (("HDR", "hdr"), ("FreeSync", "freesync_enabled")):
        value = d.get(key)
        parts.append(f'{label} {"on" if value is True else "off" if value is False else "unknown"}')
    parts.append(d.get("vsync_request") or "V-Sync request unknown")
    parts.append("Mixed output settings" if d.get("mixed") else "Output changes unknown" if d.get("mixed") is None else "One output configuration")
    if d.get("limited"):
        parts.append("Summary limit reached")
    return " · ".join(parts)


# The V-Sync request reads as the game's requested sync interval, not the driver's effective setting.
SYNC_STATES = (("Mixed", "mixed"), ("Off requested", "off"), ("On requested", "on"), ("Unknown", "unknown"))


def describe(m):
    """The same reading as config(), as fields the dashboard can draw. Unknown stays None, never off."""
    d = m.get("display")
    if not d:
        return {"recorded": False}
    request = d.get("vsync_request") or ""
    out = {k: d.get(k) for k in ("width", "height", "refresh_hz", "hdr", "freesync_supported", "freesync_enabled",
                                 "freesync_status", "vsync_request", "mixed", "limited")}
    out.update(recorded=True, vsync=next((code for prefix, code in SYNC_STATES if request.startswith(prefix)), None),
               vsync_partial="some requests unknown" in request)
    return out


def summary(matches):
    """Each output configuration once, most played first, with how many recordings and minutes used it."""
    groups = {}
    for m in matches:
        key = config(m)
        g = groups.setdefault(key, {"key": key, **describe(m), "count": 0, "minutes": 0.0})
        g["count"] += 1
        g["minutes"] += float(m.get("minutes") or 0)
    displays = sorted(groups.values(), key=lambda g: (-g["minutes"], -g["count"], g["key"]))
    for g in displays:
        g["minutes"] = round(g["minutes"], 1)
    return {"display_configs": sorted(groups), "displays": displays}
