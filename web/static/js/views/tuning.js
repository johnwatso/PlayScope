"use strict";
// All measurements are scoped by the server. Keep exploration separate from the main date filter.
const tune = { pc: "", gpu: "", selected: "", workload: "", filter: "", axis: "power", y: "fps" };
const metricNames = {
  fps: "Average FPS",
  low: "1% low",
  tail: "0.1% low",
  frame: "Frame time (ms)",
  spread: "Frame SD (ms)",
  power: "GPU power (W)",
  peak_power: "Peak power (W)",
  temperature: "GPU (°C)",
  peak: "Peak GPU (°C)",
  hotspot: "Hotspot (°C)",
  peak_hotspot: "Peak hotspot (°C)",
  memory_temp: "VRAM (°C)",
  peak_memory: "Peak VRAM (°C)",
  clock: "GPU clock (MHz)",
  efficiency: "FPS/W",
  energy: "J/frame",
  score_per_watt: "Score/W",
  score: "Score",
  graphics: "Graphics score",
  stutters: "Stutters/h",
  load: "GPU load (%)",
  aligned: "Paired seconds",
};
const tuneFields = {
  voltage_offset_mv: "Voltage offset (mV)",
  frequency_offset_mhz: "GPU offset (MHz)",
  vram_max_mhz: "VRAM (MHz)",
  vram_offset_mhz: "VRAM offset (MHz)",
  power_limit_pct: "Power limit (%)",
};
const tuneSelect = (id, label, list, value) => `<label>${esc(label)}<select id="t-${id}">${options(list, value)}</select></label>`;
const tuneButton = (action, id, label, style = "btn") =>
  `<button type="button" class="${style}" data-tune="${action}" data-id="${esc(id)}">${esc(label)}</button>`;
const tuneTitle = (d, c) =>
  c.name +
  (c.favourite ? " ★" : "") +
  (Object.keys(c.manual).length ? " · Manual" : "") +
  (Object.values(d.configs).filter((r) => r.name === c.name).length > 1 ? " · " + c.id.slice(0, 6) : "");
const tuneVram = (c) => c.manual.vram_max_mhz ?? c.detected.vram_max_mhz;
const tuneDelta = (v) =>
  !v || !isNum(v.pct)
    ? "–"
    : `<span class="${v.direction > 0 ? "better" : v.direction < 0 ? "worse" : "muted"}">${v.pct > 0 ? "+" : ""}${f1(v.pct)}%${v.direction ? "" : " · uncertain"}</span>`;
const tuneLink = (r) =>
  r.kind === "benchmark"
    ? tuneButton("record", r.key, when(r.start), "text-btn")
    : r.kind === "interrupted"
      ? esc(when(r.start))
      : `<a href="${r.kind === "benchmark" ? "#/benchmarks" : href("match", r.id)}">${esc(when(r.start))}</a>`;
function tuneEvidence(d, c) {
  if (!c) return "";
  const group = d.groups[d.workload],
    bench = group?.kind === "benchmark",
    base = d.configs[d.baseline];
  const metrics = bench
    ? [
        ["score", "Score"],
        ["graphics", "Graphics score"],
        ["power", "GPU power", "W"],
        ["score_per_watt", "Score/W"],
      ]
    : [
        ["fps", "Average FPS"],
        ["low", "1% low"],
        ["power", "GPU power", "W"],
        ["efficiency", "FPS/W"],
      ];
  return `<section class="section"><div class="section-head"><h2>${esc(tuneTitle(d, c))}</h2><span class="muted small">${plural(c.n, "run")}${base && base !== c ? " vs " + esc(base.name) + " · " + plural(base.n, "run") : ""}</span></div>
    ${
      c.n
        ? stats(
            metrics.map(([k, label, u]) => [
              label,
              (k === "efficiency" ? f2 : f1)(c.metrics[k]),
              u,
              base === c ? "Baseline" : base ? tuneDelta(d.comparison[k]) : "Select a baseline",
            ]),
          )
        : '<p class="note">No comparable runs for this workload. Try another driver or workload.</p>'
    }
    <details class="panel"><summary>Measurements and uncertainty</summary>
    ${facts(
      Object.entries(metricNames).map(([k, label]) => {
        const v = d.comparison[k];
        return [
          label,
          isNum(c.metrics[k]) ? f2(c.metrics[k]) : null,
          v && c !== base
            ? ` · ${tuneDelta(v)}<div class="small muted">Baseline → selection · ${v.ranges.map(([lo, hi], i) => f2(lo) + "–" + f2(hi) + " (" + v.n[i] + ")").join(" → ")}</div>`
            : "",
        ];
      }),
    )}<p class="small muted">Medians of matched recordings. A direction needs four or more per side, separate ranges and a change of at least 2%. Play conditions and frame caps may vary.</p>
    ${group ? facts(Object.entries(group).map(([k, v]) => [k.replaceAll("_", " "), Array.isArray(v) ? v.filter(Boolean).join(" × ") : v])) : ""}</details></section>`;
}

function tuneDetails(d, c) {
  if (!c) return "";
  const fields = (v) => facts(Object.entries(v).map(([k, x]) => [k.replaceAll("_", " "), String(x)]));
  return `<section class="section panel"><h2>Configuration details</h2>
    ${facts([
      ["First observed", when(c.first)],
      ["Last observed", when(c.last)],
      ["Gameplay", dur(c.minutes)],
      ["Matches", c.counts.match],
      ["Play sessions", c.counts.play],
      ["Benchmarks", c.counts.benchmark],
      ["Games", c.games.join(", ")],
      ["Drivers", c.drivers.join(", ")],
    ])}
    <form data-action="edit" data-id="${c.id}" class="controls mt-3">
    <label>Name<input name="name" maxlength="80" value="${esc(c.custom)}"></label><label class="t-expand">Notes<input name="note" maxlength="500" value="${esc(c.note)}"></label>
    <label class="check"><input name="favourite" type="checkbox" ${c.favourite ? "checked" : ""}>Favourite</label><button class="btn">Save</button></form>
    <details class="mt-4"><summary>Detected settings · v1 · ${c.id.slice(0, 12)}</summary>${fields(c.gpu)}${fields(c.detected)}
    ${Object.keys(c.manual).length ? "<h3>Manual · unverified</h3>" + fields(c.manual) : ""}</details></section>`;
}

function tuneHistory(d) {
  return `<section class="section"><div class="section-head"><h2>Recording history</h2>
    <select id="t-scope" aria-label="Recording history"><option value="">Selection and baseline</option><option value="all">All recordings</option><option value="unknown">Unknown or mixed</option></select></div>
    <div id="t-records"></div><div id="t-manual"></div></section>`;
}
function tuneTables(d) {
  const el = document.getElementById("t-table");
  if (el) {
    const draw = () =>
      dataTable(el, {
        key: "last",
        rows: Object.values(d.configs).filter((c) => !tune.filter || (tune.filter === "star" ? c.favourite : c.n)),
        cols: [
          {
            k: "name",
            label: "Configuration",
            l: true,
            html: (c) => tuneButton("inspect", c.id, tuneTitle(d, c), "text-btn") + (c.id === d.current ? " · Latest" : ""),
          },
          { k: "voltage", label: "Δ mV", html: (c) => f0(c.voltage) },
          { k: "vram", label: "VRAM MHz", v: tuneVram, html: (c) => f0(tuneVram(c)) },
          ...["fps", "low", "power", "efficiency", "score"].map((k) => ({
            k,
            label: metricNames[k],
            opt: true,
            v: (c) => c.metrics[k],
            html: (c) => (k === "efficiency" ? f2 : f1)(c.metrics[k]),
          })),
          { k: "n", label: "Runs" },
          { k: "status", label: "Evidence", html: (c) => esc(c.status || "Unknown") },
          { k: "last", label: "Last seen", sm: false, html: (c) => esc(day(c.last)) },
          { k: "baseline", label: "Baseline", html: (c) => (c.baseline ? "Selected" : tuneButton("baseline", c.id, "Set", "text-btn")) },
        ],
      });
    draw();
    document.getElementById("t-filter").onchange = (e) => {
      tune.filter = e.target.value;
      draw();
    };
  }
  const scope = document.getElementById("t-scope");
  if (!scope) return;
  const rows = () =>
    dataTable(document.getElementById("t-records"), {
      key: "start",
      limit: 12,
      rows: d.records.filter(
        (r) => scope.value === "all" || (scope.value === "unknown" ? !r.config : [d.selected, d.baseline].includes(r.config)),
      ),
      cols: [
        { k: "start", label: "Recorded", l: true, html: tuneLink },
        { k: "title", label: "Workload", l: true },
        { k: "config", label: "Configuration", l: true, html: (r) => esc(d.configs[r.config]?.name || "Unknown") },
        { k: "driver", label: "Driver" },
        { k: "value", label: "FPS / score", v: (r) => r.metrics.fps ?? r.metrics.score, html: (r) => f1(r.metrics.fps ?? r.metrics.score) },
        { k: "reason", label: "Comparison", l: true, html: (r) => esc(r.reason || "Included") },
        {
          k: "manual",
          label: "Manual",
          html: (r) => (r.reason.startsWith("Settings changed") ? "–" : tuneButton("document", r.key, "Document", "text-btn")),
        },
      ],
    });
  scope.onchange = rows;
  rows();
}
function tuneDocument(r) {
  const el = document.getElementById("t-manual");
  el.innerHTML = `<form class="panel mt-3" data-action="manual" data-id="${esc(r.key)}"><h3>Manual settings · ${esc(r.title)} · ${esc(when(r.start))}</h3>
    <p>Unverified, for this run only. Leave unavailable values blank.</p><div class="controls mt-3">${Object.entries(tuneFields)
      .map(([k, label]) => `<label>${label}<input name="${k}" type="number" step="any" value="${esc(r.manual[k])}"></label>`)
      .join("")}<button class="btn">Save settings</button></div></form>`;
  el.querySelector("input").focus();
}
async function viewTuning([tab = "overview"] = []) {
  if (tune.pc !== state.pc) Object.assign(tune, { pc: state.pc, gpu: "", selected: "", workload: "" });
  let d = await api(
    "/api/tuning?" +
      new URLSearchParams({
        pc: tune.pc,
        gpu: tune.gpu,
        selected: tune.selected,
        workload: tune.workload,
        incident: tab === "stability" ? tune.incident || "" : "",
      }),
  );
  if (tab === "stability" && d.incidents.length && !d.incidents.some((i) => i.id === tune.incident)) {
    tune.incident = d.incidents[0].id;
    d = await api(
      "/api/tuning?" + new URLSearchParams({ pc: d.pc, gpu: d.gpu, selected: d.selected, workload: d.workload, incident: tune.incident }),
    );
  }
  const list = Object.values(d.configs),
    c = d.configs[d.selected],
    current = d.configs[d.current],
    gpu = d.devices[d.gpu];
  const choices = list.map((v) => [v.id, tuneTitle(d, v)]);
  const workloads = Object.entries(d.groups).map(([id, g]) => [
    id,
    [g.game, g.kind, g.gpu_driver, g.version, g.display_config.split(" · ")[0], id.slice(0, 4)].filter(Boolean).join(" · "),
  ]);
  const head = pageHead(
    "Tuning",
    gpu ? `${esc(d.pc)} · ${esc(gpu)}` : "Compare changes on one PC and GPU at a time.",
    `<div class="controls">${tab !== "sessions" && gpu ? '<a class="btn" href="#/tuning/sessions">' + (d.sessions.some((s) => s.state === "active") ? "Review session" : "Start tuning session") + "</a>" : ""}<button class="btn" id="t-refresh">Refresh</button></div>`,
  );
  const tabs = [
    ["overview", "Overview"],
    ["configurations", "Configurations"],
    ["sessions", "Sessions"],
    ["stability", "Stability"],
  ];
  const navigation = `<div role="navigation" class="t-tabs" aria-label="Tuning">${tabs.map(([id, name]) => `<a href="#/tuning/${id}" ${tab === id ? 'aria-current="page"' : ""}>${name}</a>`).join("")}</div>`;
  const filters = `<div class="hardware-controls">${Object.keys(d.devices).length > 1 ? tuneSelect("gpu", "Graphics card", Object.entries(d.devices), d.gpu) : ""}
    ${list.length ? tuneSelect("selected", "Inspect", [["", "Latest recording"], ...choices], tune.selected) + tuneSelect("baseline", "Baseline", [["", "Select a baseline"], ...choices], d.baseline) : ""}
    ${workloads.length ? tuneSelect("workload", "Matched workload", workloads, d.workload) : ""}</div>`;
  const summary = d.records.length
    ? `<p class="small muted">Last recorded ${esc(when(d.records[0].start))} · ${esc(current ? tuneTitle(d, current) : "Unknown or mixed settings")} · Driver ${esc(d.records[0].driver)}${current?.gpu.vendor === "nvidia" ? " · Limited visibility, offsets unknown" : ""}</p>`
    : "";
  const configs = `<div class="section-head"><h2>Configurations</h2>${tuneSelect(
    "filter",
    "Show",
    [
      ["", "All"],
      ["star", "Favourites"],
      ["tested", "Matched runs"],
    ],
    tune.filter,
  )}</div><div id="t-table"></div>`;
  const empty = !gpu
    ? '<div class="note">No GPU recordings yet. Record a game with hardware monitoring enabled, then refresh.</div>'
    : !list.length
      ? '<div class="note">No readable tuning settings. Check the AMD helper or NVIDIA power limit support, or document a recording manually below.</div>'
      : "";
  const content =
    tab === "sessions"
      ? tuneSessions(d)
      : tab === "stability"
        ? tuneIncidents(d) + tuneSafety(d, d.configs[d.incidents.find((i) => i.id === tune.incident)?.config] || c)
        : tab === "configurations"
          ? configs + tuneDetails(d, c) + tuneEvidence(d, c) + tuneHistory(d)
          : tuneEvidence(d, c) + tuneAdvice(d.advice) + tuneAnalysis(d) + tuneSafety(d, c) + tuneHistory(d);
  return {
    title: "Tuning",
    html: head + `<div id="tuning">${navigation}${filters}${summary}<div id="t-status" role="status"></div>${empty}${gpu ? content : ""}</div>`,
    mount() {
      const byId = (id) => document.getElementById("t-" + id);
      byId("refresh").onclick = refresh;
      const save = async (action, id, extra = {}) => {
        const status = byId("status");
        status.textContent = "Saving…";
        try {
          const response = await fetch("/api/tuning", {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({
              pc: d.pc,
              gpu: d.gpu,
              selected: d.selected,
              workload: d.workload,
              action,
              id,
              ...extra,
            }),
          });
          const answer = await response.json();
          if (!response.ok) throw new Error(answer.error || "Couldn’t save");
          if (!status.isConnected) return;
          if (action === "manual") tune.selected = "";
          await refresh();
          if (byId("status")) byId("status").textContent = "Saved";
        } catch (e) {
          status.textContent = e.message;
          status.scrollIntoView({ block: "nearest" });
        }
      };
      for (const key of ["gpu", "selected", "workload", "baseline"])
        if (byId(key))
          byId(key).onchange = (e) => {
            if (key === "baseline") return save("baseline", e.target.value);
            if (key === "gpu") Object.assign(tune, { selected: "", workload: "" });
            if (key === "selected") tune.workload = d.workload;
            tune[key] = e.target.value;
            refresh();
          };
      const root = document.getElementById("tuning");
      root.onclick = (e) => {
        const btn = e.target.closest("[data-tune]");
        if (!btn) return;
        const { tune: action, id } = btn.dataset;
        if (action === "report") {
          const key = byId("report").value;
          if (key) {
            tune.incident = key;
            save(action, key, { annotation: "Unknown cause" });
          }
        } else if (action === "png") tuneExport(d);
        else if (action === "record") tuneRecord(d.records.find((r) => r.key === id));
        else if (action === "inspect") {
          tune.selected = id;
          tune.workload = d.workload;
          refresh();
        } else if (action === "document") tuneDocument(d.records.find((r) => r.key === id));
        else save(action, id);
      };
      root.onsubmit = (e) => {
        e.preventDefault();
        const form = e.target,
          values = Object.fromEntries(new FormData(form));
        if (form.dataset.action === "edit") values.favourite = values.favourite === "on";
        save(form.dataset.action, form.dataset.id, values);
      };
      if (byId("incident"))
        byId("incident").onchange = (e) => {
          tune.incident = e.target.value;
          refresh();
        };
      for (const key of ["axis", "y"])
        if (byId(key))
          byId(key).onchange = (e) => {
            tune[key] = e.target.value;
            tune.workload = d.workload;
            refresh();
          };
      tunePlot(d);
      tuneTimeline(d);
      tuneTables(d);
    },
  };
}

function tuneSafety(d, c) {
  if (!c) return "";
  return `<section class="section panel"><div class="section-head"><h2>${esc(c.status)} · ${esc(c.name)}</h2><a href="#/tuning/stability">View stability</a></div>
    <p>${dur(c.minutes)} gameplay · ${plural(c.counts.match, "match", "matches")} · ${plural(c.counts.play, "play session")} · ${plural(c.counts.benchmark, "benchmark")} · ${plural(c.games.length, "game")}</p>
    <p class="small muted mt-2">Windows logs checked for ${dur(c.covered)} · ${plural(c.timeouts, "driver timeout")} · ${plural(c.errors, "hardware error")} · ${plural(c.incident_count, "incident")} overall</p>
    <p class="small muted">Latest driver ${esc(c.latest_driver)} · ${dur(c.recent_covered)} checked · ${plural(c.recent_incidents, "incident")}. Missing events cannot prove stability.</p></section>`;
}
function tuneAnnotation(d, i) {
  return `<form data-action="annotate" data-id="${esc(i.id)}" class="controls mt-4"><label>Annotation<select name="annotation">${options(
    d.annotations.map((n) => [n, n]),
    i.annotation,
  )}</select></label>
    <label class="t-expand">Notes<input name="note" value="${esc(i.note)}" maxlength="500"></label><button class="btn">Save annotation</button></form>`;
}
function tuneIncidents(d) {
  const i = d.incidents.find((x) => x.id === tune.incident) || d.incidents[0],
    c = d.configs[i?.config],
    base = d.configs[d.baseline];
  const picker = `<div class="hardware-controls mt-4">${tuneSelect(
    "report",
    "Report an incident for a recording",
    d.records.filter((r) => r.kind !== "benchmark").map((r) => [r.key, r.title + " · " + when(r.start)]),
    "",
  )}
    ${tuneButton("report", "", "Report incident")}</div>`;
  if (!i) return picker + '<p class="note">No recorded incidents for this GPU. Check monitoring coverage before drawing conclusions.</p>';
  const previous = d.incidents.filter((x) => x.config === i.config && x.time < i.time).length;
  const notice = i.context
    ? "Windows recorded a previous unclean shutdown after the last sample. The shutdown time and active settings at failure are unknown."
    : i.kind === "Interrupted recording"
      ? "The recorder did not close its journal. A restart, update or application exit can also interrupt recording."
      : "The timing links this evidence to the recording. It cannot establish the cause.";
  const r = d.records.find((r) => r.key === i.recording);
  return `${picker}<div class="hardware-controls">${tuneSelect(
    "incident",
    "Recorded incidents",
    d.incidents.map((x) => [x.id, when(x.time) + " · " + x.kind + " · " + x.game]),
    i.id,
  )}</div>
    <section class="panel"><div class="section-head"><h2>${esc(i.kind)}</h2><span class="small">${esc(i.evidence)}</span></div>
    ${facts([
      ["Time", when(i.time)],
      ["PC", d.pc],
      ["Game", i.game],
      ["Last sampled", c?.name || "Unknown"],
      ["Driver", i.driver],
      ["Previous incidents", c ? previous : null],
      ["Baseline", base ? base.name + " · " + base.incident_count + " incidents / " + dur(base.covered) + " checked" : null],
    ])}
    ${i.events.map((e) => `<p class="mt-2">${esc(e.source)} · ${esc(clock(e.time))} · Record ${esc(e.record)}</p>`).join("")}
    <p class="mt-3 small muted">${notice} Review Reliability Monitor and recent game or driver changes, then repeat the same workload on your baseline.</p>
    ${r && r.kind !== "interrupted" ? tuneLink(r) : ""}${tuneAnnotation(d, i)}</section>
    <section class="section"><h2>Before the incident</h2>${d.samples?.length ? '<div id="t-timeline"></div>' : '<p class="small muted">No retained telemetry for this window.</p>'}</section>`;
}
function tuneTimeline(d) {
  const target = document.getElementById("t-timeline");
  if (!target) return;
  const bundles = [
    ["FPS", "fps", ["fps"]],
    ["Longest frame · ms", "consistency", ["max_frametime_ms"]],
    ["Temperature · °C", "thermal", ["gpu_temp", "gpu_hotspot", "gpu_memory_temp", "cpu_temp"]],
    ["Power · W", "power", ["gpu_power", "cpu_power"]],
    ["Clock · MHz", "clock", ["gpu_clock", "gpu_mem_clock"]],
    ["Load · %", "default", ["gpu_load", "cpu_load"]],
    ["Voltage · V", "power", ["gpu_voltage"]],
    ["Fan · RPM", "default", ["gpu_fan_rpm"]],
  ];
  for (const [label, tone, keys] of bundles) {
    const available = keys.filter((k) => d.samples.some((s) => isNum(s[k])));
    if (!available.length) continue;
    const id = "t-line-" + keys[0];
    target.insertAdjacentHTML("beforeend", `<div class="panel mt-3"><h3>${label}</h3><div id="${id}" class="t-plot"></div></div>`);
    const points = new Map(d.samples.map((s) => [s.t, s]));
    const first = d.samples[0].t,
      end = d.samples.at(-1).t;
    const result = chart(
      id,
      available.map((k, index) =>
        line(
          k.replaceAll("_", " "),
          Array.from({ length: Math.min(90, end - first + 1) }, (_, n) => [(first + n) * 1000, points.get(first + n)?.[k] ?? null]),
          index,
          { smooth: false, ...(available.length === 1 ? { tone } : {}) },
        ),
      ),
      { digits: 2 },
    );
    result.group = "tuningIncident";
  }
  echarts.connect("tuningIncident");
}

function tuneAdvice(a) {
  if (!a) return "";
  const body = `<p>${esc(a.action)}</p>
    <details class="mt-2"><summary>${esc(a.quality)} · Evidence and limitations</summary>
    ${[...a.changes, ...a.limitations].map((x) => `<p class="small muted mt-2">${esc(x)}</p>`).join("")}
    ${a.acknowledged ? "" : tuneButton("ack", a.signature, "Mark reviewed", "text-btn")}</details>`;
  return a.acknowledged
    ? `<details class="mt-3"><summary>Reviewed · ${esc(a.title)}</summary>${body}</details>`
    : `<div class="t-advice"><h3>${esc(a.title)}</h3>${body}</div>`;
}
function tuneSessions(d) {
  const base = d.configs[d.baseline || d.selected],
    active = d.sessions.find((s) => s.state === "active");
  const create = active
    ? ""
    : base && d.groups[d.workload]
      ? `<form data-action="start" data-id="${base.id}" class="controls mt-4">
    <label>Session name<input name="name" maxlength="80"></label>
    <label>Objective<select name="objective">${options(Object.entries(d.objectives), "balanced")}</select></label>
    <button class="btn">Start with ${esc(base.name)}</button></form>`
      : '<p class="note">Select a baseline with an eligible recording to begin.</p>';
  return `<section class="section"><h2>Guided sessions</h2><p class="small muted">Track the selected workload here. Make changes locally in your tuning utility. Windows sessions run separately.</p>${create}
  ${d.sessions
    .map((s) => {
      const open = ["active", "paused"].includes(s.state);
      const baseline = d.configs[s.baseline],
        target = d.configs[s.target],
        group = d.groups[s.workload];
      const review = Object.entries(s.comparison || {}).map(([k, v]) => [metricNames[k] || k, f2(v.base) + " → " + f2(v.value), tuneDelta(v)]);
      return `<details class="mt-4 panel" ${open ? "open" : ""}><summary>${esc(s.name)} · ${esc(s.state)} · ${esc(day(s.created))}</summary>
      <p class="mt-3">${esc([d.objectives[s.objective], group?.game || "Workload unavailable", group?.gpu_driver].filter(Boolean).join(" · "))}</p>
      <h3 class="mt-3">${open ? esc(s.step) : "Session results"}</h3>
      <p>${esc(baseline?.name || "Baseline unavailable")} · ${plural(s.reference, "reference run")}${target ? " → " + esc(target.name) + " · " + plural(s.trials, "trial") : ""}</p>
      ${s.advice ? tuneAdvice(s.advice) : ""}
      <details class="mt-3"><summary>Review measurements</summary>${facts(review)}
      ${d.records
        .filter((r) => s.included.includes(r.key))
        .map(
          (r) =>
            `<p class="small mt-2">${esc(when(r.start))} · ${esc(d.configs[r.config].name)} · ${f1(r.metrics.graphics ?? r.metrics.score ?? r.metrics.fps)}</p>`,
        )
        .join("")}</details>
      <form class="controls mt-4" data-action="rename" data-id="${s.id}"><label>Name<input name="name" value="${esc(s.name)}" maxlength="80" required></label>
      <button class="btn">Rename</button>${open ? (s.state === "active" ? tuneButton("pause", s.id, "Pause") : tuneButton("resume", s.id, "Resume")) + tuneButton("finish", s.id, "Finish") : ""}
      ${s.state === "archived" ? "" : tuneButton("archive", s.id, "Archive", "text-btn")}</form></details>`;
    })
    .join("")}</section>`;
}
function tuneAnalysis(d) {
  const ctx = d.groups[d.workload];
  if (!ctx) return "";
  const bench = ctx.kind === "benchmark";
  const axes = {
    power: "GPU power (W)",
    voltage: "Voltage offset (mV)",
    memory: "VRAM setting (MHz)",
    clock: "Sustained GPU clock (MHz)",
    temperature: "GPU (°C)",
    time: "Run date",
  };
  const keys = bench
    ? ["graphics", "score", "score_per_watt", "power", "temperature"]
    : ["fps", "low", "spread", "efficiency", "energy", "power", "temperature"];
  const values = keys.filter((k) => Object.values(d.configs).some((c) => isNum(c.metrics[k])));
  if (!values.length) return "";
  if (!values.includes(tune.y)) tune.y = values[0];
  if (tune.axis === "power" && !values.includes("power")) tune.axis = "time";
  const tags = (c) =>
    [
      c.id === d.baseline ? "Baseline" : "",
      c.id === d.current ? "Latest" : "",
      ...Object.keys(d.leaders).filter((k) => d.leaders[k] === c.id),
      c.unresolved ? "Incident" : "",
    ].filter(Boolean);
  return `<section class="section"><div class="section-head"><h2>Measured results</h2>
    ${d.configs[d.baseline]?.n && d.configs[d.selected]?.n && d.baseline !== d.selected ? tuneButton("png", "", "Export PNG") : ""}</div>
    <div class="hardware-controls">${tuneSelect("axis", "Horizontal axis", Object.entries(axes), tune.axis)}${tuneSelect(
      "y",
      "Measure",
      values.map((k) => [k, metricNames[k]]),
      tune.y,
    )}</div>
    <div id="t-plot"></div>
    <div class="t-keys">${Object.values(d.configs)
      .filter((c) => c.n)
      .map((c) => tuneButton("inspect", c.id, [tuneTitle(d, c), ...tags(c)].join(" · "), "text-btn"))
      .join("")}</div></section>`;
}
function tunePlot(d) {
  const el = document.getElementById("t-plot");
  if (!el) return;
  const time = tune.axis === "time";
  const points = (time ? d.records.filter((r) => !r.reason) : Object.values(d.configs).filter((c) => c.n))
    .map((r) => {
      const c = time ? d.configs[r.config] : r;
      const x = time ? r.start * 1000 : tune.axis === "memory" ? tuneVram(c) : tune.axis === "voltage" ? c.voltage : c.metrics[tune.axis];
      const y = r.metrics[tune.y];
      const key = time ? r.key : c.id;
      return {
        value: [x, y],
        key,
        config: c.id,
        symbol: c.unresolved ? "triangle" : c.baseline ? "rect" : c.id === d.current ? "diamond" : "circle",
        symbolSize: c.id === d.selected ? 18 : 13,
        itemStyle: {
          color: c.unresolved
            ? INK.series[3]
            : c.baseline
              ? INK.series[1]
              : Object.values(d.leaders).includes(c.id)
                ? INK.series[2]
                : INK.series[0],
        },
      };
    })
    .filter((p) => p.value.every(isNum));
  if (!points.length) {
    el.innerHTML = '<p class="note">No paired readings. Choose Run date to inspect individual results.</p>';
    return;
  }
  el.className = "t-plot";
  const label = (id) => document.getElementById("t-" + id).selectedOptions[0].text;
  const plot = chart(
    "t-plot",
    [
      line(label("y"), points, 0, {
        showSymbol: true,
        symbol: "diamond",
        smooth: false,
        sampling: "none",
        lineStyle: { width: 0, opacity: 0 },
        areaStyle: null,
      }),
    ],
    {
      x: { type: time ? "time" : "value", scale: true },
      tooltip: {
        trigger: "item",
        formatter: (p) =>
          esc(d.configs[p.data.config].name) +
          "<br>" +
          esc(time ? when(p.value[0] / 1000) : label("axis") + " · " + f2(p.value[0])) +
          "<br>" +
          esc(label("y") + " · " + f2(p.value[1])),
      },
    },
  );
  plot.on("click", async (p) => {
    tune.selected = p.data.config;
    tune.workload = d.workload;
    await refresh();
    if (time) tuneRecord(d.records.find((r) => r.key === p.data.key));
    else document.getElementById("t-records")?.scrollIntoView({ block: "center" });
  });
}
function tuneRecord(r) {
  const el = document.getElementById("t-manual");
  if (!el || !r) return;
  el.innerHTML = `<section class="panel mt-3"><h3>${esc(r.title)} · ${esc(when(r.start))}</h3>
  ${facts(Object.entries(r.metrics).map(([k, v]) => [metricNames[k], f2(v)]))}
  <a href="${r.kind === "benchmark" ? "#/benchmarks" : href("match", r.id)}">${r.kind === "benchmark" ? "View benchmark history" : "Open recording"}</a></section>`;
  el.scrollIntoView({ block: "nearest" });
}

// Draw from an allowlist. Machine names, identifiers, profile names and notes stay private.
function tuneExport(d) {
  const a = d.configs[d.baseline],
    b = d.configs[d.selected],
    g = d.groups[d.workload],
    bench = g.kind === "benchmark";
  const canvas = document.createElement("canvas");
  canvas.width = 1440;
  canvas.height = 920;
  const ctx = canvas.getContext("2d"),
    accent = "#75d8b2",
    muted = "#a6b5c6",
    white = "#f2f6fa";
  function box(x, y, w, h, color) {
    ctx.fillStyle = color;
    ctx.fillRect(x, y, w, h);
  }
  function draw(text, x, y, size = 26, color = white, w = 1300, bold = false) {
    ctx.fillStyle = color;
    ctx.font = (bold ? "600 " : "400 ") + size + "px system-ui";
    ctx.fillText(text, x, y, w);
  }
  box(0, 0, 1440, 920, "#10161f");
  box(64, 55, 8, 36, accent);
  draw("PlayScope   /   Tuning", 92, 84, 32, accent, 900, true);
  draw("Matched medians", 1080, 84, 26, muted);
  draw(g.game, 64, 169, 52, white, 1290, true);
  draw([b.gpu.model.toUpperCase(), g.cpu, "Driver " + g.gpu_driver, g.version].filter(Boolean).join("    ·    "), 64, 218, 26, muted);
  box(64, 262, 1312, 472, "#1b2531");
  const cols = [96, 460, 808, 1150];
  ["Measurement", "Baseline", "Selection", "Change"].forEach((s, i) => draw(s, cols[i], 316, 25, muted));
  const name = (c) => c.auto_name + (Object.keys(c.manual).length ? " (manual)" : "");
  draw("Settings", 96, 377);
  draw(name(a), 460, 377, 25, white, 310);
  draw(name(b), 808, 377, 25, white, 310);
  const primary = bench ? (g.scoring === "graphics" ? "graphics" : "score") : "fps";
  [primary, "power", bench ? "score_per_watt" : "efficiency", "temperature", "runs"].forEach((key, i) => {
    const y = 438 + i * 62,
      v = d.comparison[key];
    box(96, y - 40, 1244, 1, "#364454");
    draw(metricNames[key] || "Matched runs", 96, y);
    [a, b].forEach((c, j) => draw(key === "runs" ? String(c.n) : f2(c.metrics[key]), cols[j + 1], y, 27, white, 310, true));
    if (v) {
      const raw = ["temperature", "power"].includes(key),
        delta = raw ? v.value - v.base : v.pct;
      if (isNum(delta))
        draw(
          (delta > 0 ? "+" : "") + f1(delta) + (raw ? (key === "temperature" ? " °C" : " W") : "%") + (v.direction ? "" : " *"),
          cols[3],
          y,
          26,
          v.direction > 0 ? accent : white,
        );
    }
  });
  draw(
    b.status + "    ·    " + dur(b.minutes) + " gameplay    ·    " + dur(b.covered) + " checked    ·    " + plural(b.incident_count, "incident"),
    64,
    807,
    29,
    white,
    1290,
    true,
  );
  draw("* Uncertain change     /     – Unavailable     /     Observed results cannot establish stability.", 64, 865, 24, muted);
  canvas.toBlob((blob) => {
    if (!blob) return;
    const link = document.createElement("a");
    link.download = "PlayScope-Tuning.png";
    link.href = URL.createObjectURL(blob);
    link.click();
    setTimeout(() => URL.revokeObjectURL(link.href), 30000);
  });
}
