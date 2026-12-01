// PlayScope UI. Plain JS + ECharts; data from server.py's /api/*.
"use strict";

const C = { accent: "#3dd68c", blue: "#5b9dff", violet: "#a78bfa", amber: "#f5b14c", red: "#f0605d", cyan: "#38c6d9",
  muted: "#8a909c", faint: "#5d6472", line: "#232835", text: "#e8eaf0", panel: "#12151c" };
const GAME_COLORS = [C.accent, C.blue, C.violet, C.amber, C.cyan];
const $app = document.getElementById("app");
const state = { days: localGet("days", "30"), game: "", tab: "", charts: [] };

// ---------- helpers ----------
function localGet(k, d) { try { return localStorage.getItem(k) ?? d; } catch { return d; } }
function localSet(k, v) { try { localStorage.setItem(k, v); } catch {} }
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
const isNum = (v) => typeof v === "number" && isFinite(v);
const f0 = (v) => (isNum(v) ? Math.round(v).toLocaleString() : "–");
const f1 = (v) => (isNum(v) ? v.toFixed(1) : "–");
const f2 = (v) => (isNum(v) ? v.toFixed(2) : "–");
const dur = (min) => { if (!isNum(min)) return "–"; const h = Math.floor(min / 60), m = Math.round(min % 60); return h ? `${h}h ${m}m` : `${m}m`; };
const dt = (t, o) => new Date(t * 1000).toLocaleString(undefined, o);
const day = (t) => dt(t, { weekday: "short", day: "numeric", month: "short" });
const clock = (t) => dt(t, { hour: "2-digit", minute: "2-digit" });
const gameColor = (() => { const m = {}; let i = 0; return (g) => (m[g] ??= GAME_COLORS[i++ % GAME_COLORS.length]); })();

async function api(path) {
  const r = await fetch(path);
  const j = await r.json().catch(() => ({ error: `HTTP ${r.status}` }));
  if (!r.ok || j.error) throw new Error(j.error || `HTTP ${r.status}`);
  return j;
}

function stat(k, v, unit = "", d = "", accent = false) {
  return `<div class="stat${accent ? " accent" : ""}"><div class="k">${esc(k)}</div><div class="v">${v}${unit ? `<small>${unit}</small>` : ""}</div>${d ? `<div class="d">${d}</div>` : ""}</div>`;
}
const profChip = (v) => (v && v !== "unlabelled" ? chip(v, "prof") : "");
function chip(text, cls = "") { return `<span class="chip ${cls}">${esc(text)}</span>`; }
function gameChip(g) { return `<span class="chip g"><i style="width:7px;height:7px;border-radius:50%;background:${gameColor(g)}"></i>${esc(g)}</span>`; }
const c2p = (v) => (isNum(v) ? `Click→photon ${f1(v)} ms` : "No mouse/keyboard input");
function pctDelta(a, b, higherIsBetter = true) {
  if (!isNum(a) || !isNum(b) || b === 0) return "";
  const p = ((a - b) / b) * 100; if (Math.abs(p) < 0.05) return "";
  const good = higherIsBetter ? p > 0 : p < 0;
  return `<span class="delta ${good ? "up" : "down"}">${p > 0 ? "+" : ""}${p.toFixed(1)}%</span>`;
}

function filters({ game = true, games = [] } = {}) {
  const ranges = [["1", "24h"], ["7", "7d"], ["30", "30d"], ["90", "90d"], ["all", "All"]];
  return `<div class="filters">
    ${game && games.length > 1 ? `<select id="f-game"><option value="">All games</option>${games.map((g) => `<option ${g === state.game ? "selected" : ""}>${esc(g)}</option>`).join("")}</select>` : ""}
    <div class="seg" id="f-days">${ranges.map(([v, l]) => `<button data-v="${v}" class="${state.days === v ? "on" : ""}">${l}</button>`).join("")}</div>
  </div>`;
}
function bindFilters() {
  document.querySelectorAll("#f-days button").forEach((b) => b.onclick = () => { state.days = b.dataset.v; localSet("days", state.days); route(); });
  const g = document.getElementById("f-game"); if (g) g.onchange = () => { state.game = g.value; route(); };
}
const qs = () => `days=${state.days}${state.game ? `&game=${encodeURIComponent(state.game)}` : ""}`;

// ---------- charts ----------
function disposeCharts() { state.charts.forEach((c) => c.dispose()); state.charts = []; }
window.addEventListener("resize", () => state.charts.forEach((c) => c.resize()));

function chart(el, option) {
  const c = echarts.init(typeof el === "string" ? document.getElementById(el) : el, null, { renderer: "canvas" });
  c.setOption(Object.assign({
    backgroundColor: "transparent", animationDuration: 400,
    textStyle: { fontFamily: "Inter, system-ui, sans-serif", color: C.muted },
    grid: { left: 46, right: 16, top: 30, bottom: 26, containLabel: false },
    tooltip: { trigger: "axis", backgroundColor: "#1a1e28", borderColor: C.line, textStyle: { color: C.text, fontSize: 12 },
      axisPointer: { type: "line", lineStyle: { color: "#3a4256" } }, valueFormatter: (v) => (isNum(v) ? (Math.abs(v) >= 100 ? v.toFixed(0) : v.toFixed(2)) : "–") },
    legend: { top: 0, right: 0, icon: "roundRect", itemWidth: 10, itemHeight: 4, textStyle: { color: C.muted, fontSize: 12 } },
  }, option));
  state.charts.push(c);
  return c;
}
const yAxis = (o = {}) => Object.assign({ type: "value", splitLine: { lineStyle: { color: "#1b1f29" } }, axisLabel: { color: C.faint, fontSize: 11 }, axisLine: { show: false } }, o);
const tAxis = () => ({ type: "time", axisLabel: { color: C.faint, fontSize: 11, hideOverlap: true }, axisLine: { lineStyle: { color: C.line } }, splitLine: { show: false } });
const line = (name, data, color, o = {}) => Object.assign({ name, type: "line", data, showSymbol: false, smooth: 0.2, sampling: "lttb",
  lineStyle: { width: 1.6, color }, itemStyle: { color }, connectNulls: false }, o);
const area = (name, data, color, o = {}) => line(name, data, color, Object.assign({ areaStyle: { color: new echarts.graphic.LinearGradient(0, 0, 0, 1, [{ offset: 0, color: color + "44" }, { offset: 1, color: color + "00" }]) } }, o));

// ---------- live ----------
let liveTimer = null, liveData = null;
async function pollLive() {
  try {
    liveData = await api("/api/live");
    const pill = document.getElementById("livepill");
    pill.hidden = !liveData.live;
    if (liveData.live) {
      const n = liveData.now;
      document.getElementById("livetext").textContent = `${n.game} · ${f0(n.fps)} fps`;
      pill.onclick = () => (location.hash = "#/");
    }
    renderLive();
  } catch { /* keep last */ }
}
function renderLive() {
  const el = document.getElementById("live");
  if (!el) return;
  if (!liveData?.live) { el.hidden = true; return; }
  const n = liveData.now; el.hidden = false;
  el.querySelector(".big").innerHTML = `${f0(n.fps)}<small>fps</small>`;
  el.querySelector(".row").innerHTML = [
    ["Game", esc(n.game) + (n.region ? ` · ${esc(n.region)}` : "")], ["Frame time max", `${f1(n.max_frametime_ms)} ms`],
    ["GPU hotspot", `${f0(n.gpu_hotspot)}°`], ["CPU", `${f0(n.cpu_temp)}°`], ["GPU", `${f0(n.gpu_power)} W`],
    ["Latency", `${f1(n.pm_display_latency ?? n.pm_until_displayed_ms)} ms`], ["Server", `${f0(n.rx_pps)} pkt/s`],
  ].map(([k, v]) => `<span>${k} <b>${v}</b></span>`).join("");
  const c = state.charts.find((c) => c.getDom().id === "livechart");
  const h = liveData.history || [];
  const opt = { series: [area("FPS", h.map((r) => [r[0] * 1000, r[1]]), C.accent)] };
  if (c) c.setOption(opt); else chart("livechart", Object.assign({ grid: { left: 36, right: 6, top: 8, bottom: 20 }, legend: { show: false },
    xAxis: tAxis(), yAxis: yAxis({ scale: true }) }, opt));
}

// ---------- views ----------
async function viewOverview() {
  const d = await api(`/api/overview?${qs()}`);
  const s = d.summary;
  $app.innerHTML = `
    <div class="head"><div><h1>Overview</h1><div class="sub">${s.count} matches · ${dur(s.minutes)} played</div></div>${filters({ games: d.games })}</div>
    <div class="card live" id="live" hidden><div><div class="muted" style="font-weight:600;font-size:12px;letter-spacing:.06em">● LIVE</div><div class="big"></div></div>
      <div><div class="chart short" id="livechart" style="height:110px"></div><div class="row"></div></div></div>
    <div class="stats">
      ${stat("Average FPS", f0(s.fps_avg), "", `Displayed ${f0(s.fps_displayed_avg)}`, true)}
      ${stat("1% low", f0(s.fps_1pct_low), "", `0.1% low ${f0(s.fps_01pct_low)}`)}
      ${stat("Display latency", f1(s.display_latency_ms), "ms", c2p(s.click_to_photon_ms))}
      ${stat("GPU busy", f2(s.gpu_busy_ms), "ms", `CPU busy ${f2(s.cpu_busy_ms)} ms`)}
      ${stat("Peak hotspot", f0(s.gpu_hotspot_max), "°C", `CPU peak ${f0(s.cpu_temp_max)}°C`)}
      ${stat("Network", f1(s.stalls_per_hour), "stalls/h", `${f1(s.lost_per_hour)} lost pkts/h`)}
    </div>
    <div class="section-title"><h2>Play sessions</h2><span class="muted">a gap of ${d.session_gap_min}+ min starts a new session</span></div>
    <div class="sessions">${d.sessions.length ? d.sessions.map(sessionCard).join("") : `<div class="card empty">No matches in this range yet. Play a match with PlayScope running.</div>`}</div>`;
  bindFilters();
  renderLive();
}

function sessionCard(s) {
  const max = Math.max(...s.matches.map((m) => m.fps_avg || 0), 1);
  return `<a class="card session" href="#/session/${s.id}">
    <div class="when"><b>${day(s.start)}</b><span>${clock(s.start)} – ${clock(s.end)} · ${dur(s.minutes)}</span></div>
    <div><div class="tags">${s.games.map(gameChip).join("")}${s.drivers.map((v) => chip(`Driver ${v}`, "drv")).join("")}${(s.profiles || []).map(profChip).join("")}${chip(`${s.count} matches`)}</div>
      <div class="bars" title="Average FPS per match">${s.matches.map((m) => `<i style="height:${Math.max(8, ((m.fps_avg || 0) / max) * 100)}%;background:${gameColor(m.game)}" title="${esc(m.game)} · ${f0(m.fps_avg)} fps"></i>`).join("")}</div></div>
    <div class="nums"><div><b>${f0(s.fps_avg)}</b><span>avg fps</span></div><div><b>${f0(s.fps_1pct_low)}</b><span>1% low</span></div>
      <div><b>${f1(s.display_latency_ms)}</b><span>ms latency</span></div><div><b>${f0(s.gpu_hotspot_max)}°</b><span>hotspot</span></div></div>
  </a>`;
}

function matchTable(ms, id = "mt") {
  const cols = [
    ["start", "Start", (m) => `${day(m.start)} ${clock(m.start)}`, "l"], ["game", "Game", (m) => gameChip(m.game), "l"],
    ["region", "Region", (m) => esc(m.region || "–"), "l"], ["minutes", "Length", (m) => dur(m.minutes)],
    ["fps_avg", "Avg FPS", (m) => f0(m.fps_avg)], ["fps_1pct_low", "1% low", (m) => f0(m.fps_1pct_low)],
    ["pm_display_latency_avg", "Latency", (m) => `${f1(m.pm_display_latency_avg ?? m.pm_until_displayed_ms_avg)} ms`],
    ["dropped_pct", "Dropped", (m) => `${f1(m.dropped_pct)}%`], ["gpu_hotspot_max", "Hotspot", (m) => `${f0(m.gpu_hotspot_max)}°`],
    ["stalls", "Stalls", (m) => f0(m.stalls)], ["lost_packets", "Lost", (m) => (m.lost_packets ? `<span class="down">${m.lost_packets}</span>` : "0")],
    ["profile", "Profile", (m) => profChip(m.profile) || `<span class="muted">–</span>`, "l"],
    ["gpu_driver", "Driver", (m) => chip(m.gpu_driver, "drv"), "l"],
  ];
  const html = (rows, key, asc) => `<table><thead><tr>${cols.map(([k, t, , cls]) => `<th data-k="${k}" class="${cls || ""} ${k === key ? "sorted" + (asc ? " asc" : "") : ""}">${t}</th>`).join("")}</tr></thead>
    <tbody>${rows.map((m) => `<tr class="click" data-id="${m.id}">${cols.map(([, , fn, cls]) => `<td class="${cls || ""}">${fn(m)}</td>`).join("")}</tr>`).join("")}</tbody></table>`;
  setTimeout(() => {
    const wrap = document.getElementById(id); if (!wrap) return;
    let key = "start", asc = false;
    const draw = () => {
      const rows = [...ms].sort((a, b) => { const x = a[key], y = b[key]; const r = isNum(x) && isNum(y) ? x - y : String(x ?? "").localeCompare(String(y ?? "")); return asc ? r : -r; });
      wrap.innerHTML = html(rows, key, asc);
      wrap.querySelectorAll("th").forEach((th) => th.onclick = () => { if (key === th.dataset.k) asc = !asc; else { key = th.dataset.k; asc = false; } draw(); });
      wrap.querySelectorAll("tr.click").forEach((tr) => tr.onclick = () => (location.hash = `#/match/${tr.dataset.id}`));
    };
    draw();
  });
  return `<div class="card tablewrap" id="${id}"></div>`;
}

async function viewSession(id) {
  const s = await api(`/api/session/${id}`);
  $app.innerHTML = `
    <a class="crumb" href="#/">← Overview</a>
    <div class="head"><div><h1>${day(s.start)}</h1><div class="sub">${clock(s.start)} – ${clock(s.end)} · ${dur(s.minutes)} · ${s.count} matches ${s.games.map(gameChip).join("")} ${s.drivers.map((v) => chip(`Driver ${v}`, "drv")).join("")}</div></div></div>
    <div class="stats">
      ${stat("Average FPS", f0(s.fps_avg), "", `Displayed ${f0(s.fps_displayed_avg)}`, true)}
      ${stat("1% low", f0(s.fps_1pct_low), "", `0.1% low ${f0(s.fps_01pct_low)}`)}
      ${stat("Display latency", f1(s.display_latency_ms), "ms", c2p(s.click_to_photon_ms))}
      ${stat("Peak hotspot", f0(s.gpu_hotspot_max), "°C", `CPU peak ${f0(s.cpu_temp_max)}°C`)}
      ${stat("GPU power", f0(s.gpu_power_avg), "W", "average")}
      ${stat("Network", f1(s.stalls_per_hour), "stalls/h", `${f1(s.lost_per_hour)} lost pkts/h`)}
    </div>
    <div class="card pad"><h2>Matches in this session <span class="muted">avg FPS and 1% low</span></h2><div class="chart" id="sc"></div></div>
    <div class="section-title"><h2>Matches</h2></div>${matchTable(s.matches)}`;
  const ms = s.matches;
  chart("sc", {
    xAxis: { type: "category", data: ms.map((m) => `${clock(m.start)}\n${m.game}`), axisLabel: { color: C.faint, fontSize: 11 }, axisLine: { lineStyle: { color: C.line } } },
    yAxis: yAxis(),
    series: [{ name: "Avg FPS", type: "bar", barMaxWidth: 34, data: ms.map((m) => ({ value: m.fps_avg, itemStyle: { color: gameColor(m.game), borderRadius: [5, 5, 0, 0] } })) },
      { name: "1% low", type: "bar", barMaxWidth: 34, data: ms.map((m) => ({ value: m.fps_1pct_low, itemStyle: { color: gameColor(m.game) + "66", borderRadius: [5, 5, 0, 0] } })) }],
  }).on("click", (p) => (location.hash = `#/match/${ms[p.dataIndex].id}`));
}

async function viewMatch(id) {
  const { match: m, series: s } = await api(`/api/match/${id}`);
  const t = (s.t || []).map((x) => x * 1000);
  const col = (k) => (s[k] || []).map((v, i) => [t[i], isNum(v) ? v : null]);
  const has = (k) => (s[k] || []).some(isNum);
  const lat = m.pm_display_latency_avg ?? m.pm_until_displayed_ms_avg;
  const latKey = has("pm_display_latency") ? "pm_display_latency" : "pm_until_displayed_ms";
  const ft = 1000 / (m.fps_avg || NaN);
  const gpuShare = isNum(m.pm_gpu_busy_ms_avg) && isNum(ft) ? Math.min(1, m.pm_gpu_busy_ms_avg / ft) : null;
  const cpuShare = isNum(m.pm_cpu_busy_ms_avg) && isNum(ft) ? Math.min(1, m.pm_cpu_busy_ms_avg / ft) : null;
  const bound = gpuShare == null ? "–" : gpuShare >= 0.85 && cpuShare >= 0.85 ? chip("Balanced: CPU and GPU both near their limit", "good") : gpuShare >= 0.85 ? chip("GPU-bound", "good") : cpuShare >= 0.85 ? chip("CPU-bound", "warn") : chip("Mixed / capped");
  const kv = (k, v, raw) => (raw === undefined || isNum(raw) ? `<div class="kv"><span>${k}</span><b>${v}</b></div>` : "");

  $app.innerHTML = `
    <a class="crumb" href="javascript:history.back()">← Back</a>
    <div class="head"><div><h1>${esc(m.game)}${m.region ? ` <span class="muted" style="font-weight:500">· ${esc(m.region)}</span>` : ""}</h1>
      <div class="sub">${day(m.start)} · ${clock(m.start)} – ${clock(m.end)} · ${dur(m.minutes)} ${chip(`Driver ${m.gpu_driver}`, "drv")} ${profChip(m.profile)} ${m.pm_present_mode_mode ? chip(m.pm_present_mode_mode) : ""} <span class="mono">${esc(m.server || "")}</span></div></div></div>
    <div class="stats">
      ${stat("Average FPS", f0(m.fps_avg), "", `Displayed ${f0(m.fps_displayed_avg)}`, true)}
      ${stat("1% low", f0(m.fps_1pct_low), "", `0.1% low ${f0(m.fps_01pct_low)}`)}
      ${stat("Display latency", f1(lat), "ms", c2p(m.pm_click_to_photon_latency_ms_avg))}
      ${stat("Dropped frames", f2(m.dropped_pct), "%", `${f0(m.pm_dropped)} of ${f0(m.pm_frames)}`)}
      ${stat("Peak hotspot", f0(m.gpu_hotspot_max), "°C", `GPU core ${f0(m.gpu_temp_max)}°C`)}
      ${stat("Stalls", f0(m.stalls), "", `${f0(m.lost_packets)} lost · worst ${f0(m.worst_stall_ms)} ms`)}
    </div>
    <div class="metric-groups">
      <div class="card mg"><h3>Bottleneck</h3>${bound}
        <div class="kv"><span>GPU busy share</span><b>${f0((gpuShare ?? 0) * 100)}%</b></div><div class="bottleneck" title="GPU busy as a share of frame time"><i style="width:${(gpuShare ?? 0) * 100}%;background:${C.accent}"></i></div><div class="kv"><span>CPU busy share</span><b>${f0((cpuShare ?? 0) * 100)}%</b></div><div class="bottleneck" title="CPU busy as a share of frame time"><i style="width:${(cpuShare ?? 0) * 100}%;background:${C.blue}"></i></div>
        ${kv("Frame time", `${f2(ft)} ms`)}${kv("GPU busy", `${f2(m.pm_gpu_busy_ms_avg)} ms`)}${kv("CPU busy", `${f2(m.pm_cpu_busy_ms_avg)} ms`)}</div>
      <div class="card mg"><h3>Thermals & power</h3>${kv("CPU peak / avg", `${f0(m.cpu_temp_max)}° / ${f0(m.cpu_temp_avg)}°`)}${kv("GPU hotspot peak / avg", `${f0(m.gpu_hotspot_max)}° / ${f0(m.gpu_hotspot_avg)}°`)}${kv("GPU power avg", `${f0(m.gpu_power_avg)} W`)}${kv("GPU clock avg / max", `${f0(m.gpu_clock_avg)} / ${f0(m.gpu_clock_max)} MHz`, m.gpu_clock_avg ?? null)}${kv("GPU voltage avg / max", `${f2(m.gpu_voltage_avg)} / ${f2(m.gpu_voltage_max)} V`, m.gpu_voltage_avg ?? null)}${kv("GPU memory clock", `${f0(m.gpu_mem_clock_avg)} MHz`, m.gpu_mem_clock_avg ?? null)}${kv("GPU fan avg / max", `${f0(m.gpu_fan_rpm_avg)} / ${f0(m.gpu_fan_rpm_max)} rpm`, m.gpu_fan_rpm_avg ?? null)}${kv("CPU power avg", `${f0(m.cpu_power_avg)} W`)}${kv("CPU effective clock", `${f0(m.cpu_clock_eff_avg)} MHz`, m.cpu_clock_eff_avg ?? null)}${kv("CPU VID avg / max", `${f2(m.cpu_vid_max_avg)} / ${f2(m.cpu_vid_max_max)} V`, m.cpu_vid_max_avg ?? null)}</div>
      <div class="card mg"><h3>Latency</h3>${kv("Display latency", `${f1(lat)} ms`, lat ?? null)}${kv("Render → present", `${f2(m.pm_render_present_latency_ms_avg)} ms`, m.pm_render_present_latency_ms_avg ?? null)}${kv("GPU latency", `${f2(m.pm_gpu_latency_ms_avg)} ms`, m.pm_gpu_latency_ms_avg ?? null)}${kv("Click → photon", `${f1(m.pm_click_to_photon_latency_ms_avg)} ms`, m.pm_click_to_photon_latency_ms_avg ?? null)}${kv("All input → photon", `${f1(m.pm_all_input_to_photon_latency_ms_avg)} ms`, m.pm_all_input_to_photon_latency_ms_avg ?? null)}${kv("PC latency", `${f1(m.pm_pc_latency_ms_avg)} ms`, m.pm_pc_latency_ms_avg ?? null)}</div>
      <div class="card mg"><h3>Network</h3>${kv("Stalls", f0(m.stalls))}${kv("Loss events / packets", `${f0(m.loss_events)} / ${f0(m.lost_packets)}`)}${kv("Worst gap", `${f0(m.worst_stall_ms)} ms`)}${kv("GPU", esc(m.gpu || "–"))}</div>
    </div>
    <div class="grid">
      <div class="card pad"><h2>Frame rate <span class="muted">drag on a chart to zoom, double-click to reset</span></h2><div class="chart tall" id="c-fps"></div></div>
      <div class="two">
        <div class="card pad"><h2>Frame time breakdown</h2><div class="chart" id="c-ft"></div><div class="legend-note">GPU busy close to frame time = GPU-bound. CPU busy close to frame time = CPU-bound.</div></div>
        <div class="card pad"><h2>Latency</h2><div class="chart" id="c-lat"></div></div>
        <div class="card pad"><h2>Temperatures</h2><div class="chart" id="c-temp"></div></div>
        <div class="card pad"><h2>Power, clock and load</h2><div class="chart" id="c-pow"></div></div>
      </div>
      <div class="card pad"><h2>Network <span class="muted">packets per second from the server, stalls and lost packets</span></h2><div class="chart" id="c-net"></div></div>
      <div class="card pad"><h2>Every PresentMon metric <span class="muted">per-second means over this match</span></h2><div class="tablewrap" id="pmtable"></div></div>
    </div>`;

  const zoom = [{ type: "inside", throttle: 30 }];
  const group = "match";
  const mk = (id, series, y = {}, o = {}) => { const c = chart(id, Object.assign({ xAxis: tAxis(), yAxis: Array.isArray(y) ? y : yAxis(y), dataZoom: zoom, series }, o)); c.group = group; return c; };
  mk("c-fps", [area("FPS", col("fps"), C.accent), line("Displayed FPS", col("fps_displayed"), C.blue, { lineStyle: { width: 1.2, color: C.blue, type: "dashed" } }),
    line("Longest frame (ms)", col("max_frametime_ms"), C.amber, { yAxisIndex: 1, lineStyle: { width: 1, color: C.amber, opacity: 0.8 } })],
    [yAxis({ scale: true, name: "fps", nameTextStyle: { color: C.faint } }), yAxis({ name: "ms", position: "right", splitLine: { show: false }, nameTextStyle: { color: C.faint } })]);
  mk("c-ft", [line("Frame time", col("pm_between_presents_ms"), C.text, { lineStyle: { width: 1.4, color: "#cfd3dc" } }), area("GPU busy", col("pm_gpu_busy_ms"), C.accent), area("CPU busy", col("pm_cpu_busy_ms"), C.blue)], { name: "ms" });
  mk("c-lat", [area("Display latency", col(latKey), C.violet), ...[["Render → present", "pm_render_present_latency_ms", C.blue], ["GPU latency", "pm_gpu_latency_ms", C.accent], ["Click → photon", "pm_click_to_photon_latency_ms", C.amber], ["PC latency", "pm_pc_latency_ms", C.cyan]].filter(([, k]) => has(k)).map(([n, k, c]) => line(n, col(k), c))], { name: "ms", scale: true });
  mk("c-temp", [line("GPU hotspot", col("gpu_hotspot"), C.red), line("GPU core", col("gpu_temp"), C.amber), line("CPU", col("cpu_temp"), C.blue)], { scale: true, axisLabel: { formatter: "{value}°", color: C.faint, fontSize: 11 } });
  mk("c-pow", [line("GPU W", col("gpu_power"), C.accent), line("CPU W", col("cpu_power"), C.blue), line("GPU load %", col("gpu_load"), C.violet, { yAxisIndex: 1, lineStyle: { width: 1, type: "dashed", color: C.violet } }),
    line("GPU clock MHz", col("gpu_clock"), C.faint, { yAxisIndex: 2, lineStyle: { width: 1, color: C.faint } }),
    ...(has("gpu_voltage") ? [line("GPU voltage V", col("gpu_voltage"), C.amber, { yAxisIndex: 3, lineStyle: { width: 1.2, color: C.amber } })] : [])],
    [yAxis({ name: "W" }), yAxis({ position: "right", max: 100, splitLine: { show: false }, axisLabel: { show: false } }), yAxis({ position: "right", show: false, scale: true }), yAxis({ position: "right", show: false, scale: true })]);
  mk("c-net", [line("Packets/s in", col("rx_pps"), C.cyan),
    { name: "Stall", type: "bar", yAxisIndex: 1, barMaxWidth: 3, itemStyle: { color: C.amber }, data: col("stall").map(([x, v]) => [x, v ? 1 : null]) },
    { name: "Lost packets", type: "bar", yAxisIndex: 1, barMaxWidth: 3, itemStyle: { color: C.red }, data: col("lost_packets").map(([x, v]) => [x, v || null]) }],
    [yAxis({ name: "pkt/s" }), yAxis({ position: "right", splitLine: { show: false }, minInterval: 1 })]);
  echarts.connect(group);

  // All PresentMon columns, straight from the data (whatever this PresentMon version reports).
  const keys = Object.keys(s).filter((k) => k.startsWith("pm_") && !k.endsWith("_max") && has(k)).sort();
  const stats = keys.map((k) => { const v = s[k].filter(isNum); const mx = (s[k + "_max"] || []).filter(isNum);
    return { k, mean: v.reduce((a, b) => a + b, 0) / v.length, min: Math.min(...v), max: mx.length ? Math.max(...mx) : Math.max(...v) }; });
  const text = Object.keys(s).filter((k) => k.startsWith("pm_") && (s[k] || []).some((v) => typeof v === "string"));
  const nice = (k) => k.replace(/^pm_/, "").replace(/_ms$/, "").replace(/_/g, " ").replace(/\b(gpu|cpu|pc)\b/g, (x) => x.toUpperCase());
  document.getElementById("pmtable").innerHTML = keys.length ? `<table><thead><tr><th class="l">Metric</th><th>Mean</th><th>Best second</th><th>Worst</th><th class="l">Unit</th></tr></thead><tbody>
    ${stats.map((x) => `<tr><td class="l">${esc(nice(x.k))}</td><td>${f2(x.mean)}</td><td>${f2(x.min)}</td><td>${f2(x.max)}</td><td class="l muted">${/_ms$|latency/.test(x.k) ? "ms" : ""}</td></tr>`).join("")}
    ${text.map((k) => { const c = {}; s[k].forEach((v) => v && (c[v] = (c[v] || 0) + 1)); const top = Object.entries(c).sort((a, b) => b[1] - a[1])[0];
      return `<tr><td class="l">${esc(nice(k))}</td><td colspan="3" class="l">${esc(top?.[0] ?? "–")}</td><td class="l muted">most common</td></tr>`; }).join("")}
    </tbody></table>` : `<div class="empty">No PresentMon data for this match (PresentMon.exe not installed yet, or the game showed no frames).</div>`;
}

async function viewMatches() {
  const d = await api(`/api/matches?${qs()}`);
  const games = [...new Set(d.matches.map((m) => m.game))];
  $app.innerHTML = `<div class="head"><div><h1>Matches</h1><div class="sub">${d.matches.length} matches · click a column to sort, a row to open it</div></div>${filters({ games: state.game ? [state.game, ...games] : games })}</div>${d.matches.length ? matchTable(d.matches) : `<div class="card empty">No matches in this range.</div>`}`;
  bindFilters();
}

async function viewGames() {
  const d = await api(`/api/games?days=${state.days}`);
  $app.innerHTML = `<div class="head"><div><h1>Games</h1><div class="sub">Each game over the selected range</div></div>${filters({ game: false })}</div>
    <div class="grid">${d.games.length ? d.games.map((g, i) => `
      <div class="card pad">
        <h2><span style="display:flex;gap:10px;align-items:center">${gameChip(g.game)} <span class="muted">${g.count} matches · ${dur(g.minutes)} · last played ${day(g.last)}</span></span>
          <a class="chip" href="#/drivers" onclick="state.tab=${esc(JSON.stringify(g.game))}">Compare drivers →</a></h2>
        <div class="stats" style="margin-bottom:6px">
          ${stat("Average FPS", f0(g.fps_avg), "", `Displayed ${f0(g.fps_displayed_avg)}`, true)}${stat("1% low", f0(g.fps_1pct_low), "", `0.1% ${f0(g.fps_01pct_low)}`)}
          ${stat("Latency", f1(g.display_latency_ms), "ms", c2p(g.click_to_photon_ms))}${stat("GPU busy", f2(g.gpu_busy_ms), "ms", `CPU ${f2(g.cpu_busy_ms)} ms`)}
          ${stat("Peak hotspot", f0(g.gpu_hotspot_max), "°C")}${stat("Network", f1(g.stalls_per_hour), "stalls/h", `${f1(g.lost_per_hour)} lost/h`)}
        </div>
        <div class="chart short" id="gt${i}"></div>
      </div>`).join("") : `<div class="card empty">No matches in this range.</div>`}</div>`;
  bindFilters();
  d.games.forEach((g, i) => chart(`gt${i}`, { grid: { left: 40, right: 10, top: 26, bottom: 22 }, xAxis: tAxis(), yAxis: yAxis({ scale: true }),
    series: [line("Avg FPS", g.trend.map((r) => [r[0] * 1000, r[1]]), gameColor(g.game), { showSymbol: true, symbolSize: 5 }),
      line("1% low", g.trend.map((r) => [r[0] * 1000, r[2]]), gameColor(g.game) + "88", { showSymbol: true, symbolSize: 4, lineStyle: { width: 1, type: "dashed", color: gameColor(g.game) } })] }));
}

async function viewDrivers() {
  const d = await api(`/api/drivers?days=${state.days}`);
  const games = d.games;
  if (!state.tab || !games.includes(state.tab)) state.tab = games[0] || "";
  const rows = d.drivers.filter((r) => r.game === state.tab).sort((a, b) => a.first - b.first);
  $app.innerHTML = `<div class="head"><div><h1>Drivers</h1><div class="sub">Did a driver update help or hurt? Changes are against the previous driver.</div></div>${filters({ game: false })}</div>
    <div class="tabs">${games.map((g) => `<button class="${g === state.tab ? "on" : ""}" data-g="${esc(g)}">${esc(g)}</button>`).join("")}</div>
    ${rows.length ? `<div class="card pad" style="margin-bottom:14px"><h2>${esc(state.tab)} by driver</h2><div class="chart tall" id="dc"></div></div>
    <div class="card tablewrap"><table><thead><tr><th class="l">Driver</th><th>Matches</th><th>Played</th><th>Avg FPS</th><th>1% low</th><th>0.1% low</th><th>Latency</th><th>GPU busy</th><th>Dropped</th><th>Peak hotspot</th><th>GPU W</th><th class="l">In use</th></tr></thead><tbody>
      ${rows.map((r, i) => { const p = rows[i - 1] || {}; return `<tr><td class="l">${chip(r.gpu_driver, "drv")}</td><td>${r.count}</td><td>${dur(r.minutes)}</td>
        <td>${f0(r.fps_avg)}${pctDelta(r.fps_avg, p.fps_avg)}</td><td>${f0(r.fps_1pct_low)}${pctDelta(r.fps_1pct_low, p.fps_1pct_low)}</td><td>${f0(r.fps_01pct_low)}${pctDelta(r.fps_01pct_low, p.fps_01pct_low)}</td>
        <td>${f1(r.display_latency_ms)} ms${pctDelta(r.display_latency_ms, p.display_latency_ms, false)}</td><td>${f2(r.gpu_busy_ms)} ms</td><td>${f2(r.dropped_pct)}%</td>
        <td>${f0(r.gpu_hotspot_max)}°</td><td>${f0(r.gpu_power_avg)}</td><td class="l muted">${day(r.first)} – ${day(r.last)}</td></tr>`; }).join("")}
    </tbody></table></div>` : `<div class="card empty">No matches with a known driver in this range.</div>`}`;
  bindFilters();
  document.querySelectorAll(".tabs button").forEach((b) => b.onclick = () => { state.tab = b.dataset.g; route(); });
  if (!rows.length) return;
  chart("dc", {
    xAxis: { type: "category", data: rows.map((r) => r.gpu_driver), axisLabel: { color: C.muted }, axisLine: { lineStyle: { color: C.line } } },
    yAxis: [yAxis({ name: "fps" }), yAxis({ name: "ms", position: "right", splitLine: { show: false } })],
    series: [{ name: "Avg FPS", type: "bar", barMaxWidth: 46, itemStyle: { color: C.accent, borderRadius: [6, 6, 0, 0] }, data: rows.map((r) => r.fps_avg) },
      { name: "1% low", type: "bar", barMaxWidth: 46, itemStyle: { color: C.blue, borderRadius: [6, 6, 0, 0] }, data: rows.map((r) => r.fps_1pct_low) },
      { name: "0.1% low", type: "bar", barMaxWidth: 46, itemStyle: { color: C.violet, borderRadius: [6, 6, 0, 0] }, data: rows.map((r) => r.fps_01pct_low) },
      line("Display latency (ms)", rows.map((r) => r.display_latency_ms), C.amber, { yAxisIndex: 1, showSymbol: true, symbolSize: 7, smooth: false })],
  });
}

async function viewProfiles() {
  const d = await api(`/api/profiles?days=${state.days}`);
  const games = d.games;
  if (!state.tab || !games.includes(state.tab)) state.tab = games[0] || "";
  const rows = d.profiles.filter((r) => r.game === state.tab).sort((a, b) => a.first - b.first);
  const base = rows.find((r) => /^stock$/i.test(r.profile)) || rows[0];
  const dl = (a, b, hi = true) => (base && a !== b ? pctDelta(a, b, hi) : "");
  $app.innerHTML = `<div class="head"><div><h1>Tuning profiles</h1><div class="sub">Set <span class="mono">profile=</span> in PlayScope’s push settings (tray → Live push settings) before a match, e.g. <span class="mono">stock</span> or <span class="mono">uv-1050mV</span>. Changes are against ${base ? chip(base.profile, "prof") : "the first profile"}.</div></div>${filters({ game: false })}</div>
    <div class="tabs">${games.map((g) => `<button class="${g === state.tab ? "on" : ""}" data-g="${esc(g)}">${esc(g)}</button>`).join("")}</div>
    ${rows.length ? `<div class="card pad" style="margin-bottom:14px"><h2>${esc(state.tab)} by profile <span class="muted">for a fair test, play the same mode a few times on each</span></h2><div class="chart tall" id="pc"></div></div>
    <div class="card tablewrap"><table><thead><tr><th class="l">Profile</th><th>Matches</th><th>Played</th><th>Avg FPS</th><th>1% low</th><th>0.1% low</th><th>GPU clock</th><th>GPU V</th><th>GPU W</th><th>Hotspot avg / max</th><th>GPU fan</th><th>CPU W</th><th>CPU clock</th><th>CPU max</th><th>Latency</th></tr></thead><tbody>
      ${rows.map((r) => `<tr><td class="l">${r.profile === "unlabelled" ? `<span class="muted">unlabelled</span>` : chip(r.profile, "prof")}</td><td>${r.count}</td><td>${dur(r.minutes)}</td>
        <td>${f0(r.fps_avg)}${dl(r.fps_avg, base.fps_avg)}</td><td>${f0(r.fps_1pct_low)}${dl(r.fps_1pct_low, base.fps_1pct_low)}</td><td>${f0(r.fps_01pct_low)}${dl(r.fps_01pct_low, base.fps_01pct_low)}</td>
        <td>${f0(r.gpu_clock_avg)}${dl(r.gpu_clock_avg, base.gpu_clock_avg)}</td><td>${isNum(r.gpu_voltage_avg) ? r.gpu_voltage_avg.toFixed(3) : "–"}${dl(r.gpu_voltage_avg, base.gpu_voltage_avg, false)}</td>
        <td>${f0(r.gpu_power_avg)}${dl(r.gpu_power_avg, base.gpu_power_avg, false)}</td><td>${f0(r.gpu_hotspot_avg)}° / ${f0(r.gpu_hotspot_max)}°${dl(r.gpu_hotspot_avg, base.gpu_hotspot_avg, false)}</td>
        <td>${f0(r.gpu_fan_rpm_avg)}${dl(r.gpu_fan_rpm_avg, base.gpu_fan_rpm_avg, false)}</td><td>${f0(r.cpu_power_avg)}${dl(r.cpu_power_avg, base.cpu_power_avg, false)}</td>
        <td>${f0(r.cpu_clock_eff_avg)}</td><td>${f0(r.cpu_temp_max)}°</td><td>${f1(r.display_latency_ms)} ms${dl(r.display_latency_ms, base.display_latency_ms, false)}</td></tr>`).join("")}
    </tbody></table></div>` : `<div class="card empty">No matches in this range.</div>`}`;
  bindFilters();
  document.querySelectorAll(".tabs button").forEach((b) => b.onclick = () => { state.tab = b.dataset.g; route(); });
  if (!rows.length) return;
  chart("pc", {
    xAxis: { type: "category", data: rows.map((r) => r.profile), axisLabel: { color: C.muted }, axisLine: { lineStyle: { color: C.line } } },
    yAxis: [yAxis({ name: "fps" }), yAxis({ name: "W / °C", position: "right", splitLine: { show: false }, scale: true })],
    series: [{ name: "Avg FPS", type: "bar", barMaxWidth: 46, itemStyle: { color: C.accent, borderRadius: [6, 6, 0, 0] }, data: rows.map((r) => r.fps_avg) },
      { name: "1% low", type: "bar", barMaxWidth: 46, itemStyle: { color: C.blue, borderRadius: [6, 6, 0, 0] }, data: rows.map((r) => r.fps_1pct_low) },
      line("GPU power (W)", rows.map((r) => r.gpu_power_avg), C.amber, { yAxisIndex: 1, showSymbol: true, symbolSize: 7, smooth: false }),
      line("Hotspot avg (°C)", rows.map((r) => r.gpu_hotspot_avg), C.red, { yAxisIndex: 1, showSymbol: true, symbolSize: 7, smooth: false })],
  });
}

// ---------- router ----------
async function route() {
  disposeCharts();
  const [, page, id] = (location.hash || "#/").split("/");
  const r = page || "overview";
  document.querySelectorAll("#nav a").forEach((a) => a.classList.toggle("on", a.dataset.r === r || (r === "session" && a.dataset.r === "overview") || (r === "match" && a.dataset.r === "matches")));
  $app.innerHTML = `<div class="loading">Loading…</div>`;
  try {
    if (r === "overview") await viewOverview();
    else if (r === "session") await viewSession(id);
    else if (r === "match") await viewMatch(id);
    else if (r === "matches") await viewMatches();
    else if (r === "games") await viewGames();
    else if (r === "drivers") await viewDrivers();
    else if (r === "profiles") await viewProfiles();
    else location.hash = "#/";
  } catch (e) {
    $app.innerHTML = `<div class="error">Couldn't load this page: ${esc(e.message)}</div>`;
  }
  window.scrollTo(0, 0);
}
window.addEventListener("hashchange", route);
route();
pollLive();
liveTimer = setInterval(pollLive, 2000);
