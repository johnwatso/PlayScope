// PlayScope UI. Plain JS + ECharts, no build step. Data comes from server.py's /api/*.
// The files under js/ are plain scripts that share one global scope, loaded in the order index.html lists them;
// js/router.js comes last and starts the page. Each view fetches, then returns { title, html, mount }. Only route()
// touches the page, so a slow response for a page you have already left can never replace the one you are on.
"use strict";
// Shared state, number and date formatting, icons, cards and sortable tables.

// ---------- state ----------
const stored = (k, d) => { try { return localStorage.getItem(k) ?? d; } catch { return d; } };
const store = (k, v) => { try { localStorage.setItem(k, v); } catch { /* private mode */ } };
const state = {
  kind: stored("kind", ""), days: stored("days", "30"), pc: stored("pc", ""), game: "", gameAxis: stored("gameAxis", "matches"), gameMarks: stored("gameMarks", "icons"), liveSpan: stored("liveSpan", "10"), showNotes: stored("showNotes", "off") === "on",
  rules: { minimum: stored("networkMinimum", "3"), spikes: stored("networkSpikes", "60"), loss: stored("networkLoss", "60") },
  serverSearch: "", serverFlagged: false, starred: false, region: "",
  benchTest: "",
  compare: { game: "", profile: "", gpu_driver: "", display_config: "", version: "", arena: "", mode: "" }, baseline: {}, selected: {}, compareBar: "fps_avg", compareAll: "", refineOpen: false,
  pcs: [], live: [], connected: null, connect: {},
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
const RATINGS = { smooth: "Smooth", some: "Some lag", rough: "Unstable" };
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
/** Lucide 1.89.0 icons, copied verbatim from lucide-static (see lucide-LICENSE.txt): one per page in the menu, the rest for headline numbers and controls. */
const ICONS = {
  health: '<path d="M2 12h5l3-9 4 18 3-9h5"/>',
  search: '<circle cx="11" cy="11" r="8"/><path d="m21 21-4.35-4.35"/>',
  expand: '<path d="M8 3H3v5m13-5h5v5M3 16v5h5m13-5v5h-5"/>',
  overview: '<rect width="7" height="7" x="3" y="3" rx="1"/><rect width="7" height="7" x="14" y="3" rx="1"/><rect width="7" height="7" x="14" y="14" rx="1"/><rect width="7" height="7" x="3" y="14" rx="1"/>', // Lucide "layout-grid"
  live: '<path d="M16.247 7.761a6 6 0 0 1 0 8.478"/><path d="M19.075 4.933a10 10 0 0 1 0 14.134"/><path d="M4.925 19.067a10 10 0 0 1 0-14.134"/><path d="M7.753 16.239a6 6 0 0 1 0-8.478"/><circle cx="12" cy="12" r="2"/>', // Lucide "radio"
  sessions: '<path d="M12.83 2.18a2 2 0 0 0-1.66 0L2.6 6.08a1 1 0 0 0 0 1.83l8.58 3.91a2 2 0 0 0 1.66 0l8.58-3.9a1 1 0 0 0 0-1.83z"/><path d="M2 12a1 1 0 0 0 .58.91l8.6 3.91a2 2 0 0 0 1.65 0l8.58-3.9A1 1 0 0 0 22 12"/><path d="M2 17a1 1 0 0 0 .58.91l8.6 3.91a2 2 0 0 0 1.65 0l8.58-3.9A1 1 0 0 0 22 17"/>', // Lucide "layers"
  matches: '<path d="m13 19 6-6"/><path d="M14.5 17.5 3.586 6.586A2 2 0 0 1 3 5.172V3h2.172a2 2 0 0 1 1.414.586L17.5 14.5"/><path d="m14.828 6.172 2.586-2.586A2 2 0 0 1 18.828 3H21v2.172a2 2 0 0 1-.586 1.414l-2.586 2.586"/><path d="m16 16 4 4"/><path d="m19 21 2-2"/><path d="m5 14 4 4"/><path d="m5 21-2-2"/><path d="M7.5 16.5 4 20"/>', // Lucide "swords"
  play: '<rect x="3" y="3" width="18" height="18" rx="2"/><path d="M9 9.003a1 1 0 0 1 1.517-.859l4.997 2.997a1 1 0 0 1 0 1.718l-4.997 2.997A1 1 0 0 1 9 14.996z"/>', // Lucide "square-play"
  games: '<line x1="6" x2="10" y1="11" y2="11"/><line x1="8" x2="8" y1="9" y2="13"/><line x1="15" x2="15.01" y1="12" y2="12"/><line x1="18" x2="18.01" y1="10" y2="10"/><path d="M17.32 5H6.68a4 4 0 0 0-3.978 3.59l-.017.152C2.604 9.416 2 14.456 2 16a3 3 0 0 0 3 3c1 0 1.5-.5 2-1l1.414-1.414A2 2 0 0 1 9.828 16h4.344a2 2 0 0 1 1.414.586L17 18c.5.5 1 1 2 1a3 3 0 0 0 3-3c0-1.545-.604-6.584-.685-7.258q-.01-.075-.017-.151A4 4 0 0 0 17.32 5"/>', // Lucide "gamepad-2"
  network: '<path d="M10 8v1"/><path d="M14 8v1"/><path d="M18 8v1"/><path d="M19 17a2 2 0 0 0-1.765 1.059l-.47.882A2 2 0 0 1 15 20H9a2 2 0 0 1-1.765-1.059l-.47-.882A2 2 0 0 0 5 17H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2z"/><path d="M6 8v1"/>', // Lucide "ethernet-port"
  servers: '<path d="M10 8v1"/><path d="M14 8v1"/><path d="M18 8v1"/><path d="M19 17a2 2 0 0 0-1.765 1.059l-.47.882A2 2 0 0 1 15 20H9a2 2 0 0 1-1.765-1.059l-.47-.882A2 2 0 0 0 5 17H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2z"/><path d="M6 8v1"/>', // Lucide "ethernet-port"
  compare: '<circle cx="18" cy="18" r="3"/><circle cx="6" cy="6" r="3"/><path d="M13 6h3a2 2 0 0 1 2 2v7"/><path d="M11 18H8a2 2 0 0 1-2-2V9"/>', // Lucide "git-compare"
  benchmarks: '<path d="m12 14 4-4"/><path d="M3.34 19a10 10 0 1 1 17.32 0"/>', // Lucide "gauge"
  pcs: '<path d="M12 18h6"/><path d="M6 18h.01"/><path d="M8 6h1"/><rect x="2" y="14" width="20" height="8" rx="2"/><rect x="4" y="2" width="16" height="12" rx="2"/>', // Lucide "computer"
  tuning: '<path d="M2 6h4m4 0h12M2 12h12m4 0h4M2 18h6m4 0h10"/><circle cx="8" cy="6" r="2"/><circle cx="16" cy="12" r="2"/><circle cx="10" cy="18" r="2"/>', // Lucide sliders-horizontal
  gpu: '<path d="M2 17h18a2 2 0 0 0 2-2V7a2 2 0 0 0-2-2H2"/><path d="M2 21V3"/><path d="M7 17v3a1 1 0 0 0 1 1h5a1 1 0 0 0 1-1v-3"/><circle cx="16" cy="11" r="2"/><circle cx="8" cy="11" r="2"/>', // Lucide "gpu"
  cpu: '<path d="M12 20v2"/><path d="M12 2v2"/><path d="M17 20v2"/><path d="M17 2v2"/><path d="M2 12h2"/><path d="M2 17h2"/><path d="M2 7h2"/><path d="M20 12h2"/><path d="M20 17h2"/><path d="M20 7h2"/><path d="M7 20v2"/><path d="M7 2v2"/><rect x="4" y="4" width="16" height="16" rx="2"/><rect x="8" y="8" width="8" height="8" rx="1"/>', // Lucide "cpu"
  thermometer: '<path d="M14 4v10.54a4 4 0 1 1-4 0V4a2 2 0 0 1 4 0"/>', // Lucide "thermometer"
  gauge: '<path d="m12 14 4-4"/><path d="M3.34 19a10 10 0 1 1 17.32 0"/>', // Lucide "gauge"
  fan: '<path d="M10.827 16.379a6.082 6.082 0 0 1-8.618-7.002l5.412 1.45a6.082 6.082 0 0 1 7.002-8.618l-1.45 5.412a6.082 6.082 0 0 1 8.618 7.002l-5.412-1.45a6.082 6.082 0 0 1-7.002 8.618z"/><path d="M12 12v.01"/>', // Lucide "fan"
  memory: '<path d="M12 12v-2"/><path d="M12 18v-2"/><path d="M16 12v-2"/><path d="M16 18v-2"/><path d="M2 11h1.5"/><path d="M20 18v-2"/><path d="M20.5 11H22"/><path d="M4 18v-2"/><path d="M8 12v-2"/><path d="M8 18v-2"/><rect x="2" y="6" width="20" height="10" rx="2"/>', // Lucide "memory-stick"
  pulse: '<path d="M22 12h-2.48a2 2 0 0 0-1.93 1.46l-2.35 8.36a.25.25 0 0 1-.48 0L9.24 2.18a.25.25 0 0 0-.48 0l-2.35 8.36A2 2 0 0 1 4.49 12H2"/>', // Lucide "activity"
  low: '<path d="M16 17h6v-6"/><path d="m22 17-8.5-8.5-5 5L2 7"/>', // Lucide "trending-down"
  clock: '<circle cx="12" cy="12" r="10"/><path d="M12 6v6l4 2"/>', // Lucide "clock"
  thermal: '<path d="M14 4v10.54a4 4 0 1 1-4 0V4a2 2 0 0 1 4 0"/>', // Lucide "thermometer"
  power: '<path d="M15.914 4a1.5 1.5 0 0 0-2.474-1.561l-9 9A1.5 1.5 0 0 0 5.5 14h4.002a.5.5 0 0 1 .471.666L8.086 20a1.5 1.5 0 0 0 2.475 1.56l9-9A1.5 1.5 0 0 0 18.5 10h-3.997a.5.5 0 0 1-.472-.667z"/>', // Lucide "zap"
  spike: '<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/>', // Lucide "triangle-alert"
  settings: '<path d="M9.671 4.136a2.34 2.34 0 0 1 4.659 0 2.34 2.34 0 0 0 3.319 1.915 2.34 2.34 0 0 1 2.33 4.033 2.34 2.34 0 0 0 0 3.831 2.34 2.34 0 0 1-2.33 4.033 2.34 2.34 0 0 0-3.319 1.915 2.34 2.34 0 0 1-4.659 0 2.34 2.34 0 0 0-3.32-1.915 2.34 2.34 0 0 1-2.33-4.033 2.34 2.34 0 0 0 0-3.831A2.34 2.34 0 0 1 6.35 6.051a2.34 2.34 0 0 0 3.319-1.915"/><circle cx="12" cy="12" r="3"/>', // Lucide "settings"
  menu: '<path d="M4 5h16"/><path d="M4 12h16"/><path d="M4 19h16"/>', // Lucide "menu"
  lost: '<path d="M12 22V12"/><path d="m16.5 14.5 5 5"/><path d="m16.5 19.5 5-5"/><path d="M21 10.5V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.729l7 4a2 2 0 0 0 2 .001l.13-.074"/><path d="M3.29 7 12 12l8.71-5"/><path d="m7.5 4.27 8.997 5.148"/>', // Lucide "package-x"
  driver: '<path d="M10 12h4"/><path d="M10 17h4"/><path d="M10 7h4"/><path d="M18 12h2"/><path d="M18 18h2"/><path d="M18 6h2"/><path d="M4 12h2"/><path d="M4 18h2"/><path d="M4 6h2"/><rect x="6" y="2" width="12" height="20" rx="2"/>', // Lucide "microchip"
  sliders: '<path d="M10 5H3"/><path d="M12 19H3"/><path d="M14 3v4"/><path d="M16 17v4"/><path d="M21 12h-9"/><path d="M21 19h-5"/><path d="M21 5h-7"/><path d="M8 10v4"/><path d="M8 12H3"/>', // Lucide "sliders-horizontal"
  globe: '<circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20"/><path d="M2 12h20"/>', // Lucide "globe"
  monitor: '<rect width="20" height="14" x="2" y="3" rx="2"/><line x1="8" x2="16" y1="21" y2="21"/><line x1="12" x2="12" y1="17" y2="21"/>', // Lucide "monitor"
  sun: '<circle cx="12" cy="12" r="4"/><path d="M12 2v2"/><path d="M12 20v2"/><path d="m4.93 4.93 1.41 1.41"/><path d="m17.66 17.66 1.41 1.41"/><path d="M2 12h2"/><path d="M20 12h2"/><path d="m6.34 17.66-1.41 1.41"/><path d="m19.07 4.93-1.41 1.41"/>', // Lucide "sun"
  sync: '<path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/>', // Lucide "refresh-cw"
  layers: '<path d="M12.83 2.18a2 2 0 0 0-1.66 0L2.6 6.08a1 1 0 0 0 0 1.83l8.58 3.91a2 2 0 0 0 1.66 0l8.58-3.9a1 1 0 0 0 0-1.83z"/><path d="M2 12a1 1 0 0 0 .58.91l8.6 3.91a2 2 0 0 0 1.65 0l8.58-3.9A1 1 0 0 0 22 12"/><path d="M2 17a1 1 0 0 0 .58.91l8.6 3.91a2 2 0 0 0 1.65 0l8.58-3.9A1 1 0 0 0 22 17"/>', // Lucide "layers"
  alert: '<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/>', // Lucide "triangle-alert"
  info: '<circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/>', // Lucide "info"
  check: '<circle cx="12" cy="12" r="10"/><path d="m16 9-5.5 5.5L8 12"/>', // Lucide "circle-check"
  up: '<path d="m5 12 7-7 7 7"/><path d="M12 19V5"/>', // Lucide "arrow-up"
  down: '<path d="M12 5v14"/><path d="m19 12-7 7-7-7"/>', // Lucide "arrow-down"
  bars: '<path d="M3 3v16a2 2 0 0 0 2 2h16"/><path d="M18 17V9"/><path d="M13 17V5"/><path d="M8 17v-3"/>', // Lucide "chart-column"
  timer: '<line x1="10" x2="14" y1="2" y2="2"/><line x1="12" x2="15" y1="14" y2="11"/><circle cx="12" cy="14" r="8"/>', // Lucide "timer"
  chevron: '<path d="m6 9 6 6 6-6"/>', // Lucide "chevron-down"
  close: '<path d="M18 6 6 18"/><path d="m6 6 12 12"/>', // Lucide "x"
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
const facts = (rows) => `<dl class="facts">${rows.filter(([, v]) => v != null && v !== "" && !String(v).startsWith("–")).map(([k, v, more = ""]) => `<div><dt>${esc(k)}</dt><dd>${esc(v)}${more}</dd></div>`).join("")}</dl>`;
/** `lead` with a small ? after it, which opens a short explanation underneath. `text` is trusted markup written here, never data. */
const why = (text, label = "What does this mean?", lead = "") => `<details class="why"><summary title="${esc(label)}">${lead}<span class="why-mark" aria-hidden="true">?</span><span class="why-label">${esc(label)}</span></summary><p>${text}</p></details>`;
const ESTIMATED_PING = "This server doesn’t answer ping, so PlayScope timed the last network router on the way to it instead. The real ping is usually a few milliseconds higher.";
const pingText = (ms, estimated) => (isNum(ms) ? `${estimated ? "~" : ""}${f0(ms)} ms` : "–");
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
// Browsers offer navigator.clipboard only over HTTPS and on localhost, and most dashboards are opened over HTTP.
async function copyText(text) {
  if (navigator.clipboard) return navigator.clipboard.writeText(text);
  const box = document.createElement("textarea"), focused = document.activeElement;
  box.value = text;
  box.setAttribute("readonly", "");
  box.style.cssText = "position:fixed;top:0;opacity:0";
  document.body.append(box);
  box.select();
  const copied = document.execCommand("copy");
  box.remove();
  focused?.focus();
  if (!copied) throw new Error("Couldn’t copy");
}
const connectLink = (c, dashboard) => `playscope://connect?${Object.entries({ url: c.url, org: c.org, bucket: c.bucket, token: c.token, ...(dashboard && { dashboard }) }).map(([k, v]) => `${k}=${encodeURIComponent(v)}`).join("&")}`;
const addPcSteps = () => {
  return `<ol><li>On the gaming PC, download <a href="https://github.com/johnwatso/PlayScope/releases/latest/download/PlayScope-Setup.exe">PlayScope-Setup.exe</a>. <a href="https://github.com/johnwatso/PlayScope/blob/main/docs/windows-app.md#verify-the-download">Verify the GitHub attestation</a> before running it as administrator. A Windows publisher certificate is optional. If verification fails, do not run the installer.</li>
  <li>Open <a href="#/settings"><b>Dashboard Settings</b></a> on that PC, create an upload token pinned to this PC’s name, then choose <b>Connect this PC</b> in the one-time result.</li>
  <li>PlayScope opens with the dashboard’s upload address and scoped token filled in. Check the PC name, then save.</li>
  <li>Play a match. It appears here when the match ends.</li></ol>`;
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
  ping: { k: "ping", label: "Ping", opt: true, v: (r) => r.network_metrics.ping_ms,
    html: (r) => r.network_metrics.ping_estimated && isNum(r.network_metrics.ping_ms) ? `<span title="Estimated: the server doesn’t answer ping">${pingText(r.network_metrics.ping_ms, true)}</span>` : unit(f0(r.network_metrics.ping_ms), " ms") },
  last: { k: "last", label: "Last played", html: (r) => day(r.last) },
};
/** `kind`: "match" or "play" leaves out what the other kind has; anything else shows both. */
const matchColumns = (kind = "") => [
  { k: "start", label: "Started", l: true, html: (m) => when(m.start) }, COL.pc(),
  { k: "game", label: "Game", l: true, html: gameLabel }, ...(kind ? [] : [{ k: "session_kind", label: "Type", l: true, html: (m) => isPlay(m) ? "Play session" : "Online match" }]),
  { k: "region", label: "Region", l: true, opt: true, v: (m) => isPlay(m) ? null : m.region || "Unknown", html: (m) => isPlay(m) ? "–" : regionLabel(m.region || "Unknown") },
  { k: "arena", label: "Arena", l: true, opt: true, v: (m) => (!isPlay(m) && m.arena ? m.arena : null),
    html: (m) => (!isPlay(m) && m.arena ? `<span title="${esc(m.mode || "")}">${esc(m.arena)}</span>` : "–") },
  { k: "ping", label: "Ping", opt: true, v: (m) => (!isPlay(m) && m.ping_samples > 0 ? m.ping_sum_ms / m.ping_samples : null),
    html: (m) => (!isPlay(m) && m.ping_samples > 0 ? (m.ping_estimated ? `<span title="Estimated: the server doesn’t answer ping">${pingText(m.ping_sum_ms / m.ping_samples, true)}</span>` : pingText(m.ping_sum_ms / m.ping_samples, false)) : "–") },
  { k: "minutes", label: "Length", html: (m) => dur(m.minutes) }, COL.fps, COL.low,
  { k: "pm_pc_latency_ms_avg", label: "PC latency", opt: true, html: (m) => unit(f1(m.pm_pc_latency_ms_avg), " ms"), sm: false }, COL.hotspot,
  { k: "connection", label: "Connection", l: true, opt: true, v: (m) => ({ smooth: 0, some: 1, rough: 2 })[m.connection], html: (m) => rating(m.connection) },
  { k: "spikes", label: "Lag spikes", opt: true, v: (m) => perHour(m.spikes, m.minutes), html: (m) => every(perHour(m.spikes, m.minutes)) },
  { k: "lost_packets", label: "Lost packets", opt: true, html: (m) => f0(m.lost_packets) },
  { k: "profile", label: "Profile", l: true, html: (m) => profileText(m.profile), sm: false },
  { k: "gpu_driver", label: "Driver", l: true, sm: false },
].filter((c) => kind !== "play" || !["region", "arena", "ping", "connection", "spikes", "lost_packets"].includes(c.k));
/** The list a recording belongs in. */
const recordingsPage = (m) => isPlay(m) ? "sessions/play" : "sessions/matches";
const matchLink = (m) => href("match", m.id);

/** Accessible modal confirmation dialog replacing window.confirm(). Restores focus on close. */
let dismissConfirmation = null;
function confirmDialog({ title = "Confirm", message = "", confirmLabel = "Confirm", cancelLabel = "Cancel", danger = false } = {}) {
  const dlg = document.getElementById("confirm-dialog");
  if (!dlg || dlg.open || typeof dlg.showModal !== "function") return Promise.resolve(false);
  const opener = document.activeElement;
  const titleEl = document.getElementById("confirm-title");
  const msgEl = document.getElementById("confirm-message");
  const cancelBtn = document.getElementById("confirm-cancel");
  const okBtn = document.getElementById("confirm-ok");
  titleEl.textContent = title;
  msgEl.textContent = message;
  cancelBtn.textContent = cancelLabel;
  okBtn.textContent = confirmLabel;
  okBtn.className = danger ? "btn btn-danger-solid" : "btn btn-primary";
  return new Promise((resolve) => {
    let settled = false;
    const finish = (result) => {
      if (settled) return;
      settled = true;
      cancelBtn.onclick = null;
      okBtn.onclick = null;
      dlg.oncancel = null;
      dlg.onclick = null;
      dlg.onclose = null;
      dismissConfirmation = null;
      if (dlg.open) dlg.close();
      if (opener?.isConnected && typeof opener.focus === "function") opener.focus({ preventScroll: true });
      resolve(result);
    };
    dismissConfirmation = () => finish(false);
    cancelBtn.onclick = () => finish(false);
    okBtn.onclick = () => finish(true);
    dlg.oncancel = (e) => { e.preventDefault(); finish(false); };
    dlg.onclose = () => finish(false);
    dlg.onclick = (e) => {
      if (e.target !== dlg) return;
      const r = dlg.getBoundingClientRect();
      if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom) finish(false);
    };
    dlg.showModal();
    // Focus cancel on destructive confirmations to prevent accidental Enter confirmation.
    (danger ? cancelBtn : okBtn).focus();
  });
}
