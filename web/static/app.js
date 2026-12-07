// PlayScope UI. Plain JS + ECharts, no build step. Data comes from server.py's /api/*.
// Each view fetches, then returns { title, html, mount }. Only route() touches the page, so a slow
// response for a page you have already left can never replace the one you are on.
"use strict";

// ---------- state ----------
const stored = (k, d) => { try { return localStorage.getItem(k) ?? d; } catch { return d; } };
const store = (k, v) => { try { localStorage.setItem(k, v); } catch { /* private mode */ } };
const state = {
  kind: stored("kind", ""), days: stored("days", "30"), pc: stored("pc", ""), game: "", gameAxis: stored("gameAxis", "matches"), gameMarks: stored("gameMarks", "icons"), liveSpan: stored("liveSpan", "10"),
  rules: { minimum: stored("networkMinimum", "3"), spikes: stored("networkSpikes", "60"), loss: stored("networkLoss", "60") },
  compare: { game: "", region: "", profile: "", gpu_driver: "", display_config: "" }, baseline: {},
  pcs: [], live: [], connect: {},
};

// ---------- formatting ----------
const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
const isNum = (v) => typeof v === "number" && isFinite(v);
const fixed = (digits) => (v) => (isNum(v) ? v.toLocaleString(undefined, { minimumFractionDigits: digits, maximumFractionDigits: digits }) : "–");
const f0 = fixed(0), f1 = fixed(1), f2 = fixed(2);
const unit = (text, u) => (text === "–" ? text : `${text}${u}`);
const plural = (n, one, many = `${one}s`) => `${f0(n)} ${n === 1 ? one : many}`;
const dur = (min) => { if (!isNum(min)) return "–"; const t = Math.round(min), h = Math.floor(t / 60); return h ? `${h}h ${t % 60}m` : `${t}m`; };
const dt = (t, o) => new Date(t * 1000).toLocaleString(undefined, o);
const day = (t) => dt(t, { weekday: "short", day: "numeric", month: "short" });
const clock = (t) => dt(t, { hour: "2-digit", minute: "2-digit" });
const when = (t) => `${day(t)}, ${clock(t)}`;
function ago(t, now = Date.now() / 1000) {
  const s = Math.max(0, now - t);
  const [n, u] = s < 3600 ? [s / 60, "minute"] : s < 86400 ? [s / 3600, "hour"] : [s / 86400, "day"];
  return new Intl.RelativeTimeFormat(undefined, { numeric: "auto" }).format(-Math.floor(n), u);
}
/** "every 9s" / "every 1m 12s": how often something happened, from a rate per hour. */
function every(perHour) {
  if (!isNum(perHour)) return "–";
  if (perHour <= 0) return "none";
  const s = Math.max(1, Math.round(3600 / perHour));
  if (s < 60) return `every ${s}s`;
  if (s < 3600) return `every ${Math.floor(s / 60)}m${s % 60 ? ` ${s % 60}s` : ""}`;
  return `every ${dur(s / 60)}`;
}
const perHour = (n, minutes) => (isNum(n) && minutes > 0 ? (n * 60) / minutes : null);
const RATINGS = { smooth: "Smooth", some: "Some lag", rough: "Rough" };
const rating = (r) => (RATINGS[r] ? `<span class="rating ${r}">${RATINGS[r]}</span>` : `<span class="muted" title="Too short to judge">–</span>`);
const verdict = (a) => `<span class="rating ${esc(a.status)}">${esc(a.label)}</span>`;
function delta(a, b, higherIsBetter = true) {
  if (!isNum(a) || !isNum(b) || b === 0) return "";
  const p = ((a - b) / b) * 100;
  if (Math.abs(p) < 0.5) return "";
  return `<span class="delta ${(p > 0) === higherIsBetter ? "better" : "worse"}">${p > 0 ? "+" : "−"}${Math.abs(p).toFixed(Math.abs(p) < 10 ? 1 : 0)}%</span>`;
}
const href = (...parts) => `#/${parts.map((p) => encodeURIComponent(p)).join("/")}`;
const countryNames = typeof Intl.DisplayNames === "function" ? new Intl.DisplayNames(undefined, {type: "region"}) : null;
/** Presentation only: never change provider labels, filter values or the recorded location. */
function regionLabel(value) {
  const label = String(value || "Unknown"), locations = typeof PlayScopeLocations === "undefined" ? null : PlayScopeLocations;
  const code = locations?.countryCode(label), url = locations?.flagUrl(label);
  return `<span class="region-label">${url ? `<img class="region-flag" src="${url}" width="18" height="14" alt="${esc(countryNames?.of(code) || code)}" decoding="async">` : ""}${esc(label)}</span>`;
}
const isPlay = (r) => r.session_kind === "play";
const NO_VERSION = "Not recorded"; // what the server calls a recording without a game version
const gameIconUrl = (r) => typeof r.icon_url === "string" && /^\/artwork\/steam-icons\/[1-9][0-9]{0,9}\.jpg$/.test(r.icon_url) ? r.icon_url : "";
const gameArtwork = (r, large = false) => {
  const initials = String(r.game || "?").split(/\s+/).filter(Boolean).slice(0, 2).map((s) => [...s][0]).join("").toUpperCase();
  const url = gameIconUrl(r);
  return `<span class="game-art${large ? " large" : ""}" aria-hidden="true">${esc(initials)}${url ? `<img src="${esc(url)}" data-art-src="${esc(url)}" alt="" loading="lazy" decoding="async">` : ""}</span>`;
};
const gameLabel = (r, large = false) => `<span class="game-label" title="${esc(r.game)}">${gameArtwork(r, large)}<span>${esc(r.game)}</span></span>`;
/** A recording's point on a graph drawn as its game's icon, sized to fit how many recordings share the width. */
const markerSize = (count, width) => Math.round(Math.max(14, Math.min(24, (width || 600) / Math.max(1, count))));
const gameMarker = (r, size) => {
  const url = gameIconUrl(r);
  return url ? { symbol: `image://${url}`, symbolSize: size } : { symbol: "circle", symbolSize: Math.max(6, Math.round(size / 2)) };
};
/** Indexes of the first recording with a reading after each change of game. */
const gameChanges = (rows, values) => {
  const out = [];
  let last;
  rows.forEach((r, i) => { if (isNum(values[i]) && r.game !== last) { out.push(i); last = r.game; } });
  return out;
};
const sessionArtwork = (s, game) => s.matches.find((m) => m.game === game && gameIconUrl(m)) || s.matches.find((m) => m.game === game) || {game};
const sessionGames = (s) => s.games.map((game) => gameLabel(sessionArtwork(s, game))).join(" ");
const recordingCount = (s) => s.play_count ? (s.match_count ? `${plural(s.match_count, "match", "matches")} + ${plural(s.play_count, "play session")}` : plural(s.play_count, "play session")) : plural(s.count, "match", "matches");
const multiPc = () => state.pcs.length > 1;
const profileText = (p) => (p && p !== "unlabelled" ? esc(p) : `<span class="muted">–</span>`);

// ---------- pieces ----------
/** 24×24 line drawings: one per page in the menu, the rest for headline numbers. */
const ICONS = {
  overview: '<rect x="3" y="3" width="7" height="7" rx="2"/><rect x="14" y="3" width="7" height="7" rx="2"/><rect x="3" y="14" width="7" height="7" rx="2"/><rect x="14" y="14" width="7" height="7" rx="2"/>',
  live: '<circle cx="12" cy="12" r="2"/><path d="M7.8 16.2a6 6 0 0 1 0-8.4M16.2 7.8a6 6 0 0 1 0 8.4M5 19a10 10 0 0 1 0-14M19 5a10 10 0 0 1 0 14"/>',
  matches: '<path d="M8 3h12v18H4V7zM8 3v4H4M8 11h8M8 15h8"/>',
  play: '<rect x="3" y="3" width="18" height="18" rx="4"/><path d="M10 8.5v7l5.5-3.5z"/>',
  games: '<path d="M7 7h10a4 4 0 0 1 4 4l1 6a2 2 0 0 1-3 2l-4-3H9l-4 3a2 2 0 0 1-3-2l1-6a4 4 0 0 1 4-4zM5 11h6M8 8v6M16 11h.01M19 13h.01"/>',
  network: '<path d="M10 8v1"/><path d="M14 8v1"/><path d="M18 8v1"/><path d="M19 17a2 2 0 0 0-1.765 1.059l-.47.882A2 2 0 0 1 15 20H9a2 2 0 0 1-1.765-1.059l-.47-.882A2 2 0 0 0 5 17H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2z"/><path d="M6 8v1"/>', // Lucide "ethernet-port" 1.87.0, see lucide-LICENSE.txt
  compare: '<path d="M4 7h16M4 17h16"/><circle cx="9" cy="7" r="3"/><circle cx="15" cy="17" r="3"/>',
  pcs: '<rect x="3" y="4" width="18" height="12" rx="2"/><path d="M12 16v4M8 20h8"/>',
  gpu: '<path d="M2 17h18a2 2 0 0 0 2-2V7a2 2 0 0 0-2-2H2"/><path d="M2 21V3"/><path d="M7 17v3a1 1 0 0 0 1 1h5a1 1 0 0 0 1-1v-3"/><circle cx="16" cy="11" r="2"/><circle cx="8" cy="11" r="2"/>', // Lucide "gpu" 1.88.0, see lucide-LICENSE.txt
  cpu: '<path d="M12 20v2M12 2v2M17 20v2M17 2v2M2 12h2M2 17h2M2 7h2M20 12h2M20 17h2M20 7h2M7 20v2M7 2v2"/><rect x="4" y="4" width="16" height="16" rx="2"/><rect x="8" y="8" width="8" height="8" rx="1"/>', // Lucide "cpu" 1.88.0
  thermometer: '<path d="M14 4v10.54a4 4 0 1 1-4 0V4a2 2 0 0 1 4 0"/>', // Lucide "thermometer" 1.88.0
  gauge: '<path d="m12 14 4-4"/><path d="M3.34 19a10 10 0 1 1 17.32 0"/>', // Lucide "gauge" 1.88.0
  fan: '<path d="M10.827 16.379a6.082 6.082 0 0 1-8.618-7.002l5.412 1.45a6.082 6.082 0 0 1 7.002-8.618l-1.45 5.412a6.082 6.082 0 0 1 8.618 7.002l-5.412-1.45a6.082 6.082 0 0 1-7.002 8.618z"/><path d="M12 12v.01"/>', // Lucide "fan" 1.88.0
  memory: '<path d="M12 12v-2M12 18v-2M16 12v-2M16 18v-2M2 11h1.5M20 18v-2M20.5 11H22M4 18v-2M8 12v-2M8 18v-2"/><rect x="2" y="6" width="20" height="10" rx="2"/>', // Lucide "memory-stick" 1.88.0
  pulse: '<path d="M2 12h4l3-8 6 16 3-8h4"/>',
  low: '<path d="M3 6l6 6 4-4 8 9M21 11v6h-6"/>',
  clock: '<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>',
  thermal: '<path d="M9 14V5a3 3 0 0 1 6 0v9a5 5 0 1 1-6 0M12 9v9"/>',
  power: '<path d="M13 3L5 14h6l-1 7 8-11h-6z"/>',
  spike: '<path d="M2 18h6l4-13 4 13h6"/>',
  settings: '<path d="M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8M9 3h6l1 3 3 1 2 5-2 5-3 1-1 3H9l-1-3-3-1-2-5 2-5 3-1z"/>',
  menu: '<path d="M4 6h16M4 12h16M4 18h16"/>',
  lost: '<path d="M4 8l8-4 8 4v8l-8 4-8-4zM9.5 9.5l5 5M14.5 9.5l-5 5"/>',
};
const STAT_ICONS = { FPS: "pulse", "Average FPS": "pulse", "1% low": "low", "PC latency": "clock", "GPU hotspot": "thermal", "GPU hotspot peak": "thermal", "GPU power": "power", "GPU clock": "pulse", "Lag spikes": "spike", "Lost packets": "lost", "Packet loss": "lost", Connection: "network", Ping: "clock", Matches: "matches" };
const icon = (name) => (Object.hasOwn(ICONS, name) ? `<svg class="icon" viewBox="0 0 24 24" aria-hidden="true">${ICONS[name]}</svg>` : "");
/** rows: [label, value, unit, sub]. Values and subs are HTML, already escaped. */
const METRIC_TONES = { "Average FPS": "fps", FPS: "fps", "1% low": "consistency", "PC latency": "latency", "GPU hotspot peak": "thermal", "GPU hotspot": "thermal", "GPU power": "power", "GPU clock": "clock", "Lag spikes": "spike", "Lost packets": "lost", "Packet loss": "lost" };
const SPARK_FIELDS = { "Average FPS": "fps_avg", "1% low": "fps_1pct_low", "PC latency": "pm_pc_latency_ms_avg", "GPU hotspot peak": "gpu_hotspot_max", "GPU power": "gpu_power_avg", "GPU clock": "gpu_clock_avg", "Lag spikes": "spikes", "Lost packets": "lost_packets" };
/** Genuine recording summaries in chronological order; missing samples remain gaps. */
let sparkId = 0;
function metricSpark(label, recordings) {
  return sparkline(label, recordings.map((m) => {
    const v = m[SPARK_FIELDS[label]];
    return label === "Lag spikes" || label === "Lost packets" ? perHour(v, m.minutes) : v;
  }));
}
/** points: oldest first; missing ones stay gaps. */
function sparkline(label, points) {
  const values = points.filter(isNum);
  if (values.length < 2) return "";
  const low = Math.min(...values), span = Math.max(...values) - low;
  const segments = [];
  let segment = [];
  points.forEach((v, i) => {
    if (!isNum(v)) { if (segment.length) segments.push(segment); segment = []; return; }
    segment.push([(i * 100 / (points.length - 1)).toFixed(1), (30 - (span ? (v - low) / span : .5) * 24).toFixed(1)]);
  });
  if (segment.length) segments.push(segment);
  const path = segments.map((pts) => pts.map(([x, y], i) => `${i ? "L" : "M"}${x},${y}`).join(" ")).join("  ");
  const area = segments.filter((pts) => pts.length > 1).map((pts) => `${pts.map(([x,y], i) => `${i ? "L" : "M"}${x},${y}`).join(" ")} L${pts.at(-1)[0]},36 L${pts[0][0]},36 Z`).join(" ");
  // IDs are unique per mounted set of cards; comparison pages can contain repeated metrics.
  const id = `spark-${++sparkId}`;
  return `<svg class="sparkline" viewBox="0 0 100 36" role="img" aria-label="${esc(label)} across ${points.length} recent recordings, oldest first"><defs><linearGradient id="${id}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="currentColor" stop-opacity=".22"/><stop offset="1" stop-color="currentColor" stop-opacity="0"/></linearGradient></defs>${area ? `<path class="spark-area" d="${area}" fill="url(#${id})"/>` : ""}<path class="spark-stroke" d="${path}" fill="none" stroke="currentColor" stroke-width="1.8" vector-effect="non-scaling-stroke"/></svg>`;
}
const METRIC_DESTINATIONS = { "Average FPS": ["gpu", "fps_avg"], "1% low": ["gpu", "fps_1pct_low"], "PC latency": ["cpu", "pm_pc_latency_ms_avg"],
  "GPU hotspot peak": ["gpu", "gpu_hotspot_max"], "GPU power": ["gpu", "gpu_power_avg"], "GPU clock": ["gpu", "gpu_clock_avg"],
  "Lag spikes": ["metrics", "network", "spikes_per_hour"], "Lost packets": ["metrics", "network", "lost_per_hour"] };
const stats = (rows, recordings = [], links = {}) => `<dl class="stats of${rows.length}">${rows.map(([k, v, u, sub]) => {
  const spark = metricSpark(k, recordings);
  const label = links[k] ? `<a class="metric-link" href="${href(...links[k])}" aria-label="${esc(k)}: open metric graph">${esc(k)}</a>` : esc(k);
  return `<div class="metric-${METRIC_TONES[k] || "default"}${links[k] ? " linked" : ""}"><dt>${label}${icon(STAT_ICONS[k])}</dt><dd class="metric-value">${v}${u && v !== "–" ? `<small>${esc(u)}</small>` : ""}</dd>${sub ? `<dd class="sub">${sub}</dd>` : ""}${spark ? `<dd class="metric-history">${spark}</dd>` : ""}</div>`;
}).join("")}</dl>`;
const facts = (rows) => `<dl class="facts">${rows.filter(([, v]) => v != null && v !== "" && !String(v).startsWith("–")).map(([k, v]) => `<div><dt>${esc(k)}</dt><dd>${esc(v)}</dd></div>`).join("")}</dl>`;
const options = (list, selected) => list.map(([v, label]) => `<option value="${esc(v)}" ${v === selected ? "selected" : ""}>${esc(label)}</option>`).join("");
const pageHead = (title, sub, controls = "", back = "") =>
  `${back}<div class="head"><div><h1>${title}</h1>${sub ? `<p>${sub}</p>` : ""}</div>${controls}</div>`;
const RANGE_NAMES = { 1: "Last 24 hours", 7: "Last 7 days", 30: "Last 30 days", 90: "Last 90 days", all: "All time" };
const RANGES = [["1", "24h"], ["7", "7d"], ["30", "30d"], ["90", "90d"], ["all", "All"]];
const filters = (games, network = false, kinds = !network) => `<div class="controls">
  <div class="seg" id="f-days" role="group" aria-label="Date range">${RANGES.map(([v, l]) => `<button type="button" data-v="${v}" aria-pressed="${state.days === v}">${l}</button>`).join("")}</div>
  ${games && (games.length > 1 || state.game) ? `<select id="f-game" aria-label="Game">${options([["", "All games"], ...games.map((g) => [g, g])], state.game)}</select>` : ""}
  ${kinds ? `<select id="f-kind" aria-label="Recording type">${options([["", "All recordings"], ["match", "Online matches"], ["play", "Play sessions"]], state.kind)}</select>` : ""}</div>`;
function bindFilters() {
  const kind = document.getElementById("f-kind");
  if (kind) kind.onchange = () => { state.kind = kind.value; store("kind", state.kind); refresh(); };
  document.querySelectorAll("#f-days button").forEach((b) => b.onclick = () => { state.days = b.dataset.v; store("days", state.days); refresh(); });
  const game = document.getElementById("f-game");
  if (game) game.onchange = () => { state.game = game.value; refresh(); };
}
const query = (extra = {}) => new URLSearchParams(Object.entries({ days: state.days, pc: state.pc, kind: state.kind, ...extra }).filter(([, v]) => v)).toString();
const uploadUrl = (c, host) => c.url || `http://${host}:8086`;
const connectLink = (c, host, dashboard) => `playscope://connect?${Object.entries({ url: uploadUrl(c, host), org: c.org, bucket: c.bucket, token: c.token, ...(dashboard && { dashboard }) }).map(([k, v]) => `${k}=${encodeURIComponent(v)}`).join("&")}`;
const addPcSteps = () => {
  const c = state.connect, host = location.hostname;
  return `<ol><li>On the gaming PC, download <a href="https://github.com/johnwatso/PlayScope/releases/latest/download/PlayScope-Setup.exe">PlayScope-Setup.exe</a> and run it.</li>
  ${c.token ? `<li>On the same PC, open this page and choose <b>Connect this PC</b>. Your browser and Windows will each ask before opening PlayScope.<p><a class="btn" href="${esc(connectLink(c, host, location.origin))}">Connect this PC</a></p></li>
  <li>PlayScope opens with the server filled in. Check the PC name, then save. Each PC needs a different name.</li>`
    : `<li>Open <b>Settings</b> from its tray icon. Enter this server’s InfluxDB address (port 8086, not this page’s port) and a write-only token.</li>
  <li>Give the PC a name, turn on uploads and save. Each PC needs a different name.</li>`}
  <li>Play a match. It appears here when the match ends.</li></ol>
  ${c.token ? `<details><summary>Enter the settings by hand</summary><p>In <b>Settings</b>, from the PlayScope tray icon:</p>
  <ul><li>Server URL: <code>${esc(uploadUrl(c, host))}</code></li><li>Organization: <code>${esc(c.org)}</code></li><li>Bucket: <code>${esc(c.bucket)}</code></li><li>Token: <code style="overflow-wrap:anywhere">${esc(c.token)}</code></li></ul></details>` : ""}`;
};
const nothing = (text) => (state.pcs.length ? `<p class="empty">${text}</p>`
  : `<section class="panel prose"><h2 style="margin-top:0">No PC has reported a match yet</h2>${addPcSteps()}</section>`);

/**
 * Sortable table that turns into labelled cards on phones.
 * cols: { k, label, html(row), v(row) sort value, l: left-align, opt: drop when no row has a value, sm: false hides it on phones }
 */
function dataTable(el, { cols, rows, key, asc = false, link, limit = Infinity, empty = "Nothing to show." }) {
  if (!rows.length) { el.innerHTML = `<p class="empty">${empty}</p>`; return; }
  const value = (c, r) => (c.v ? c.v(r) : r[c.k]);
  cols = cols.filter((c) => c && (!c.opt || rows.some((r) => value(c, r) != null && value(c, r) !== "")));
  const draw = (focus) => {
    const sorted = sortRows(rows, (r) => value(cols.find((c) => c.k === key) || cols[0], r), asc);
    el.innerHTML = `<div class="sortbar"><label>Sort by <select>${options(cols.map((c) => [c.k, c.label]), key)}</select></label><button type="button" class="btn">${asc ? "Lowest first" : "Highest first"}</button></div>
      <div class="table"><table><thead><tr>${cols.map((c) => `<th scope="col" class="${c.l ? "l" : ""}" aria-sort="${c.k === key ? (asc ? "ascending" : "descending") : "none"}"><button type="button" data-k="${c.k}">${esc(c.label)}${c.k === key ? (asc ? " ↑" : " ↓") : ""}</button></th>`).join("")}</tr></thead>
      <tbody>${sorted.slice(0, limit).map((r) => `<tr${link ? ` data-href="${esc(link(r))}"` : ""}>${cols.map((c, i) => {
        const cell = c.html ? c.html(r) : esc(r[c.k]);
        return `<td data-label="${esc(c.label)}" class="${c.l ? "l" : ""}${c.sm === false ? " hide-sm" : ""}">${i === 0 && link ? `<a href="${esc(link(r))}">${cell}</a>` : cell}</td>`;
      }).join("")}</tr>`).join("")}</tbody></table></div>
      ${sorted.length > limit ? `<button type="button" class="btn more">Show all ${sorted.length}</button>` : ""}`;
    el.querySelectorAll("th button").forEach((b) => b.onclick = () => { asc = key === b.dataset.k ? !asc : false; key = b.dataset.k; draw(`th button[data-k="${key}"]`); });
    el.querySelector(".sortbar select").onchange = (e) => { key = e.target.value; draw(".sortbar select"); };
    el.querySelector(".sortbar button").onclick = () => { asc = !asc; draw(".sortbar button"); };
    el.querySelectorAll("tr[data-href]").forEach((tr) => tr.onclick = (e) => { if (!e.target.closest("a") && !String(getSelection())) location.hash = tr.dataset.href; });
    const more = el.querySelector(".more");
    if (more) more.onclick = () => { limit = Infinity; draw(); };
    if (focus) el.querySelector(focus)?.focus();
  };
  draw();
}
/** Missing values sort last in either direction. */
function sortRows(rows, value, asc) {
  return [...rows].sort((a, b) => {
    const x = value(a), y = value(b);
    if (x == null || y == null) return (x == null) - (y == null);
    const d = isNum(x) && isNum(y) ? x - y : String(x).localeCompare(String(y));
    return asc ? d : -d;
  });
}

// Columns shared between tables, so a number means the same thing everywhere.
const COL = {
  pc: () => multiPc() && { k: "pc", label: "PC", l: true, html: (r) => esc(r.pc) },
  fps: { k: "fps_avg", label: "Avg FPS", html: (r) => f0(r.fps_avg) },
  low: { k: "fps_1pct_low", label: "1% low", html: (r) => f0(r.fps_1pct_low) },
  hotspot: { k: "gpu_hotspot_max", label: "GPU hotspot", html: (r) => unit(f0(r.gpu_hotspot_max), "°"), sm: false },
  latency: { k: "pc_latency_ms", label: "PC latency", opt: true, html: (r) => unit(f1(r.pc_latency_ms), " ms"), sm: false },
  spikes: { k: "spikes_per_hour", label: "Lag spikes", opt: true, html: (r) => every(r.spikes_per_hour) },
  lost: { k: "lost_per_hour", label: "Lost packets / h", opt: true, html: (r) => f0(r.lost_per_hour) },
  worst: { k: "worst_gap_ms", label: "Longest spike", html: (r) => (r.worst_gap_ms ? `${f0(r.worst_gap_ms)} ms` : "–"), sm: false },
  loss: { k: "loss", label: "Packet loss", opt: true, v: (r) => r.network_metrics.loss_pct, html: (r) => unit(f2(r.network_metrics.loss_pct), "%") },
  ping: { k: "ping", label: "Ping", opt: true, v: (r) => r.network_metrics.ping_ms, html: (r) => unit(f0(r.network_metrics.ping_ms), " ms") },
  last: { k: "last", label: "Last played", html: (r) => day(r.last) },
};
/** `kind`: "match" or "play" leaves out what the other kind has; anything else shows both. */
const matchColumns = (kind = "") => [
  { k: "start", label: "Started", l: true, html: (m) => when(m.start) }, COL.pc(),
  { k: "game", label: "Game", l: true, html: gameLabel }, ...(kind ? [] : [{ k: "session_kind", label: "Type", l: true, html: (m) => isPlay(m) ? "Play session" : "Online match" }]),
  { k: "region", label: "Region", l: true, opt: true, v: (m) => isPlay(m) ? null : m.region || "Unknown", html: (m) => isPlay(m) ? "–" : regionLabel(m.region || "Unknown") },
  { k: "minutes", label: "Length", html: (m) => dur(m.minutes) }, COL.fps, COL.low,
  { k: "pm_pc_latency_ms_avg", label: "PC latency", opt: true, html: (m) => unit(f1(m.pm_pc_latency_ms_avg), " ms"), sm: false }, COL.hotspot,
  { k: "connection", label: "Connection", l: true, opt: true, v: (m) => ({ smooth: 0, some: 1, rough: 2 })[m.connection], html: (m) => rating(m.connection) },
  { k: "spikes", label: "Lag spikes", opt: true, v: (m) => perHour(m.spikes, m.minutes), html: (m) => every(perHour(m.spikes, m.minutes)) },
  { k: "lost_packets", label: "Lost packets", opt: true, html: (m) => f0(m.lost_packets) },
  { k: "profile", label: "Profile", l: true, html: (m) => profileText(m.profile), sm: false },
  { k: "gpu_driver", label: "Driver", l: true, sm: false },
].filter((c) => kind !== "play" || !["region", "connection", "spikes", "lost_packets"].includes(c.k));
/** The list a recording belongs in. */
const recordingsPage = (m) => isPlay(m) ? "play" : "matches";
const matchLink = (m) => href("match", m.id);

// ---------- charts ----------
let charts = [];
let INK = { series: ["#338ced", "#e76624", "#00a888", "#d28e05"], muted: "#a0a7b4", inactive: "#87909f", line: "#2a2f39", text: "#e8eaee", raised: "#20242c" };
function readInk() {
  const v = (name) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  INK = { series: ["--s1", "--s2", "--s3", "--s4"].map(v), muted: v("--muted"), inactive: v("--inactive"), line: v("--line"), text: v("--text"), raised: v("--raised") };
}
/** Recolour mounted charts without fetching data or resetting the selected zoom. */
function updateAppearance() {
  const previous = INK;
  readInk();
  charts.slice().forEach((c) => {
    if (c.redraw) return c.redraw(); // drawn in a card's colour
    const option = c.getOption();
    const series = option.series.map((s) => {
      const fill = s.itemStyle?.color, gradient = fill && typeof fill === "object" && Array.isArray(fill.colorStops);
      const slot = previous.series.indexOf(gradient ? fill.colorStops[0]?.color : fill);
      const color = INK.series[slot] ?? INK.muted;
      return { itemStyle: { color: gradient ? barFill(color) : color }, ...(s.type === "line" ? { lineStyle: { color } } : {}) };
    });
    const base = chartOption([]);
    c.setOption({ textStyle: base.textStyle, legend: { textStyle: base.legend.textStyle, inactiveColor: INK.inactive },
      tooltip: { backgroundColor: INK.raised, borderColor: INK.line, textStyle: base.tooltip.textStyle, axisPointer: base.tooltip.axisPointer },
      xAxis: { axisLabel: base.xAxis.axisLabel, axisLine: base.xAxis.axisLine },
      yAxis: { axisLabel: base.yAxis.axisLabel, splitLine: base.yAxis.splitLine }, series,
      ...(option.toolbox?.some((t) => t.feature?.dataZoom) ? {
        toolbox: { feature: { dataZoom: { brushStyle: { color: INK.line } } } },
      } : {}),
    });
  });
}
/** A card's colour, as the stylesheet has it for this theme. */
const toneColor = (tone) => getComputedStyle(document.documentElement).getPropertyValue(tone === "default" ? "--accent" : `--m-${tone}`).trim() || INK.series[0];
const fade = (color, alpha) => /^#[0-9a-f]{6}$/i.test(color) ? `${color}${Math.round(alpha * 255).toString(16).padStart(2, "0")}` : color;
const line = (name, data, slot, o = {}) => ({ name, type: "line", data, showSymbol: false, sampling: "lttb", connectNulls: false,
  lineStyle: { width: 2, color: INK.series[slot] ?? INK.muted }, itemStyle: { color: INK.series[slot] ?? INK.muted }, ...o });
const barFill = (color) => ({ type: "linear", x: 0, y: 0, x2: 0, y2: 1,
  colorStops: [{offset: 0, color}, {offset: 1, color: /^#[0-9a-f]{6}$/i.test(color) ? `${color}b0` : color}] });
const bar = (name, data, slot, o = {}) => ({ name, type: "bar", data, itemStyle: { color: INK.series[slot], borderRadius: [3, 3, 0, 0] }, barMaxWidth: 28, ...o });
/** One y axis per chart, always. The unit goes in the panel title, so nothing has to share space with the legend. */
function chartOption(series, { x, digits = 0, fromZero = false, ticks = 4, tooltip: tooltipOverrides, ...rest } = {}) {
  const legend = series.length > 1;
  return {
    animation: false, textStyle: { fontFamily: 'Inter, system-ui, -apple-system, "Segoe UI", sans-serif', color: INK.muted },
    grid: { left: 4, right: 12, top: legend ? 34 : 10, bottom: 4, containLabel: true },
    legend: { show: legend, inactiveColor: INK.inactive, type: "scroll", top: 0, left: 0, itemWidth: 12, itemHeight: 8, icon: "roundRect", textStyle: { color: INK.muted, fontSize: 12 } },
    tooltip: { trigger: "axis", confine: true, padding: [10, 12], extraCssText: "border-radius:10px;box-shadow:0 8px 24px rgba(0,0,0,.18);max-width:100%;", backgroundColor: INK.raised, borderColor: INK.line, textStyle: { color: INK.text, fontSize: 12, lineHeight: 20 }, axisPointer: { type: "line", lineStyle: { color: INK.muted, type: "dashed", opacity: .5 } },
      valueFormatter: (v) => (isNum(v) ? v.toFixed(digits) : "–"), ...tooltipOverrides },
    xAxis: { type: "time", axisLabel: { color: INK.muted, fontSize: 11, hideOverlap: true, margin: 10 }, axisLine: { lineStyle: { color: INK.line } }, axisTick: { show: false }, splitLine: { show: false }, ...x },
    yAxis: { type: "value", scale: !fromZero, splitNumber: ticks, axisLabel: { color: INK.muted, fontSize: 11, margin: 10 }, axisLine: {show: false}, axisTick: {show: false}, splitLine: { lineStyle: { color: INK.line, type: "dashed", opacity: .65 } } },
    series, ...rest,
  };
}
function chart(id, series, opts) {
  const c = echarts.init(document.getElementById(id));
  c.setOption(chartOption(series, opts));
  charts.push(c);
  return c;
}
const categories = (data) => ({ type: "category", data });
/** Drag selects a time range on every chart of the match; double-click or the button goes back. */
function linkZoom(list, button) {
  const reset = () => list[0]?.dispatchAction({ type: "dataZoom", start: 0, end: 100 });
  list.forEach((c) => {
    c.group = "match";
    // A hidden slider holds the zoom that dragging and reset both change. (An "inside" zoom would capture the mouse wheel and stop the page scrolling.)
    c.setOption({ dataZoom: [{ type: "slider", show: false }], toolbox: { top: -100, feature: { dataZoom: { yAxisIndex: "none", brushStyle: { color: INK.line, opacity: 0.5 } } } } });
    c.dispatchAction({ type: "takeGlobalCursor", key: "dataZoomSelect", dataZoomSelectActive: true });
    c.getZr().on("dblclick", reset);
    c.on("dataZoom", () => { const z = c.getOption().dataZoom[0]; button.hidden = !z || (z.start <= 0.01 && z.end >= 99.99); });
  });
  echarts.connect("match");
  button.onclick = reset;
}

// ---------- live and header ----------
const versionNote = (v) => (v.update ? `<a class="update" href="${esc(v.update.url)}" target="_blank" rel="noopener">PlayScope ${esc(v.update.version)} is available</a> (this is ${esc(v.version)}).`
  : v.version ? `PlayScope ${esc(v.version)}` : "");
/** Beside the name at the top of every page. */
const versionTag = (v) => (v.version ? `<a href="#/updates" title="Updates">${esc(v.version)}</a>${v.update ? ` <a class="update" href="#/updates">Update available</a>` : ""}` : "");
const livePcs = () => state.live.filter((p) => !state.pc || p.name === state.pc);
function drawHeader(error) {
  const el = document.getElementById("status"), playing = livePcs();
  const last = state.pcs.filter((p) => !state.pc || p.name === state.pc).sort((a, b) => b.last - a.last)[0];
  document.getElementById("last-recording").textContent = last?.last ? `Last recording ${ago(last.last)}` : "No recordings yet";
  document.querySelector(".pc-dot").className = `pc-dot ${error ? "down" : playing.length ? "live" : ""}`;
  el.className = `status ${error ? "down" : playing.length ? "live" : ""}`;
  el.innerHTML = error ? "Can’t reach the database"
    : playing.length > 1 ? `<a href="#/live">${playing.length} PCs playing</a>`
    : playing.length ? `<a href="#/live">${esc(playing[0].now.game)} · ${f0(playing[0].now.fps)} fps</a>`
    : last ? "Not recording" : "Connect a gaming PC";
  document.querySelector('#nav [data-page="live"]').classList.toggle("on", playing.length > 0);
  const names = state.pcs.map((p) => p.name), box = document.getElementById("pc");
  const wanted = names.join("\n") + `\n${state.pc}`;
  if (box.dataset.shown === wanted) return; // don't close a select someone has open
  box.dataset.shown = wanted;
  box.innerHTML = names.length > 1 ? `<select aria-label="PC">${options([["", "All PCs"], ...names.map((n) => [n, n])], state.pc)}</select>` : esc(names[0] || "No PC connected");
  const select = box.querySelector("select");
  if (select) select.onchange = () => {
    state.pc = select.value; store("pc", state.pc); drawHeader();
    const { page, args } = parseHash(location.hash);
    if (["gpu", "cpu"].includes(page) && args[1]) {
      const source = args[1].startsWith("live:") && state.pc ? `live:${state.pc}` : "";
      location.hash = hardwareHref(page, args[0], source);
    } else refresh();
  };
}
function mergePcs(recorded, live) {
  const known = new Set(recorded.map((p) => p.name));
  return [...recorded, ...live.filter((p) => !known.has(p.name)).map((p) => ({ name: p.name, matches: 0, last: p.now.t, gpu: null }))];
}
async function loadPcs() {
  const [recorded, connect] = await Promise.all([api("/api/pcs"), api("/api/connect")]);
  state.connect = connect;
  state.pcs = mergePcs(recorded.pcs, state.live);
  if (state.pc && !state.pcs.some((p) => p.name === state.pc)) { state.pc = ""; store("pc", ""); }
}
/** Returns whether a match has started or ended since the last look. */
async function loadLive() {
  const names = () => state.live.map((p) => [p.name, p.now.game, p.now.session_kind, p.now.server, p.now.session_start_unix].join("|")).join("\n"), before = names();
  state.live = (await api("/api/live")).pcs;
  if (before === names()) return false;
  await loadPcs();
  return true;
}
let polling = false;
// Renew only for a visible Live page. Closing or leaving the page lets the server's lease expire.
async function watchLive() {
  if (document.hidden) return;
  const { page, args } = parseHash(location.hash);
  const hardwarePc = ["gpu", "cpu"].includes(page) && args[1]?.startsWith("live:") ? args[1].slice(5) : null;
  if (page !== "live" && hardwarePc === null) return;
  try {
    await fetch("/api/live/watch", { method: "POST", headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ pc: hardwarePc ?? (args[0] || state.pc || "") }), signal: AbortSignal.timeout(3000) });
  } catch { /* Older dashboards and temporary failures must not interrupt the live charts. */ }
}
async function pollLive() {
  if (document.hidden || polling) return;
  polling = true;
  try {
    await watchLive();
    const changed = await loadLive();
    drawHeader();
    if (changed && ["gpu", "cpu"].includes(currentPage()) && !hardwareFeed) await refresh();
    // A match just started or ended, so the lists are out of date.
    if (changed && ["overview", "pcs", "live"].includes(currentPage())) refresh(); else { drawLive(); await feedLive(); }
    if (hardwareFeed) await hardwareFeed();
  } catch { drawHeader(true); }
  polling = false;
}
const livePanels = () => livePcs().map((p, i) => `<section class="panel playing" data-live="${esc(p.name)}" aria-label="Playing now"><div><div class="muted small">${multiPc() ? esc(p.name) : "Playing now"}</div>${gameLabel(p.now)}<div class="fps"></div></div><div class="chart" id="live-${i}"></div><div class="now"></div><a class="watch" href="${href("live", p.name)}">Watch live →</a></section>`).join("");
function drawLive() {
  livePcs().forEach((p, i) => {
    const el = document.querySelector(`[data-live="${CSS.escape(p.name)}"]`);
    if (!el) return;
    const n = p.now;
    el.querySelector(".fps").innerHTML = `${f0(n.fps)}<small>fps</small>`;
    el.querySelector(".now").innerHTML = [["Game", n.game], ["Server", n.region], ["Longest frame", unit(f1(n.max_frametime_ms), " ms")], ["PC latency", unit(f1(n.pm_pc_latency_ms), " ms")],
      ["GPU hotspot", unit(f0(n.gpu_hotspot), "°")], ["CPU", unit(f0(n.cpu_temp), "°")], ["GPU power", unit(f0(n.gpu_power), " W")]]
      .filter(([, v]) => v && v !== "–").map(([k, v]) => `<span>${k} <b>${k === "Server" ? regionLabel(v) : esc(v)}</b></span>`).join("");
    const series = [line("FPS", p.history.map((r) => [r[0] * 1000, r[1]]), 0)];
    const c = charts.find((c) => c.getDom().id === `live-${i}`);
    if (c) c.setOption({ series }); else chart(`live-${i}`, series, { ticks: 1 });
  });
}

// ---------- views ----------
async function api(path) {
  const r = await fetch(path);
  const j = await r.json().catch(() => ({ error: `HTTP ${r.status}` }));
  if (!r.ok || j.error) throw new Error(j.error || `HTTP ${r.status}`);
  return j;
}
/** The same answer for `ttl` ms, so going back and forth between pages and recordings doesn't download it again. Never change what it returns. */
const apiCache = new Map();
function cachedApi(path, ttl) {
  const hit = apiCache.get(path);
  if (hit && Date.now() - hit.at < ttl) return hit.value;
  const value = api(path);
  apiCache.set(path, { at: Date.now(), value });
  value.catch(() => apiCache.delete(path));
  if (apiCache.size > 30) apiCache.delete(apiCache.keys().next().value);
  return value;
}
const latencyStat = (s, against) => ["PC latency", `${f1(s.pc_latency_ms)}${against ? delta(s.pc_latency_ms, against.pc_latency_ms, false) : ""}`, "ms",
  isNum(s.until_displayed_ms) ? `Frame on screen in ${f1(s.until_displayed_ms)}&nbsp;ms` : ""];
const gpuBusy = (pct) => (isNum(pct) ? `GPU busy ${f0(pct)}%` : "");
const summaryStats = (s, against, recordings = [], linked = false) => stats([
  ["Average FPS", `${f0(s.fps_avg)}${against ? delta(s.fps_avg, against.fps_avg) : ""}`, "", gpuBusy(s.gpu_busy_pct)],
  ["1% low", `${f0(s.fps_1pct_low)}${against ? delta(s.fps_1pct_low, against.fps_1pct_low) : ""}`, "fps", `0.1% low ${f0(s.fps_01pct_low)}`],
  latencyStat(s, against),
  ["GPU hotspot peak", f0(s.gpu_hotspot_max), "°C", linked ? `<a href="${href("cpu", "cpu_temp_max")}">CPU peak ${unit(f0(s.cpu_temp_max), "°C")}</a>` : `CPU peak ${unit(f0(s.cpu_temp_max), "°C")}`],
  ["GPU power", f0(s.gpu_power_avg), "W", linked ? `<a href="${href("cpu", "cpu_power_avg")}">CPU ${unit(f0(s.cpu_power_avg), " W")}</a>` : `CPU ${unit(f0(s.cpu_power_avg), " W")}`],
  ["GPU clock", f0(s.gpu_clock_avg), "MHz", isNum(s.gpu_voltage_avg) ? `Average ${f2(s.gpu_voltage_avg)} V` : ""],
  ...(s.match_count === 0 ? [] : [["Lag spikes", every(s.spikes_per_hour), "", s.worst_gap_ms ? `Longest ${f0(s.worst_gap_ms)} ms` : ""],
  ["Lost packets", f0(s.lost_per_hour), "per hour", `${f0(s.lost_packets)} in all`]]),
], recordings, linked ? METRIC_DESTINATIONS : {});

/** Grouped endpoint uses the same duration-weighted summaries as the rest of the UI. */
function gameBreakdown(games, total) {
  return `<section class="panel game-breakdown"><div class="section-head"><h2>Games <span class="period-note">(${esc(RANGE_NAMES[state.days].toLowerCase())})</span></h2><span class="muted small">Avg</span></div>${[...games].sort((a, b) => b.minutes - a.minutes).map((g) => {
    const pct = total > 0 ? Math.min(100, Math.max(0, g.minutes / total * 100)) : 0;
    return `<div class="game-row">${gameLabel(g)}<div class="game-share"><div class="game-row-meta"><span>${dur(g.minutes)} (${f1(pct)}%)</span></div><div class="proportion" role="img" aria-label="${esc(g.game)}: ${f1(pct)}% of playtime"><i style="width:${pct}%"></i></div></div><span class="game-fps">${f0(g.fps_avg)} <small class="muted">FPS</small></span></div>`;
  }).join("")}</section>`;
}
/** One artwork tile plus a count keeps multi-game sessions readable in compact rows. */
function sessionBadges(s) {
  const names = s.games.join(", ");
  return `<span class="session-game-list" role="img" aria-label="${esc(names)}" title="${esc(names)}">${gameArtwork(sessionArtwork(s, s.games[0]))}${s.games.length > 1 ? `<span class="game-extra" aria-hidden="true">+${s.games.length - 1}</span>` : ""}</span>`;
}
/** A compact entry point; the complete sortable metrics stay in session history. */
function recentSessionsPreview(sessions) {
  return `<section class="panel recent-preview"><div class="section-head"><h2>Recent sessions</h2><button type="button" class="text-btn" id="view-history">View all →</button></div><div class="recent-table"><table><thead><tr><th scope="col" class="l"><span class="sr">Session</span></th><th scope="col"><span class="sr">Games</span></th><th scope="col">Played</th><th scope="col"><span class="label-wide">Recordings</span><abbr class="label-short" title="Recordings">Rec.</abbr></th><th scope="col" class="l">FPS</th></tr></thead><tbody>${sessions.slice(0, 4).map((r) => `<tr data-href="${href("session", r.id)}"><td class="l"><a href="${href("session", r.id)}" aria-label="${esc(when(r.start))} · ${esc(r.games.join(", "))} · ${esc(dur(r.minutes))}" title="${esc(when(r.start))}${multiPc() ? ` · ${esc(r.pc)}` : ""}"><span class="session-date">${day(r.start)}</span><span class="session-time">${clock(r.start)}</span></a></td><td class="l">${sessionBadges(r)}</td><td>${dur(r.minutes)}</td><td>${f0(r.count)}</td><td class="l">${sparkBars(r.matches)}</td></tr>`).join("")}</tbody></table></div></section>`;
}
/** Session identifiers only; summaries always come from the existing session endpoint. */
function sessionIds(recordings, gapMinutes) {
  const current = new Map(), sessions = [];
  for (const m of [...recordings].sort((a, b) => a.start - b.start)) {
    let session = current.get(m.pc);
    if (!session || m.start - session.end > gapMinutes * 60) {
      session = { id: m.id, start: m.start, end: m.end };
      current.set(m.pc, session); sessions.push(session);
    }
    session.end = Math.max(session.end, m.end);
  }
  return sessions.sort((a, b) => b.start - a.start).map((s) => s.id);
}
async function viewOverview() {
  const [d, games] = await Promise.all([api(`/api/overview?${query({ game: state.game })}`), api(`/api/games?${query({ game: state.game })}`)]), s = d.summary;
  const recordings = d.sessions.flatMap((session) => session.matches).sort((a, b) => a.start - b.start).slice(-40);
  return {
    title: "Overview",
    html: `<div class="overview-head">${pageHead("Overview", s.count ? `${recordingCount(s)} · ${dur(s.minutes)} played · ${RANGE_NAMES[state.days]}` : RANGE_NAMES[state.days], filters(d.games))}</div>${livePanels()}
      ${s.count ? summaryStats(s, null, recordings, true) : nothing("No recordings in this range.")}
      ${d.sessions.length ? `<div class="overview-grid">${latestSession(d.sessions[0])}<div class="overview-aside">${gameBreakdown(games.games, s.minutes)}${recentSessionsPreview(d.sessions)}</div></div>` : ""}
      ${d.sessions.length ? `<details class="panel section session-history" id="session-history"><summary>Session history <span class="muted small">All metrics and recordings</span></summary><div class="section-head"><h2>Sessions</h2><span class="small"><a href="#/matches">Matches</a> · <a href="#/play">Play sessions</a></span></div><p class="muted small session-note">${d.sessions.length === 30 ? "Latest 30 sessions. " : ""}A break of ${d.session_gap_min} minutes starts a new session.</p><div id="sessions"></div>${d.sessions.length === 30 ? `<button class="btn more" id="earlier-sessions" type="button">Load earlier sessions</button><p id="history-status" class="small muted" role="status"></p>` : ""}</details>` : ""}`,
    mount() {
      bindFilters(); drawLive();
      if (!d.sessions.length) return;
      sessionChart("c-latest", d.sessions[0]);
      document.getElementById("view-history").onclick = () => {
        const history = document.getElementById("session-history");
        history.open = true;
        history.scrollIntoView({ block: "start", behavior: "auto" });
        history.querySelector("summary").focus({ preventScroll: true });
      };
      document.querySelectorAll(".recent-table tr[data-href]").forEach((tr) => tr.onclick = (e) => {
        if (!e.target.closest("a") && !String(getSelection())) location.hash = tr.dataset.href;
      });
      const drawSessions = (limit = 6) => dataTable(document.getElementById("sessions"), { rows: d.sessions, key: "start", limit, link: (r) => href("session", r.id), cols: [
        { k: "start", label: "Session", l: true, html: (r) => `${day(r.start)}, ${clock(r.start)}<span class="sub">${clock(r.start)}–${clock(r.end)}</span>` }, COL.pc(),
        { k: "games", label: "Games", l: true, v: (r) => r.games.join(), html: sessionGames },
        { k: "minutes", label: "Played", html: (r) => dur(r.minutes) }, { k: "count", label: "Recordings" },
        { k: "trend", label: "FPS by recording", l: true, v: (r) => r.fps_avg, html: (r) => sparkBars(r.matches) },
        COL.fps, COL.low, COL.latency, COL.hotspot, COL.spikes, COL.lost] });
      drawSessions();
      const earlier = document.getElementById("earlier-sessions"), historyStatus = document.getElementById("history-status");
      let remaining;
      if (earlier) earlier.onclick = async () => {
        earlier.disabled = true; historyStatus.textContent = "Loading earlier sessions…";
        try {
          if (!remaining) {
            const all = await api(`/api/matches?${query({ game: state.game })}`), known = new Set(d.sessions.map((s) => s.id));
            remaining = sessionIds(all.matches, d.session_gap_min).filter((id) => !known.has(id));
          }
          const next = remaining.slice(0, 20);
          const older = await Promise.all(next.map((id) => api(`/api/session/${encodeURIComponent(id)}`)));
          if (!earlier.isConnected) return;
          d.sessions.push(...older); remaining.splice(0, next.length); drawSessions(Infinity);
          earlier.hidden = !remaining.length;
          historyStatus.textContent = remaining.length ? `${remaining.length} earlier sessions remaining.` : "All sessions in this range are shown.";
        } catch (e) { historyStatus.textContent = `Couldn’t load earlier sessions: ${e.message}. Try again.`; }
        finally { earlier.disabled = false; }
      };
    },
  };
}
const latestSession = (s) => `<section class="panel latest"><div class="latest-head"><div class="latest-summary">
  <div class="latest-title">${gameArtwork(sessionArtwork(s, s.games[0]))}<h2>Latest session <span aria-hidden="true">—</span> ${esc(s.games.join(", "))}</h2></div>
  <p class="muted small">${day(s.start)}, ${clock(s.start)}–${clock(s.end)} · ${recordingCount(s)} · ${dur(s.minutes)}${multiPc() ? ` · ${esc(s.pc)}` : ""}</p></div>
  <div class="latest-score"><strong>${f0(s.fps_avg)}</strong><span>average FPS</span></div>
  <a class="btn primary" href="${href("session", s.id)}">View session →</a></div>
  <div class="chart" id="c-latest" role="img" aria-label="Average FPS and 1% low for each recording in the latest session"></div>
  <div class="sr">${s.matches.map((m) => `<a href="${matchLink(m)}">${esc(m.game)}, ${when(m.start)}: ${f0(m.fps_avg)} FPS, 1% low ${f0(m.fps_1pct_low)}</a>`).join(" ")}</div></section>`;
/** A tooltip uses the selected recording's real samples and escapes all database text. */
function sessionTooltip(matches, points) {
  const items = Array.isArray(points) ? points : [points], m = matches[items[0]?.dataIndex];
  if (!m) return "";
  return `<div class="chart-tooltip-title">${esc(m.game)}</div><div class="chart-tooltip-sub">${esc(when(m.start))}${multiPc() ? ` · ${esc(m.pc)}` : ""}</div>${items.map((p) => `<div class="chart-tooltip-row"><span class="chart-tooltip-dot" style="background:var(--s${p.seriesIndex === 1 ? 2 : 1})"></span><span>${esc(p.seriesName)}</span><strong>${f0(p.value)} <small>FPS</small></strong></div>`).join("")}`;
}
/** Average and 1% low for each match of a session. Click a bar to open its match. */
function sessionChart(id, s) {
  const ms = s.matches;
  chart(id, [bar("Average FPS", ms.map((m) => m.fps_avg), 0, {itemStyle: {color: barFill(INK.series[0]), borderRadius: [3, 3, 0, 0]}}), bar("1% low", ms.map((m) => m.fps_1pct_low), 1, {itemStyle: {color: barFill(INK.series[1]), borderRadius: [3, 3, 0, 0]}})],
    { x: categories(ms.map((m) => (s.games.length > 1 && ms.length <= 6 ? `${clock(m.start)}\n${m.game}` : clock(m.start)))), fromZero: true, tooltip: {formatter: (points) => sessionTooltip(ms, points)} })
    .on("click", (e) => { if (ms[e.dataIndex]) location.hash = matchLink(ms[e.dataIndex]); });
}
function sparkBars(ms) {
  const max = Math.max(...ms.map((m) => m.fps_avg || 0), 1);
  return `<span class="bars" style="gap:${ms.length > 40 ? 0 : 2}px" role="img" aria-label="Average FPS by match: ${ms.map((m) => f0(m.fps_avg)).join(", ")}">${ms.map((m) => `<i title="${esc(m.game)}, ${clock(m.start)}: ${f0(m.fps_avg)} fps" style="height:${isNum(m.fps_avg) ? Math.max(0, m.fps_avg / max * 100) : 0}%"></i>`).join("")}</span>`;
}

async function viewSession([id]) {
  const s = await api(`/api/session/${encodeURIComponent(id)}`), p = s.previous, ms = s.matches;
  return {
    title: `Session, ${day(s.start)}`, page: "overview",
    html: `${pageHead(day(s.start), [`${clock(s.start)}–${clock(s.end)}`, `${recordingCount(s)}, ${dur(s.minutes)} played`, multiPc() && s.pc, s.games.join(", ")].filter(Boolean).map(esc).join(" · "), "", `<a class="back" href="#/">← Overview</a>`)}
      ${summaryStats(s, p)}
      ${p ? `<p class="muted small" style="margin-top:8px">Percentages compare with <a href="${href("session", p.id)}">${day(p.start)}</a>, the last session with the same games, driver and tuning.</p>` : ""}
      <section class="panel section"><h3>FPS by recording</h3><div class="chart" id="c-session"></div></section>
      <section class="section"><div class="section-head"><h2>Recordings</h2></div><div id="matches"></div></section>`,
    mount() {
      sessionChart("c-session", s);
      dataTable(document.getElementById("matches"), { rows: ms, key: "start", asc: true, link: matchLink, cols: matchColumns() });
    },
  };
}

/** Online matches, or play sessions: everything played without one. */
async function viewRecordings(kind) {
  const d = await api(`/api/matches?${query({ game: state.game, kind })}`), play = kind === "play";
  const title = play ? "Play sessions" : "Matches", count = play ? plural(d.matches.length, "play session") : plural(d.matches.length, "match", "matches");
  const empty = play
    ? "No play sessions in this range. The Windows app records Steam games that Steam lists as single-player, and time in other games outside online matches. Choose other games in its settings."
    : "No online matches in this range.";
  const minutes = d.matches.reduce((sum, m) => sum + (m.minutes || 0), 0);
  return {
    title, page: play ? "play" : "matches",
    html: `${pageHead(title, d.matches.length ? `${count} · ${dur(minutes)} played` : "", filters(d.games, false, false))}${d.matches.length ? `<div id="matches"></div>` : nothing(empty)}`,
    mount() {
      bindFilters();
      if (d.matches.length) dataTable(document.getElementById("matches"), { rows: d.matches, key: "start", link: matchLink, cols: matchColumns(kind), limit: innerWidth <= 1100 ? 15 : 100 });
    },
  };
}

/** How much of each frame the CPU and GPU were busy for, 0 to 1, or null without the data. */
function busyShares(m) {
  const frame = 1000 / m.fps_avg, share = (v) => (isNum(v) && isFinite(frame) && frame > 0 ? Math.min(1, v / frame) : null);
  const gpu = share(m.pm_gpu_busy_ms_avg), cpu = share(m.pm_cpu_busy_ms_avg);
  return gpu == null || cpu == null ? null : { gpu, cpu };
}
/** Which part of the PC held the frame rate back, from how much of each frame it was busy for. */
function bottleneck(m) {
  const b = busyShares(m);
  if (!b) return null;
  const { gpu, cpu } = b;
  const who = gpu >= 0.85 && cpu >= 0.85 ? "CPU and GPU about equally" : gpu >= 0.85 ? "GPU" : cpu >= 0.85 ? "CPU" : "Neither (a frame cap, or a mix)";
  return `${who}. Busy for ${f0(cpu * 100)}% (CPU) and ${f0(gpu * 100)}% (GPU) of each frame`;
}
/** A few plain sentences about the match, from figures already on the page. Each is [tone, text]; nothing is guessed when data is missing. */
function insights(m) {
  const out = [], pct = (v) => `${f0(v * 100)}%`;
  const b = busyShares(m);
  if (b) {
    const { gpu, cpu } = b, busy = `CPU ${pct(cpu)}, GPU ${pct(gpu)} of each frame`;
    if (gpu >= 0.85 && cpu >= 0.85) out.push(["info", `The CPU and GPU were evenly matched: both were busy for almost all of each frame (${busy}).`]);
    else if (gpu >= 0.85) out.push(["info", `The GPU set the frame rate${cpu >= 0.7 ? ", with the CPU not far behind" : ""} (${busy}).`]);
    else if (cpu >= 0.85) out.push(["info", `The CPU or the game set the frame rate${gpu >= 0.7 ? ", with the GPU not far behind" : ""} (${busy}).`]);
    else out.push(["info", `Neither the CPU nor the GPU was busy for most of each frame (${busy}), so something else limited FPS, such as a frame rate cap, V-Sync or the game itself.`]);
  }
  if (isNum(m.gpu_hotspot_max) && m.gpu_hotspot_max >= 100) out.push(["warn", `The GPU hotspot peaked at ${f0(m.gpu_hotspot_max)}°C. Many graphics cards slow down to protect themselves at around 105–110°C.`]);
  if (isNum(m.cpu_temp_max) && m.cpu_temp_max >= 90) out.push(["warn", `The CPU peaked at ${f0(m.cpu_temp_max)}°C, close to where many CPUs slow down to protect themselves.`]);
  if (!isPlay(m) && m.connection === "rough") {
    const rate = perHour(m.spikes, m.minutes);
    out.push(["warn", `The connection was rough${isNum(rate) && rate > 0 ? `, with ${f0(rate)} lag spikes an hour` : ""}${isNum(m.loss_pct) && m.loss_pct >= 1 ? ` and ${f2(m.loss_pct)}% packet loss` : ""}.`]);
  }
  if (isNum(m.fps_avg) && m.fps_avg > 0 && isNum(m.fps_1pct_low)) {
    const ratio = m.fps_1pct_low / m.fps_avg;
    if (ratio < 0.5) out.push(["warn", `Frame times were uneven: the 1% low (${f0(m.fps_1pct_low)} fps) was less than half the average (${f0(m.fps_avg)} fps).`]);
    else if (ratio >= 0.7) out.push(["good", `Frame times were steady: the 1% low (${f0(m.fps_1pct_low)} fps) was ${f0(ratio * 100)}% of the average.`]);
  }
  const st = m.stutters;
  if (st?.method === "per-frame" && st.observed_seconds >= 180) {
    if (st.count === 0) out.push(["good", `No frame stutters in ${f0(st.observed_seconds / 60)} minutes of checked frames.`]);
    else if (st.per_hour >= 30) {
      const cause = st.gpu > st.count / 2 ? ", mostly when the GPU was busy" : st.cpu > st.count / 2 ? ", mostly when the CPU or game was busy" : "";
      out.push(["warn", `Frame stutters were frequent: ${f0(st.per_hour)} an hour${cause}.`]);
    }
  }
  const d = m.display;
  if (d && !d.mixed && isNum(d.refresh_hz) && isNum(m.fps_avg) && m.fps_avg > d.refresh_hz * 1.1)
    out.push(["info", `Average FPS (${f0(m.fps_avg)}) was above the ${f0(d.refresh_hz)} Hz refresh rate. Extra frames can still lower latency, but the screen refreshes ${f0(d.refresh_hz)} times a second.`]);
  const r = d?.range;
  if (r && isNum(r.coverage_pct) && r.coverage_pct >= 50) {
    if (r.below_pct >= 25) out.push(["warn", `FPS was below the monitor’s FreeSync range for ${f0(r.below_pct)}% of checked frame time.`]);
    else if (r.in_range_pct >= 90) out.push(["good", `FPS stayed inside the monitor’s FreeSync range for ${f0(r.in_range_pct)}% of checked frame time.`]);
  }
  // The balance line first, then problems, then the rest; five at most.
  const order = { warn: 0, info: 1, good: 2 };
  return b ? [out[0], ...out.slice(1).sort((x, y) => order[x[0]] - order[y[0]])].slice(0, 5) : out.sort((x, y) => order[x[0]] - order[y[0]]).slice(0, 5);
}
const INSIGHT_LABELS = { warn: "Worth a look", info: "Note", good: "Good" };
const insightsPanel = (m) => {
  const list = insights(m);
  return list.length ? `<section class="panel section insights"><h2>Insights</h2><ul>${list.map(([tone, text]) => `<li class="${tone}"><span class="sr">${INSIGHT_LABELS[tone]}: </span>${esc(text)}</li>`).join("")}</ul>
    <p class="muted small">Worked out from this match’s own figures. <a href="#/help">What the numbers mean</a></p></section>` : "";
};
const pair = (a, b, f, u) => (isNum(a) || isNum(b) ? `${f(a)} / ${f(b)}${u}` : null);
// The app names fans "chip / fan", such as "Nuvoton NCT6701D / Chipset / Disk". Only the fan's own name is shown, unless two share it.
const shortFan = (name) => (name || "").replace(/^.*? \/ /, "");
const fanName = (m, i) => {
  const full = m[`fan_${i}_name`], short = shortFan(full);
  return !full ? `Fan ${i}` : fans(m).some((j) => j !== i && shortFan(m[`fan_${j}_name`]) === short) ? full : short;
};
// The graphics card's fan has its own row and chart, so it is left out here when those have data.
const fans = (m) => Array.from({ length: 8 }, (_, i) => i + 1).filter((i) => (m[`fan_${i}_name`] || isNum(m[`fan_${i}_rpm_avg`]))
  && !(isNum(m.gpu_fan_rpm_avg) && m.gpu && m[`fan_${i}_name`] === `${m.gpu} / GPU Fan`));
function stutterPanel(m) {
  const s = m.stutters;
  if (!s) return `<section class="panel section"><h2>Frame stutters</h2><p class="muted">Not recorded. There wasn’t enough usable frame capture to count stutters in this match.</p></section>`;
  const coverage = s.observed_seconds < 1 ? "Less than 1 second checked" : `${Number.isInteger(s.observed_seconds) ? f0(s.observed_seconds) : f1(s.observed_seconds)} seconds checked`;
  const shortCapture = s.observed_seconds < 180 ? " Short capture; the per-hour rate may be unrepresentative." : "";
  if (s.method === "estimate") return `<section class="panel section"><h2>Slow seconds (estimate)</h2>
    <p><b>${plural(s.count, "slow second")}</b> · ${f1(s.per_hour)} per hour · ${coverage}.</p>
    <p class="muted small">Estimated from each second’s longest frame. This cannot count individual stutters or identify their cause, and is kept separate from measured frame stutters.${shortCapture}</p></section>`;
  return `<section class="panel section"><h2>Frame stutters</h2>
    <p class="muted small" style="margin:4px 0 12px">${coverage} · ${f0(s.observed_frames)} frames checked. Each unusually slow frame counts once. These are separate from network lag spikes.${shortCapture}</p>
    ${stats([["Stutters", f0(s.count), "", `${f1(s.per_hour)} per hour of checked time`],
      ["Likely GPU", f0(s.gpu)], ["Likely CPU / game", f0(s.cpu)], ["Cause unclear", f0(s.unclear)]])}
    <p class="muted small" style="margin-top:10px">Likely causes need a busy-time jump in the same frame; they aren’t proof of the cause. <a href="#/help">How stutters are counted</a></p></section>`;
}
const stutterCompareCols = () => [["stutter", "Stutters / h"], ["slow_seconds", "Slow seconds / h (est.)"]].map(([prefix, label]) => ({
  k: `${prefix}_per_hour`, label, opt: true,
  html: (r) => isNum(r[`${prefix}_per_hour`]) ? `${f1(r[`${prefix}_per_hour`])}<span class="sub">${r[`${prefix}_observed_seconds`] < 1 ? "&lt;1" : f0(r[`${prefix}_observed_seconds`])}s checked · ${plural(r[`${prefix}_matches`], "match", "matches")}</span>` : "–",
}));
function matchFacts(m) {
  return facts([
    ["Held back by", bottleneck(m)],
    ["Frame time", unit(f2(1000 / m.fps_avg), " ms")], ["GPU busy", unit(f2(m.pm_gpu_busy_ms_avg), " ms")], ["CPU busy", unit(f2(m.pm_cpu_busy_ms_avg), " ms")],
    ["Dropped frames", isNum(m.pm_dropped) ? `${f0(m.pm_dropped)} of ${f0(m.pm_frames)}` : null], ["Displayed FPS", f0(m.fps_displayed_avg)], ["Present mode", m.pm_present_mode_mode],
    ["Display latency", unit(f1(m.pm_display_latency_avg), " ms")], ["Until displayed", unit(f1(m.pm_until_displayed_ms_avg), " ms")],
    ["Render to present", unit(f2(m.pm_render_present_latency_ms_avg), " ms")], ["GPU latency", unit(f2(m.pm_gpu_latency_ms_avg), " ms")],
    ["Mouse click to display, average", unit(f1(m.pm_click_to_photon_latency_ms_avg), " ms")], ["Keyboard or mouse to display, average", unit(f1(m.pm_all_input_to_photon_latency_ms_avg), " ms")],
    ["GPU hotspot, average / peak", pair(m.gpu_hotspot_avg, m.gpu_hotspot_max, f0, "°C")], ["CPU, average / peak", pair(m.cpu_temp_avg, m.cpu_temp_max, f0, "°C")],
    ["GPU power, average", unit(f0(m.gpu_power_avg), " W")], ["CPU power, average", unit(f0(m.cpu_power_avg), " W")],
    ["GPU clock, average / max", pair(m.gpu_clock_avg, m.gpu_clock_max, f0, " MHz")], ["GPU memory clock", unit(f0(m.gpu_mem_clock_avg), " MHz")], ["CPU effective clock", unit(f0(m.cpu_clock_eff_avg), " MHz")],
    ["GPU voltage, average / max", pair(m.gpu_voltage_avg, m.gpu_voltage_max, f2, " V")], ["CPU VID, average / max", pair(m.cpu_vid_max_avg, m.cpu_vid_max_max, f2, " V")],
    ["GPU fan, average / max", pair(m.gpu_fan_rpm_avg, m.gpu_fan_rpm_max, f0, " rpm")],
    ["Server", isPlay(m) ? null : m.server], ["Hosting", [m.region_provider, m.region_code].filter(Boolean).join(", ")], ["Times packets were lost", f0(m.loss_events)],
    ["Packet loss", unit(f2(m.loss_pct), "%")], ["Times this PC froze", isNum(m.pc_freezes) ? f0(m.pc_freezes) : null],
    ["Ping, average", m.ping_samples > 0 ? `${f0(m.ping_sum_ms / m.ping_samples)} ms` : null],
  ]);
}
const knownFlag = (v, yes = "On", no = "Off") => v === true ? yes : v === false ? no : "Not recorded";
/** Display settings describe the output, not the game's internal render resolution. */
function displayPanel(m) {
  const d = m.display;
  if (!d) return `<section class="panel section"><h2>Display and sync</h2><p class="muted">Not recorded by this version of the Windows app.</p></section>`;
  const range = d.range;
  return `<section class="panel section"><h2>Display and sync</h2>
    <p class="muted small">${esc(d.scope || "Most frequently sampled output settings")}. The game’s render resolution and graphics quality can differ.</p>
    ${d.mixed ? `<p class="note">The output, mode or HDR state changed during this recording. ${d.limited ? "Only a limited summary is available." : "The settings below describe the most frequently sampled configuration."}</p>` : ""}
    ${d.limited ? `<p class="note">There were too many output changes to keep a complete summary. These settings describe the tracked samples; use a shorter recording for comparisons.</p>` : ""}
    ${facts([
      ["Output resolution", d.width && d.height ? `${d.width} × ${d.height}` : "Not recorded"],
      ["Output refresh rate", isNum(d.refresh_hz) ? `${f2(d.refresh_hz)} Hz` : "Not recorded"],
      ["Windows HDR", knownFlag(d.hdr)],
      ["Windows Advanced Color", knownFlag(d.advanced_color_enabled)],
      ["Game window", d.game_window_width && d.game_window_height ? `${d.game_window_width} × ${d.game_window_height}` : "Not recorded"],
      ["FreeSync supported", knownFlag(d.freesync_supported, "Yes", "No")],
      ["FreeSync enabled at recording start", knownFlag(d.freesync_enabled)],
      ["G-Sync / other VRR", "Not recorded"],
      ["VRR active during gameplay", "Not measured"],
      ["Monitor-advertised FreeSync range", isNum(d.vrr_min_hz) && isNum(d.vrr_max_hz) ? `${f2(d.vrr_min_hz)}–${f2(d.vrr_max_hz)} Hz` : "Not recorded"],
      ["V-Sync request", d.vsync_request || "Not recorded"],
      ["Frame rate limit", d.frame_limit || "Not recorded"],
      ["Display capture", d.status], ["FreeSync capture", d.freesync_status],
    ])}
    ${range ? `<p><b>${f1(range.in_range_pct)}% of checked frame time inside the FreeSync range${d.mixed ? " (across sampled monitors and modes)" : ""}</b> · ${f1(range.observed_seconds)} seconds checked${isNum(range.coverage_pct) ? ` (${f1(range.coverage_pct)}% of captured frame time)` : ""}.</p>
      <p class="muted small">${f1(range.below_pct)}% below · ${f1(range.above_pct)}% above. Each eligible frame is checked against its monitor’s advertised range. Driver range overrides and low frame rate compensation aren’t measured.</p>` : `<p class="muted">Time inside the FreeSync range: not recorded.</p>`}
    <p class="muted small">Support, enabled status and actual VRR activity are different. FPS inside the range does not prove VRR was active; low frame rate compensation can operate below it. A V-Sync request does not establish the driver’s effective setting. <a href="#/help">What these measurements mean</a></p>
    </section>`;
}
function pcFacts(m) {
  return facts([["GPU", m.gpu], ["GPU driver", m.gpu_driver], ["CPU", m.cpu], ["Cores / threads", m.cpu_cores && m.cpu_threads ? `${m.cpu_cores} / ${m.cpu_threads}` : null], ["Memory", m.ram_gb ? `${m.ram_gb} GB usable` : null],
    ["Windows", m.windows], ["Power plan", m.power_plan], ["Tuning tools installed", m.tools_installed], ["Tuning tools running", m.tools_running], ["Sensors", m.sensors_status],
    ["Tuning profile", m.profile === "unlabelled" ? null : m.profile], ["AMD tuning status", m.tuning_status], ["Tuned GPU", m.tuning_gpu], ["AMD factory settings", m.tuning_factory], ["AMD preset", m.tuning_preset],
    ["Automatic GPU undervolt", m.tuning_auto_uv], ["Automatic GPU overclock", m.tuning_auto_oc], ["Automatic VRAM overclock", m.tuning_auto_vram_oc],
    ["Set voltage or offset (mV)", m.tuning_voltage_mv], ["Default voltage or offset (mV)", m.tuning_default_voltage_mv],
    ["Set max GPU frequency or offset (MHz)", m.tuning_max_frequency_mhz], ["Default max GPU frequency or offset (MHz)", m.tuning_default_max_frequency_mhz],
    ["Set max VRAM frequency (MHz)", m.tuning_vram_max_mhz], ["Default max VRAM frequency (MHz)", m.tuning_default_vram_max_mhz],
    ["VRAM timing", m.tuning_memory_timing], ["Set power limit (%)", m.tuning_power_limit_pct], ["Default power limit (%)", m.tuning_default_power_limit_pct],
    ...fans(m).map((i) => [`${fanName(m, i)}, average / peak`, pair(m[`fan_${i}_rpm_avg`], m[`fan_${i}_rpm_max`], f0, " rpm")]),
    ["PlayScope app version", m.collector_version], ["Sensor read time, average / max", pair(m.sensor_poll_ms_avg, m.sensor_poll_ms_max, f1, " ms")]]);
}

/** The per-second charts, for a finished match or one in progress. Each is [title, what it shows, series, options]. */
function timePanels(s, { anySpikes, anyLost, fanList = [], fanName = String, play = false }) {
  const t = (s.t || []).map((x) => x * 1000);
  const has = (k) => (s[k] || []).some(isNum);
  const col = (k) => (s[k] || []).map((v, i) => [t[i], isNum(v) ? v : null]);
  const lines = (list) => list.filter(([, k]) => has(k)).map(([name, k, slot]) => line(name, col(k), slot));
  const display = has("pm_display_latency") ? ["Display latency", "pm_display_latency", 1] : ["Until displayed", "pm_until_displayed_ms", 1];
  // The height of a bar is how long updates stopped for. Seconds without one stay empty.
  const gaps = (kind) => t.map((x, i) => [x, s[kind]?.[i] ? s.max_rx_gap_ms?.[i] ?? null : null]);
  const froze = (s.pc_freeze || []).some(Boolean);
  return [
    ["Frame rate (fps)", "", lines([["FPS", "fps", 0]]), { wide: true }],
    ["Lag spikes (ms)", `Each bar is a moment the game server went quiet. Taller means longer.${froze ? " Moments when this PC froze are shown separately and aren’t counted." : ""}`,
      anySpikes || froze ? [bar("Server quiet for", gaps("spike"), 3, { barWidth: 3, barGap: "-100%" }), ...(froze ? [bar("This PC froze", gaps("pc_freeze"), 1, { barWidth: 3 })] : [])] : [], { wide: true, fromZero: true }],
    ["Frame time (ms)", "Whichever of CPU or GPU sits closest to frame time is holding the frame rate back.", lines([["Frame time", "pm_between_presents_ms", -1], ["GPU busy", "pm_gpu_busy_ms", 0], ["CPU busy", "pm_cpu_busy_ms", 1]]), { digits: 2 }],
    ["Longest frame each second (ms)", "Tall peaks show long frames; the stutter counts below use the surrounding frame times.", lines([["Longest frame", "max_frametime_ms", 0]]), { digits: 1, fromZero: true }],
    ["Frame stutters each second", "Each unusually slow frame counts once; possible causes use busy-time changes in the same frame.",
      has("stutter_count") ? [["Likely GPU", "stutter_gpu", 0], ["Likely CPU / game", "stutter_cpu", 1], ["Cause unclear", "stutter_unclear", 3]]
        .filter(([, k]) => has(k)).map(([name, k, slot]) => bar(name, col(k), slot, { stack: "stutters" })) : [], { fromZero: true }],
    ["Slow seconds (estimate)", "A slow second may contain several stutters. This estimate cannot identify the cause.",
      has("slow_second_estimate") ? [bar("Slow second", col("slow_second_estimate"), 3)] : [], { fromZero: true }],
    ["Latency (ms)", "", lines([["PC latency", "pm_pc_latency_ms", 0], display, ["Render to present", "pm_render_present_latency_ms", 2], ["GPU latency", "pm_gpu_latency_ms", 3]]), { digits: 1 }],
    ["Temperature (°C)", "", lines([["GPU core", "gpu_temp", 0], ["CPU", "cpu_temp", 1], ["GPU hotspot", "gpu_hotspot", 3]]), {}],
    ["Power (W)", "", lines([["GPU", "gpu_power", 0], ["CPU", "cpu_power", 1]]), { fromZero: true }],
    ["Load (%)", "", lines([["GPU", "gpu_load", 0], ["CPU", "cpu_load", 1]]), { fromZero: true }],
    ["Clock speed (MHz)", "", lines([["GPU", "gpu_clock", 0], ["CPU, effective", "cpu_clock_eff", 1]]), {}],
    ["GPU voltage (V)", "", lines([["GPU voltage", "gpu_voltage", 0]]), { digits: 3 }],
    ["Packets from the server (per second)", "", lines([["Packets", "rx_pps", 0]]), { fromZero: true }],
    ["Lost packets (per second)", "", anyLost ? [bar("Lost packets", col("lost_packets").map(([x, v]) => [x, v || null]), 3, { barWidth: 3 })] : [], { fromZero: true }],
    // One panel per fan group of four, so a colour is never reused within a chart.
    ...[0, 4].map((from) => ["Fans (rpm)", "", lines(fanList.slice(from, from + 4).map((i, n) => [fanName(i), `fan_${i}_rpm`, n])), {}]),
    ["GPU fan (rpm)", "", lines([["GPU fan", "gpu_fan_rpm", 0]]), {}],
  ].filter(([title, , series]) => series.length && !(play && ["Lag spikes (ms)", "Packets from the server (per second)", "Lost packets (per second)"].includes(title)));
}
const panelGrid = (panels) => `<div class="charts">${panels.map(([title, sub, , o], i) => `<section class="panel${o.wide ? " wide" : ""}"><h3>${title}</h3>${sub ? `<p>${sub}</p>` : ""}<div class="chart" id="c-${i}"></div></section>`).join("")}</div>`;

async function viewMatch([id]) {
  const { match: m, series: s } = await api(`/api/match/${encodeURIComponent(id)}`);
  const panels = timePanels(s, { play: isPlay(m), anySpikes: m.spikes, anyLost: m.lost_packets, fanList: fans(m), fanName: (i) => fanName(m, i) });
  const spikeRate = perHour(m.spikes, m.minutes);
  return {
    title: `${m.game}, ${day(m.start)}`, page: recordingsPage(m),
    html: `${pageHead(`${isPlay(m) ? "Play session: " : ""}${gameLabel(m, true)}${m.region ? ` in ${regionLabel(m.region)}` : ""}`, [`${day(m.start)}, ${clock(m.start)}–${clock(m.end)}`, dur(m.minutes), multiPc() && m.pc, m.version && m.version !== NO_VERSION && `Version ${m.version}`, `Driver ${m.gpu_driver}`, m.profile !== "unlabelled" && m.profile].filter(Boolean).map(esc).join(" · "), "", `<a class="back" href="#/${recordingsPage(m)}">← ${isPlay(m) ? "Play sessions" : "Matches"}</a>`)}
      ${stats([["Average FPS", f0(m.fps_avg), "", gpuBusy(isNum(m.fps_avg) && isNum(m.pm_gpu_busy_ms_avg) ? Math.min(100, (m.fps_avg * m.pm_gpu_busy_ms_avg) / 10) : null)], ["1% low", f0(m.fps_1pct_low), "fps", `0.1% low ${f0(m.fps_01pct_low)}`],
        latencyStat({ pc_latency_ms: m.pm_pc_latency_ms_avg, until_displayed_ms: m.pm_until_displayed_ms_avg }),
        ["GPU hotspot peak", f0(m.gpu_hotspot_max), "°C", `CPU peak ${unit(f0(m.cpu_temp_max), "°C")}`],
        ...(isPlay(m) ? [] : [["Connection", rating(m.connection), "", isNum(m.loss_pct) ? `${f2(m.loss_pct)}% packet loss` : `${f0(m.lost_packets)} lost packets`],
        ["Lag spikes", every(spikeRate), "", m.spikes ? `${f0(m.spikes)} in all, longest ${f0(m.worst_spike_ms)} ms` : ""]])])}
      ${insightsPanel(m)}
      ${displayPanel(m)}
      ${stutterPanel(m)}
      ${panels.length ? `<div class="section-head" style="margin:20px 0 -6px"><span class="muted small">Drag across a chart to zoom in on all of them.</span><button type="button" class="btn" id="zoom-reset" hidden>Reset zoom</button></div>
      ${panelGrid(panels)}` : `<p class="empty">No per-second data was uploaded for this match.</p>`}
      <section class="panel section"><h3 style="margin-bottom:8px">${isPlay(m) ? "Play session" : "Match"} details</h3>${matchFacts(m)}</section>
      <section class="panel" style="margin-top:16px"><h3 style="margin-bottom:8px">PC at recording start</h3>${pcFacts(m)}</section>
      <details class="panel"><summary>Every PresentMon metric</summary><div id="raw"></div></details>`,
    mount() {
      const x = { min: s.t?.[0] * 1000, max: s.t?.at(-1) * 1000 }; // same extent everywhere, so linked zooms line up
      const list = panels.map(([, , series, { wide, ...o }], i) => chart(`c-${i}`, series, { x, ...o }));
      if (list.length) linkZoom(list, document.getElementById("zoom-reset"));
      dataTable(document.getElementById("raw"), { rows: rawMetrics(s), key: "name", asc: true, empty: "No PresentMon data for this match. PresentMon.exe was not installed, or the game showed no frames.", cols: [
        { k: "name", label: "Metric", l: true }, { k: "mean", label: "Mean", html: (r) => r.text ? esc(r.text) : f2(r.mean) }, { k: "min", label: "Lowest second", html: (r) => f2(r.min) }, { k: "max", label: "Highest", html: (r) => f2(r.max) }, { k: "unit", label: "Unit", l: true }] });
    },
  };
}
/** Adds newer seconds to what is already held and drops those before `from`. A metric missing from either part is a gap. */
function appendSeries(held, newer, from) {
  const a = held.t || [], b = newer.t || [], skip = a.filter((t) => t < from).length;
  return Object.fromEntries([...new Set([...Object.keys(held), ...Object.keys(newer)])].map((k) =>
    [k, [...(held[k] || a.map(() => null)).slice(skip), ...(newer[k] || b.map(() => null))]]));
}
const LIVE_SPANS = [["2", "2 min"], ["10", "10 min"], ["30", "30 min"]];
const liveSeries = (name, since = 0) => api(`/api/live/series?${new URLSearchParams({ pc: name, minutes: state.liveSpan, since })}`);
let feed = null; // what the Live page is showing; mount() replaces it
async function viewLive([name]) {
  await loadLive();
  drawHeader();
  const playing = name ? state.live : livePcs(), p = name ? playing.find((p) => p.name === name) : playing[0];
  const tabs = playing.length > 1 || (playing.length && !p) ? `<div class="seg" role="group" aria-label="PC">${playing.map((o) => `<a href="${href("live", o.name)}" ${o === p ? 'aria-current="true"' : ""}>${esc(o.name)}</a>`).join("")}</div>` : "";
  if (!p) {
    const last = (await api(`/api/matches?${new URLSearchParams({ days: "all", pc: name || state.pc })}`)).matches[0];
    return { title: "Live", html: `${pageHead("Live", "", tabs)}<div class="empty"><p>${name ? `${esc(name)} isn’t recording a game.` : "No recording in progress."} This page starts by itself when one begins.</p>
      ${last ? `<p>Last ${isPlay(last) ? "play session" : "match"}: <a href="${matchLink(last)}">${esc(last.game)}${last.region ? ` in ${regionLabel(last.region)}` : ""}, ${when(last.start)}</a></p>` : ""}</div>`, mount() {} };
  }
  const d = await liveSeries(p.name), next = { name: p.name, server: d.server, kind: d.session_kind, game: d.game, start: d.session_start_unix, series: d.series, arrived: Date.now() };
  return {
    title: `Live: ${p.now.game}`,
    html: `${pageHead(`${gameLabel(p.now, true)}${p.now.region ? ` in ${regionLabel(p.now.region)}` : ""}`, `<span id="live-state"></span>`, `<div class="controls">${tabs}<div class="seg" id="live-span" role="group" aria-label="Time shown">${LIVE_SPANS.map(([v, l]) => `<button type="button" data-v="${v}" aria-pressed="${state.liveSpan === v}">${l}</button>`).join("")}</div></div>`)}
      <div id="live-body"></div>`,
    mount() {
      feed = next;
      feed.el = document.getElementById("live-body");
      document.querySelectorAll("#live-span button").forEach((b) => { b.onclick = () => { state.liveSpan = b.dataset.v; store("liveSpan", b.dataset.v); refresh(); }; });
      drawFeed();
    },
  };
}
const sameRecording = (held, fresh) => held.server === fresh.server && held.kind === fresh.session_kind && held.game === fresh.game && held.start === fresh.session_start_unix;
/** Fetches only the seconds that are new. Runs on every poll while the Live page is open. */
async function feedLive() {
  const f = feed;
  if (!f?.el.isConnected) return;
  const held = f.series.t || [], d = await liveSeries(f.name, held.at(-1) || 0);
  if (f !== feed || !f.el.isConnected) return; // moved on while this was loading
  const fresh = d.series.t || [];
  if (fresh.length) {
    if (held.length && (!sameRecording(f, d) || fresh[0] - held.at(-1) > 60)) return refresh(); // a new match
    Object.assign(f, { server: d.server, kind: d.session_kind, game: d.game, start: d.session_start_unix, series: appendSeries(f.series, d.series, fresh.at(-1) - state.liveSpan * 60), arrived: Date.now() });
  }
  drawFeed(fresh.length > 0);
}
function liveStats(s, play = false) {
  const list = (k) => (s[k] || []).filter(isNum), sum = (k) => list(k).reduce((a, b) => a + b, 0), now = (k) => list(k).at(-1);
  const t = s.t || [], span = t.length ? t.at(-1) - t[0] + 1 : 0, shown = `In the last ${span < 60 ? `${span}s` : dur(span / 60)}`, fps = list("fps");
  return stats([["FPS", f0(now("fps")), "", fps.length ? `Average ${f0(sum("fps") / fps.length)}` : ""], ["PC latency", f1(now("pm_pc_latency_ms")), "ms"],
    ["GPU hotspot", f0(now("gpu_hotspot")), "°C", `CPU ${unit(f0(now("cpu_temp")), "°C")}`],
    ...(play ? [] : [["Lag spikes", f0(sum("spike")), "", shown], ["Lost packets", f0(sum("lost_packets")), "", shown]])]);
}
function drawFeed(changed = true) {
  const f = feed, quiet = Math.round((Date.now() - f.arrived) / 1000);
  document.getElementById("live-state").innerHTML = quiet > 10 ? `Waiting for data from ${esc(f.name)}. Last update ${quiet}s ago.` : `<span class="rating smooth">Live from ${esc(f.name)}</span>`;
  if (!changed) return;
  const s = f.series, panels = timePanels(s, { play: f.kind === "play", anySpikes: true, anyLost: true }), shape = panels.map(([title, , series]) => title + series.map((l) => l.name)).join();
  if (f.shape !== shape) { // a metric appeared or went away
    (f.charts || []).forEach((c) => { c.dispose(); charts.splice(charts.indexOf(c), 1); });
    f.el.innerHTML = `<div id="live-stats"></div>${panelGrid(panels)}`;
    f.charts = panels.map(([, , series, { wide, ...o }], i) => chart(`c-${i}`, series, o));
    f.shape = shape;
  }
  document.getElementById("live-stats").innerHTML = liveStats(s, f.kind === "play");
  const end = (s.t?.at(-1) || 0) * 1000, x = { min: Math.max((s.t?.[0] || 0) * 1000, end - state.liveSpan * 60000), max: end };
  f.charts.forEach((c, i) => c.setOption({ xAxis: x, series: panels[i][2] }));
}
/** All PresentMon columns, straight from the data (whatever this PresentMon version reports). */
function rawMetrics(s) {
  const nice = (k) => k.replace(/^pm_/, "").replace(/_ms$/, "").replace(/_/g, " ").replace(/\b(gpu|cpu|pc)\b/g, (x) => x.toUpperCase());
  return Object.keys(s).filter((k) => k.startsWith("pm_") && !k.endsWith("_max")).flatMap((k) => {
    const v = s[k].filter(isNum), name = nice(k);
    if (v.length) {
      const peaks = (s[`${k}_max`] || []).filter(isNum);
      const most = (list, pick) => list.reduce((a, b) => pick(a, b));
      return [{ name, mean: v.reduce((a, b) => a + b, 0) / v.length, min: most(v, Math.min), max: most(peaks.length ? peaks : v, Math.max), unit: /_ms$|latency/.test(k) ? "ms" : "" }];
    }
    const count = {};
    s[k].forEach((x) => { if (typeof x === "string") count[x] = (count[x] || 0) + 1; });
    const top = Object.entries(count).sort((a, b) => b[1] - a[1])[0];
    return top ? [{ name, text: top[0], unit: "most common" }] : [];
  });
}

async function viewGames() {
  const d = await api(`/api/games?${query()}`);
  return {
    title: "Games",
    html: `${pageHead("Games", "", `<div class="controls"><div class="seg" id="axis" role="group" aria-label="Chart spacing">${[["matches", "Recording by recording"], ["time", "By date"]].map(([v, l]) => `<button type="button" data-v="${v}" aria-pressed="${state.gameAxis === v}">${l}</button>`).join("")}</div></div>${filters()}`)}
      ${d.games.length ? d.games.map((g, i) => `<section class="section"${i ? "" : ` style="margin-top:0"`}><div class="section-head"><h2>${gameLabel(g, true)}</h2><span class="muted small">${recordingCount(g)}, ${dur(g.minutes)}, last played ${day(g.last)} · ${g.versions > 1 ? `<a href="${href("compare", "version", g.game)}">Compare versions</a> · ` : ""}<a href="${href("compare", "driver", g.game)}">Compare drivers</a></span></div>
        ${summaryStats(g)}<div class="panel" style="margin-top:12px"><h3>FPS by recording</h3><div class="chart" id="g-${i}"></div></div></section>`).join("") : nothing("No recordings in this range.")}`,
    mount() {
      bindFilters();
      document.querySelectorAll("#axis button").forEach((b) => b.onclick = () => { state.gameAxis = b.dataset.v; store("gameAxis", state.gameAxis); refresh(); });
      d.games.forEach((g, i) => { const { series, ...o } = gameTrend(g, d.session_gap_min); chart(`g-${i}`, series, o); });
    },
  };
}
/** Where a game's version changed, oldest first: the first recording of each new version. Unrecorded versions are skipped. */
function versionChanges(rows) {
  const out = [];
  let last;
  rows.forEach((r, i) => {
    const v = r[4];
    if (!v || v === NO_VERSION) return;
    if (v !== last) out.push({ index: i, start: r[0], version: v });
    last = v;
  });
  return out;
}
function gameTrend(g, gapMinutes, mode = state.gameAxis) {
  const rows = [...g.trend].sort((a, b) => a[0] - b[0]), byDate = mode === "time";
  const dots = { showSymbol: true, symbolSize: 6, sampling: undefined };
  const data = (i) => (byDate ? trendPoints(rows, i, gapMinutes * 60) : rows.map((r) => r[i]));
  // A dashed line where each version was first played, so a change in FPS after an update is easy to see.
  const marks = versionChanges(rows).map((c) => ({ xAxis: byDate ? c.start * 1000 : c.index, label: { formatter: c.version } }));
  const markLine = marks.length ? { silent: true, symbol: "none", lineStyle: { color: INK.muted, type: "dashed", width: 1, opacity: .6 },
    label: { position: "end", distance: 4, color: INK.muted, fontSize: 11 }, data: marks } : undefined;
  return { series: [line("Average", data(1), 0, { ...dots, markLine }), line("1% low", data(2), 1, dots)], x: byDate ? {} : categories(rows.map((r) => when(r[0]))),
    ...(marks.length ? { grid: { left: 4, right: 12, top: 50, bottom: 4, containLabel: true } } : {}) };
}
/** Breaks the line wherever there was a longer pause than a session gap. */
function trendPoints(rows, index, gap) {
  return rows.flatMap((r, i) => {
    const end = i ? rows[i - 1][3] ?? rows[i - 1][0] : r[0];
    return [...(r[0] - end > gap ? [[end * 1000 + 1, null]] : []), [r[0] * 1000, r[index]]];
  });
}

const findingText = (r) => `<p><b>${esc(r.game)}</b> loses far more packets in <b>${regionLabel(r.region)}</b>: ${f0(r.lost_per_hour)} an hour, against ${f0(r.finding.lost_per_hour)} in ${regionLabel(r.finding.region)} (${r.count} and ${r.finding.count} matches).${r.finding.worst_match_share >= 33 ? ` One match accounts for ${r.finding.worst_match_share}% of that, but it still stands out without it.` : ""}</p>`;
async function viewNetwork() {
  const d = await api(`/api/network?${query({ game: state.game, ...state.rules })}`), found = d.regions.filter((r) => r.finding);
  return {
    title: "Network",
    html: `${pageHead("Network", "", filters(d.games, true))}
      ${d.regions.length ? `${found.length ? `<div class="note">${found.map(findingText).join("")}</div>` : ""}
      <section><div class="section-head"><h2>Regions</h2><span class="muted small">A lag spike is a moment the game server goes quiet. <a href="#/help">More</a></span></div><div id="regions"></div></section>
      <section class="section"><div class="section-head"><h2>Servers</h2><div class="controls"><label class="check"><input type="checkbox" id="flagged"> Only ones to watch</label><input type="search" id="search" aria-label="Find a server" placeholder="IP, game or region"></div></div><div id="servers"></div></section>
      <details class="panel"><summary>Repeat-problem thresholds</summary><form id="rules" class="controls">
        <label>Matches, at least<input name="minimum" type="number" min="3" max="100" value="${esc(state.rules.minimum)}" required></label>
        <label>Lag spikes per hour<input name="spikes" type="number" min="1" max="1000000" value="${esc(state.rules.spikes)}" required></label>
        <label>Lost packets per hour<input name="loss" type="number" min="1" max="1000000" value="${esc(state.rules.loss)}" required></label><button class="btn">Apply</button></form>
        <p class="muted small" style="margin-top:10px">A server is marked as a repeat problem when two-thirds of its matches pass one of these. This doesn’t change the advice column. <a href="#/help">How the advice works</a></p></details>` : nothing("No servers recorded in this range.")}`,
    mount() {
      bindFilters();
      if (!d.regions.length) return;
      dataTable(document.getElementById("regions"), { rows: d.regions, key: "lost_per_hour", cols: [
        { k: "region", label: "Region", l: true, html: (r) => regionLabel(r.region || "Unknown") }, { k: "game", label: "Game", l: true }, { k: "count", label: "Matches" },
        { k: "rough", label: "Rough matches", v: (r) => (r.rated ? r.rough / r.rated : null), html: (r) => (r.rated ? `${r.rough} of ${r.rated}` : "–") },
        COL.spikes, COL.lost, COL.loss, COL.ping, COL.worst, COL.fps, { k: "servers", label: "Servers", sm: false }, COL.last] });
      const search = document.getElementById("search"), flagged = document.getElementById("flagged");
      const draw = () => {
        const needle = search.value.trim().toLowerCase();
        const rows = d.servers.filter((s) => (!flagged.checked || ["watch", "avoid"].includes(s.assessment.status) || s.flag_reasons.length) && `${s.server_ip} ${s.game} ${s.region}`.toLowerCase().includes(needle));
        dataTable(document.getElementById("servers"), { rows, key: "advice", limit: 10, empty: "No servers match.", link: (s) => href("server", s.game, s.server_ip), cols: [
          { k: "server_ip", label: "Server", l: true }, { k: "game", label: "Game", l: true }, { k: "region", label: "Region", l: true, html: (s) => regionLabel(s.region || "Unknown") },
          { k: "advice", label: "Advice", l: true, v: serverConcern, html: (s) => `${verdict(s.assessment)}${s.flag_reasons.length ? `<span class="sub">${s.flag_reasons.map(esc).join(", ")}</span>` : ""}` },
          { k: "count", label: "Matches" }, COL.spikes, COL.lost, COL.loss, COL.ping, COL.worst, COL.last] });
      };
      search.oninput = draw; flagged.onchange = draw; draw();
      document.getElementById("rules").onsubmit = (e) => {
        e.preventDefault();
        for (const [k, name] of [["minimum", "networkMinimum"], ["spikes", "networkSpikes"], ["loss", "networkLoss"]]) { state.rules[k] = e.target.elements[k].value; store(name, state.rules[k]); }
        refresh();
      };
    },
  };
}
/** Worst first: the advice decides, then repeat problems, then how many matches back it up. Missing ping never counts against a server. */
const serverConcern = (s) => s.assessment.priority * 1e6 + (s.flag_reasons?.length || 0) * 1e5 + Math.min(s.count, 9999);

async function viewServer([game, ip]) {
  const d = await api(`/api/network?${query({ game, ...state.rules })}`);
  const s = d.servers.find((x) => x.server_ip === ip), a = s?.assessment, back = `<a class="back" href="#/network">← Network</a>`;
  if (!s) return { title: ip, page: "network", html: `${pageHead(esc(ip), esc(game), filters(null, true), back)}<p class="empty">No matches on this server in this range.</p>`, mount: bindFilters };
  return {
    title: ip, page: "network",
    html: `${pageHead(esc(ip), [esc(game), regionLabel(s.region || "Unknown region"), esc(s.region_provider)].filter(Boolean).join(" · "), filters(null, true), back)}
      <div class="note"><p><b>${verdict(a)}</b></p>${a.reasons.map((r) => `<p>${esc(r)}</p>`).join("")}${s.flag_reasons.map((r) => `<p>${esc(r)}</p>`).join("")}</div>
      ${stats([["Matches", f0(s.count), "", `${plural(s.sessions, "session")}, ${dur(s.minutes)}`], ["Lag spikes", every(s.spikes_per_hour), "", s.worst_gap_ms ? `Longest ${f0(s.worst_gap_ms)} ms` : ""], ["Lost packets", f0(s.lost_per_hour), "per hour"],
        ["Packet loss", f2(s.network_metrics.loss_pct), "%", s.network_metrics.loss_pct == null ? "Not recorded" : "Estimated"], ["Ping", f0(s.network_metrics.ping_ms), "ms", s.network_metrics.ping_ms == null ? "Not recorded" : `${f0(s.network_metrics.ping_coverage_pct)}% of pings answered`]])}
      <section class="section"><div class="section-head"><h2>${s.count > 10 ? "Latest 10 matches" : "Matches"}</h2></div><div id="matches"></div></section>
      ${a.peer_matches.length ? `<section class="section"><div class="section-head"><h2>Compared with other servers</h2></div><div id="peers"></div></section>` : ""}`,
    mount() {
      bindFilters();
      const started = { k: "start", label: "Started", l: true, html: (m) => when(m.start) };
      dataTable(document.getElementById("matches"), { rows: s.recent_matches, key: "start", link: matchLink, cols: [started, COL.pc(), { k: "minutes", label: "Length", html: (m) => dur(m.minutes) },
        { k: "connection", label: "Connection", l: true, opt: true, html: (m) => rating(m.connection) }, { k: "spikes", label: "Lag spikes", opt: true, v: (m) => perHour(m.spikes, m.minutes), html: (m) => every(perHour(m.spikes, m.minutes)) }, { k: "lost_packets", label: "Lost packets", opt: true, html: (m) => f0(m.lost_packets) }, COL.fps] });
      if (a.peer_matches.length) dataTable(document.getElementById("peers"), { rows: a.peer_matches, key: "start", link: matchLink, cols: [started, { k: "server_ip", label: "Server", l: true }, { k: "loss_pct", label: "Packet loss", html: (m) => `${f2(m.loss_pct)}%` }] });
    },
  };
}

const BY = { driver: ["Driver", "driver"], profile: ["Tuning profile", "tuning profile"], pc: ["PC", "PC"], version: ["Game version", "game version"] };
/** Keeps the chosen baseline while it is available, otherwise stock, then anything labelled, then the oldest. */
function pickBaseline(by, rows) {
  if (!rows.some((r) => r.name === state.baseline[by])) state.baseline[by] = (rows.find((r) => /^stock$/i.test(r.name)) || rows.find((r) => r.name !== "unlabelled" && r.name !== NO_VERSION) || rows[0])?.name || "";
  return rows.find((r) => r.name === state.baseline[by]);
}
/** Open on the game with the most to compare, then the most matches. */
const gameToCompare = (d) => {
  const score = (g) => { const rows = d.rows.filter((r) => r.game === g); return rows.length * 1e6 + rows.reduce((n, r) => n + r.count, 0); };
  return [...d.games].sort((a, b) => score(b) - score(a))[0] || "";
};
async function viewCompare([by = "driver", game]) {
  if (!BY[by]) by = "driver";
  if (game) state.compare.game = game;
  const { game: _, ...held } = state.compare;
  const d = await api(`/api/compare?${query({ by, ...held })}`);
  if (!d.games.includes(state.compare.game)) state.compare.game = gameToCompare(d);
  const rows = d.rows.filter((r) => r.game === state.compare.game).sort((a, b) => a.first - b.first), base = pickBaseline(by, rows), [title, noun] = BY[by];
  const mixed = by !== "pc" && rows.some((r) => r.pcs.length > 1);
  const labels = { region: "Region", profile: "Tuning profile", gpu_driver: "Driver", display_config: "Captured output settings" };
  const configs = new Set(rows.flatMap((r) => r.display_configs || ["Not recorded"]));
  const mixedDisplay = configs.size > 1 || [...configs].some((v) => /unknown|Mixed|Not recorded|Summary limit/.test(v));
  const cell = (k, label, f, u = "", better) => ({ k, label, opt: true, html: (r) => `${unit(f(r[k]), u)}${better == null || r === base ? "" : delta(r[k], base[k], better)}` });
  return {
    title: "Compare",
    html: `${pageHead("Compare", "", filters())}
      <div class="controls" style="margin-bottom:16px"><div class="seg" role="group" aria-label="Compare by">${Object.entries(BY).map(([k, [l]]) => `<a href="${href("compare", k)}" ${k === by ? `aria-current="true"` : ""}>${l}</a>`).join("")}</div></div>
      ${d.games.length ? `<div class="controls" style="margin-bottom:16px"><label>Game<select id="c-game">${options(d.games.map((g) => [g, g]), state.compare.game)}</select></label>
        ${Object.entries(d.options).map(([k, list]) => `<label${k === "display_config" ? ' class="output-filter"' : ""}>${labels[k]}<select data-held="${k}">${options([["", "All"], ...list.filter(Boolean).map((v) => [v, v])], held[k])}</select></label>`).join("")}
        ${rows.length > 1 ? `<label>Baseline<select id="c-base">${options(rows.map((r) => [r.name, r.name]), base.name)}</select></label>` : ""}</div>
      ${mixed ? `<div class="note"><p>These rows mix matches from more than one PC. Choose a PC at the top of the page for a fair comparison.</p></div>` : ""}
      ${rows.length && mixedDisplay ? `<div class="note"><p>Output settings differ, changed during play or weren’t fully recorded. Use the output settings filter to compare recordings with the same captured settings. Each recording is labelled by its most frequently sampled configuration; FreeSync settings were read at recording start.</p></div>` : ""}
      ${by === "version" && !rows.some((r) => r.name !== NO_VERSION) ? `<div class="note"><p>No game versions recorded for ${esc(state.compare.game)} yet. The Windows app records them from the next update on; earlier recordings show as ${NO_VERSION}.</p></div>` : ""}
      ${rows.length === 1 && !(by === "version" && rows[0].name === NO_VERSION) ? `<div class="note"><p>Only one ${noun} recorded for ${esc(state.compare.game)}${by === "pc" ? ". Matches from a second PC will show up beside it. " : `, so there’s nothing to compare yet.`}${by === "pc" ? `<a href="#/pcs">Add a PC</a>` : ""}</p></div>` : ""}
      ${rows.length > 1 ? `<section class="panel" style="margin-bottom:16px"><h3>FPS by ${noun}</h3><div class="chart tall" id="c-compare"></div></section>` : ""}
      ${rows.length ? `<div id="rows"></div><p class="muted small" style="margin-top:10px">${rows.length > 1 ? `Percentages are against ${esc(base.name)}. ` : ""}Output settings are separate from the game’s render resolution, graphics quality, map, mode and in-game frame cap. Play similar matches on each. Stutter rates use only checked time; slow-second estimates are shown separately.</p>` : `<p class="empty">No matches with these filters.</p>`}` : nothing("No recordings in this range.")}`,
    mount() {
      bindFilters();
      const on = (id, fn) => { const el = document.getElementById(id); if (el) el.onchange = () => { fn(el.value); refresh(); }; };
      on("c-game", (v) => { state.compare.game = v; if (game) history.replaceState(null, "", href("compare", by)); });
      on("c-base", (v) => { state.baseline[by] = v; });
      document.querySelectorAll("[data-held]").forEach((el) => el.onchange = () => { state.compare[el.dataset.held] = el.value; refresh(); });
      if (rows.length > 1) chart("c-compare", [["Average", "fps_avg"], ["1% low", "fps_1pct_low"], ["0.1% low", "fps_01pct_low"]].map(([n, k], i) => bar(n, rows.map((r) => r[k]), i)), { x: categories(rows.map((r) => r.name)), fromZero: true });
      if (rows.length) dataTable(document.getElementById("rows"), { rows, key: "first", asc: true, cols: [
        { k: "name", label: title, l: true, html: (r) => by === "region" ? regionLabel(r.name) : esc(r.name) }, { k: "count", label: "Recordings" }, { k: "minutes", label: "Played", html: (r) => dur(r.minutes) },
        { k: "display_configs", label: "Captured output settings", l: true, html: (r) => `<span class="display-config">${(r.display_configs || ["Not recorded"]).map(esc).join("<br><br>")}</span>` },
        cell("fps_avg", "Avg FPS", f0, "", true), cell("fps_1pct_low", "1% low", f0, "", true), cell("fps_01pct_low", "0.1% low", f0, "", true), cell("pc_latency_ms", "PC latency", f1, " ms", false),
        ...stutterCompareCols(),
        cell("gpu_clock_avg", "GPU clock", f0, " MHz"), cell("gpu_voltage_avg", "GPU voltage", fixed(3), " V"), cell("gpu_power_avg", "GPU power", f0, " W", false), cell("gpu_hotspot_avg", "Hotspot avg", f0, "°", false),
        cell("gpu_fan_rpm_avg", "GPU fan", f0, " rpm", false), cell("cpu_power_avg", "CPU power", f0, " W", false), { k: "first", label: "Used", l: true, html: (r) => (day(r.first) === day(r.last) ? day(r.first) : `${day(r.first)} – ${day(r.last)}`) }] });
    },
  };
}

async function viewPcs() {
  await loadPcs();
  drawHeader();
  const playing = (p) => state.live.find((l) => l.name === p.name);
  return {
    title: "PCs",
    html: `${pageHead("PCs", "")}${state.pcs.length ? `<div id="pcs"></div><section class="panel section prose"><h2 style="margin-top:0">Add another PC</h2>${addPcSteps()}</section>` : nothing("")}`,
    mount() {
      if (!state.pcs.length) return;
      dataTable(document.getElementById("pcs"), { rows: state.pcs, key: "last", cols: [
        { k: "name", label: "Name", l: true }, { k: "status", label: "Now", l: true, v: (p) => (playing(p) ? 1 : 0), html: (p) => (playing(p) ? `<span class="rating smooth">Playing ${esc(playing(p).now.game)}</span>` : `<span class="muted">Not playing</span>`) },
        { k: "last", label: "Last recording", html: (p) => (p.matches ? when(p.last) : "–") }, { k: "matches", label: "Recordings" }, { k: "gpu", label: "GPU", l: true, opt: true, html: (p) => esc(p.gpu || "–") }, { k: "cpu", label: "CPU", l: true, opt: true, html: (p) => esc(p.cpu || "–") }] });
    },
  };
}

const UPDATE_STATES = { checking: "Checking for a new version, and installing it if there is one.", current: "Already up to date.", updated: "Installed a new version.",
  offline: "The download failed. Check the server’s internet connection.", failed: "The update failed. The updater’s log on the server says why.",
  reverted: "The new version didn’t start, so the previous one is back.", waiting: "The newest version didn’t start earlier, so it’s waiting for another." };
function updateState(u) {
  if (u.requested) return "Starting…";
  if (u.state === "current" && u.update) return "Nothing newer for the version chosen in <code>PLAYSCOPE_IMAGE</code>.";
  return Object.hasOwn(UPDATE_STATES, u.state) ? `${UPDATE_STATES[u.state]}${u.state !== "checking" && u.at ? ` <span class="muted">${when(u.at)}</span>` : ""}` : "Not checked yet.";
}
const updateBusy = (u) => u.available && (u.requested || u.state === "checking");
const updatesPanel = (u) => `<p>${u.version ? `This is PlayScope <b>${esc(u.version)}</b>.` : "This copy of PlayScope isn’t a published version."}${u.update ? ` <a href="${esc(u.update.url)}" target="_blank" rel="noopener">See what’s new in ${esc(u.update.version)}</a>` : ""}</p>
  ${u.available ? `<p><label class="check"><input type="checkbox" id="auto-update"${u.auto ? " checked" : ""}> Install new versions automatically, once a day</label></p>
    <p><button type="button" class="btn" id="update-now"${updateBusy(u) ? " disabled" : ""}>Update now</button></p>
    <p role="status" id="update-state">${updateState(u)}</p>
    <p class="muted small">Matches and settings are kept. The dashboard is away for a few seconds while a new version starts.</p>`
  : `<p>Updates can’t be controlled from this page, because the updater isn’t running or is from an older setup. To add it, run the <a href="https://github.com/johnwatso/PlayScope#readme" target="_blank" rel="noopener">install command</a> on the server again. If you turned it off with <code>AUTO_UPDATE=0</code> or have a setup of your own, see <a href="https://github.com/johnwatso/PlayScope/blob/main/docs/dashboard.md#updates" target="_blank" rel="noopener">the guide</a>.</p>`}`;
/** Game artwork is a server setting, so it applies to every browser. GAME_ARTWORK=false on the server overrides it. */
const artworkPanel = (a) => a.allowed
  ? `<p><label class="check"><input type="checkbox" id="game-artwork"${a.on ? " checked" : ""}> Show game icons from Steam</label></p>
    <p role="status" id="artwork-state" class="muted small">The server caches Steam’s square library-list icons, so browsers only contact this dashboard. When off, games show their initials and nothing is downloaded. This applies to everyone who uses this dashboard.</p>`
  : `<p>Game artwork is turned off on the server with <code>GAME_ARTWORK=false</code> in its <code>.env</code> file. Remove that line and run <code>docker compose up -d</code> to choose here instead.</p>`;
async function viewUpdates() {
  const [u, a] = await Promise.all([api("/api/updates"), api("/api/artwork")]);
  return {
    title: "Settings",
    html: `${pageHead("Settings", "")}<h2 class="settings-head">Updates</h2><section class="panel prose" id="updates">${updatesPanel(u)}</section><p class="muted small" style="margin-top:12px">This is the dashboard only. The Windows app has its own update setting.</p>
      <h2 class="settings-head">Game icons</h2><section class="panel prose" id="artwork-settings">${artworkPanel(a)}</section>`,
    mount() {
      const art = document.getElementById("game-artwork");
      if (art) art.onchange = async () => {
        const state = document.getElementById("artwork-state");
        try {
          const r = await fetch("/api/artwork", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ on: art.checked }) });
          const j = await r.json();
          if (!r.ok) throw new Error(j.error);
          art.checked = j.on;
          state.textContent = j.on ? "Artwork is on. Thumbnails appear as pages load them." : "Artwork is off. Games show their initials.";
        } catch (e) { art.checked = !art.checked; state.textContent = e.message || "That didn’t work."; }
      };
      const box = document.getElementById("updates"), auto = document.getElementById("auto-update"), now = document.getElementById("update-now");
      if (!auto) return;
      const send = async (change) => {
        try {
          const r = await fetch("/api/updates", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(change) });
          const j = await r.json();
          if (!r.ok) throw new Error(j.error);
          await refresh();
        } catch (e) { auto.checked = u.auto; document.getElementById("update-state").textContent = e.message || "That didn’t work."; }
      };
      auto.onchange = () => send({ auto: auto.checked });
      now.onclick = () => { now.disabled = true; send({ now: true }).finally(() => { if (box.isConnected) now.disabled = false; }); };
      // Follow an update to its end. The dashboard doesn't answer while it is being replaced.
      const follow = async () => {
        if (!box.isConnected) return;
        let next;
        try { next = await api("/api/updates"); } catch { document.getElementById("update-state").textContent = "Restarting…"; setTimeout(follow, 3000); return; }
        if (!box.isConnected) return;
        if (next.version !== u.version) location.reload();
        else if (updateBusy(next)) { document.getElementById("update-state").innerHTML = updateState(next); setTimeout(follow, 3000); }
        else refresh();
      };
      if (updateBusy(u)) setTimeout(follow, 3000);
    },
  };
}

async function viewHelp() {
  return { title: "What the numbers mean", html: `<article class="prose"><h1>What the numbers mean</h1>
    <h2>Insights</h2><p>Each match page starts with a few sentences worked out from that match’s own figures: which part of the PC set the frame rate, high temperatures, a rough connection, how steady frame times were, frame stutters, and FPS against the monitor’s refresh rate and FreeSync range. A sentence only appears when its data was recorded. The limits behind them, such as 85% busy or 100°C, are judgements.</p>
    <h2>Lag spikes</h2><p>During a match the game server sends your PC a steady stream of updates, usually dozens a second. A lag spike is a moment when that stream goes quiet for at least 100 milliseconds, and at least three times longer than the usual wait between updates. In the game it can look like rubber-banding, players skipping, or shots that don’t register.</p>
    <p>“Every 1m 12s” is how often they happened on average. At most one is counted per second. “Longest” is the longest the server was quiet for.</p>
    <p>Some gaps aren’t counted: the first and last 15 seconds of a match, moments when the server changes how often it sends updates (such as the end of a round), and moments when a frame hung on your PC in the same second. Those last ones are shown on the match page as “This PC froze”. The 100 millisecond limit is a judgement, so a spike won’t always be something you felt.</p>
    <h2>Connection</h2><p><b>Rough</b> means at least one lag spike a minute, or 1% packet loss. <b>Some lag</b> means at least one every four minutes, or 0.1% packet loss. Anything less is <b>Smooth</b>. Matches under three minutes, or without second-by-second data, aren’t rated.</p>
    <p>PlayScope sees what arrives at your PC. It can’t tell whether the game server, your internet provider or your home network caused a problem. Spikes on every server point towards your side; spikes in one region point towards that region.</p>
    <h2>Lost packets and packet loss</h2><p>Updates that never arrived, estimated from gaps in the stream. Packet loss is the share of all updates that went missing. On the Network page it only covers matches recorded by a recent version of the Windows app.</p>
    <h2>FPS, 1% low and 0.1% low</h2><p>The 1% low is the frame rate during the slowest 1% of a match. It shows stutter better than the average does. Over several matches, these are averages of each match’s figure, with longer matches counting for more.</p>
    <h2>Frame stutters</h2><p>A stutter is an unusually slow frame, separate from a network lag spike. Each frame counts once, so a burst can include several stutters. After 30 valid frames, the Windows app compares each frame with the median of up to 120 preceding frames. It must exceed 20 ms, 2.5 times that median and the median plus 8 ms.</p>
    <p>A likely GPU or CPU/game cause needs that part’s busy time in the same frame to exceed its own recent median by both 1.5 times and 4 ms. Both or neither means unclear. This is a heuristic, not proof. Rates use only the seconds in which frames were checked; missing capture is never treated as zero.</p>
    <p>Older matches show <b>Slow seconds (estimate)</b>, using their longest frame each second against recent average frame times. This counts seconds, cannot count individual stutters or their causes, and is kept separate in comparisons. Matches without enough frame data show Not recorded.</p>
    <h2>Display and sync</h2><p>Output resolution and refresh rate describe Windows’ mode on the game’s monitor. Game window size is its client area in physical pixels. Neither reveals internal render resolution, upscaling or graphics quality. The summary uses the most frequently sampled output configuration and flags changes; if its limit is reached, only the most frequently tracked settings are shown. Compare can filter on those captured settings before calculating averages.</p>
    <p>Windows HDR uses the newer display API where available. Legacy Advanced Color can also mean wide colour on an SDR display, so it is shown separately. Neither proves the game rendered HDR.</p>
    <p><b>FreeSync supported</b> and <b>enabled at recording start</b> are separate AMD driver readings. Missing APIs and ambiguous monitor matches stay unknown. <b>VRR active during gameplay</b> is not measured. G-Sync and other VRR readings are not available yet.</p>
    <p><b>Time inside the FreeSync range</b> adds individual captured frame times inside the monitor’s advertised range, with separate below/above shares and checked-time coverage. It does not use second-average FPS or treat missing readings as outside the range. Each long frame contributes at most one second. This is not proof of VRR activity: low frame rate compensation can work below the advertised range, and driver range overrides are not read.</p>
    <p><b>V-Sync request</b> uses the most common PresentMon SyncInterval each captured second: 0 requests off, 1 or more requests on. Changes between seconds can show mixed requests. Driver overrides can change the effective setting. <b>Frame rate limits</b> are not recorded and are never guessed from steady FPS.</p>
    <h2>Latency</h2><p><b>PC latency</b> is PresentMon’s estimate of how long your PC takes to turn input into a displayed frame. <b>Until displayed</b> and <b>display latency</b> cover only the last part of that, after the frame is handed over, so they’re much smaller. They’re different measurements and can’t be compared with each other.</p>
    <p>Click and keyboard measurements cover mouse and keyboard only, not controllers, and leave out part of the delay in your mouse and monitor. They can be thrown off by a few odd readings, so they’re shown for single matches and never averaged across them.</p>
    <h2>GPU busy</h2><p>The share of the time the graphics card was working on a frame, averaged over the matches shown.</p>
    <h2>Held back by</h2><p>If the GPU is busy for nearly all of each frame, it sets the frame rate, and lower graphics settings will help. If the CPU is, they mostly won’t.</p>
    <h2>Regions</h2><p>Regions come from the address ranges Google Cloud and Vultr publish, refreshed daily. That’s where the server is hosted, which may not match the region name your game shows.</p>
    <p>A region is called out on the Network page only if it has at least 3 matches, 30 minutes and 2 sessions, loses at least 60 packets an hour, and loses at least 3 times as many as the best region for that game. It must still do so with its worst match left out.</p>
    <h2>Server advice</h2><p>Advice is about single server addresses. Many games hand you a new one each match, so “Insufficient history” is normal. Judging one takes at least 3 measured matches, 15 minutes and 2 sessions.</p>
    <p><b>No repeated issues:</b> no match reached 1% packet loss. <b>Watch:</b> loss was seen, but not enough to blame this server.</p>
    <p><b>Consider blocking</b> needs at least 5 matches and 30 minutes with a packet loss percentage, covering 80% of the time played there. Two-thirds of those matches must reach 1% loss, across 3 sessions. Other servers must also have done clearly better in the same sessions: at most 0.2% loss, at least 3 times less and 0.5 points lower, for the same game, tuning and driver within 90 minutes. That must hold in at least 2 sessions and two-thirds of those compared.</p>
    <p>Ping, lag spikes and FPS never lead to blocking advice, and PlayScope never blocks anything itself.</p>
    <h2>Tuning profiles</h2><p>The Windows app records the graphics card’s driver settings when a match starts, and this dashboard works out the profile. A lower voltage than the default is an undervolt. A higher maximum GPU or memory frequency is an overclock. This needs an AMD card and the AMD part of the installer; other matches have no profile. Labels chosen by hand in older versions are kept. The profile describes the graphics card only, and doesn’t mean the tuning is stable or faster.</p><h2>Image credits</h2><p>Country flags are <a href="https://github.com/twitter/twemoji/tree/v14.0.2">Twemoji</a> by Twitter and contributors, used under <a href="https://creativecommons.org/licenses/by/4.0/">CC BY 4.0</a>. Game icons belong to their respective publishers and are cached from Steam.</p></article>`, mount() {} };
}

// ---------- component metrics ----------
// The same metric key is used in card links and in historical graphs. Per-second views use its source reading.
const SENSOR_METRICS = {
  gpu_temp: ["GPU core temperature", "°C"], gpu_hotspot: ["GPU hotspot", "°C"], gpu_memory_temp: ["GPU memory temperature", "°C"],
  gpu_power: ["GPU power", "W"], gpu_load: ["GPU load", "%"], gpu_clock: ["GPU clock", "MHz"], gpu_mem_clock: ["GPU memory clock", "MHz"],
  gpu_voltage: ["GPU voltage", "V", 3], gpu_vram_mb: ["GPU memory used", "MB"], gpu_fan_rpm: ["GPU fan", "rpm"], gpu_fan_pct: ["GPU fan speed", "%"],
  cpu_temp: ["CPU temperature", "°C"], cpu_power: ["CPU power", "W"], cpu_load: ["CPU load", "%"], cpu_clock: ["CPU clock", "MHz"],
  cpu_clock_eff: ["CPU effective clock", "MHz"], cpu_vid_max: ["CPU requested VID", "V", 3], ram_load: ["System memory load", "%"],
};
const EXTRA_METRICS = {
  fps_avg: ["Average FPS", "fps", "fps"], fps_1pct_low: ["1% low", "fps", null], fps_01pct_low: ["0.1% low", "fps", null],
  fps_displayed_avg: ["Displayed FPS", "fps", "fps_displayed"], dropped_pct: ["Dropped frames", "%", null],
  pm_pc_latency_ms_avg: ["PC latency", "ms", "pm_pc_latency_ms", 2],
  spikes_per_hour: ["Lag spikes per hour", "per hour", null], lost_per_hour: ["Lost packets per hour", "per hour", null],
  stutter_gpu: ["Total likely GPU stutters", "frames", "stutter_gpu"], stutter_cpu: ["Total likely CPU / game stutters", "frames", "stutter_cpu"],
};
const metricBase = (key) => key.replace(/_(avg|max|min)$/, "");
function metricGroup(key) {
  if (key === "spikes_per_hour" || key === "lost_per_hour") return "network";
  if (/^(gpu_|pm_gpu_|fps(?:_|$)|dropped_pct)/.test(key) || key === "stutter_gpu") return "gpu";
  if (/^(cpu_|pm_cpu_|ram_load(?:_|$)|fan_[1-8]_rpm(?:_|$)|pm_pc_latency)/.test(key) || key === "stutter_cpu") return "cpu";
  return "";
}
function metricSpec(key) {
  if (EXTRA_METRICS[key]) {
    const [label, unit, source, digits = 0] = EXTRA_METRICS[key];
    return { key, label, unit, source, digits };
  }
  const base = metricBase(key), known = SENSOR_METRICS[base];
  const name = known?.[0] || base.replace(/^pm_/, "").replace(/_/g, " ").replace(/\b(gpu|cpu|ram|vid)\b/g, (s) => s.toUpperCase()).replace(/ ms$/, "");
  const unit = known?.[1] || (base.endsWith("_ms") ? "ms" : base.endsWith("_rpm") ? "rpm" : "");
  // "Average system memory load", but "Average GPU clock".
  const inner = /^[A-Z][a-z]/.test(name) ? name[0].toLowerCase() + name.slice(1) : name;
  const label = key.endsWith("_max") ? `Peak ${inner}` : key.endsWith("_min") ? `Minimum ${inner}` : key.endsWith("_avg") ? `Average ${inner}` : name;
  return { key, label, unit, source: base, digits: known?.[2] ?? (unit === "ms" ? 2 : 0) };
}
function hardwareMetrics(group, rows, series, wanted) {
  const keys = new Set(rows.flatMap((r) => Object.keys(r).filter((k) => isNum(r[k]) && metricGroup(k) === group)));
  for (const key of Object.keys(series || {})) {
    if (metricGroup(key) === group && series[key].some?.(isNum)) keys.add(key.startsWith("stutter_") ? key : key === "fps" ? "fps_avg" : `${key}_avg`);
  }
  // Inventory describes the device; it is not a sampled measurement.
  ["cpu_cores", "cpu_threads"].forEach((k) => keys.delete(k));
  if (wanted && metricGroup(wanted) === group) keys.add(wanted);
  return [...keys].sort().map(metricSpec);
}
function hardwareValue(rows, series, metric) {
  // Summary-only metrics, such as 1% low, come from the chosen recording itself. Live readings have none.
  if (metric.source === null && rows.length === 1) series = null;
  const values = series ? (series[metric.source] || []).filter(isNum) : rows.map((r) => r[metric.key]).filter(isNum);
  if (!values.length) return null;
  if (["stutter_gpu", "stutter_cpu"].includes(metric.key)) return values.reduce((a, b) => a + b, 0);
  if (metric.key.endsWith("_max")) return Math.max(...values);
  if (metric.key.endsWith("_min")) return Math.min(...values);
  if (series) return values.reduce((a, b) => a + b, 0) / values.length;
  const measured = rows.filter((r) => isNum(r[metric.key]) && isNum(r.minutes) && r.minutes > 0);
  const total = measured.reduce((n, r) => n + r.minutes, 0);
  return total ? measured.reduce((n, r) => n + r[metric.key] * r.minutes, 0) / total : values.reduce((a, b) => a + b, 0) / values.length;
}
function hardwareHistory(rows, metric) {
  const pcs = [...new Set(rows.map((r) => r.pc))];
  return pcs.map((pc) => {
    const recordings = rows.filter((r) => r.pc === pc).sort((a, b) => a.start - b.start);
    return { pc, recordings, data: recordings.map((r) => [r.start * 1000, isNum(r[metric.key]) ? r[metric.key] : null]) };
  });
}
const hardwareHref = (group, key, source = "") => group === "network" ? href("metrics", group, key, source) : href(group, key, source);
/** The cards at the top of each page, in order. Others are listed below the graph. */
const HARDWARE_HEADLINES = {
  gpu: ["fps_avg", "fps_1pct_low", "gpu_temp_avg", "gpu_hotspot_max", "gpu_power_avg", "gpu_clock_avg", "gpu_load_avg", "gpu_vram_mb_avg"],
  cpu: ["cpu_temp_avg", "cpu_temp_max", "cpu_power_avg", "cpu_load_avg", "cpu_clock_avg", "cpu_clock_eff_avg", "pm_pc_latency_ms_avg", "ram_load_avg"],
  network: ["spikes_per_hour", "lost_per_hour"],
};
/** Colour, icon and the group a metric is listed under, as on the Overview cards. */
function metricLook(key) {
  const looks = [
    [/^fps_(1pct|01pct)_low/, "consistency", "low", "Frames"], [/^(fps|dropped)/, "fps", "pulse", "Frames"],
    [/stutter/, "spike", "spike", "Stutters"], [/^(spikes|lost)_per_hour/, "spike", "spike", "Connection"],
    [/temp|hotspot/, "thermal", "thermometer", "Temperatures"], [/power/, "power", "power", "Power and voltage"],
    [/voltage|vid/, "power", "power", "Power and voltage"], [/fan/, "default", "fan", "Fans"],
    [/vram|mem_clock|ram_load|_mb_/, "default", "memory", "Memory"], [/clock/, "clock", "pulse", "Clocks"],
    [/latency|_ms_/, "latency", "clock", "Frame timing and latency"], [/load/, "default", "gauge", "Load"],
  ];
  const [, tone, glyph, family] = looks.find(([re]) => re.test(key)) || [null, "default", "", "Other"];
  return { tone, glyph, family };
}
const HARDWARE_FAMILIES = ["Frames", "Temperatures", "Power and voltage", "Clocks", "Load", "Memory", "Fans", "Frame timing and latency", "Stutters", "Connection", "Other"];
/** A second-by-second series as at most 60 averages, for a card's sparkline. */
function sparkPoints(values) {
  if (values.length <= 60) return values;
  const size = values.length / 60;
  return Array.from({ length: 60 }, (_, i) => {
    const part = values.slice(Math.floor(i * size), Math.floor((i + 1) * size)).filter(isNum);
    return part.length ? part.reduce((a, b) => a + b, 0) / part.length : null;
  });
}
let hardwareFeed = null;
async function viewHardware(group, [wanted, source = ""] = []) {
  // Recordings don't change once saved, and switching metric never fetches anything.
  const d = await cachedApi(`/api/matches?${query({ game: state.game })}`, 30000), rows = d.matches.map((r) => ({ ...r, spikes_per_hour: perHour(r.spikes, r.minutes), lost_per_hour: perHour(r.lost_packets, r.minutes) }));
  const livePc = source.startsWith("live:") ? source.slice(5) : null;
  const detail = source && livePc === null ? await cachedApi(`/api/match/${encodeURIComponent(source)}`, 300000) : null;
  const liveData = livePc !== null && state.live.some((p) => p.name === livePc) ? await liveSeries(livePc) : null;
  let series = detail?.series || liveData?.series || (livePc !== null ? {} : null);
  const selectedRows = detail ? [detail.match] : rows;
  const recent = [...rows].sort((a, b) => a.start - b.start).slice(-40);
  const defaultKey = HARDWARE_HEADLINES[group]?.[0] || "spikes_per_hour";
  const wantedKey = wanted || defaultKey;
  const metrics = hardwareMetrics(group, selectedRows, series, wantedKey);
  let metric = metrics.find((m) => m.key === wantedKey) || metrics.find((m) => m.key.endsWith("_avg")) || metrics[0];
  const byKey = new Map(metrics.map((m) => [m.key, m]));
  const headlines = (HARDWARE_HEADLINES[group] || []).map((k) => byKey.get(k)).filter(Boolean);
  const rest = metrics.filter((m) => !headlines.includes(m));
  const title = group === "gpu" ? "GPU" : group === "cpu" ? "CPU" : "Connection metrics";
  const choices = [["", "Across recordings"], ...(group === "network" ? [] : livePcs().map((p) => [`live:${p.name}`, `Live · ${p.name}`])), ...(group === "network" ? [] : rows.map((r) => [r.id, `${r.pc} · ${r.game} · ${when(r.start)}`]))];
  if (source && !choices.some(([v]) => v === source)) choices.push([source, livePc !== null ? `Live · ${livePc}` : `${detail.match.pc} · ${detail.match.game} · ${when(detail.match.start)}`]);
  const devices = [...new Set(selectedRows.map((r) => r[group]).filter(Boolean))];
  const note = series ? "Second-by-second readings. Missing readings stay as gaps." : "Each point is a recording, oldest on the left, as on the card. Select one to see it second by second.";
  const emptyText = () => series && metric?.source === null ? "This metric was recorded as a summary. Choose Across recordings to see its graph." : "No readings were recorded for this metric. Choose another metric or recording.";

  /** Overview's card, for one metric: its value here, a note and its history. */
  const card = (m, { spark = true } = {}) => {
    const { tone, glyph } = metricLook(m.key), value = fixed(m.digits)(hardwareValue(selectedRows, series, m));
    const twin = m.key.endsWith("_avg") ? byKey.get(m.key.replace(/_avg$/, "_max")) : m.key.endsWith("_max") ? byKey.get(m.key.replace(/_max$/, "_avg")) : null;
    const twinValue = twin && hardwareValue(selectedRows, series, twin);
    const sub = isNum(twinValue) ? `${twin.key.endsWith("_max") ? "Peak" : "Average"} ${esc(fixed(twin.digits)(twinValue))}${twin.unit ? `&nbsp;${esc(twin.unit)}` : ""}` : "";
    const points = !spark ? [] : series ? sparkPoints(series[m.source] || []) : recent.map((r) => r[m.key]);
    const line = spark ? sparkline(m.label, points) : "";
    const selected = m.key === metric?.key;
    return `<div class="metric-${tone} linked${selected ? " selected" : ""}" data-metric="${esc(m.key)}"><dt><a class="metric-link" href="${hardwareHref(group, m.key, source)}" data-metric="${esc(m.key)}"${selected ? ' aria-current="true"' : ""}>${esc(m.label)}</a>${icon(glyph)}</dt>
      <dd class="metric-value">${value}${m.unit && value !== "–" ? `<small>${esc(m.unit)}</small>` : ""}</dd>${sub ? `<dd class="sub">${sub}</dd>` : ""}${line ? `<dd class="metric-history">${line}</dd>` : ""}</div>`;
  };
  const headlineCards = () => headlines.map((m) => card(m)).join("");
  const restCards = () => HARDWARE_FAMILIES.map((family) => {
    const list = rest.filter((m) => metricLook(m.key).family === family);
    return list.length ? `<section class="hardware-family"><h3>${esc(family)}</h3><dl class="stats compact">${list.map((m) => card(m, { spark: false })).join("")}</dl></section>` : "";
  }).join("");

  let plot;
  // The graph is the card's sparkline made large: its colour, a soft fill, recordings side by side, and the card's value as a dashed line.
  const ordered = [...rows].sort((a, b) => a.start - b.start);
  const draw = () => {
    const empty = document.getElementById("hardware-empty"), el = document.getElementById("hardware-chart");
    if (!metric) { el.hidden = true; return; }
    const values = series ? (series.t || []).map((t, i) => [t * 1000, isNum(series[metric.source]?.[i]) ? series[metric.source][i] : null]) : ordered.map((r) => isNum(r[metric.key]) ? r[metric.key] : null);
    const has = values.some((v) => isNum(Array.isArray(v) ? v[1] : v));
    empty.textContent = emptyText();
    empty.hidden = has;
    el.hidden = !has;
    if (plot) { charts.splice(charts.indexOf(plot), 1); plot.dispose(); plot = null; }
    if (!has) return;
    const color = toneColor(metricLook(metric.key).tone), format = (v) => `${fixed(metric.digits)(v)}${metric.unit ? ` ${metric.unit}` : ""}`;
    const shown = hardwareValue(selectedRows, series, metric), total = metric.key.startsWith("stutter_");
    const mark = isNum(shown) && !total ? { silent: true, symbol: "none", lineStyle: { color, type: "dashed", width: 1, opacity: .7 },
      label: { position: "insideEndTop", color: INK.muted, fontSize: 11, formatter: `${metric.key.endsWith("_max") ? "Peak" : metric.key.endsWith("_min") ? "Lowest" : "Average"} ${format(shown)}` },
      data: [{ yAxis: shown }] } : undefined;
    const days = ordered.map((r) => day(r.start));
    // The game's icon marks where play switches to another game, so it is clear which game each stretch of the line came from.
    const icons = !series && state.gameMarks === "icons", changes = icons ? gameChanges(ordered, values) : [];
    const size = markerSize(changes.length, el.clientWidth), marked = new Set(changes);
    const data = icons ? values.map((v, i) => marked.has(i) ? { value: v, ...gameMarker(ordered[i], size) } : { value: v, symbol: "none" }) : values;
    const toggle = document.getElementById("hardware-marks");
    if (toggle) toggle.hidden = !!series;
    plot = chart("hardware-chart", [{ name: metric.label, type: "line", data, showAllSymbol: icons ? true : "auto", smooth: 0.25, smoothMonotone: "x", connectNulls: false, showSymbol: icons, symbol: "circle", symbolSize: 7,
      sampling: series ? "lttb" : undefined, lineStyle: { width: 2.2, color }, itemStyle: { color, borderColor: INK.raised, borderWidth: 2 },
      areaStyle: { color: { type: "linear", x: 0, y: 0, x2: 0, y2: 1, colorStops: [{ offset: 0, color: fade(color, .28) }, { offset: 1, color: fade(color, 0) }] } },
      markLine: mark }], {
      digits: metric.digits, grid: { left: 4, right: 12, top: 24, bottom: 4, containLabel: true }, // room for the dashed line's label
      // Recordings sit side by side, as in the cards, so days without play don't stretch the line. Each day is named once.
      x: series ? {} : { type: "category", data: days, boundaryGap: false, axisLabel: { color: INK.muted, fontSize: 11, hideOverlap: true, margin: 10, interval: 0, formatter: (v, i) => (i && days[i - 1] === v ? "" : v) } },
      tooltip: { formatter: (points) => {
        const p = (Array.isArray(points) ? points : [points])[0];
        if (!p) return "";
        if (series) return `<div>${esc(when(p.value[0] / 1000))}</div><b>${esc(format(p.value[1]))}</b>`;
        const r = ordered[p.dataIndex];
        return `<div>${esc(when(r.start))}${multiPc() ? ` · ${esc(r.pc)}` : ""}</div><div class="muted">${esc(r.game)}</div><b>${esc(format(p.value))}</b>`;
      } } });
    plot.redraw = draw;
    plot.on("click", (e) => {
      const recording = series ? null : ordered[e.dataIndex];
      if (recording) location.hash = group === "network" || metric.source === null ? matchLink(recording) : hardwareHref(group, metric.key, recording.id);
    });
    const reset = document.getElementById("hardware-reset");
    reset.hidden = true;
    linkZoom([plot], reset);
  };
  /** Shows another metric without loading the page again. */
  const choose = (key) => {
    const next = byKey.get(key);
    if (!next || next === metric) return;
    metric = next;
    history.replaceState(null, "", hardwareHref(group, key, source));
    document.querySelectorAll("#app [data-metric]").forEach((el) => {
      const on = el.dataset.metric === key;
      if (el.tagName === "DIV") el.classList.toggle("selected", on); else if (on) el.setAttribute("aria-current", "true"); else el.removeAttribute("aria-current");
    });
    document.getElementById("hardware-title").textContent = `${metric.label}${metric.unit ? ` (${metric.unit})` : ""}`;
    document.getElementById("hardware-metric").value = key;
    draw();
  };
  return { title, page: group === "network" ? "network" : group,
    html: `${pageHead(`${group === "network" ? "" : `<span class="page-icon">${icon(group)}</span>`}${title}`, devices.map(esc).join(" · ") || "All recorded metrics for the selected PC and games", source ? "" : filters(d.games))}
      ${headlines.length ? `<dl class="stats of${headlines.length} hardware-headlines" id="hardware-headlines">${headlineCards()}</dl>` : ""}
      <section class="panel hardware-panel"><div class="section-head"><h2 id="hardware-title">${esc(metric?.label || "Metrics")}${metric?.unit ? ` (${esc(metric.unit)})` : ""}</h2><div class="controls"><div class="seg" id="hardware-marks" role="group" aria-label="Points on the graph"${series ? " hidden" : ""}>${[["icons", "Game icons"], ["line", "Line only"]].map(([v, l]) => `<button type="button" data-v="${v}" aria-pressed="${state.gameMarks === v}">${l}</button>`).join("")}</div><button type="button" class="btn" id="hardware-reset" hidden>Reset zoom</button></div></div>
      <div class="hardware-controls"><label>Readings<select id="hardware-source">${options(choices, source)}</select></label>${metric ? `<label>Metric<select id="hardware-metric">${options(metrics.map((m) => [m.key, `${m.label}${m.unit ? ` (${m.unit})` : ""}`]), metric.key)}</select></label>` : ""}${livePc !== null ? `<label>Time shown<select id="hardware-span">${options(LIVE_SPANS, state.liveSpan)}</select></label>` : ""}</div>
      <p class="muted small" id="hardware-status">${livePc !== null ? (liveData ? `Live from ${esc(livePc)} · ` : `${esc(livePc)} isn’t recording. Waiting for data. `) : ""}${note}</p>
      <div class="chart" id="hardware-chart" role="img" aria-label="${esc(metric?.label || title)} over time"></div><p class="empty" id="hardware-empty" hidden></p></section>
      ${rest.length ? `<h2 class="hardware-heading">${headlines.length ? "More" : "All"} ${group === "network" ? "connection" : title} metrics</h2><p class="muted small">${series ? "Averages and peaks within the chart’s time window." : "Averages are weighted by recorded play time; peaks are the highest recorded value; stutter counts are totals."} Choose one to see its graph.</p>
      <div id="hardware-readings">${restCards()}</div>` : ""}${group === "network" ? '<p><a href="#/network">Connection analysis →</a></p>' : ""}`,
    mount() {
      bindFilters(); draw();
      document.getElementById("app").onclick = (e) => {
        const link = e.target.closest?.("a.metric-link[data-metric]");
        if (!link || e.ctrlKey || e.metaKey || e.shiftKey) return;
        e.preventDefault();
        choose(link.dataset.metric);
      };
      document.querySelectorAll("#hardware-marks button").forEach((b) => b.onclick = () => {
        state.gameMarks = b.dataset.v; store("gameMarks", state.gameMarks);
        document.querySelectorAll("#hardware-marks button").forEach((x) => x.setAttribute("aria-pressed", String(x === b)));
        draw();
      });
      document.getElementById("hardware-source").onchange = (e) => { location.hash = hardwareHref(group, metric?.key || wantedKey, e.target.value); };
      const span = document.getElementById("hardware-span");
      if (span) span.onchange = (e) => { state.liveSpan = e.target.value; store("liveSpan", state.liveSpan); refresh(); };
      const selector = document.getElementById("hardware-metric");
      if (selector) selector.onchange = (e) => choose(e.target.value);
      if (livePc !== null) {
        const el = document.getElementById("hardware-chart");
        let identity = liveData;
        hardwareFeed = async () => {
          if (!el.isConnected) return;
          const active = state.live.some((p) => p.name === livePc);
          document.getElementById("hardware-status").textContent = active ? `Live from ${livePc} · ${note}` : `${livePc} isn’t recording. Waiting for data.`;
          if (!active) return;
          const latest = await liveSeries(livePc, series.t?.at(-1) || 0);
          if (!el.isConnected) return;
          if (latest.series.t?.length) {
            series = identity && ["server", "session_kind", "game", "session_start_unix"].every((k) => identity[k] === latest[k]) ? appendSeries(series, latest.series, latest.series.t.at(-1) - state.liveSpan * 60) : latest.series;
            identity = latest;
            if (hardwareMetrics(group, selectedRows, series, wantedKey).map((m) => m.key).join() !== metrics.map((m) => m.key).join()) return refresh();
            const top = document.getElementById("hardware-headlines"), more = document.getElementById("hardware-readings");
            if (top) top.innerHTML = headlineCards();
            if (more) more.innerHTML = restCards();
            draw();
          }
        };
      }
    } };
}

// ---------- router ----------
const VIEWS = { gpu: (args) => viewHardware("gpu", args), cpu: (args) => viewHardware("cpu", args), metrics: ([group, ...args]) => viewHardware(group === "network" ? "network" : "gpu", args), overview: viewOverview, live: viewLive, session: viewSession, matches: () => viewRecordings("match"), play: () => viewRecordings("play"), match: viewMatch, games: viewGames, network: viewNetwork, server: viewServer, compare: viewCompare, pcs: viewPcs, updates: viewUpdates, settings: viewUpdates, help: viewHelp };
const MOVED = { drivers: "#/compare/driver", profiles: "#/compare/profile" };
function parseHash(hash) {
  const [page, ...args] = hash.replace(/^#\/?/, "").split("/").filter(Boolean).map((p) => { try { return decodeURIComponent(p); } catch { return p; } });
  return { page: page || "overview", args };
}
const currentPage = () => parseHash(location.hash).page;
let visit = 0;
async function route({ keepScroll = false } = {}) {
  const mine = ++visit, { page, args } = parseHash(location.hash), app = document.getElementById("app");
  void watchLive();
  if (!Object.hasOwn(VIEWS, page)) { location.replace(Object.hasOwn(MOVED, page) ? MOVED[page] : "#/"); return; }
  app.setAttribute("aria-busy", "true");
  let view;
  try { view = await VIEWS[page](args); } catch (e) {
    view = { title: "Error", html: `<div class="note" role="alert"><p><b>This page couldn’t load.</b></p><p>${esc(e.message)}</p><p><button type="button" class="btn" id="retry">Try again</button></p></div>`, mount() { document.getElementById("retry").onclick = () => refresh(); } };
  }
  if (mine !== visit) return; // a newer navigation owns the page
  charts.forEach((c) => c.dispose());
  charts = [];
  const focused = keepScroll && document.activeElement?.id;
  document.title = `${view.title} · PlayScope`;
  document.querySelectorAll("#nav a").forEach((a) => { if (a.dataset.page === (view.page || page)) a.setAttribute("aria-current", "page"); else a.removeAttribute("aria-current"); });
  app.dataset.page = view.page || page;
  hardwareFeed = null;
  app.onclick = null;
  app.innerHTML = view.html;
  app.removeAttribute("aria-busy");
  view.mount();
  if (focused) document.getElementById(focused)?.focus({ preventScroll: true });
  if (!keepScroll) window.scrollTo(0, 0);
}
/** Reload the current page's data after a filter change, without losing your place. */
const refresh = () => route({ keepScroll: true });

async function start() {
  // A cache miss is a transparent local image. Retry briefly while the server downloads it.
  document.addEventListener("load", (e) => {
    const img = e.target;
    if (!img.matches?.(".game-art img") || img.naturalWidth > 1) return;
    const retry = Number(img.dataset.retry || 0) + 1;
    if (retry > 8) { img.remove(); return; }
    img.dataset.retry = retry;
    setTimeout(() => { if (img.isConnected) img.src = `${img.dataset.artSrc}?retry=${retry}`; }, 3000);
  }, true);
  document.addEventListener("error", (e) => { if (e.target.matches?.(".game-art img")) e.target.remove(); }, true);
  readInk();
  const appearance = window.playScopeAppearance;
  for (const key of ["theme", "accent"]) {
    const control = document.getElementById(key);
    control.value = appearance[key];
    control.onchange = () => appearance.set(key, control.value);
  }
  window.addEventListener("appearancechange", updateAppearance);
  const settings = document.getElementById("appearance-panel"), settingsButton = document.getElementById("settings-toggle");
  const nativePopover = typeof settings.showPopover === "function";
  const settingsOpen = () => nativePopover ? settings.matches(":popover-open") : !settings.hidden;
  const closeSettings = () => {
    if (nativePopover) { if (settingsOpen()) settings.hidePopover(); }
    else { settings.hidden = true; settingsButton.setAttribute("aria-expanded", "false"); }
  };
  if (nativePopover) {
    settings.hidden = false; // Native popovers remain hidden until their trigger is used.
    settings.addEventListener("toggle", (e) => settingsButton.setAttribute("aria-expanded", String(e.newState === "open")));
  } else {
    // Older tablet browsers keep the same appearance controls and full settings access.
    settings.removeAttribute("popover");
    settingsButton.removeAttribute("popovertarget");
    settingsButton.onclick = () => {
      if (settingsOpen()) closeSettings();
      else { settings.hidden = false; settingsButton.setAttribute("aria-expanded", "true"); document.getElementById("theme").focus(); }
    };
    settings.querySelector('[popovertargetaction="hide"]').onclick = () => { closeSettings(); settingsButton.focus(); };
    document.addEventListener("pointerdown", (e) => {
      if (settingsOpen() && !settings.contains(e.target) && !settingsButton.contains(e.target)) closeSettings();
    });
  }
  document.getElementById("timezone").textContent = `Times in ${Intl.DateTimeFormat().resolvedOptions().timeZone.replaceAll("_", " ")}`;
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && settingsOpen()) {
      e.preventDefault(); e.stopImmediatePropagation(); closeSettings(); settingsButton.focus();
    }
  });
  document.querySelectorAll("#nav a").forEach((a) => a.insertAdjacentHTML("afterbegin", icon(a.dataset.page)));
  document.querySelector(".skip").onclick = (e) => { e.preventDefault(); document.getElementById("app").focus(); };
  const toggle = document.getElementById("nav-toggle"), shell = document.querySelector(".top"), scrim = document.getElementById("nav-scrim");
  toggle.innerHTML = icon("menu");
  document.querySelector(".settings-link").innerHTML = icon("settings");
  const setContentInert = (open) => {
    document.getElementById("app").inert = open;
    document.querySelector("footer").inert = open;
  };
  const closeNav = () => { setContentInert(false); shell.dataset.open = "false"; toggle.setAttribute("aria-expanded", "false"); toggle.setAttribute("aria-label", "Open navigation"); scrim.hidden = true; };
  document.querySelectorAll("#nav a").forEach((a) => a.addEventListener("click", () => { closeNav(); document.getElementById("app").focus({ preventScroll: true }); }));
  toggle.onclick = () => {
    const open = shell.dataset.open !== "true";
    shell.dataset.open = String(open); toggle.setAttribute("aria-expanded", String(open));
    toggle.setAttribute("aria-label", open ? "Close navigation" : "Open navigation"); scrim.hidden = !open;
    setContentInert(open);
    if (open) document.querySelector("#nav a[aria-current], #nav a").focus();
  };
  scrim.onclick = () => { closeNav(); toggle.focus(); };
  shell.addEventListener("keydown", (e) => {
    if (e.key !== "Tab" || shell.dataset.open !== "true" || settingsOpen()) return;
    const focusable = [...shell.querySelectorAll('a, button, select')].filter((el) => el.getClientRects().length);
    const first = focusable[0], last = focusable[focusable.length - 1];
    if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus(); }
    else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
  });
  window.matchMedia("(min-width: 1101px)").addEventListener("change", (e) => { if (e.matches) closeNav(); });
  document.addEventListener("keydown", (e) => { if (e.key === "Escape" && shell.dataset.open === "true") { closeNav(); toggle.focus(); } });
  window.addEventListener("hashchange", () => { closeSettings(); closeNav(); route(); });
  window.addEventListener("resize", () => charts.forEach((c) => c.resize()));
  document.addEventListener("visibilitychange", pollLive);
  try { await loadPcs(); drawHeader(); } catch { drawHeader(true); }
  await route();
  pollLive();
  setInterval(pollLive, 2000);
  api("/api/version").then((v) => { document.getElementById("version").innerHTML = versionNote(v); document.getElementById("release").innerHTML = versionTag(v); }, () => {});
}
if (typeof echarts !== "undefined") start(); // the tests load this file without a page
