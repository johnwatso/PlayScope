// PlayScope UI. Plain JS + ECharts; data from server.py's /api/*.
"use strict";

const C = { accent: "#62e4cf", blue: "#8799ff", violet: "#b19cff", amber: "#f5b14c", red: "#f0605d", cyan: "#38c6d9",
  muted: "#98a7bb", faint: "#8495ac", line: "#253047", text: "#edf3fc", panel: "#111925" };
const GAME_COLORS = [C.accent, C.blue, C.violet, C.amber, C.cyan];
const $app = document.getElementById("app");
const state = { days: localGet("days", "30"), game: "", tab: "", charts: [], baseline: {}, networkSort: localGet("networkSort", "worst"), networkMinimum: localGet("networkMinimum", "3"), networkStalls: localGet("networkStalls", "120"), networkLoss: localGet("networkLoss", "60"), gameAxis: localGet("gameAxis", "matches"), editingKey: "", tagNotice: "", compare: { region: "", profile: "", gpu_driver: "" } };

// ---------- helpers ----------
function localGet(k, d) { try { return localStorage.getItem(k) ?? d; } catch { return d; } }
function localSet(k, v) { try { localStorage.setItem(k, v); } catch {} }
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
const isNum = (v) => typeof v === "number" && isFinite(v);
const f0 = (v) => (isNum(v) ? Math.round(v).toLocaleString() : "–");
const f1 = (v) => (isNum(v) ? v.toFixed(1) : "–");
const f2 = (v) => (isNum(v) ? v.toFixed(2) : "–");
const dur = (min) => { if (!isNum(min)) return "–"; const total = Math.round(min), h = Math.floor(total / 60), m = total % 60; return h ? `${h}h ${m}m` : `${m}m`; };
const dt = (t, o) => new Date(t * 1000).toLocaleString(undefined, o);
const day = (t) => dt(t, { weekday: "short", day: "numeric", month: "short" });
const clock = (t) => dt(t, { hour: "2-digit", minute: "2-digit" });
const gameColor = (() => { const m = {}; let i = 0; return (g) => (m[g] ??= GAME_COLORS[i++ % GAME_COLORS.length]); })();

async function api(path, options) {
  const r = await fetch(path, options);
  const j = await r.json().catch(() => ({ error: `HTTP ${r.status}` }));
  if (!r.ok || j.error) throw new Error(j.error || `HTTP ${r.status}`);
  return j;
}

const ICONS = {
  overview: '<rect x="3" y="3" width="7" height="7" rx="2"/><rect x="14" y="3" width="7" height="7" rx="2"/><rect x="3" y="14" width="7" height="7" rx="2"/><rect x="14" y="14" width="7" height="7" rx="2"/>',
  matches: '<path d="M8 3h12v18H4V7zM8 3v4H4M8 11h8M8 15h8"/>',
  games: '<path d="M7 7h10a4 4 0 0 1 4 4l1 6a2 2 0 0 1-3 2l-4-3H9l-4 3a2 2 0 0 1-3-2l1-6a4 4 0 0 1 4-4zM5 11h6M8 8v6M16 11h.01M19 13h.01"/>',
  drivers: '<path d="M9 3v4M15 3v4M9 17v4M15 17v4M3 9h4M3 15h4M17 9h4M17 15h4"/><rect x="7" y="7" width="10" height="10" rx="2"/>',
  profiles: '<path d="M4 7h16M4 17h16"/><circle cx="9" cy="7" r="3"/><circle cx="15" cy="17" r="3"/>',
  pulse: '<path d="M2 12h4l3-8 6 16 3-8h4"/>',
  clock: '<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>',
  thermal: '<path d="M9 14V5a3 3 0 0 1 6 0v9a5 5 0 1 1-6 0M12 9v9"/>',
  network: '<path d="M3 8a14 14 0 0 1 18 0M6 12a9 9 0 0 1 12 0M9 16a4 4 0 0 1 6 0M12 20h.01"/>',
  arrow: '<path d="M5 12h14M13 6l6 6-6 6"/>'
};
const icon = (name) => `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${ICONS[name] || ICONS.pulse}</svg>`;
function stat(k, v, unit = "", d = "", accent = false) {
  const glyph = /latency/i.test(k) ? "clock" : /hotspot/i.test(k) ? "thermal" : /network|stalls/i.test(k) ? "network" : /GPU|power/i.test(k) ? "drivers" : "pulse";
  return `<div class="stat${accent ? " accent" : ""}" data-tone="${glyph}"><div class="stat-top"><div class="k">${esc(k)}</div><span class="stat-icon">${icon(glyph)}</span></div><div class="v">${v}${unit ? `<small>${unit}</small>` : ""}</div>${d ? `<div class="d">${d}</div>` : ""}</div>`;
}
function overviewHero(sessions) {
  const latest = sessions[0];
  if (!latest) return `<section class="hero"><div><span class="eyebrow">NO SESSIONS</span><h2>No sessions recorded.</h2><p>Play a match with PlayScope running to see your performance here.</p></div></section>`;
  return `<section class="hero"><div class="hero-copy"><span class="eyebrow"><i></i> LATEST SESSION · ${day(latest.start)}</span><h2>${latest.games.map(esc).join(" + ")}</h2>
    <p>${clock(latest.start)} – ${clock(latest.end)} <span class="hero-separator">/</span> ${dur(latest.minutes)} played</p>
    <a class="primary-link" href="#/session/${latest.id}">View session ${icon("arrow")}</a></div>
    <div class="hero-performance"><div class="hero-score"><div><span class="eyebrow">SESSION AVERAGE</span><strong>${f0(latest.fps_avg)}<small>FPS</small></strong></div><span class="hero-chip">${latest.count} matches · ${dur(latest.minutes)}</span></div>
    <div class="hero-chart" id="hero-trend" role="img" aria-label="Average FPS and 1% low for each match in the latest session"></div>
    <div class="hero-bottom"><span><i></i>Average FPS</span><span><i></i>1% low <b>${f0(latest.fps_1pct_low)}</b></span><span>Per match</span></div></div></section>`;
}
function renderHero(latest) {
  if (!latest) return;
  const ms = latest.matches;
  chart("hero-trend", { grid: { left: 8, right: 8, top: 12, bottom: 10 }, legend: { show: false },
    xAxis: { type: "category", data: ms.map(m => clock(m.start)), show: false, boundaryGap: false },
    yAxis: yAxis({ show: false, scale: true }),
    series: [area("Average FPS", ms.map(m => m.fps_avg), C.accent, { smooth: false, showSymbol: true, symbolSize: 6, lineStyle: { width: 2.5, color: C.accent } }),
      line("1% low", ms.map(m => m.fps_1pct_low), C.blue, { smooth: false, lineStyle: { color: C.blue, width: 1.5, type: "dashed" } })]
  });
}
const profChip = (v) => (v && v !== "unlabelled" ? chip(v, "prof") : "");
function chip(text, cls = "") { return `<span class="chip ${cls}">${esc(text)}</span>`; }
function gameChip(g) { return `<span class="chip g"><i style="width:7px;height:7px;border-radius:50%;background:${gameColor(g)}"></i>${esc(g)}</span>`; }
const c2p = (v) => (isNum(v) ? `Mouse click→display ${f1(v)} ms` : "Mouse click latency unavailable");
function metricHelp(s = {}) {
  return `<details class="card metric-help"><summary>How to read these metrics</summary>
    <p>Display latency and click→photon measure different parts of the pipeline. They are reported by PresentMon and should not be compared as equivalent measurements.</p>
    <dl><dt>Display latency</dt><dd>PresentMon display latency, falling back to its until-displayed reading when needed.</dd>
    <dt>Mouse click→display</dt><dd>PresentMon tracks mouse clicks; its all-input metric tracks keyboard and mouse. Controller input-to-photon measurement is not supported. These software estimates exclude parts of device and display latency. A missing reading does not establish whether input occurred.</dd>
    <dt>FPS and lows</dt><dd>Summary values are match-duration-weighted averages of per-match metrics, including the 1% and 0.1% lows; they are not percentiles of all frames combined.</dd>
    <dt>Network</dt><dd>Recorded stalls and lost packets, normalized per hour in summaries. These are observations, not a diagnosis of their cause.</dd></dl>
    ${s.count != null ? `<p>Latency coverage: display readings in ${s.display_latency_count ?? "–"} of ${s.count} matches; mouse-click latency in ${s.click_to_photon_count ?? "–"}. Coverage counts matches, not individual input events.</p>` : ""}</details>`;
}
function observations(ms) {
  if (!ms.length) return "";
  const byNetwork = ms.filter(m => isNum(m.lost_packets) || isNum(m.stalls))
    .sort((a, b) => (b.lost_packets || 0) - (a.lost_packets || 0) || (b.stalls || 0) - (a.stalls || 0));
  const m = byNetwork[0];
  if (!m || !((m.lost_packets || 0) + (m.stalls || 0))) return "";
  return `<aside class="card insight"><h2>Highest recorded packet loss</h2><p><a href="#/match/${m.id}">${esc(m.game)} · ${day(m.start)} ${clock(m.start)} →</a></p>
    <p>${f0(m.lost_packets)} lost packets · ${f0(m.stalls)} stalls in ${dur(m.minutes)}. This match has the most recorded packet loss in this view. Open its network timeline to investigate.</p></aside>`;
}
function sessionComparison(sessions) {
  const latest = sessions[0];
  if (!latest) return "";
  const signature = s => JSON.stringify([s.games, s.drivers, s.profiles]);
  const previous = sessions.slice(1).find(s => signature(s) === signature(latest));
  if (!previous || !isNum(latest.fps_avg) || !isNum(previous.fps_avg)) return "";
  return `<aside class="card insight"><h2>Latest session compared with ${day(previous.start)}</h2><p>Average FPS ${f0(latest.fps_avg)} ${pctDelta(latest.fps_avg, previous.fps_avg)} · 1% low ${f0(latest.fps_1pct_low)} ${pctDelta(latest.fps_1pct_low, previous.fps_1pct_low)}</p><p>Same recorded games, drivers and profiles. Mode, map and settings may differ; this is an observed change, not a controlled benchmark. <a href="#/session/${previous.id}">Open previous session →</a></p></aside>`;
}
function trendPoints(trend, index, gap = 45 * 60) {
  const points = [];
  [...trend].sort((a,b) => a[0] - b[0]).forEach((r, i, rows) => {
    const prev = rows[i - 1];
    if (prev && r[0] - (prev[3] ?? prev[0]) > gap) points.push([(prev[3] ?? prev[0]) * 1000 + 1, null]);
    points.push([r[0] * 1000, r[index]]);
  });
  return points;
}
function pctDelta(a, b, higherIsBetter = true) {
  if (!isNum(a) || !isNum(b) || b === 0) return "";
  const p = ((a - b) / b) * 100; if (Math.abs(p) < 0.05) return "";
  const good = higherIsBetter ? p > 0 : p < 0;
  return `<span class="delta ${good ? "up" : "down"}">${p > 0 ? "+" : ""}${p.toFixed(1)}%</span>`;
}

function filters({ game = true, games = [] } = {}) {
  const ranges = [["1", "24h"], ["7", "7d"], ["30", "30d"], ["90", "90d"], ["all", "All"]];
  return `<div class="filters">
    ${game && (games.length > 1 || state.game) ? `<select id="f-game" aria-label="Game"><option value="">All games</option>${[...new Set(games)].map((g) => `<option ${g === state.game ? "selected" : ""}>${esc(g)}</option>`).join("")}</select>` : ""}
    <div class="seg" id="f-days">${ranges.map(([v, l]) => `<button aria-pressed="${state.days === v}" data-v="${v}" class="${state.days === v ? "on" : ""}">${l}</button>`).join("")}</div>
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
    backgroundColor: "transparent", animation: !window.matchMedia("(prefers-reduced-motion: reduce)").matches, animationDuration: 400,
    textStyle: { fontFamily: "Inter, system-ui, sans-serif", color: C.muted },
    grid: { left: 46, right: 16, top: 30, bottom: 26, containLabel: false },
    tooltip: { trigger: "axis", backgroundColor: "#1a1e28", borderColor: C.line, textStyle: { color: C.text, fontSize: 12 },
      axisPointer: { type: "line", lineStyle: { color: "#3a4256" } }, valueFormatter: (v) => (isNum(v) ? (Math.abs(v) >= 100 ? v.toFixed(0) : v.toFixed(2)) : "–") },
    legend: { type: "scroll", top: 0, left: 0, right: 0, icon: "roundRect", itemWidth: 10, itemHeight: 4, textStyle: { color: C.muted, fontSize: 12 } },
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
    <div class="head"><div><span class="eyebrow page-eyebrow">PERFORMANCE SUMMARY</span><h1>Performance overview<span class="title-dot">.</span></h1><div class="sub">${s.count} matches · ${dur(s.minutes)} played across the selected range</div></div>${filters({ games: d.games })}</div>
    <div class="card live" id="live" hidden><div><div class="muted" style="font-weight:600;font-size:12px;letter-spacing:.06em">● LIVE</div><div class="big"></div></div>
      <div><div class="chart short" id="livechart" style="height:110px"></div><div class="row"></div></div></div>
    ${overviewHero(d.sessions)}
    <div class="stats">
      ${stat("Average FPS", f0(s.fps_avg), "", `Displayed ${f0(s.fps_displayed_avg)}`, true)}
      ${stat("1% low", f0(s.fps_1pct_low), "", `0.1% low ${f0(s.fps_01pct_low)}`)}
      ${stat("Display latency", f1(s.display_latency_ms), "ms", c2p(s.click_to_photon_ms))}
      ${stat("GPU busy", f2(s.gpu_busy_ms), "ms", `CPU busy ${f2(s.cpu_busy_ms)} ms`)}
      ${stat("Peak hotspot", f0(s.gpu_hotspot_max), "°C", `CPU peak ${f0(s.cpu_temp_max)}°C`)}
      ${stat("Network", f1(s.stalls_per_hour), "stalls/h", `${f1(s.lost_per_hour)} lost pkts/h`)}
    </div>
    <div class="insights-grid">${sessionComparison(d.sessions)}${observations(d.sessions.flatMap(s => s.matches))}</div>${metricHelp(s)}
    <div class="section-title"><h2>Play sessions</h2><span class="muted">Grouped by ${d.session_gap_min}+ minute breaks</span></div>
    <div class="sessions">${d.sessions.length ? d.sessions.map(sessionCard).join("") : `<div class="card empty">No matches in this range yet. Play a match with PlayScope running.</div>`}</div>`;
  bindFilters();
  renderHero(d.sessions[0]);
  renderLive();
}

function sessionCard(s) {
  const max = Math.max(...s.matches.map((m) => m.fps_avg || 0), 1);
  return `<a class="card session" href="#/session/${s.id}">
    <div class="when"><span class="session-label">PLAY SESSION</span><b>${day(s.start)}</b><span>${clock(s.start)} – ${clock(s.end)} · ${dur(s.minutes)}</span></div>
    <div><div class="tags">${s.games.map(gameChip).join("")}${s.drivers.map((v) => chip(`Driver ${v}`, "drv")).join("")}${(s.profiles || []).map(profChip).join("")}${chip(`${s.count} matches`)}</div>
      <div class="bars" title="Average FPS per match">${s.matches.map((m) => `<i style="height:${Math.max(8, ((m.fps_avg || 0) / max) * 100)}%;background:${gameColor(m.game)}" title="${esc(m.game)} · ${f0(m.fps_avg)} fps"></i>`).join("")}</div></div>
    <div class="nums"><div><b>${f0(s.fps_avg)}</b><span>avg fps</span></div><div><b>${f0(s.fps_1pct_low)}</b><span>1% low</span></div>
      <div><b>${f1(s.display_latency_ms)}</b><span>ms latency</span></div><div><b>${f0(s.gpu_hotspot_max)}°</b><span>hotspot</span></div></div>
  </a>`;
}

function matchTable(ms, id = "mt") {
  const cols = [
    ["start", "Start", (m) => `${day(m.start)} ${clock(m.start)}`, "l"], ["game", "Game", (m) => gameChip(m.game), "l"],
    ["region", "Region", (m) => `<span title="${esc(m.region_provider ? `${m.region_provider} · ${m.region_code}` : m.region_source || "No provider mapping")}">${esc(m.region || "Unknown region")}</span>`, "l"], ["minutes", "Length", (m) => dur(m.minutes)],
    ["fps_avg", "Avg FPS", (m) => f0(m.fps_avg)], ["fps_1pct_low", "1% low", (m) => f0(m.fps_1pct_low)],
    ["pm_display_latency_avg", "Latency", (m) => `${f1(m.pm_display_latency_avg ?? m.pm_until_displayed_ms_avg)} ms`],
    ["dropped_pct", "Dropped", (m) => `${f1(m.dropped_pct)}%`], ["gpu_hotspot_max", "Hotspot", (m) => `${f0(m.gpu_hotspot_max)}°`],
    ["stalls", "Stalls", (m) => f0(m.stalls)], ["lost_packets", "Lost", (m) => (m.lost_packets ? `<span class="down">${m.lost_packets}</span>` : "0")],
    ["profile", "Profile", (m) => profChip(m.profile) || `<span class="muted">–</span>`, "l"],
    ["gpu_driver", "Driver", (m) => chip(m.gpu_driver, "drv"), "l"],
  ];
  const html = (rows, key, asc) => `<table><thead><tr>${cols.map(([k, t, , cls]) => `<th scope="col" aria-sort="${k === key ? (asc ? "ascending" : "descending") : "none"}" class="${cls || ""}"><button class="sort" data-k="${k}">${t}${k === key ? (asc ? " ↑" : " ↓") : ""}</button></th>`).join("")}</tr></thead>
    <tbody>${rows.map((m) => `<tr class="click" data-id="${m.id}">${cols.map(([, , fn, cls], i) => `<td class="${cls || ""}">${i === 0 ? `<a href="#/match/${m.id}">${fn(m)}</a>` : fn(m)}</td>`).join("")}</tr>`).join("")}</tbody></table>`;
  setTimeout(() => {
    const wrap = document.getElementById(id); if (!wrap) return;
    let key = "start", asc = false;
    const draw = () => {
      const rows = [...ms].sort((a, b) => { const value = m => key === "pm_display_latency_avg" ? (m.pm_display_latency_avg ?? m.pm_until_displayed_ms_avg) : m[key]; const x = value(a), y = value(b); if (x == null) return y == null ? 0 : 1; if (y == null) return -1; const r = isNum(x) && isNum(y) ? x - y : String(x ?? "").localeCompare(String(y ?? "")); return asc ? r : -r; });
      wrap.innerHTML = `<div class="mobile-matches"><label>Sort matches <select class="mobile-sort">${cols.map(([k,t]) => `<option value="${k}" ${k === key ? "selected" : ""}>${t}</option>`).join("")}</select></label><button class="order" aria-label="${asc ? "Sort descending" : "Sort ascending"}">${asc ? "Ascending ↑" : "Descending ↓"}</button>
        ${rows.map(m => `<a class="card match-card" href="#/match/${m.id}"><div><b>${esc(m.game)}</b><span>${day(m.start)} ${clock(m.start)} · ${dur(m.minutes)}</span></div><div class="match-numbers"><span><b>${f0(m.fps_avg)}</b>Avg FPS</span><span><b>${f0(m.fps_1pct_low)}</b>1% low</span><span><b>${f0(m.lost_packets)}</b>Lost packets</span></div><div class="muted">${esc(m.region || "Unknown region")} · ${esc(m.profile || "Unlabelled")} · Driver ${esc(m.gpu_driver || "unknown")}</div></a>`).join("")}</div><div class="desktop-matches">${html(rows, key, asc)}</div>`;
      wrap.querySelector(".mobile-sort").onchange = e => { key = e.target.value; draw(); wrap.querySelector(".mobile-sort").focus(); };
      wrap.querySelector(".order").onclick = () => { asc = !asc; draw(); wrap.querySelector(".order").focus(); };
      wrap.querySelectorAll("button.sort").forEach((th) => th.onclick = () => { if (key === th.dataset.k) asc = !asc; else { key = th.dataset.k; asc = false; } draw(); wrap.querySelector(`button[data-k="${key}"]`)?.focus(); });
      wrap.querySelectorAll("tr.click").forEach((tr) => tr.onclick = e => { if (!e.target.closest("a")) location.hash = `#/match/${tr.dataset.id}`; });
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
    <div id="tag-editor"></div>${metricHelp(s)}${observations(s.matches)}
    <div class="card pad"><h2>Matches in this session <span class="muted">avg FPS and 1% low</span></h2><div class="chart" id="sc"></div></div>
    <div class="section-title"><h2>Matches</h2></div>${matchTable(s.matches)}`;
  mountTagEditor("matches", s.matches.map(m => m.id), s.profiles?.length === 1 ? s.profiles[0] : "");
  const ms = s.matches;
  chart("sc", {
    xAxis: { type: "category", data: ms.map((m) => `${clock(m.start)}\n${m.game}`), axisLabel: { color: C.faint, fontSize: 11 }, axisLine: { lineStyle: { color: C.line } } },
    yAxis: yAxis(),
    series: [{ name: "Avg FPS", type: "bar", barMaxWidth: 34, data: ms.map((m) => ({ value: m.fps_avg, itemStyle: { color: gameColor(m.game), borderRadius: [5, 5, 0, 0] } })) },
      { name: "1% low", type: "bar", barMaxWidth: 34, data: ms.map((m) => ({ value: m.fps_1pct_low, itemStyle: { color: gameColor(m.game) + "66", borderRadius: [5, 5, 0, 0] } })) }],
  }).on("click", (p) => (location.hash = `#/match/${ms[p.dataIndex].id}`));
}

function diagnosticsPanel(m) {
  const fields = [["CPU", m.cpu], ["Cores / threads", m.cpu_cores && m.cpu_threads ? `${m.cpu_cores} / ${m.cpu_threads}` : null],
    ["Memory", m.ram_gb ? `${m.ram_gb} GB usable` : null], ["Windows", m.windows], ["Power plan", m.power_plan],
    ["Installed tuning tools", m.tools_installed], ["Tools running at match start", m.tools_running], ["Sensor status", m.sensors_status],
    ["Collector version", m.collector_version], ["Sensor poll avg / max", isNum(m.sensor_poll_ms_avg) ? `${f2(m.sensor_poll_ms_avg)} / ${f2(m.sensor_poll_ms_max)} ms` : null]];
  const present = fields.filter(([,v]) => v != null && v !== "");
  const fans = Array.from({length:8}, (_,i) => i + 1).filter(i => m[`fan_${i}_name`] || isNum(m[`fan_${i}_rpm_avg`]));
  return `<details class="card pad diagnostics" ${present.length ? "open" : ""}><summary>PC diagnostics <span class="muted">${present.length ? "Recorded with this match" : "Available with the updated Windows collector"}</span></summary>
    ${present.length ? `<dl>${present.map(([k,v]) => `<div><dt>${esc(k)}</dt><dd>${esc(v)}</dd></div>`).join("")}</dl>` : `<p class="muted">This match predates diagnostic inventory. Install the updated PlayScope collector and play a new match to record CPU, memory, Windows build, tuning tools and fan readings.</p>`}
    ${fans.length ? `<h3>Fan readings · average / peak</h3><dl>${fans.map(i => `<div><dt>${esc(m[`fan_${i}_name`] || `Fan ${i}`)}</dt><dd>${f0(m[`fan_${i}_rpm_avg`])} / ${f0(m[`fan_${i}_rpm_max`])} rpm</dd></div>`).join("")}</dl>` : ""}
    <p class="legend-note">Detected tools do not establish that OC/UV is active. Voltages and clocks show observed operation; tuning profiles are labelled in Server settings. CPU/GPU/memory sensors poll every 2 seconds, motherboard fans every 10 seconds. Poll timing measures sensor-read elapsed time, not total collector overhead. Fan readings depend on hardware support.</p></details>`;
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
    <a class="crumb" href="#/matches">← Matches</a>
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
    <div id="tag-editor"></div>${metricHelp()}
    ${diagnosticsPanel(m)}
    <div class="metric-groups">
      <div class="card mg"><h3>Bottleneck</h3>${bound}
        <div class="kv"><span>GPU busy share</span><b>${f0((gpuShare ?? 0) * 100)}%</b></div><div class="bottleneck" title="GPU busy as a share of frame time"><i style="width:${(gpuShare ?? 0) * 100}%;background:${C.accent}"></i></div><div class="kv"><span>CPU busy share</span><b>${f0((cpuShare ?? 0) * 100)}%</b></div><div class="bottleneck" title="CPU busy as a share of frame time"><i style="width:${(cpuShare ?? 0) * 100}%;background:${C.blue}"></i></div>
        ${kv("Frame time", `${f2(ft)} ms`)}${kv("GPU busy", `${f2(m.pm_gpu_busy_ms_avg)} ms`)}${kv("CPU busy", `${f2(m.pm_cpu_busy_ms_avg)} ms`)}</div>
      <div class="card mg"><h3>Thermals & power</h3>${kv("CPU peak / avg", `${f0(m.cpu_temp_max)}° / ${f0(m.cpu_temp_avg)}°`)}${kv("GPU hotspot peak / avg", `${f0(m.gpu_hotspot_max)}° / ${f0(m.gpu_hotspot_avg)}°`)}${kv("GPU power avg", `${f0(m.gpu_power_avg)} W`)}${kv("GPU clock avg / max", `${f0(m.gpu_clock_avg)} / ${f0(m.gpu_clock_max)} MHz`, m.gpu_clock_avg ?? null)}${kv("GPU voltage avg / max", `${f2(m.gpu_voltage_avg)} / ${f2(m.gpu_voltage_max)} V`, m.gpu_voltage_avg ?? null)}${kv("GPU memory clock", `${f0(m.gpu_mem_clock_avg)} MHz`, m.gpu_mem_clock_avg ?? null)}${kv("GPU fan avg / max", `${f0(m.gpu_fan_rpm_avg)} / ${f0(m.gpu_fan_rpm_max)} rpm`, m.gpu_fan_rpm_avg ?? null)}${kv("CPU power avg", `${f0(m.cpu_power_avg)} W`)}${kv("CPU effective clock", `${f0(m.cpu_clock_eff_avg)} MHz`, m.cpu_clock_eff_avg ?? null)}${kv("CPU VID avg / max", `${f2(m.cpu_vid_max_avg)} / ${f2(m.cpu_vid_max_max)} V`, m.cpu_vid_max_avg ?? null)}</div>
      <div class="card mg"><h3>Latency</h3>${kv("Display latency", `${f1(lat)} ms`, lat ?? null)}${kv("Render → present", `${f2(m.pm_render_present_latency_ms_avg)} ms`, m.pm_render_present_latency_ms_avg ?? null)}${kv("GPU latency", `${f2(m.pm_gpu_latency_ms_avg)} ms`, m.pm_gpu_latency_ms_avg ?? null)}${kv("Mouse click → display", `${f1(m.pm_click_to_photon_latency_ms_avg)} ms`, m.pm_click_to_photon_latency_ms_avg ?? null)}${kv("Keyboard/mouse → display", `${f1(m.pm_all_input_to_photon_latency_ms_avg)} ms`, m.pm_all_input_to_photon_latency_ms_avg ?? null)}${kv("PC latency", `${f1(m.pm_pc_latency_ms_avg)} ms`, m.pm_pc_latency_ms_avg ?? null)}</div>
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
      ${Array.from({length:8}, (_,i) => `fan_${i+1}_rpm`).some(has) || has("gpu_fan_rpm") ? `<div class="card pad"><h2>Fan speeds <span class="muted">Read-only · rpm</span></h2><div class="chart" id="c-fans"></div></div>` : ""}
      <details class="card pad advanced"><summary>Advanced · every PresentMon metric</summary><p class="muted">Mean and minimum use per-second means. Maximum uses recorded per-second maxima where available, otherwise per-second means.</p><div class="tablewrap" id="pmtable"></div></details>
    </div>`;

  mountTagEditor("matches", [m.id], m.profile);
  const zoom = [{ type: "inside", throttle: 30 }];
  const group = "match";
  const mk = (id, series, y = {}, o = {}) => { const c = chart(id, Object.assign({ xAxis: tAxis(), yAxis: Array.isArray(y) ? y : yAxis(y), dataZoom: zoom, series }, o)); c.group = group; return c; };
  mk("c-fps", [area("FPS", col("fps"), C.accent), line("Displayed FPS", col("fps_displayed"), C.blue, { lineStyle: { width: 1.2, color: C.blue, type: "dashed" } }),
    line("Longest frame (ms)", col("max_frametime_ms"), C.amber, { yAxisIndex: 1, lineStyle: { width: 1, color: C.amber, opacity: 0.8 } })],
    [yAxis({ scale: true, name: "fps", nameTextStyle: { color: C.faint } }), yAxis({ name: "ms", position: "right", splitLine: { show: false }, nameTextStyle: { color: C.faint } })]);
  mk("c-ft", [line("Frame time", col("pm_between_presents_ms"), C.text, { lineStyle: { width: 1.4, color: "#cfd3dc" } }), area("GPU busy", col("pm_gpu_busy_ms"), C.accent), area("CPU busy", col("pm_cpu_busy_ms"), C.blue)], { name: "ms" });
  mk("c-lat", [area("Display latency", col(latKey), C.violet), ...[["Render → present", "pm_render_present_latency_ms", C.blue], ["GPU latency", "pm_gpu_latency_ms", C.accent], ["Mouse click → display", "pm_click_to_photon_latency_ms", C.amber], ["PC latency", "pm_pc_latency_ms", C.cyan]].filter(([, k]) => has(k)).map(([n, k, c]) => line(n, col(k), c))], { name: "ms", scale: true });
  mk("c-temp", [line("GPU hotspot", col("gpu_hotspot"), C.red), line("GPU core", col("gpu_temp"), C.amber), line("CPU", col("cpu_temp"), C.blue)], { scale: true, axisLabel: { formatter: "{value}°", color: C.faint, fontSize: 11 } });
  mk("c-pow", [line("GPU W", col("gpu_power"), C.accent), line("CPU W", col("cpu_power"), C.blue), line("GPU load %", col("gpu_load"), C.violet, { yAxisIndex: 1, lineStyle: { width: 1, type: "dashed", color: C.violet } }),
    line("GPU clock MHz", col("gpu_clock"), C.faint, { yAxisIndex: 2, lineStyle: { width: 1, color: C.faint } }),
    ...(has("gpu_voltage") ? [line("GPU voltage V", col("gpu_voltage"), C.amber, { yAxisIndex: 3, lineStyle: { width: 1.2, color: C.amber } })] : [])],
    [yAxis({ name: "W" }), yAxis({ position: "right", max: 100, splitLine: { show: false }, axisLabel: { show: false } }), yAxis({ position: "right", show: false, scale: true }), yAxis({ position: "right", show: false, scale: true })]);
  mk("c-net", [line("Packets/s in", col("rx_pps"), C.cyan),
    { name: "Stall", type: "bar", yAxisIndex: 1, barMaxWidth: 3, itemStyle: { color: C.amber }, data: col("stall").map(([x, v]) => [x, v ? 1 : null]) },
    { name: "Lost packets", type: "bar", yAxisIndex: 1, barMaxWidth: 3, itemStyle: { color: C.red }, data: col("lost_packets").map(([x, v]) => [x, v || null]) }],
    [yAxis({ name: "pkt/s" }), yAxis({ position: "right", splitLine: { show: false }, minInterval: 1 })]);
  const fanKeys = Array.from({length:8}, (_,i) => i + 1).filter(i => has(`fan_${i}_rpm`));
  if (document.getElementById("c-fans")) {
    const series = fanKeys.length ? fanKeys.map((i,n) => line(m[`fan_${i}_name`] || `Fan ${i}`, col(`fan_${i}_rpm`), GAME_COLORS[n % GAME_COLORS.length])) : [line("GPU fan", col("gpu_fan_rpm"), C.accent)];
    mk("c-fans", series, { name: "rpm" });
  }
  echarts.connect(group);

  // All PresentMon columns, straight from the data (whatever this PresentMon version reports).
  const keys = Object.keys(s).filter((k) => k.startsWith("pm_") && !k.endsWith("_max") && has(k)).sort();
  const stats = keys.map((k) => { const v = s[k].filter(isNum); const mx = (s[k + "_max"] || []).filter(isNum);
    return { k, mean: v.reduce((a, b) => a + b, 0) / v.length, min: Math.min(...v), max: mx.length ? Math.max(...mx) : Math.max(...v) }; });
  const text = Object.keys(s).filter((k) => k.startsWith("pm_") && (s[k] || []).some((v) => typeof v === "string"));
  const nice = (k) => k.replace(/^pm_/, "").replace(/_ms$/, "").replace(/_/g, " ").replace(/\b(gpu|cpu|pc)\b/g, (x) => x.toUpperCase());
  document.getElementById("pmtable").innerHTML = keys.length ? `<table><thead><tr><th class="l">Metric</th><th>Mean</th><th>Minimum second</th><th>Maximum</th><th class="l">Unit</th></tr></thead><tbody>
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
  $app.innerHTML = `<div class="head"><div><h1>Games</h1><div class="sub">Each game over the selected range</div></div>${filters({ game: false })}</div><div class="game-chart-controls"><label>Chart spacing <select id="game-axis"><option value="matches" ${state.gameAxis !== "time" ? "selected" : ""}>By match · omit inactive time</option><option value="time" ${state.gameAxis === "time" ? "selected" : ""}>Elapsed time · show gaps</option></select></label><span class="muted">${state.gameAxis === "time" ? "Gaps between sessions are left blank." : "Matches are equally spaced. Hover a point for its date and time."}</span></div>
    <div class="grid">${d.games.length ? d.games.map((g, i) => `
      <div class="card pad">
        <h2><span style="display:flex;gap:10px;align-items:center">${gameChip(g.game)} <span class="muted">${g.count} matches · ${dur(g.minutes)} · last played ${day(g.last)}</span></span>
          <a class="chip" href="#/drivers" onclick="state.tab=${esc(JSON.stringify(g.game))}">Compare drivers →</a></h2>
        <div class="stats" style="margin-bottom:6px">
          ${stat("Average FPS", f0(g.fps_avg), "", `Displayed ${f0(g.fps_displayed_avg)}`, true)}${stat("1% low", f0(g.fps_1pct_low), "", `0.1% ${f0(g.fps_01pct_low)}`)}
          ${stat("Latency", f1(g.display_latency_ms), "ms", c2p(g.click_to_photon_ms))}${stat("GPU busy", f2(g.gpu_busy_ms), "ms", `CPU ${f2(g.cpu_busy_ms)} ms`)}
          ${stat("Peak hotspot", f0(g.gpu_hotspot_max), "°C")}${stat("Network", f1(g.stalls_per_hour), "stalls/h", `${f1(g.lost_per_hour)} lost/h`)}
        </div>
        <div class="chart game-trend" id="gt${i}"></div>
      </div>`).join("") : `<div class="card empty">No matches in this range.</div>`}</div>`;
  bindFilters();
  document.getElementById("game-axis").onchange = e => { state.gameAxis = e.target.value; localSet("gameAxis", state.gameAxis); route(); };
  d.games.forEach((g, i) => chart(`gt${i}`, gameTrendOption(g, d.session_gap_min || 45)));

}

function gameTrendOption(g, gapMinutes = 45, mode = state.gameAxis) {
  const rows = [...g.trend].sort((a,b) => a[0] - b[0]);
  const equal = mode !== "time";
  return { grid: { left: 42, right: 12, top: 30, bottom: rows.length > 20 ? 64 : 40 },
    xAxis: equal ? { type: "category", data: rows.map(r => `${day(r[0])} ${clock(r[0])}`),
      axisLabel: {color:C.faint,fontSize:10,hideOverlap:true}, axisLine: {lineStyle:{color:C.line}} } : tAxis(),
    yAxis: yAxis({scale:true}),
    dataZoom: rows.length > 20 ? [{type:"slider",height:16,bottom:0,borderColor:C.line,textStyle:{color:C.muted},showDetail:false}] : [],
    series: [line("Avg FPS", equal ? rows.map(r => r[1]) : trendPoints(rows,1,gapMinutes*60), gameColor(g.game), {smooth:false,showSymbol:true,symbolSize:5}),
      line("1% low", equal ? rows.map(r => r[2]) : trendPoints(rows,2,gapMinutes*60), C.blue, {smooth:false,showSymbol:true,symbolSize:4,lineStyle:{width:1,type:"dashed",color:C.blue}})] };
}

async function mountTagEditor(scope, ids = [], current = "") {
  const el = document.getElementById("tag-editor");
  if (!el) return;
  try {
    const config = await api("/api/labels");
    if (!el.isConnected) return;
    const value = scope === "future" ? config.profile || "" : current === "unlabelled" ? "" : current;
    const notice = state.tagNotice; state.tagNotice = "";
    el.innerHTML = `<details class="card pad tag-editor" ${scope === "future" || notice ? "open" : ""}><summary>${scope === "future" ? "Tag future matches" : `Edit tuning tag · ${ids.length === 1 ? "this match" : `${ids.length} matches in this session`}`}</summary>
      <p class="muted">${scope === "future" ? "Overrides the collector tag for matches starting after you save. Past matches keep their tags." : "Updates dashboard labels and comparisons. The collector’s original tag is retained."} Tags describe your settings; they do not change clocks or voltages.</p>
      ${config.editing_enabled ? `<form class="tag-form"><label>Tuning tag<input name="profile" list="tuning-tags" maxlength="128" value="${esc(value)}" placeholder="Choose or enter a tag" required></label>
      <datalist id="tuning-tags"><option value="stock"><option value="undervolt"><option value="overclock"><option value="overclock + undervolt"></datalist>
      <label>Editing key<input name="key" type="password" autocomplete="off" placeholder="${state.editingKey ? "Key remembered in this tab" : "Server editing key"}"></label>
      <div class="tag-actions"><button type="submit">Save tag</button><button type="button" class="reset-tag">${scope === "future" ? "Use collector tags" : "Remove web override"}</button></div></form>` : '<p class="muted">Web editing is disabled. The server owner can enable it with PLAYSCOPE_EDIT_TOKEN and a persistent data directory.</p>'}
      <p class="tag-status" role="status">${esc(notice)}</p></details>`;
    const form = el.querySelector("form"); if (!form) return;
    const submit = async reset => {
      const status = el.querySelector(".tag-status");
      const key = form.elements.key.value || state.editingKey;
      if (!key) { status.textContent = "Enter the server editing key."; form.elements.key.focus(); return; }
      const profile = reset ? null : form.elements.profile.value.trim();
      if (!reset && !profile) { status.textContent = "Choose or enter a tuning tag."; return; }
      form.querySelectorAll("button").forEach(b => b.disabled = true);
      try {
        await api("/api/labels", {method:"POST",headers:{"Content-Type":"application/json","Authorization":`Bearer ${key}`},body:JSON.stringify({scope,match_ids:ids,profile})});
        state.editingKey = key;
        state.tagNotice = reset ? "Web override removed." : scope === "future" ? `Future matches will be tagged ${profile}.` : `Tag saved for ${ids.length} ${ids.length === 1 ? "match" : "matches"}.`;
        await route();
      } catch(e) { status.textContent = e.message; form.querySelectorAll("button").forEach(b => b.disabled = false); }
    };
    form.onsubmit = e => { e.preventDefault(); submit(false); };
    form.querySelector(".reset-tag").onclick = () => submit(true);
  } catch(e) { if (el.isConnected) el.innerHTML = `<p class="error">Tuning tags could not be loaded: ${esc(e.message)}</p>`; }
}

function sortedServers(servers, order) {
  return [...servers].sort((a,b) => {
    if (order === "matches") return b.count-a.count || b.last-a.last;
    if (order === "recent") return b.last-a.last;
    const direction = order === "best" ? 1 : -1;
    const concern = direction * (a.assessment.priority-b.assessment.priority);
    if (concern) return concern;
    const x=a.network_metrics.loss_pct, y=b.network_metrics.loss_pct;
    if (x != null && y != null && x !== y) return direction * (x-y);
    const px=a.network_metrics.ping_ms, py=b.network_metrics.ping_ms;
    if (px != null && py != null && px !== py) return direction * (px-py);
    return b.count-a.count || b.last-a.last;
  });
}
function serverAssessment(assessment) {
  const tone = {avoid:"poor",watch:"mixed",clear:"good",insufficient:""}[assessment.status] || "";
  return `<div class="server-score server-assessment ${tone}"><span>Server recommendation</span><b>${esc(assessment.label)}</b><span>${assessment.matches} measured ${assessment.matches === 1 ? "match" : "matches"} · ${assessment.sessions} ${assessment.sessions === 1 ? "session" : "sessions"}</span></div>`;
}

async function viewNetwork() {
  const query = `${qs()}&minimum=${state.networkMinimum}&stalls=${state.networkStalls}&loss=${state.networkLoss}`;
  const d = await api(`/api/network?${query}`);
  d.servers = sortedServers(d.servers, state.networkSort);
  const avoid = d.servers.filter(s => s.assessment.status === "avoid");
  const watch = d.servers.filter(s => s.assessment.status === "watch");
  const data = d.region_data;
  $app.innerHTML = `<div class="head"><div><h1>Network</h1><div class="sub">Identify servers worth avoiding using repeated loss and comparisons within the same sessions.</div></div>${filters({games:d.games})}</div>
    <details class="card pad network-rules"><summary>Diagnostic flag rules</summary><form id="network-rules" class="compare-controls">
      <label>Minimum matches<input name="minimum" type="number" min="3" max="100" value="${esc(state.networkMinimum)}" required></label>
      <label>Stalls per hour<input name="stalls" type="number" min="1" max="1000000" value="${esc(state.networkStalls)}" required></label>
      <label>Lost packets per hour<input name="loss" type="number" min="1" max="1000000" value="${esc(state.networkLoss)}" required></label><button>Apply rules</button></form>
      <p class="muted">These rules affect diagnostic flags only, not avoidance recommendations. A flag requires at least the chosen match count, 15 minutes of capture and two play sessions, with at least two-thirds of matches exceeding the relevant rate. Flags describe observations from this PC and connection; they do not identify the cause.</p></details>
    <details class="card pad score-explanation"><summary>How recommendations work</summary><p>Insufficient history means fewer than 3 measured matches, 15 minutes or 2 sessions, or not enough percentage-based loss data. No repeated issues means adequate history with no match reaching 1% estimated loss. Watch means loss has been observed but evidence for avoiding this particular server is incomplete.</p><p>Consider blocking requires at least 5 matches with packet-loss percentages and 30 measured minutes; at least two-thirds of those matches must reach 1% estimated loss across at least 3 sessions. Percentage measurements must cover at least 80% of recorded time. Cleaner alternatives must be observed in at least 2 sessions and two-thirds of sessions with comparisons.</p><p>Comparisons use other IPs for the same game and session, within 90 minutes, with matching tuning tags and graphics drivers. Alternatives must have at most 0.2% estimated loss; this server must have at least 3× their loss and a 0.5 percentage-point gap. Sessions with conflicting comparisons do not count as cleaner alternatives. If other servers also show loss, the explanation calls that out.</p><p>Packet loss is inferred from packet arrivals, not confirmed by the game. Older loss counts can support Watch but cannot justify blocking. Ping is supporting information when available; blocked ICMP, stalls and FPS never cause a blocking recommendation. An IP may host multiple game instances and its quality can change. Recommendations use the selected date range, do not prove the server caused an issue, and do not block anything automatically.</p></details>
    <div class="stats">${stat("Server IPs",d.servers.length)}${stat("Consider blocking",avoid.length)}${stat("Watch",watch.length)}${stat("Region coverage",d.servers.filter(s=>s.region).length,"",`of ${d.servers.length} server IPs`)}</div>
    <p class="legend-note">Hosting locations come from ${data.networks.toLocaleString()} published Google Cloud/Vultr network ranges, refreshed automatically every ${data.refresh_interval_hours} hours. ${data.updated ? `Snapshot loaded ${day(data.updated)} ${clock(data.updated)}.` : "Bundled fallback in use."} ${data.refresh_error || ""} Hosting location may differ from a game's matchmaking-region name.</p>
    <div class="server-search"><label>Sort servers<select id="network-sort">${[["worst","Needs attention first"],["best","Fewest concerns first"],["matches","Most matches"],["recent","Recently seen"]].map(([v,t])=>`<option value="${v}" ${state.networkSort===v ? "selected" : ""}>${t}</option>`).join("")}</select></label><label>Find a server<input id="server-search" type="search" placeholder="Server IP, game or region"></label><label><input id="flagged-only" type="checkbox"> Watch / consider blocking only</label></div>
    <div class="server-list">${d.servers.length ? d.servers.map(s => `<article class="card pad server-card" data-search="${esc(`${s.server_ip} ${s.game} ${s.region}`.toLowerCase())}" data-flagged="${["watch","avoid"].includes(s.assessment.status)}"><header><div><h2>${esc(s.server_ip)} ${gameChip(s.game)}</h2><p class="muted">${esc(s.region || "Unknown region")}${s.region_provider ? ` · ${esc(s.region_provider)}` : ""} · ${s.count} ${s.count === 1 ? "match" : "matches"} · ${s.sessions} ${s.sessions === 1 ? "session" : "sessions"} · ${dur(s.minutes)}</p></div><div class="server-flags">${s.flag_reasons.length ? s.flag_reasons.map(r=>chip(r,"warn")).join("") : ""}</div></header>
      <div class="server-performance">${serverAssessment(s.assessment)}<div class="server-metrics"><div><b>${s.network_metrics.loss_pct == null ? "—" : s.network_metrics.loss_pct + "%"}</b><span>estimated packet loss</span></div><div><b>${s.network_metrics.ping_ms == null ? "—" : f1(s.network_metrics.ping_ms) + " ms"}</b><span>average ping (ICMP)${s.network_metrics.ping_coverage_pct == null ? "" : ` · ${f1(s.network_metrics.ping_coverage_pct)}% coverage`}</span></div><div><b>${f1(s.stalls_per_hour)}</b><span>stalls / hour</span></div><div><b>${f1(s.lost_per_hour)}</b><span>lost packets / hour</span></div><div><b>${f0(s.worst_gap_ms)} ms</b><span>worst receive gap</span></div><div><b>${f0(s.fps_avg)}</b><span>average FPS</span></div><div><b>${s.problem_matches} / ${s.count}</b><span>matches above a diagnostic threshold</span></div></div></div>
      <div class="assessment-reasons">${s.assessment.reasons.map(r=>`<p>${esc(r)}</p>`).join("")}</div>
      ${s.assessment.peer_matches.length ? `<details class="peer-evidence"><summary>Compared matches on other servers</summary><div class="server-history">${s.assessment.peer_matches.map(m=>`<a href="#/match/${m.id}"><span>${day(m.start)} ${clock(m.start)} · ${esc(m.server_ip)}</span><span>${m.loss_pct}% estimated loss →</span></a>`).join("")}</div></details>` : ""}
      <details><summary>Recent matches · last seen ${day(s.last)} ${clock(s.last)}</summary><div class="server-history">${s.recent_matches.map(m=>`<a href="#/match/${m.id}"><span>${day(m.start)} ${clock(m.start)}</span><span>${dur(m.minutes)} · ${f0(m.stalls)} stalls · ${f0(m.lost_packets)} lost · ${f0(m.fps_avg)} FPS →</span></a>`).join("")}</div></details></article>`).join("") : '<div class="card empty">No server captures in this range.</div>'}</div>`;
  bindFilters();
  document.getElementById("network-sort").onchange=e=>{ state.networkSort=e.target.value; localSet("networkSort",state.networkSort); route(); };
  const filterServers = () => {
    const q=document.getElementById("server-search").value.toLowerCase();
    const flagged=document.getElementById("flagged-only").checked;
    document.querySelectorAll(".server-card").forEach(card => card.hidden = !card.dataset.search.includes(q) || (flagged && card.dataset.flagged !== "true"));
  };
  document.getElementById("server-search").oninput=filterServers;
  document.getElementById("flagged-only").onchange=filterServers;
  document.getElementById("network-rules").onsubmit = e => {
    e.preventDefault(); const f=e.target;
    state.networkMinimum = f.elements.minimum.value; state.networkStalls = f.elements.stalls.value; state.networkLoss = f.elements.loss.value;
    for (const k of ["networkMinimum","networkStalls","networkLoss"]) localSet(k,state[k]);
    route();
  };
}

function comparisonQuery(kind) {
  const fields = kind === "drivers" ? ["region", "profile"] : ["region", "gpu_driver"];
  return fields.map(k => state.compare[k] ? `&${k}=${encodeURIComponent(state.compare[k])}` : "").join("");
}
function comparisonControls(kind, options, rows, key) {
  const selected = state.baseline[kind];
  const defaultRow = kind === "profiles" ? (rows.find(r => /^stock$/i.test(r[key])) || rows.find(r => r[key] !== "unlabelled") || rows[0]) : rows[0];
  if (!rows.some(r => r[key] === selected)) state.baseline[kind] = defaultRow?.[key] || "";
  return `<div class="compare-controls">${Object.entries(options || {}).map(([field, values]) => `<label>${field === "gpu_driver" ? "Driver" : field === "region" ? "Region" : "Tuning profile"}<select data-compare="${field}"><option value="">All</option>${values.filter(Boolean).map(v => `<option value="${esc(v)}" ${state.compare[field] === v ? "selected" : ""}>${esc(v)}</option>`).join("")}</select></label>`).join("")}
    ${rows.length > 1 ? `<label>Baseline<select id="baseline">${rows.map(r => `<option value="${esc(r[key])}" ${state.baseline[kind] === r[key] ? "selected" : ""}>${esc(r[key])}</option>`).join("")}</select></label>` : ""}</div>
    <details class="comparison-note"><summary>About this comparison</summary><p>Duration-weighted match averages. Map, mode, resolution and game settings are not recorded, so these changes are observational. Missing regions are included only when Region is All.</p></details>`;
}
function bindComparison(kind) {
  document.querySelectorAll("[data-compare]").forEach(el => el.onchange = () => { state.compare[el.dataset.compare] = el.value; route(); });
  const baseline = document.getElementById("baseline");
  if (baseline) baseline.onchange = () => { state.baseline[kind] = baseline.value; route(); };
}

async function viewDrivers() {
  const d = await api(`/api/drivers?days=${state.days}${comparisonQuery("drivers")}`);
  const games = d.games;
  if (!state.tab || !games.includes(state.tab)) state.tab = games[0] || "";
  const rows = d.drivers.filter((r) => r.game === state.tab).sort((a, b) => a.first - b.first);
  const controls = comparisonControls("drivers", d.options, rows, "gpu_driver");
  const base = rows.find(r => r.gpu_driver === state.baseline.drivers) || {};
  $app.innerHTML = `<div class="head"><div><h1>Drivers</h1><div class="sub">Compare recorded driver performance. Changes are against your selected baseline.</div></div>${filters({ game: false })}</div>
    <div class="tabs">${games.map((g) => `<button aria-pressed="${g === state.tab}" class="${g === state.tab ? "on" : ""}" data-g="${esc(g)}">${esc(g)}</button>`).join("")}</div>
    ${controls}
    ${rows.length ? `${rows.length < 2 ? `<div class="card insight"><h2>One driver recorded</h2><p>Record matches with another driver to compare results. Current readings are shown below.</p></div>` : `<div class="card pad" style="margin-bottom:14px"><h2>${esc(state.tab)} by driver</h2><div class="chart tall" id="dc"></div></div>`}
    <div class="card tablewrap"><table><thead><tr><th class="l">Driver</th><th>Matches</th><th>Played</th><th>Avg FPS</th><th>1% low</th><th>0.1% low</th><th>Latency</th><th>GPU busy</th><th>Dropped</th><th>Peak hotspot</th><th>GPU W</th><th class="l">In use</th></tr></thead><tbody>
      ${rows.map((r) => { const p = base; return `<tr><td class="l">${chip(r.gpu_driver, "drv")}</td><td>${r.count}</td><td>${dur(r.minutes)}</td>
        <td>${f0(r.fps_avg)}${pctDelta(r.fps_avg, p.fps_avg)}</td><td>${f0(r.fps_1pct_low)}${pctDelta(r.fps_1pct_low, p.fps_1pct_low)}</td><td>${f0(r.fps_01pct_low)}${pctDelta(r.fps_01pct_low, p.fps_01pct_low)}</td>
        <td>${f1(r.display_latency_ms)} ms${pctDelta(r.display_latency_ms, p.display_latency_ms, false)}</td><td>${f2(r.gpu_busy_ms)} ms</td><td>${f2(r.dropped_pct)}%</td>
        <td>${f0(r.gpu_hotspot_max)}°</td><td>${f0(r.gpu_power_avg)}</td><td class="l muted">${day(r.first)} – ${day(r.last)}</td></tr>`; }).join("")}
    </tbody></table></div>` : `<div class="card empty">No matches match these filters. Try another region or tuning profile.</div>`}`;
  bindFilters();
  document.querySelectorAll(".tabs button").forEach((b) => b.onclick = () => { state.tab = b.dataset.g; route(); });
  bindComparison("drivers");
  if (rows.length < 2) return;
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
  const d = await api(`/api/profiles?days=${state.days}${comparisonQuery("profiles")}`);
  const games = d.games;
  if (!state.tab || !games.includes(state.tab)) state.tab = games[0] || "";
  const rows = d.profiles.filter((r) => r.game === state.tab).sort((a, b) => a.first - b.first);
  const controls = comparisonControls("profiles", d.options, rows, "profile");
  const base = rows.find(r => r.profile === state.baseline.profiles);
  const dl = (a, b, hi = true) => (base && a !== b ? pctDelta(a, b, hi) : "");
  $app.innerHTML = `<div class="head"><div><h1>Tuning profiles</h1><div class="sub">Set a tag for future matches below, or edit a match/session to correct its tag. Changes are against ${base ? chip(base.profile, "prof") : "the first profile"}.</div></div>${filters({ game: false })}</div>
    <div class="tabs">${games.map((g) => `<button aria-pressed="${g === state.tab}" class="${g === state.tab ? "on" : ""}" data-g="${esc(g)}">${esc(g)}</button>`).join("")}</div>
    <div id="tag-editor"></div>${controls}
    ${rows.length ? `${rows.length < 2 ? `<div class="card insight"><h2>One profile recorded</h2><p>Record matches with another tuning profile to compare results. Current readings are shown below.</p></div>` : `<div class="card pad" style="margin-bottom:14px"><h2>${esc(state.tab)} by profile <span class="muted">for a fair test, play the same mode a few times on each</span></h2><div class="chart tall" id="pc"></div></div>`}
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
  bindComparison("profiles");
  mountTagEditor("future");
  if (rows.length < 2) return;
  chart("pc", {
    xAxis: { type: "category", data: rows.map((r) => r.profile), axisLabel: { color: C.muted }, axisLine: { lineStyle: { color: C.line } } },
    grid: { left: 46, right: 100, top: 55, bottom: 30 },
    legend: { type: "scroll", top: 0, left: 0, right: 0, textStyle: { color: C.muted, fontSize: 12 } },
    yAxis: [yAxis({ name: "fps" }), yAxis({ name: "W", position: "right", splitLine: { show: false } }), yAxis({ name: "°C", position: "right", offset: 50, splitLine: { show: false } })],
    series: [{ name: "Avg FPS", type: "bar", barMaxWidth: 46, itemStyle: { color: C.accent, borderRadius: [6, 6, 0, 0] }, data: rows.map((r) => r.fps_avg) },
      { name: "1% low", type: "bar", barMaxWidth: 46, itemStyle: { color: C.blue, borderRadius: [6, 6, 0, 0] }, data: rows.map((r) => r.fps_1pct_low) },
      line("GPU power (W)", rows.map((r) => r.gpu_power_avg), C.amber, { yAxisIndex: 1, showSymbol: true, symbolSize: 7, smooth: false }),
      line("Hotspot avg (°C)", rows.map((r) => r.gpu_hotspot_avg), C.red, { yAxisIndex: 2, showSymbol: true, symbolSize: 7, smooth: false })],
  });
}

// ---------- router ----------
async function route() {
  disposeCharts();
  const [, page, id] = (location.hash || "#/").split("/");
  const r = page || "overview";
  document.querySelectorAll("#nav a").forEach(a => {
    const active = a.dataset.r === r || (r === "session" && a.dataset.r === "overview") || (r === "match" && a.dataset.r === "matches");
    a.classList.toggle("on", active);
    if (active) a.setAttribute("aria-current", "page"); else a.removeAttribute("aria-current");
  });
  $app.innerHTML = `<div class="loading">Loading…</div>`;
  try {
    if (r === "overview") await viewOverview();
    else if (r === "session") await viewSession(id);
    else if (r === "match") await viewMatch(id);
    else if (r === "matches") await viewMatches();
    else if (r === "games") await viewGames();
    else if (r === "network") await viewNetwork();
    else if (r === "drivers") await viewDrivers();
    else if (r === "profiles") await viewProfiles();
    else location.hash = "#/";
  } catch (e) {
    $app.innerHTML = `<div class="error">Couldn't load this page: ${esc(e.message)}</div>`;
  }
  window.scrollTo(0, 0);
}
document.querySelector(".skip").addEventListener("click", e => { e.preventDefault(); $app.focus(); $app.scrollIntoView(); });
document.querySelectorAll("#nav a").forEach(a => a.insertAdjacentHTML("afterbegin", icon(a.dataset.r)));
window.addEventListener("hashchange", route);
route();
pollLive();
liveTimer = setInterval(pollLive, 2000);
