"""Allowlisted, time-bounded evidence. Windows reports an event, never a tuning diagnosis."""

from __future__ import annotations

import re
from collections import defaultdict

import display

EVENTS = {
    "display": ("Driver timeout", "Display 4101"),
    "live141": ("Driver timeout", "Windows Error Reporting 1001 · LiveKernelEvent 141"),
    "live117": ("Driver timeout", "Windows Error Reporting 1001 · LiveKernelEvent 117"),
    "power": ("Unexpected shutdown", "Kernel-Power 41"),
    "shutdown": ("Unexpected shutdown", "EventLog 6008"),
    "bugcheck": ("Unexpected shutdown", "WER-SystemErrorReporting 1001 · Bugcheck"),
    "firmware": ("Firmware limit", "Kernel-Processor-Power 37"),
    "crash": ("Application failure", "Application Error 1000 · game process"),
    "hang": ("Application failure", "Application Hang 1002 · game process"),
    "whea17": ("Corrected hardware error", "WHEA-Logger 17"),
    "whea19": ("Corrected hardware error", "WHEA-Logger 19"),
    "whea47": ("Corrected hardware error", "WHEA-Logger 47"),
    "whea18": ("Uncorrected hardware error", "WHEA-Logger 18"),
    "whea20": ("Uncorrected hardware error", "WHEA-Logger 20"),
    "whea1": ("Hardware error", "WHEA-Logger 1"),
}
NOTES = (
    "Unknown cause",
    "Manual restart",
    "Known game issue",
    "Power outage",
    "Driver installation",
    "Suspected tuning instability",
    "Unrelated issue",
)
SENSORS = (
    "fps",
    "max_frametime_ms",
    "gpu_load",
    "gpu_temp",
    "gpu_hotspot",
    "gpu_memory_temp",
    "gpu_power",
    "gpu_clock",
    "gpu_mem_clock",
    "gpu_voltage",
    "cpu_temp",
    "cpu_power",
    "cpu_load",
    "gpu_fan_rpm",
    "gpu_fan_pct",
)


def samples(raw, start, end):
    if not isinstance(raw, str) or len(raw) > 32768:
        return []
    out = []
    for line in raw.split("|")[-90:]:
        fields = line.split(",")
        if len(fields) != 1 + len(SENSORS):
            continue
        t = display.number(fields[0], start, end, True)
        if t and (not out or t > out[-1]["t"]):
            out.append(dict(t=t, **{k: display.number(v, 0, 10**6) for k, v in zip(SENSORS, fields[1:])}))
    return out


def events(row, start, end, recovered):
    raw = row.get("events", "")
    if not isinstance(raw, str) or len(raw) > 8192:
        return [], False
    complete = row.get("covered") == 1 and not recovered
    parsed = []
    for line in raw.split("|")[:128]:
        if not line:
            continue
        m = re.fullmatch(r"(\d{1,11}),([a-z0-9]{1,20}),(\d{1,20})", line)
        if not m:
            complete = False
            continue
        t, key, record = int(m[1]), m[2], m[3]
        if start <= t <= end + (3600 if recovered else 0):
            parsed.append((t, key, record))
    incidents = []
    planned = False
    for t, key, record in sorted(set(parsed)):
        if key in ("sleep", "planned", "restart"):
            complete = False
            planned |= t >= end - 60
            continue
        if key not in EVENTS:
            complete = False
            continue
        kind, source = EVENTS[key]
        boot = kind == "Unexpected shutdown"
        # A reboot can be minutes or hours after the fault. Keep it as context only.
        if boot and not recovered or not boot and t > end:
            continue
        ev = dict(source=source, time=t, record=record)
        previous = next((i for i in reversed(incidents) if i["kind"] == kind and t - i["time"] <= (180 if boot else 10)), None)
        if previous:
            previous["events"].append(ev)
        else:
            incidents.append(dict(time=t, kind=kind, events=[ev], evidence="Windows event", context=boot))
    if planned:
        incidents = [i for i in incidents if not i["context"]]
    if recovered and not planned and not any(i["context"] for i in incidents):
        incidents.append(dict(time=end, kind="Interrupted recording", events=[], evidence="Unclosed journal", context=False))
    return incidents, complete


def merge(matches, snapshots, identifier):
    index = {(m["pc"], m["start"]): m for m in matches}
    for row in snapshots:
        start = row["start"]
        last = display.number(row.get("last_unix"), start, start + 86400, True)
        if not last or row.get("recovered") not in (0, 1):
            continue
        m = index.get((row["pc"], start))
        recovered = row["recovered"] == 1
        if not m and recovered:
            m = {k: v for k, v in row.items() if k.startswith("tuning_") or k in ("gpu", "gpu_driver", "game", "pc", "start")}
            m.update(id=identifier(start, row.get("tag")), recovered=True, end=last, session_kind="interrupted")
            m["samples"] = samples(row.get("samples"), start, last)
            matches.append(m)
        if not m or m.get("hidden"):
            continue
        m["incidents"], covered = events(row, start, min(m["end"], last), bool(m.get("recovered")))
        m["covered"] = covered and abs(last - m["end"]) <= 10


def attach(db, result):
    scope = (result["pc"], result["gpu"])
    notes = {r["incident"]: dict(r) for r in db.execute("SELECT * FROM tuning_incident WHERE pc=? AND gpu=?", scope)}
    out = []
    for r in result["records"]:
        events_for_run = r.pop("incidents", [])
        if r["key"] in notes and notes[r["key"]]["reported"]:
            events_for_run = events_for_run + [
                dict(time=r["end"], kind="User report", evidence="Reported for recording", context=False, events=[])
            ]
        for e in events_for_run:
            key = r["key"] if e["kind"] == "User report" else f"{r['key']}/{e['time']}/{e['kind']}"
            note = notes.get(key, {})
            out.append(
                dict(
                    **e,
                    id=key,
                    recording=r["key"],
                    config=r["config"],
                    game=r["title"],
                    driver=r["driver"],
                    annotation=note.get("annotation", ""),
                    note=note.get("note", ""),
                    start=r["start"],
                    end=r["end"],
                )
            )
    result.update(incidents=sorted(out, key=lambda x: -x["time"]), annotations=NOTES)
    gameplay, evidence, latest = defaultdict(list), defaultdict(list), {}
    for r in result["records"]:
        latest.setdefault(r["config"], r["driver"])
        if r["gameplay"]:
            gameplay[r["config"]].append(r)
    for i in out:
        evidence[i["config"]].append(i)
    for c in result["configs"].values():
        rr, ii = gameplay[c["id"]], evidence[c["id"]]
        unresolved = [i for i in ii if i["annotation"] not in NOTES[1:5] + ("Unrelated issue",)]
        covered = sum(r["minutes"] for r in rr if r["covered"])
        driver = latest[c["id"]]
        status = (
            "Repeated incidents"
            if len(unresolved) > 1
            else "Further testing recommended"
            if unresolved
            and (
                unresolved[0]["context"]
                or unresolved[0]["kind"] in ("Interrupted recording", "Application failure", "Firmware limit", "User report")
            )
            else "Potential instability"
            if unresolved
            else "Further testing recommended"
            if ii
            else "Benchmark tested"
            if not rr and c["counts"]["benchmark"]
            else "Untested"
            if not rr
            else "Insufficient data"
            if covered < 60 or len([r for r in rr if r["covered"]]) < 3
            else "No issues observed"
        )
        c.update(
            status=status,
            covered=covered,
            incident_count=len(ii),
            unresolved=len(unresolved),
            timeouts=sum(i["kind"] == "Driver timeout" for i in ii),
            errors=sum("hardware error" in i["kind"].lower() for i in ii),
            latest_driver=driver,
            recent_covered=sum(r["minutes"] for r in rr if r["covered"] and r["driver"] == driver),
            recent_incidents=sum(i["driver"] == driver for i in ii),
        )


def annotate(db, data, body, clean):
    key = body["id"]
    report = body["action"] == "report"
    r = next((r for r in data["records"] if r["key"] == key), None)
    i = next((i for i in data["incidents"] if i["id"] == key), None)
    if (report and not r) or (not report and not i) or body.get("annotation") not in NOTES:
        raise ValueError("Select a known incident and annotation")
    db.execute(
        "INSERT OR REPLACE INTO tuning_incident VALUES(?,?,?,?,?,?,?)",
        (
            data["pc"],
            data["gpu"],
            key,
            r["key"] if report else i["recording"],
            int(report or i["kind"] == "User report"),
            body["annotation"],
            clean(body.get("note"), 500),
        ),
    )
