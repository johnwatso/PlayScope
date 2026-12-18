"""Local, read-only analysis. The retained Influx rows own all measured values."""

from __future__ import annotations

import hashlib
import json
import math
import re
from statistics import median
from collections import Counter, defaultdict

import display
import insights
import stutters
import stability

# Frozen v1 schema. A missing key means unknown, including defaults.
FLAGS = ("factory", "auto_uv", "auto_oc", "auto_vram_oc", "zero_rpm")
NUMBERS = (
    "voltage_mv",
    "min_frequency_mhz",
    "max_frequency_mhz",
    "vram_max_mhz",
    "power_limit_pct",
    "power_limit_mw",
    "min_fan",
    "target_fan",
    "acoustic_limit",
)
MANUAL = ("voltage_offset_mv", "frequency_offset_mhz", "vram_offset_mhz", "vram_max_mhz", "power_limit_pct")
METRICS = {
    "fps": "fps_avg",
    "low": "fps_1pct_low",
    "tail": "fps_01pct_low",
    "spread": "frame_sd_ms",
    "power": "gpu_power_avg",
    "peak_power": "gpu_power_max",
    "temperature": "gpu_temp_avg",
    "peak": "gpu_temp_max",
    "hotspot": "gpu_hotspot_avg",
    "peak_hotspot": "gpu_hotspot_max",
    "memory_temp": "gpu_memory_temp_avg",
    "peak_memory": "gpu_memory_temp_max",
    "clock": "gpu_clock_avg",
    "load": "gpu_load_avg",
    "score": "score",
    "graphics": "graphics_score",
}
LOWER = {"spread", "power", "temperature", "peak", "hotspot", "memory_temp", "frame", "stutters", "energy"}


def encode(obj):
    return json.dumps(obj, sort_keys=True, separators=(",", ":"), allow_nan=False, ensure_ascii=False)


def digest(obj):
    return hashlib.sha256(encode(obj).encode()).hexdigest()


def clean(v, limit=128):
    if not isinstance(v, str) or len(v) > limit or not v.isprintable():
        return ""
    return " ".join(v.split())


def number(v, low=0, high=10**9):
    if isinstance(v, str) and len(v) <= 24 and re.fullmatch(r"[+-]?\d+(?:\.\d+)?", v.strip()):
        v = float(v)
    if type(v) in (float, int) and low <= v <= high:
        return int(v) if int(v) == v else v


def settings(row):
    gpu = clean(row.get("gpu")).casefold()
    if row.get("tuning_status") != "available" or clean(row.get("tuning_gpu"), 256).casefold() not in ("", gpu):
        return {}
    values = {}
    for k in FLAGS:
        v = display.flag(str(row.get("tuning_" + k)).lower())
        if v is not None:
            values[k] = v
    for key in (*NUMBERS, *("default_" + k for k in NUMBERS)):
        n = number(row.get("tuning_" + key), -100000, 10000000)
        if n is not None:
            values[key] = n
    for key, pattern in (
        ("memory_timing", r"default|fast|fast level 2|automatic|level [12]"),
        ("preset", r"rage|turbo|power saver|quiet|balanced"),
        ("fan_curve", r"\d{1,4}:\d{1,6}(?:\|\d{1,4}:\d{1,6}){0,15}"),
    ):
        v = clean(row.get("tuning_" + key), 256).lower()
        if re.fullmatch(pattern, v):
            values[key] = v
    return values


def device(row):
    gpu = clean(row.get("gpu")).casefold()
    vendor = "amd" if "radeon" in gpu else "nvidia" if "geforce" in gpu or "nvidia" in gpu else "unknown"
    hardware = {"model": gpu, "vendor": vendor}
    if clean(row.get("tuning_gpu")).casefold() in ("", gpu):
        for k in ("device_id", "subsystem_id"):
            value = clean(row.get("tuning_" + k), 32).lower()
            if re.fullmatch(r"(?:0x)?[a-f0-9]+", value):
                hardware[k] = value.removeprefix("0x")
    return hardware


def configuration(row, manual=None):
    d = settings(row)
    hardware = device(row)
    known = any(k in d for k in NUMBERS + ("preset", "memory_timing", "fan_curve")) or any(d.get(k) for k in FLAGS)
    if (
        (not known and not manual)
        or not hardware["model"]
        or row.get("tuning_incomplete") in ("true", True, 1)
        or row.get("tuning_mixed") in ("true", True, 1)
    ):
        return None
    return {"v": 1, "gpu": hardware, "detected": d, "manual": manual or {}}


def offset(d, key):
    if key in d and "default_" + key in d:
        return d[key] - d["default_" + key]


def describe(c):
    d, manual = c["detected"], c["manual"]
    stock = d.get("factory") and not manual
    voltage = (
        0 if stock and "voltage_mv" in d and "default_voltage_mv" in d else manual.get("voltage_offset_mv", offset(d, "voltage_mv"))
    )
    parts = []
    if voltage:
        parts.append(f"{voltage:+g} mV")
    for key, label in (("frequency_offset_mhz", "GPU"), ("vram_offset_mhz", "VRAM")):
        if manual.get(key):
            parts.append(f"{manual[key]:+g} MHz {label}")
    for key, unit in (("max_frequency_mhz", " MHz GPU"), ("min_frequency_mhz", " MHz min"), ("vram_max_mhz", " MHz")):
        if key in manual or offset(d, key):
            parts.append(f"{manual.get(key, d.get(key)):g}{unit}")
    if d.get("memory_timing") not in (None, "automatic", "default"):
        parts.append(d["memory_timing"].title() + " Timing")
    power = manual.get("power_limit_pct", offset(d, "power_limit_pct"))
    if power:
        parts.append(f"{power:+g}% Power")
    for key, label in (("auto_uv", "Auto UV"), ("auto_oc", "Auto OC"), ("auto_vram_oc", "Auto memory OC")):
        if d.get(key):
            parts.append(label)
    if d.get("preset"):
        parts.append(d["preset"].title())
    fallback = f"{d['power_limit_mw'] / 1000:g} W limit" if "power_limit_mw" in d else "Partial settings"
    name = "Stock" if stock else " · ".join(parts) or fallback
    return name.replace("-", "−"), voltage


def workload(m):
    """Extend Compare's profile context with game, window, hardware and known workload conditions."""
    bench = bool(m.get("test"))
    d = m.get("display") or {}
    ctx = {k: clean(str(m.get(k, ""))) for k in insights.CONTEXT["profile"]}
    ctx.update(
        kind="benchmark" if bench else m.get("session_kind", "match"),
        game=clean(m.get("test") if bench else m.get("game")),
        display_config="" if bench else display.config(m),
        window=[d.get("game_window_width"), d.get("game_window_height")],
        version=clean(m.get("benchmark_version" if bench else "version")),
        scoring=("graphics" if number(m.get("graphics_score"), 1) else "overall") if bench else "",
    )
    for key in (
        "game_version",
        "steam_build",
        "cpu",
        "ram_gb",
        "power_plan",
        "graphics_settings",
        "upscaling",
        "frame_generation",
        "benchmark_preset",
        "resolution",
        "fps_cap",
        "map",
        "mode",
        "pm_present_mode_mode",
    ):
        ctx[key] = clean(str(m.get(key, "")))
    return ctx


def metrics(m):
    result = {k: number(m.get(field), 0, 10**7) for k, field in METRICS.items()}
    for key, limit in (
        ("temperature", 150),
        ("peak", 150),
        ("hotspot", 150),
        ("peak_hotspot", 150),
        ("memory_temp", 150),
        ("peak_memory", 150),
        ("load", 100),
        ("fps", 10000),
        ("low", 10000),
        ("tail", 10000),
        ("power", 10000),
        ("peak_power", 10000),
        ("clock", 20000),
    ):
        if result[key] is not None and (result[key] > limit or result[key] == 0 and key not in ("load", "low", "tail")):
            result[key] = None
    if m.get("test") and result["power"]:
        result["score_per_watt"] = (result["graphics"] or result["score"] or 0) / result["power"]
    if result["fps"]:
        result["frame"] = 1000 / result["fps"]
    if (number(m.get("pm_frames")) or 0) < 10000:
        result["tail"] = None
    measured = stutters.measured(m)
    if measured:
        result["stutters"] = measured["per_hour"]
    n = number(m.get("aligned_seconds"), 1)
    minutes = number(m.get("minutes"))
    if n and minutes and minutes * 48 <= n <= minutes * 60 + 2:
        fps = number(m.get("aligned_fps_sum"), 1, n * 10000)
        watts = number(m.get("aligned_watts_sum"), 1, n * 10000)
        if fps and watts:
            result.update(efficiency=fps / watts, energy=watts / fps, aligned=n)
    return {k: v for k, v in result.items() if v is not None}


def exclusion(m, ctx):
    if m.get("test") and m.get("attribution") != "Observed":
        return "Run settings unverified"
    if m.get("recovered"):
        return "Interrupted recording"
    if m.get("tuning_mixed") in ("true", True, 1):
        return "Settings changed during recording"
    if m.get("tuning_incomplete") in ("true", True, 1):
        return "Tuning probe incomplete"
    if not ctx["game"] or ctx["gpu_driver"] in ("", "unknown", "Not recorded") or ctx["version"] in ("", "Not recorded"):
        return "Missing driver or workload version"
    if ctx["kind"] == "benchmark":
        return "" if number(m.get("score"), 1) else "Missing score"
    if m.get("steam_appid") == 223850 or ctx["game"].casefold() == "3dmark":
        return "3DMark launcher session"
    d = m.get("display") or {}
    if not d.get("width") or not d.get("height") or d.get("mixed") or d.get("limited"):
        return "Output missing, mixed or incomplete"
    if not number(m.get("minutes"), 3, 1440):
        return "Less than three minutes or invalid duration"
    if not number(m.get("fps_avg"), 1, 10000):
        return "No usable FPS"
    if any(m.get(k) in (1, True, "true") for k in ("loading", "menu", "shader_compilation", "thermal_throttling")):
        return "Loading, shader compilation, menu or throttling reported"
    return ""


def compare(a, b):
    """Equal weight per recording. Require full separation and a practical effect before assigning direction."""
    result = {}
    for k in set().union(*(r["metrics"] for r in a + b)) - {"aligned"}:
        x, y = ([r["metrics"][k] for r in rows if k in r["metrics"]] for rows in (a, b))
        if not x or not y:
            continue
        base, value = median(x), median(y)
        pct = (value / base - 1) * 100 if base else None
        direction = 0
        if (
            min(len(x), len(y)) >= 4
            and (max(x) < min(y) or max(y) < min(x))
            and abs(value - base) >= max(0.02 * base, 1 if k == "stutters" else 0)
        ):
            direction = 1 if (value > base) != (k in LOWER) else -1
        result[k] = dict(
            base=base, value=value, pct=pct, direction=direction, n=[len(x), len(y)], ranges=[[min(x), max(x)], [min(y), max(y)]]
        )
    return result


def report(store, rows, params):
    visible = sorted((m for m in rows if not m.get("hidden") and clean(m.get("gpu"))), key=lambda m: -m["start"])
    pc = params.get("pc") or (visible[0]["pc"] if visible else "")
    visible = [m for m in visible if m["pc"] == pc]
    devices = {}
    for m in visible:
        hw = device(m)
        devices.setdefault(digest(hw), clean(m["gpu"]) + (" · " + hw["device_id"] if "device_id" in hw else ""))
    gpu = params.get("gpu") or next(iter(devices), "")
    scope = (pc, gpu)
    records, configs, groups = [], {}, {}
    with store.transaction() as db:
        manual = {
            r["recording"]: json.loads(r["settings"]) for r in db.execute("SELECT * FROM tuning_manual WHERE pc=? AND gpu=?", scope)
        }
        meta = {r["fingerprint"]: dict(r) for r in db.execute("SELECT * FROM tuning_config WHERE pc=? AND gpu=?", scope)}
        for m in visible:
            if digest(device(m)) != gpu:
                continue
            key = ("bench/" if m.get("test") else "game/") + str(m["id"])
            c = configuration(m, manual.get(key))
            if m.get("test") and m.get("attribution") != "Observed":
                c = configuration(dict(m, tuning_status="unknown"), manual.get(key))
            ctx = workload(m)
            wid = digest(ctx)
            fid = digest(c) if c else ""
            reason = exclusion(m, ctx) or ("Settings unknown" if not c else "")
            rec = dict(
                key=key,
                id=m["id"],
                start=m["start"],
                end=m["end"],
                minutes=number(m.get("minutes")) or 0,
                config=fid,
                workload=wid,
                title=ctx["game"],
                kind=ctx["kind"],
                driver=ctx["gpu_driver"],
                metrics=metrics(m),
                incidents=m.get("incidents", []),
                covered=m.get("covered", False),
                reason=reason,
                checks=number(m.get("tuning_checks")),
                manual=manual.get(key, {}),
            )
            rec["gameplay"] = (
                ctx["kind"] in ("play", "match") and ctx["game"].casefold() != "3dmark" and m.get("steam_appid") != 223850
            )
            rec["eligible"] = not reason
            rec["flags"] = []
            if ctx.get("fps_cap") or m.get("fps_capped") in (1, True, "true"):
                rec["flags"].append("A frame limit was reported.")
            if (
                rec["metrics"].get("load", 100) < 90
                or (number(m.get("pm_cpu_busy_ms_avg")) or 0) * rec["metrics"].get("fps", 0) >= 850
            ):
                rec["flags"].append("Low GPU load or high CPU busy time can limit FPS.")
            records.append(rec)
            if not reason:
                groups.setdefault(wid, ctx)
            if not c:
                continue
            if fid not in configs:
                if fid not in meta:
                    db.execute(
                        "INSERT OR IGNORE INTO tuning_config(pc,gpu,fingerprint,canonical) VALUES (?,?,?,?)",
                        (*scope, fid, encode(c)),
                    )
                info = meta.get(fid, {})
                name, voltage = describe(c)
                configs[fid] = dict(
                    id=fid,
                    **c,
                    auto_name=name,
                    name=info.get("name") or name,
                    custom=info.get("name", ""),
                    note=info.get("note", ""),
                    favourite=bool(info.get("favourite")),
                    voltage=voltage,
                    baseline=bool(info.get("baseline")),
                    rows=[],
                )
            configs[fid]["rows"].append(rec)
    baseline = next((c["id"] for c in configs.values() if c["baseline"]), "")
    latest = records[0] if records else {}
    selected = params.get("selected") if params.get("selected") in configs else latest.get("config", "")
    counts = Counter((r["config"], r["workload"]) for r in records if not r["reason"])

    def support(w):
        n = counts[selected, w]
        return min(n, counts[baseline, w]), n

    chosen = params.get("workload") if params.get("workload") in groups else max(groups, key=support, default="")
    for r in records:
        if not r["reason"] and r["workload"] != chosen:
            r["reason"] = "Different " + ", ".join(
                k.replace("_", " ") for k, v in groups[r["workload"]].items() if groups.get(chosen, {}).get(k) != v
            )
    for c in configs.values():
        rr = c.pop("rows")
        included = [r for r in rr if not r["reason"]]
        c.update(
            first=rr[-1]["start"],
            last=rr[0]["start"],
            minutes=sum(r["minutes"] for r in rr if r["gameplay"]),
            games=sorted({r["title"] for r in rr if r["gameplay"]}),
            drivers=sorted({r["driver"] for r in rr}),
            counts={
                k: sum(r["kind"] == k and (r["gameplay"] or k == "benchmark") for r in rr) for k in ("match", "play", "benchmark")
            },
            n=len(included),
            metrics={
                k: median(r["metrics"][k] for r in included if k in r["metrics"])
                for k in set().union(*(r["metrics"] for r in included))
            },
        )
    a, b = ([r for r in records if r["config"] == f and not r["reason"]] for f in (baseline, selected))
    result = dict(
        pc=pc,
        gpu=gpu,
        devices=devices,
        configs=configs,
        records=records,
        groups=groups,
        workload=chosen,
        current=latest.get("config", ""),
        selected=selected,
        baseline=baseline,
        comparison=compare(a, b),
    )
    with store.transaction() as db:
        stability.attach(db, result)
        guided(db, result)
    return result


def change(store, data, body):
    scope = (data["pc"], data["gpu"])
    action, fid = body.get("action"), body.get("id")
    if not all(scope) or not isinstance(fid, str) or not isinstance(action, str):
        raise ValueError("Choose a recording or configuration")
    with store.transaction() as db:
        if action in ("start", "ack", "pause", "resume", "rename", "archive", "finish"):
            session_change(db, data, body)
        elif action in ("report", "annotate"):
            stability.annotate(db, data, body, clean)
        elif action == "manual":
            row = next((r for r in data["records"] if r["key"] == fid), None)
            if not row or row["reason"] == "Settings changed during recording":
                raise ValueError("Recording unavailable or mixed")
            values = {}
            for k in MANUAL:
                if body.get(k) not in (None, ""):
                    v = number(body[k], -100000, 100000)
                    if v is None:
                        raise ValueError("Invalid setting")
                    values[k] = v
            db.execute("INSERT OR REPLACE INTO tuning_manual VALUES (?,?,?,?)", (*scope, fid, encode(values)))
        elif fid in data["configs"] and action == "baseline":
            db.execute("UPDATE tuning_config SET baseline=0 WHERE pc=? AND gpu=?", scope)
            db.execute("UPDATE tuning_config SET baseline=1 WHERE pc=? AND gpu=? AND fingerprint=?", (*scope, fid))
        elif fid in data["configs"] and action == "edit":
            db.execute(
                "UPDATE tuning_config SET name=?, note=?, favourite=? WHERE pc=? AND gpu=? AND fingerprint=?",
                (clean(body.get("name"), 80), clean(body.get("note"), 500), int(body.get("favourite") is True), *scope, fid),
            )
        else:
            raise ValueError("Unknown configuration or action")


OBJECTIVES = {
    "undervolt": "Undervolting",
    "performance": "Maximum performance",
    "efficiency": "Maximum efficiency",
    "cool": "Lower temperatures",
    "consistency": "Improved frame consistency",
    "balanced": "Balanced performance",
    "validation": "Stability validation",
}


def differences(a, b):
    changes, missing = [], []
    if a and b:
        for source in ("detected", "manual"):
            x, y = a[source], b[source]
            for key in sorted(x.keys() | y.keys()):
                if key == "factory" or key == "power_limit_pct" and "power_limit_mw" in x and "power_limit_mw" in y:
                    continue
                name = ("Manual " if source == "manual" else "") + key.replace("_", " ")
                if key not in x or key not in y or key.startswith("default_") and x[key] != y[key]:
                    missing.append(name)
                elif x[key] != y[key]:
                    changes.append(f"{name} {x[key]} → {y[key]}")
    return changes, missing


def advice(data, objective="balanced"):
    a = data["configs"].get(data["baseline"])
    b = data["configs"].get(data["selected"])
    rows = [r for r in data["records"] if not r["reason"] and r["config"] in (data["selected"], data["baseline"])]
    ctx = data["groups"].get(data["workload"], {})
    bench = ctx.get("kind") == "benchmark"
    metrics = data["comparison"]
    primary = "graphics" if ctx.get("scoring") == "graphics" else "score" if bench else "fps"
    efficiency = "score_per_watt" if bench else "efficiency"
    goal = {"efficiency": efficiency, "undervolt": "power", "cool": "temperature", "consistency": "spread"}.get(objective, primary)
    changes, missing = differences(a, b)
    limits = []
    flags = sorted({flag for row in rows for flag in row.get("flags", [])})
    limits.extend(flags)
    if bench:
        limits.append(
            "Settings match before and after the test. Verify the same preset in 3DMark. Power covers the full test window."
        )
    else:
        limits.append("Frame caps, render scale, menus, shader work and map changes may be unmeasured.")
        if any(not r["checks"] for r in rows):
            limits.append("Some recordings have only an initial settings snapshot.")
    if any(r["manual"] for r in rows):
        limits.append("Manual settings are unverified.")
    if missing:
        limits.append("Different defaults or visibility for " + ", ".join(missing) + ".")
    if len(changes) > 1:
        limits.append("Multiple settings changed. Their individual effects cannot be isolated.")
    if b and b["status"] != "No issues observed":
        limits.append(f"{b['status']} · {b['covered']:.0f} minutes checked · {b['incident_count']} incidents.")
    if b and b["gpu"]["vendor"] == "nvidia":
        limits.append("Only supported power settings are detected. Other offsets can differ.")
    if a and b and min(a["n"], b["n"]) and a != b:
        durations = [median(r["minutes"] for r in rows if r["config"] == c["id"]) for c in (a, b)]
        if min(durations) and max(durations) > 2 * min(durations):
            flags.append("Recording lengths differ")
            limits.append("Typical durations differ by more than twofold. Repeat equal-length runs.")
    quality = "Limited evidence"

    def direction(k):
        return metrics.get(k, {}).get("direction", 0)

    negative = [
        label
        for key, label in (
            (primary, "lower " + primary + " result"),
            ("low", "lower 1% lows"),
            ("spread", "more variable frame times"),
            ("stutters", "more stutters"),
            ("clock", "lower sustained clock"),
            (efficiency, "lower efficiency"),
        )
        if direction(key) < 0
    ]
    if direction(primary) <= 0:
        if direction("power") < 0:
            negative.append("higher power without a clear performance gain")
        if direction("temperature") < 0:
            negative.append("higher temperature without a clear performance gain")
    if b and b["unresolved"]:
        title = f"{b['unresolved']} unresolved incident(s) near this configuration"
        action = "Review the evidence. Consider returning to your baseline externally and repeating the workload."
    elif not b:
        title, action = "Settings unavailable", "Record a full run or document the settings manually."
    elif not a or a == b:
        title = "Establish a reference" if not a else "Baseline selected"
        action = "Select a baseline, then repeat the same workload after one external change."
    elif flags:
        title, action = (
            "Workload limitations",
            "Check frame limits, GPU load and run length. Repeat the same scene before judging maximum performance.",
        )
    elif missing:
        title, action = "Settings coverage differs", "Check the reported settings and repeat with the same monitoring support."
    elif min(a["n"], b["n"]) < 4:
        title, action = (
            "Insufficient comparable runs",
            "Collect at least four separate runs per configuration with this workload and driver.",
        )
    elif objective == "validation":
        title, action = b["status"], "Continue normal gameplay across several sessions and review the incident log."
    elif goal not in metrics or min(metrics[goal]["n"]) < 4:
        title, action = "Objective lacks measurements", "Choose gameplay with the required sensors and repeat on both settings."
    elif negative:
        quality = "Separated run ranges"
        title = "Observed " + ", ".join(negative)
        action = "Retest the previous configuration before keeping the change."
    elif objective == "undervolt" and (a["voltage"] is None or b["voltage"] is None or b["voltage"] >= a["voltage"]):
        title, action = "No measured offset reduction", "Check the configured voltage offset in your vendor utility."
    elif direction(goal) > 0 or (
        objective == "balanced" and direction(efficiency) > 0 and (metrics.get(primary, {}).get("pct") or 0) >= -2
    ):
        quality = "Separated run ranges"
        title = {
            "cool": "Lower measured temperatures",
            "balanced": "Improved performance or efficiency",
            "consistency": "More consistent frame times",
            "undervolt": "Lower power at a reduced offset",
            "efficiency": "Higher measured efficiency",
            "performance": "Higher performance",
        }[objective]
        if objective == "balanced" and direction(primary) > 0 and direction(efficiency) > 0:
            title = "Higher performance and efficiency"
        action = (
            "Consider keeping this configuration and continue monitoring."
            if b["status"] == "No issues observed"
            and len(changes) == 1
            and not bench
            and not any(r["manual"] or not r["checks"] for r in rows)
            else "Repeat with one change and validate in longer gameplay before keeping it."
        )
    else:
        title, action = "No clear gain for this objective", "Retest the baseline. Small or overlapping results are inconclusive."
    signature = digest(
        [
            data["baseline"],
            data["selected"],
            data["workload"],
            objective,
            title,
            action,
            sorted((r["key"], r["metrics"]) for r in rows),
            [(i["id"], i["annotation"]) for i in data["incidents"] if i["config"] in (data["baseline"], data["selected"])],
        ]
    )
    return dict(title=title, action=action, quality=quality, limitations=limits, changes=changes, signature=signature)


def leaders(data):
    """Observed leaders within a single workload. Only label clear winners over eligible peers."""
    matched = defaultdict(list)
    for r in data["records"]:
        if not r["reason"]:
            matched[r["config"]].append(r)
    eligible = [c for c in data["configs"].values() if c["n"] >= 4 and not c["unresolved"]]
    result = {}
    if eligible:
        result["Most runs"] = max(eligible, key=lambda c: c["n"])["id"]

    def runs(c):
        return matched[c["id"]]

    eligible = [c for c in eligible if not any(r["flags"] for r in runs(c))]
    ctx = data["groups"].get(data["workload"], {})
    primary = "graphics" if ctx.get("scoring") == "graphics" else "score" if ctx.get("kind") == "benchmark" else "fps"
    for key, title in ((primary, "Best performance"), ("efficiency" if primary == "fps" else "score_per_watt", "Best efficiency")):
        peers = [c for c in eligible if c["metrics"].get(key)]
        if len(peers) < 2:
            continue
        best = max(peers, key=lambda c: c["metrics"][key])
        if all(compare(runs(c), runs(best)).get(key, {}).get("direction") == 1 for c in peers if c != best):
            result[title] = best["id"]
    if primary == "fps" and "Best efficiency" in result:
        winner = data["configs"][result["Best efficiency"]]
        if winner["status"] == "No issues observed" and winner["metrics"].get("fps", 0) >= 0.98 * max(
            c["metrics"].get("fps", 0) for c in eligible
        ):
            result["Balanced"] = winner["id"]
    return result


def guided(db, data):
    scope = data["pc"], data["gpu"]
    sessions = [dict(r) for r in db.execute("SELECT * FROM tuning_session WHERE pc=? AND gpu=? ORDER BY id DESC", scope)]
    data.update(sessions=sessions, objectives=OBJECTIVES, leaders=leaders(data))
    workloads = defaultdict(list)
    for r in data["records"]:
        if r["eligible"]:
            workloads[r["workload"]].append(r)
    for s in sessions:
        runs = workloads[s["workload"]]
        windows = json.loads(s.pop("windows"))
        baseline = [
            r
            for r in runs
            if r["config"] == s["baseline"]
            and (r["end"] <= s["created"] or any(start <= r["start"] and (not stop or r["end"] <= stop) for start, stop in windows))
        ]
        tests = [
            r
            for r in runs
            if r["config"] != s["baseline"]
            and any(start <= r["start"] and (not stop or r["end"] <= stop) for start, stop in windows)
        ]
        target = tests[0]["config"] if tests else ""
        trial = [r for r in tests if r["config"] == target]
        s.update(
            target=target,
            reference=len(baseline),
            trials=len(trial),
            included=[r["key"] for r in baseline + trial],
            changes=differences(data["configs"].get(s["baseline"]), data["configs"].get(target))[0],
        )
        s["step"] = (
            "Validate the baseline in normal gameplay"
            if s["objective"] == "validation" and not target
            else "Record more baseline runs"
            if len(baseline) < 4
            else "Make one external change and repeat this workload"
            if not target
            else "Collect comparable trials"
            if len(trial) < 4
            else "Review the results"
        )
        if target:
            local = dict(
                data,
                baseline=s["baseline"],
                selected=target,
                workload=s["workload"],
                comparison=compare(baseline, trial),
                configs={
                    **data["configs"],
                    s["baseline"]: dict(data["configs"].get(s["baseline"], {}), n=len(baseline)),
                    target: dict(data["configs"][target], n=len(trial)),
                },
                records=[dict(r, reason="") for r in baseline + trial],
            )
            if s["baseline"] in data["configs"]:
                s.update(advice=advice(local, s["objective"]), comparison=local["comparison"])
    data["advice"] = advice(data)
    for a in [data["advice"]] + [s["advice"] for s in sessions if "advice" in s]:
        a["acknowledged"] = bool(
            db.execute("SELECT 1 FROM tuning_ack WHERE pc=? AND gpu=? AND signature=?", (*scope, a["signature"])).fetchone()
        )


def session_change(db, data, body):
    import time

    scope = (data["pc"], data["gpu"])
    action, key = body["action"], body["id"]
    now = int(time.time())
    if action == "ack":
        if not any(x.get("advice", {}).get("signature") == key for x in [data, *data["sessions"]]):
            raise ValueError("The evidence changed. Refresh before acknowledging.")
        db.execute("INSERT OR IGNORE INTO tuning_ack VALUES(?,?,?)", (*scope, key))
        return
    name = clean(body.get("name"), 80)
    if action == "start":
        objective = body.get("objective")
        if key not in data["configs"] or objective not in tuple(OBJECTIVES) or data["workload"] not in data["groups"]:
            raise ValueError("Choose an objective, baseline and recorded workload")
        if db.execute("SELECT 1 FROM tuning_session WHERE pc=? AND gpu=? AND state='active'", scope).fetchone():
            raise ValueError("Pause or finish the active session first")
        db.execute(
            """INSERT INTO tuning_session(pc,gpu,name,objective,baseline,workload,state,windows,created)
                    VALUES(?,?,?,?,?,?,'active',?,?)""",
            (*scope, name or OBJECTIVES[objective], objective, key, data["workload"], encode([[now, 0]]), now),
        )
        return
    s = db.execute("SELECT * FROM tuning_session WHERE pc=? AND gpu=? AND id=?", (*scope, key)).fetchone()
    if not s:
        raise ValueError("Session unavailable")
    windows = json.loads(s["windows"])
    state = s["state"]
    if action == "rename" and name:
        db.execute("UPDATE tuning_session SET name=? WHERE id=?", (name, key))
        return
    if (
        action == "resume"
        and state == "paused"
        and not db.execute("SELECT 1 FROM tuning_session WHERE pc=? AND gpu=? AND state='active'", scope).fetchone()
    ):
        windows.append([now, 0])
        state = "active"
    elif action in ("pause", "finish", "archive") and (
        state == "active" or action != "pause" and state == "paused" or action == "archive" and state == "finished"
    ):
        if not windows[-1][1]:
            windows[-1][1] = now
        state = {"pause": "paused", "finish": "finished", "archive": "archived"}[action]
    else:
        raise ValueError("Check the session state or pause another active session")
    db.execute("UPDATE tuning_session SET state=?,windows=? WHERE id=?", (state, encode(windows), key))
