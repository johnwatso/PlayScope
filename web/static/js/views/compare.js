"use strict";
// The Compare page: one driver, tuning profile, PC or game version in detail, measured against another.

/** [tab label, noun, plural, icon, heading word] */
const BY = { driver: ["Driver", "driver", "drivers", "driver", "Driver"], profile: ["Tuning profile", "tuning profile", "tuning profiles", "sliders", "Profile"],
  pc: ["PC", "PC", "PCs", "pcs", "PC"], version: ["Game version", "game version", "game versions", "games", "Version"] };
/** Which way is better. Clocks, voltages, power, heat and fan speed are only different, never better or worse. */
const COMPARE_METRICS = [
  { k: "fps_avg", label: "Average FPS", f: f0, u: "", better: "higher", tone: "fps", bar: "Avg FPS" },
  { k: "fps_1pct_low", label: "1% low", f: f0, u: "", better: "higher", tone: "low", bar: "1% low" },
  { k: "fps_01pct_low", label: "0.1% low", f: f0, u: "", better: "higher", tone: "low", bar: "0.1% low" },
  { k: "pc_latency_ms", label: "PC latency", f: f1, u: "ms", better: "lower", tone: "latency", bar: "PC latency" },
  { k: "stutter_per_hour", label: "Stutters / h", f: f1, u: "", better: "lower", icon: "spike" },
  { k: "slow_seconds_per_hour", label: "Slow seconds / h", f: f1, u: "", better: "lower", icon: "timer", estimate: true },
  { k: "gpu_clock_avg", label: "GPU clock", f: f0, u: "MHz", icon: "pulse" },
  { k: "gpu_voltage_avg", label: "GPU voltage", f: fixed(3), u: "V", icon: "power" },
  { k: "gpu_power_avg", label: "GPU power", f: f0, u: "W" },
];
const metric = (k) => COMPARE_METRICS.find((m) => m.k === k);
const PRIMARY = ["fps_avg", "fps_1pct_low", "fps_01pct_low", "pc_latency_ms"].map(metric);
const SECONDARY = ["stutter_per_hour", "slow_seconds_per_hour", "gpu_clock_avg", "gpu_voltage_avg"].map(metric);
const value = (m, r) => (isNum(r?.[m.k]) ? `${m.f(r[m.k])}${m.u ? ` ${m.u}` : ""}` : "–");
/** Few recordings or little time: a difference of a few percent could be the maps and matches played. */
const thin = (r) => r.count < 3 || r.minutes < 20;

/** Keeps the chosen baseline while it is available, otherwise stock, then anything labelled, then the oldest. */
function pickBaseline(by, rows, avoid) {
  const pool = rows.length > 1 ? rows.filter((r) => r.name !== avoid) : rows; // never the one shown in detail
  if (!pool.some((r) => r.name === state.baseline[by])) state.baseline[by] = (pool.find((r) => /^stock$/i.test(r.name)) || pool.find((r) => r.name !== "unlabelled" && r.name !== NO_VERSION) || pool[0])?.name || "";
  return rows.find((r) => r.name === state.baseline[by]);
}
/** The one shown in detail: the chosen one while it is available, otherwise the most recently used that isn't the baseline. */
function pickSelected(by, rows, base) {
  const chosen = rows.find((r) => r.name === state.selected[by]);
  if (chosen && (chosen !== base || rows.length === 1)) return chosen;
  const pick = [...rows].sort((a, b) => b.last - a.last).find((r) => r !== base) || base;
  state.selected[by] = pick?.name || "";
  return pick;
}
/** Open on the game with the most to compare, then the most matches. */
const gameToCompare = (d) => {
  const score = (g) => { const rows = d.rows.filter((r) => r.game === g); return rows.length * 1e6 + rows.reduce((n, r) => n + r.count, 0); };
  return [...d.games].sort((a, b) => score(b) - score(a))[0] || "";
};
/** Percentage change from the baseline, and whether that is better, worse or only different. Null when either is missing.
 * `margin` is the run-to-run variation of the difference: a change inside it may be chance, so it isn't called better or
 * worse, and without one (too few recordings, or no per-recording values) a change is shown but not judged. */
function change(m, a, b, margin) {
  if (!isNum(a) || !isNum(b) || b === 0) return null;
  const p = ((a - b) / b) * 100, size = Math.abs(p);
  const text = `${p > 0 ? "+" : "−"}${size.toFixed(size < 10 ? 1 : 0)}%`, arrow = p > 0 ? "up" : "down";
  if (size < 0.5) return { p, cls: "same", text: "±0%", arrow: "" };
  if (!m.better) return { p, cls: "neutral", text, arrow };
  if (!isNum(margin)) return { p, cls: "untested", text, arrow };
  if (Math.abs(a - b) <= margin) return { p, cls: "noise", text, arrow, margin: (margin / b) * 100 };
  return { p, cls: (p > 0) === (m.better === "higher") ? "better" : "worse", text, arrow, margin: (margin / b) * 100 };
}
const CAVEAT = "These are averages over whatever was played. Maps, modes, graphics settings and frame caps aren’t recorded, so treat a difference as a guide, not a controlled benchmark.";
function changeChip(m, cmp) {
  const a = cmp.sel[m.k], b = cmp.base[m.k], c = change(m, a, b, cmp.margin[m.k]);
  if (!c) return "";
  const how = c.cls === "same" ? `About the same as ${cmp.base.name}` : `${Math.abs(c.p).toFixed(1)}% ${c.p > 0 ? "higher" : "lower"} than ${cmp.base.name}`;
  const pm = isNum(c.margin) ? ` (±${c.margin.toFixed(1)}%)` : "";
  const verdict = { better: ` That’s more than the usual run-to-run variation${pm}, so it’s likely real. Better.`, worse: ` That’s more than the usual run-to-run variation${pm}, so it’s likely real. Worse.`,
    noise: ` That’s within the usual run-to-run variation${pm}, so it may be chance.`, untested: POINT[m.k] == null ? " Single recordings aren’t kept for this measure, so it isn’t judged against run-to-run variation." : " There are too few recordings to tell this apart from run-to-run variation.",
    neutral: " Neither better nor worse on its own.", same: "" }[c.cls];
  const basis = cmp.all ? "all recordings, not matched" : "like-for-like recordings";
  return `<span class="chg ${c.cls}" tabindex="0" data-tip="${esc(`${how}: ${value(m, cmp.sel)} against ${value(m, cmp.base)}, from ${basis}.${verdict} ${CAVEAT}`)}">${c.arrow ? icon(c.arrow) : ""}${c.text}</span>`;
}

// ---------- like-for-like ----------
// Each row arrives split into parts by everything that must match (server.py CONTEXT). Only parts both sides have are
// compared, each weighted by how much both sides played it, so a faster PC or a lower resolution on one side can't pass
// for a better driver. This is a stratified comparison: within each part, only the compared thing differs.
const CONTEXT_LABELS = { pc: "PC", profile: "tuning profile", gpu_driver: "driver", display_config: "output settings", version: "game version", kind: "recording type" };
const CONTEXT_PLURALS = { pc: "PCs", profile: "tuning profiles", gpu_driver: "drivers", display_config: "output configurations", version: "game versions", kind: "recording types" };
const POINT = { fps_avg: 2, fps_1pct_low: 3, fps_01pct_low: 4, pc_latency_ms: 5, stutter_per_hour: 6 };
const WEIGHT = { stutter_per_hour: "stutter_observed_seconds", slow_seconds_per_hour: "slow_seconds_observed_seconds" };
const partId = (c) => JSON.stringify(c.key);
/** Parts both sides have, as [selected part, baseline part]. With `all`, each side whole, as one pair. */
function pairsOf(sel, base, all) {
  if (all) return [[{ ...sel, points: sel.contexts.flatMap((c) => c.points) }, { ...base, points: base.contexts.flatMap((c) => c.points) }]];
  const theirs = new Map(base.contexts.map((c) => [partId(c), c]));
  return sel.contexts.filter((c) => theirs.has(partId(c))).map((c) => [c, theirs.get(partId(c))]);
}
/** A part's weight: large only when both sides played it a fair amount (the harmonic mean of their times, halved). */
const pairWeight = (s, t, k) => { const x = s[WEIGHT[k] || "minutes"] || 0, y = t[WEIGHT[k] || "minutes"] || 0; return x + y > 0 ? (x * y) / (x + y) : 0; };
/** Each side's value over the parts both have readings for. */
function combined(pairs, k) {
  let w = 0, a = 0, b = 0;
  for (const [s, t] of pairs) {
    const pw = pairWeight(s, t, k);
    if (isNum(s[k]) && isNum(t[k]) && pw > 0) { w += pw; a += pw * s[k]; b += pw * t[k]; }
  }
  if (w) return [a / w, b / w];
  // Nothing to set against: each side over its own parts, so a value is still shown without a change.
  const one = (i) => { let n = 0, v = 0; for (const p of pairs) { const x = p[i]; const pw = x[WEIGHT[k] || "minutes"] || 0; if (isNum(x[k]) && pw > 0) { n += pw; v += pw * x[k]; } } return n ? v / n : null; };
  return [one(0), one(1)];
}
/** How far apart the two sides could be by chance: twice the standard error of the weighted difference, from how much
 * single recordings vary around their part's average (pooled across both sides). Null when there's too little to tell. */
function variation(pairs, k) {
  const i = POINT[k];
  if (i == null) return null;
  let squares = 0, n = 0, groups = 0, w = 0, v = 0;
  for (const [s, t] of pairs) {
    const xs = s.points.map((p) => p[i]).filter(isNum), ys = t.points.map((p) => p[i]).filter(isNum), pw = pairWeight(s, t, k);
    if (!xs.length || !ys.length || !(pw > 0)) continue;
    for (const list of [xs, ys]) { const mean = list.reduce((a, x) => a + x, 0) / list.length; squares += list.reduce((a, x) => a + (x - mean) ** 2, 0); n += list.length; groups++; }
    w += pw; v += pw * pw * (1 / xs.length + 1 / ys.length);
  }
  const df = n - groups;
  return df >= 2 && w ? (2 * Math.sqrt((squares / df) * v)) / w : null;
}
/** Everything the panel says about one pair: values, margins, what was matched and what was left out. */
function compareSides(sel, base, all = false) {
  const pairs = pairsOf(sel, base, all), used = (i) => pairs.reduce((n, p) => n + p[i].count, 0), time = (i) => pairs.reduce((n, p) => n + p[i].minutes, 0);
  const out = { all, pairs, sel: { name: sel.name, count: used(0), minutes: time(0) }, base: { name: base.name, count: used(1), minutes: time(1) }, margin: {} };
  for (const m of COMPARE_METRICS) {
    [out.sel[m.k], out.base[m.k]] = combined(pairs, m.k);
    out.margin[m.k] = variation(pairs, m.k);
  }
  return out;
}

const entityName = (by, name) => (by === "version" && name === NO_VERSION ? "Version not recorded" : by === "profile" && name === "unlabelled" ? "Unlabelled" : name);
const usedDates = (r) => (day(r.first) === day(r.last) ? day(r.first) : `${day(r.first)} – ${day(r.last)}`);
const checked = (r, prefix) => (r[`${prefix}_observed_seconds`] < 1 ? "less than 1 second" : dur(r[`${prefix}_observed_seconds`] / 60));
/** Why a value is missing, or how it was measured. */
function metricTip(m, r, matched = false) {
  if (m.k === "stutter_per_hour") return isNum(r[m.k]) ? `Unusually slow frames, counted one by one${r.stutter_observed_seconds != null ? ` over ${checked(r, "stutter")} of checked time in ${plural(r.stutter_matches, "recording")}` : matched ? " across matched recordings" : ""}. Separate from network lag spikes.`
    : "Not recorded: these recordings were made before the Windows app counted stutters frame by frame.";
  if (m.k === "slow_seconds_per_hour") return isNum(r[m.k]) ? `Estimated from each second’s longest frame${r.slow_seconds_observed_seconds != null ? `, over ${checked(r, "slow_seconds")} in ${plural(r.slow_seconds_matches, "older recording")}` : matched ? " across matched recordings" : ""}. Can’t count single stutters, so it isn’t mixed with stutter counts.`
    : "Only estimated for older recordings without frame-by-frame stutter counts.";
  return isNum(r[m.k]) ? matched ? "Like-for-like average, weighted by the time both sides played under each shared set of conditions." : `Average over ${dur(r.minutes)} played, weighted by recording length.` : "Not recorded for these recordings.";
}

async function viewCompare([by = "driver", game]) {
  if (!BY[by]) by = "driver";
  if (game) state.compare.game = game;
  const { game: _, ...held } = state.compare;
  const d = await api(`/api/compare?${query({ by, ...held })}`);
  if (!d.games.includes(state.compare.game)) state.compare.game = gameToCompare(d);
  const rows = d.rows.filter((r) => r.game === state.compare.game).sort((a, b) => a.first - b.first);
  const base = pickBaseline(by, rows, state.selected[by]), sel = pickSelected(by, rows, base), other = rows.length > 1 && sel !== base ? base : null;
  const active = Object.keys(d.options).filter((k) => held[k]);
  // "Use all recordings" holds only for the pair it was chosen for; any other pair opens like-for-like again.
  const pair = other ? JSON.stringify([by, state.compare.game, sel.name, other.name]) : "";
  const cmp = other ? compareSides(sel, other, state.compareAll === pair) : null;
  const art = d.rows.find((r) => r.game === state.compare.game && r.icon_url) || { game: state.compare.game };
  return {
    title: "Compare",
    html: `${pageHead("Compare", "Compare performance across drivers, tuning profiles, PCs and game versions.", filters())}
      ${compareTabs(by)}
      ${d.games.length ? `${compareFilters(d, by, held, art, active)}
        ${rows.length ? `<div class="cmp-grid">${overview(by, sel, cmp, rows)}${comparisonPanel(d, by, sel, other, cmp, rows, active.length > 0)}</div>
          ${rows.length > 1 ? `<details class="panel cmp-all"><summary>Full table <span class="muted">· ${plural(rows.length, BY[by][1], BY[by][2])} · overall averages, not matched</span></summary><div id="rows"></div></details>` : ""}`
        : `<section class="panel cmp-none"><p>No recordings of ${esc(state.compare.game)} match these filters.</p>${active.length ? `<button type="button" class="btn" data-clear>Clear filters</button>` : ""}</section>`}`
      : nothing("No recordings in this range.")}`,
    mount() {
      bindFilters();
      const on = (id, fn) => { const el = document.getElementById(id); if (el) el.onchange = () => { fn(el.value); refresh(); }; };
      on("c-game", (v) => { state.compare.game = v; if (game) history.replaceState(null, "", href("compare", by)); });
      on("c-base", (v) => { state.baseline[by] = v; });
      on("c-sel", (v) => { state.selected[by] = v; });
      document.querySelectorAll("[data-held]").forEach((el) => el.onchange = () => { state.compare[el.dataset.held] = el.value; refresh(); });
      document.querySelectorAll("[data-clear]").forEach((b) => b.onclick = () => { Object.keys(d.options).forEach((k) => { state.compare[k] = ""; }); refresh(); });
      const refine = document.getElementById("c-refine-btn");
      if (refine) refine.onclick = () => {
        state.refineOpen = refine.getAttribute("aria-expanded") !== "true";
        refine.setAttribute("aria-expanded", String(state.refineOpen));
        document.getElementById("c-refine").hidden = !state.refineOpen;
      };
      document.querySelectorAll("[data-all]").forEach((b) => b.onclick = () => { state.compareAll = b.dataset.all === "true" ? pair : ""; refresh(); });
      document.querySelectorAll("#c-bar button").forEach((b) => b.onclick = () => { state.compareBar = b.dataset.v; drawBars(by, sel, other, rows); });
      const caveatLink = document.querySelector(".cmp-star");
      if (caveatLink) caveatLink.onclick = showCompareCaveat;
      if (sel) drawBars(by, sel, other, rows);
      if (sel && sel.trend.length > 1) recordingChart("c-trend", sel, other);
      const table = document.getElementById("rows");
      if (table) dataTable(table, { rows, key: "first", asc: true, cols: allColumns(by, base) });
    },
  };
}
/** Keep this in-page link out of the hash router, while moving keyboard focus to its explanation. */
function showCompareCaveat(e) {
  e.preventDefault();
  const caveat = document.getElementById("cmp-caveat");
  if (!caveat) return;
  caveat.tabIndex = -1;
  caveat.focus({ preventScroll: true });
  caveat.scrollIntoView({ block: "nearest" });
}

function compareTabs(by) {
  return `<div class="cmp-tabs" role="navigation" aria-label="Compare by"><a href="#/review"${by==="review" ? ' aria-current="page"' : ""}>${icon("compare")}Before and after</a>${Object.entries(BY).map(([k, [label, , , ic]]) =>
    `<a href="${href("compare", k)}"${k === by ? ` aria-current="page"` : ""}>${icon(ic)}${label.includes(" ") ? `<span class="label-wide">${label}</span><span class="label-short">${label.split(" ").at(-1).replace(/^./, (c) => c.toUpperCase())}</span>` : `<span>${label}</span>`}</a>`).join("")}</div>`;
}
/** A labelled select with an icon inside it. */
const field = (label, lead, select, cls = "") => `<label class="cmp-field ${cls}"><span>${label}</span><span class="cmp-select">${lead}${select}</span></label>`;
/** How a part's value reads, for each thing a comparison holds the same. */
function contextText(d, dim, v) {
  if (dim === "display_config") return v === "Not recorded" ? "Output not recorded" : displayText(d.displays?.[v]);
  if (dim === "version") return v === NO_VERSION ? "Version not recorded" : `Version ${v}`;
  if (dim === "kind") return v === "play" ? "Play sessions" : "Online matches";
  if (dim === "profile") return !v ? "No tuning profile" : v === "unlabelled" ? "Unlabelled profile" : `${v} profile`;
  if (dim === "gpu_driver") return v ? `Driver ${v}` : "Driver not recorded";
  return v;
}
const notRecorded = (dim, v) => (dim === "display_config" && v === "Not recorded") || (dim === "version" && v === NO_VERSION) || (dim === "gpu_driver" && !v);
const listText = (items) => (items.length < 2 ? items.join("") : `${items.slice(0, -1).join(", ")} and ${items.at(-1)}`);
/** The game, and the hand-set filters behind Refine: matching already holds these the same, so they are rarely needed. */
function compareFilters(d, by, held, art, active) {
  const labels = { profile: ["Tuning profile", "sliders", "All profiles"], gpu_driver: ["Driver", "driver", "All drivers"], display_config: ["Output configuration", "monitor", "All configurations"], version: ["Game version", "games", "All versions"], arena: ["Arena", "games", "All arenas"], mode: ["Mode", "sliders", "All modes"] };
  // Two configurations can read the same in short form (240 Hz and 239.96 Hz); those keep their full description.
  const short = (v) => displayText(d.displays?.[v]), counts = {};
  d.options.display_config?.forEach((v) => { counts[short(v)] = (counts[short(v)] || 0) + 1; });
  const label = (k, v) => (k === "display_config" ? (counts[short(v)] > 1 ? v : short(v)) : k === "version" ? (v === NO_VERSION ? "Not recorded" : v) : entityName(k === "profile" ? "profile" : "", v));
  const keys = Object.keys(d.options), open = state.refineOpen || false;
  const held_ = listText((d.context || []).map((k) => CONTEXT_LABELS[k]));
  return `<div class="cmp-filters">
    ${field("Game", gameArtwork(art), `<select id="c-game">${options(d.games.map((g) => [g, g]), state.compare.game)}</select>`, "game")}
    ${keys.length ? `<div class="cmp-refine-bar"><button type="button" class="btn" id="c-refine-btn" aria-expanded="${open}" aria-controls="c-refine">${icon("sliders")}Refine${active.length ? ` <span class="count">${active.length}</span>` : ""}</button>
      ${active.length ? `<button type="button" class="text-btn" data-clear>Clear</button>` : ""}</div>` : ""}
  </div>
  ${keys.length ? `<div class="cmp-refine" id="c-refine"${open ? "" : " hidden"}>
    <p class="muted small">Comparisons already match the ${esc(held_)}, so each difference comes from the ${esc(BY[by][1])} alone. Use these to look at one setup only.</p>
    <div class="cmp-refine-fields">${keys.map((k) => field(labels[k][0], icon(labels[k][1]), `<select data-held="${k}">${options([["", labels[k][2]], ...d.options[k].filter(Boolean).map((v) => [v, label(k, v)])], held[k] || "")}</select>`, k === "display_config" ? "wide" : "")).join("")}</div>
  </div>` : ""}`;
}

/** The selected driver, profile, PC or version in detail. */
function overview(by, sel, cmp, rows) {
  const [, noun, , ic, word] = BY[by], name = entityName(by, sel.name);
  const pcs = by !== "pc" && sel.pcs.length > 1 ? `<span tabindex="0" data-tip="${esc(`Recorded on ${listText(sel.pcs)}. Comparisons match each PC with itself.`)}">${plural(sel.pcs.length, "PC")}</span>` : "";
  const title = rows.length > 1
    ? `<label class="cmp-pick"><span class="sr">Show ${noun}</span><select id="c-sel">${options(rows.map((r) => [r.name, `${word} ${entityName(by, r.name)}`]), sel.name)}</select></label>`
    : `<h2>${by === "version" && sel.name === NO_VERSION ? "" : `${word} `}${esc(name)}</h2>`;
  const matched = Boolean(cmp && !cmp.all && cmp.pairs.length > 0);
  const shown = matched ? cmp.sel : sel;
  const subset = matched && cmp.sel.count < sel.count;
  const chip = (m) => (cmp && (cmp.pairs.length || cmp.all) ? changeChip(m, cmp) : "");
  const scope = matched
    ? `Matched ${plural(cmp.sel.count, "recording")} (${dur(cmp.sel.minutes)})${subset ? ` of ${f0(sel.count)} total` : ""} · Overall: ${usedDates(sel)}${pcs ? ` · ${pcs}` : ""}`
    : `${plural(sel.count, "recording")} · ${dur(sel.minutes)} played · ${usedDates(sel)}${pcs ? ` · ${pcs}` : ""}`;
  return `<section class="panel cmp-main" aria-label="${esc(`${word} ${name}`)}">
    <div class="cmp-head">
      <span class="cmp-icon">${icon(ic)}</span>
      <div class="cmp-title">${title}<p>${scope}</p></div>
      ${displaySummary(sel.displays)}
    </div>
    <dl class="kpis">${PRIMARY.map((m) => `<div class="kpi tone-${m.tone}"><dt>${m.label}</dt><dd><span class="kpi-value" tabindex="0" data-tip="${esc(metricTip(m, shown, matched))}">${isNum(shown[m.k]) ? m.f(shown[m.k]) : "–"}${m.u && isNum(shown[m.k]) ? `<small>${m.u}</small>` : ""}</span>${chip(m)}${matched && isNum(sel[m.k]) ? `<span class="kpi-overall">Overall: ${value(m, sel)}</span>` : ""}</dd></div>`).join("")}</dl>
    <dl class="kpis minor">${SECONDARY.map((m) => `<div>${icon(m.icon)}<dt>${m.label}${m.estimate ? ` <span class="muted">(est.)</span>` : ""}</dt><dd tabindex="0" data-tip="${esc(metricTip(m, shown, matched))}">${value(m, shown)}</dd></div>`).join("")}</dl>
    <div class="cmp-chart">
      <div class="cmp-chart-head"><h3>FPS by recording</h3><span class="muted small">${sel.trend.length > 1 ? `Each point is one recording${cmp ? `, with ${esc(entityName(by, cmp.base.name))} for reference` : ""}` : ""}</span></div>
      ${sel.trend.length > 1 ? `<div class="chart" id="c-trend" role="img" aria-label="${esc(`Average FPS and 1% low for each recording with ${word} ${name}`)}"></div>`
        : `<p class="cmp-quiet">One recording so far. A trend appears after the next one.</p>`}
    </div>
    ${details(sel)}
  </section>`;
}
/** Everything else that was measured, and what the numbers do and don't account for. */
function details(r) {
  const extra = [["GPU power", unit(f0(r.gpu_power_avg), " W")], ["GPU hotspot, average", unit(f0(r.gpu_hotspot_avg), "°C")], ["GPU hotspot, peak", unit(f0(r.gpu_hotspot_max), "°C")],
    ["GPU fan", unit(f0(r.gpu_fan_rpm_avg), " rpm")], ["GPU memory clock", unit(f0(r.gpu_mem_clock_avg), " MHz")], ["CPU power", unit(f0(r.cpu_power_avg), " W")],
    ["Displayed FPS", f0(r.fps_displayed_avg)], ["Until displayed", unit(f1(r.until_displayed_ms), " ms")],
    ["Frame-by-frame stutters checked", isNum(r.stutter_per_hour) ? `${checked(r, "stutter")} in ${plural(r.stutter_matches, "recording")}` : null],
    ["Slow seconds estimated over", isNum(r.slow_seconds_per_hour) ? `${checked(r, "slow_seconds")} in ${plural(r.slow_seconds_matches, "recording")}` : null],
    ["Recordings", recordingCount(r)], ["PCs", r.pcs.join(", ")], ["Game versions", r.versions ? f0(r.versions) : null]];
  const configs = r.displays || [];
  return `<details class="cmp-details"><summary><span>Captured settings &amp; details</span><span class="muted small">${configs.length === 1 ? (configs[0].recorded ? "One output configuration" : "Output not recorded") : `${configs.length} output configurations`}</span></summary>
    <h4>Output settings</h4>
    <ul class="cmp-configs">${configs.map((c) => `<li>${displayBadges(c)}<span class="muted small">${plural(c.count, "recording")} · ${dur(c.minutes)}${c.recorded ? ` · ${esc(c.key)}` : ""}</span></li>`).join("")}</ul>
    <h4>Other measurements</h4>
    ${facts(extra)}
    <p class="muted small cmp-fine">These numbers cover every recording shown here, averaged by how long each lasted. Each recording is labelled by the output settings sampled most often; FreeSync was read at recording start. Output settings are separate from the game’s render resolution, graphics quality, map, mode and in-game frame cap. Stutter rates use only checked time; slow-second estimates are kept separate. <a href="#/help">What the numbers mean</a></p>
  </details>`;
}

/** What was held the same, what was left out, and what the numbers still don't account for. */
function matchSummary(d, by, cmp, selRow, baseRow) {
  const dims = d.context || [], sel = esc(entityName(by, cmp.sel.name)), base = esc(entityName(by, cmp.base.name));
  const valuesOf = (rows, i) => [...new Set(rows.map((c) => c.key[i]))];
  if (cmp.all) {
    const differ = dims.filter((dim, i) => valuesOf(selRow.contexts, i).sort().join("|") !== valuesOf(baseRow.contexts, i).sort().join("|")).map((k) => CONTEXT_LABELS[k]);
    return `<div class="cmp-match raw">${icon("alert")}<div><b>All recordings, not matched.</b> ${differ.length ? `The ${esc(listText(differ))} ${differ.length > 1 ? "differ" : "differs"} between the two, so part of any difference may come from that.` : "Both sides were recorded under the same conditions overall."}
      ${pairsOf(selRow, baseRow, false).length ? ` <button type="button" class="text-btn" data-all="false">Match like-for-like</button>` : ""}</div></div>`;
  }
  const chips = dims.map((dim, i) => {
    const vs = valuesOf(cmp.pairs.map((p) => p[0]), i), unknown = vs.some((v) => notRecorded(dim, v));
    const text = vs.length === 1 ? contextText(d, dim, vs[0]) : `${vs.length} ${CONTEXT_PLURALS[dim]}`;
    const tip = `${vs.length > 1 ? `Compared within each ${dim === "display_config" ? "output configuration" : CONTEXT_LABELS[dim]} and then combined: ${vs.map((v) => contextText(d, dim, v)).join("; ")}.` : `Both sides: ${contextText(d, dim, vs[0])}.`}${unknown ? " Not recorded on some recordings, so it can’t be confirmed as the same." : ""}`;
    return `<li class="${unknown ? "unknown" : ""}" tabindex="0" data-tip="${esc(tip)}">${esc(dim === "display_config" && vs.length === 1 && !unknown ? displayText(d.displays?.[vs[0]]).split(" · ").slice(0, 2).join(" · ") : text)}</li>`;
  }).join("");
  const left = (row, i) => row.contexts.filter((c) => !cmp.pairs.some((p) => partId(p[i]) === partId(c)));
  const leftSel = left(selRow, 0), leftBase = left(baseRow, 1), leftCount = [...leftSel, ...leftBase].reduce((n, c) => n + c.count, 0);
  const describe = (c) => `${plural(c.count, "recording")}: ${c.key.map((v, i) => contextText(d, dims[i], v)).join(" · ")}`;
  const leftTip = [leftSel.length ? `${entityName(by, cmp.sel.name)}: ${leftSel.slice(0, 3).map(describe).join("; ")}${leftSel.length > 3 ? "; and more" : ""}.` : "",
    leftBase.length ? `${entityName(by, cmp.base.name)}: ${leftBase.slice(0, 3).map(describe).join("; ")}${leftBase.length > 3 ? "; and more" : ""}.` : ""].filter(Boolean).join(" ");
  return `<div class="cmp-match">
    <p class="cmp-match-head">${icon("check")}<b>Like-for-like</b><span class="muted">· matched on</span></p>
    <ul class="cmp-matched">${chips}</ul>
    <p class="muted small">Uses ${f0(cmp.sel.count)} of ${plural(selRow.count, "recording")} with ${sel} and ${f0(cmp.base.count)} of ${f0(baseRow.count)} with ${base}.${leftCount ? ` <span class="left-out" tabindex="0" data-tip="${esc(`Left out because nothing on the other side was recorded the same way. ${leftTip}`)}">${plural(leftCount, "recording")} left out</span>` : ""}
      <button type="button" class="text-btn" data-all="true">Use all recordings</button></p>
  </div>`;
}
/** Why there is no like-for-like comparison: the things the two were never recorded with in common. */
function noMatch(d, by, selRow, baseRow) {
  const dims = d.context || [];
  const apart = dims.filter((dim, i) => { const mine = new Set(selRow.contexts.map((c) => c.key[i])); return !baseRow.contexts.some((c) => mine.has(c.key[i])); });
  const why = apart.length ? `They were never recorded with the same ${listText(apart.map((k) => CONTEXT_LABELS[k]))}.`
    : `They were never recorded with the same combination of ${listText(dims.map((k) => CONTEXT_LABELS[k]))}.`;
  return `<div class="cmp-empty compact">${icon("info")}<h3>No like-for-like recordings</h3><p>${esc(entityName(by, selRow.name))} and ${esc(entityName(by, baseRow.name))} can’t be compared fairly yet. ${esc(why)} Play with each under the same conditions to compare them.</p>
    <button type="button" class="btn" data-all="true">Compare all recordings anyway</button></div>`;
}
/** Notes on how far the comparison can be trusted, each [tone, label, explanation]. */
function cautions(d, cmp, selRow, baseRow) {
  const out = [], sides = [cmp.sel, cmp.base];
  const few = sides.filter((r) => r.count < 3 || r.minutes < 20);
  if (few.length) out.push(["warn", "Not much data", `${few.map((r) => `${r.name} has ${plural(r.count, "recording")} (${dur(r.minutes)})`).join("; ")} in this comparison. Single matches vary a lot, so a few percent may be chance.`]);
  const used = cmp.all ? [...(selRow.displays || []), ...(baseRow.displays || [])] : cmp.pairs.map((p) => d.displays?.[p[0].key[(d.context || []).indexOf("display_config")]]).filter(Boolean);
  if (used.some((c) => c.mixed || c.limited)) out.push(["warn", "Settings changed during play", "The output, refresh rate or HDR changed during some recordings. Each is labelled by the settings sampled most often."]);
  if (isNum(cmp.sel.stutter_per_hour) !== isNum(cmp.base.stutter_per_hour)) out.push(["info", "Stutters measured differently", "One side has frame-by-frame stutter counts and the other only older slow-second estimates. The two aren’t compared with each other."]);
  return out;
}
function comparisonPanel(d, by, sel, base, cmp, rows, filtered) {
  const [label, noun] = BY[by];
  const head = `<div class="cmp-side-head"><span class="cmp-icon">${icon("bars")}</span><div><h2>${label} comparison</h2><p>${base ? `How ${esc(entityName(by, sel.name))} did against another ${noun}.` : `Compare this ${noun} with another one.`}</p></div></div>`;
  if (!base) {
    const noVersions = by === "version" && rows.every((r) => r.name === NO_VERSION);
    const text = noVersions ? `No game versions recorded for ${esc(state.compare.game)} yet. Recordings made before the Windows app recorded game versions show as ${NO_VERSION}.`
      : by === "pc" ? `Only one PC has recordings of ${esc(state.compare.game)}. Matches from a second PC will show up here. <a href="#/pcs">Add a PC</a>`
      : `Only one ${noun} has been recorded for ${esc(state.compare.game)}${state.days === "all" ? "" : " in this range"}. Play with another ${noun}${state.days === "all" ? "" : ", or choose a longer range"}${filtered ? " or clear a filter" : ""}, and the two can be compared here.`;
    return `<aside class="panel cmp-side">${head}<div class="cmp-empty">${icon("bars")}<h3>Nothing to compare yet</h3><p>${text}</p></div></aside>`;
  }
  const comparable = cmp.all || cmp.pairs.length > 0;
  const shown = COMPARE_METRICS.filter((m) => isNum(cmp.sel[m.k]) || isNum(cmp.base[m.k]));
  const cell = (m, r, row) => `<span${isNum(r[m.k]) ? "" : ` class="muted" tabindex="0" data-tip="${esc(metricTip(m, row))}"`}>${value(m, r)}</span>`;
  const notes = comparable ? cautions(d, cmp, sel, base) : [];
  return `<aside class="panel cmp-side">${head}<div class="cmp-side-body"><div>
    ${field("Compare with", "", `<select id="c-base">${options(rows.filter((r) => r !== sel).map((r) => [r.name, `${entityName(by, r.name)} (${plural(r.count, "recording")})`]), base.name)}</select>`, "inline")}
    ${comparable ? matchSummary(d, by, cmp, sel, base) : noMatch(d, by, sel, base)}
    ${notes.length ? `<ul class="cmp-notes">${notes.map(([tone, text, tip]) => `<li class="${tone}" tabindex="0" data-tip="${esc(tip)}">${icon(tone === "warn" ? "alert" : "info")}${text}</li>`).join("")}</ul>` : ""}
    ${comparable ? `<div class="cmp-table"><table>
      <thead><tr><th scope="col" class="l">Metric</th><th scope="col" title="${esc(base.name)}">${esc(entityName(by, base.name))}</th><th scope="col" title="${esc(sel.name)}">${esc(entityName(by, sel.name))}</th><th scope="col">Change<a class="cmp-star" href="#cmp-caveat" aria-label="About these averages">*</a></th></tr></thead>
      <tbody>${shown.map((m) => `<tr><th scope="row" class="l">${m.label}${m.estimate ? " (est.)" : ""}</th><td>${cell(m, cmp.base, base)}</td><td class="sel">${cell(m, cmp.sel, sel)}</td><td>${changeChip(m, cmp) || `<span class="muted">–</span>`}</td></tr>`).join("")}</tbody>
    </table></div>
    <p class="muted small cmp-key">Green and red are changes bigger than the usual run-to-run variation. Grey ones may be chance, have too few recordings to judge, or are only different (clocks, voltage and power).</p>
    <p class="cmp-caveat" id="cmp-caveat">${icon("info")}<span><b>*</b> ${CAVEAT}</span></p>` : ""}
    </div><div class="cmp-side-bars"><div class="cmp-bars-head"><h3 id="c-bar-title">${rows.length > 2 ? `Every ${noun}` : "Side by side"}</h3>
      <div class="seg" id="c-bar" role="group" aria-label="Metric">${PRIMARY.map((m) => `<button type="button" data-v="${m.k}" aria-pressed="${(state.compareBar || "fps_avg") === m.k}">${m.bar}</button>`).join("")}</div></div>
    <div id="c-bars"></div>
    <p class="muted small">Overall averages, not matched.${rows.length > 2 ? ` Choose a ${noun} to show it in detail.` : ""}</p>
  </div></div></aside>`;
}
/** Horizontal bars from zero, one per driver (or profile, PC, version), oldest first. */
function drawBars(by, sel, base, rows) {
  const el = document.getElementById("c-bars");
  if (!el) return;
  const m = metric(state.compareBar || "fps_avg"), max = Math.max(...rows.map((r) => r[m.k]).filter(isNum), 0);
  document.querySelectorAll("#c-bar button").forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.v === m.k)));
  const bar = (r) => {
    const role = r === sel ? "sel" : r === base ? "base" : "";
    const width = isNum(r[m.k]) && max > 0 ? (r[m.k] / max) * 100 : 0;
    const what = r === sel ? "shown in detail" : r === base ? "compared with" : "";
    return `<li class="${role}"><button type="button" data-pick="${esc(r.name)}" aria-label="${esc(`${entityName(by, r.name)}: ${value(m, r)}${what ? `, ${what}` : ""}. Show in detail`)}"${r === sel ? " disabled" : ""}>
      <span class="cmp-bar-name">${esc(entityName(by, r.name))}</span><span class="cmp-bar-track"><span style="width:${width.toFixed(1)}%"></span></span><span class="cmp-bar-value">${value(m, r)}</span></button></li>`;
  };
  el.innerHTML = `<ul class="cmp-bars">${rows.map(bar).join("")}</ul>${m.better === "lower" ? `<p class="muted small">Lower is better.</p>` : ""}`;
  el.querySelectorAll("[data-pick]").forEach((b) => b.onclick = () => { state.selected[by] = b.dataset.pick; refresh(); });
}
/** One point per recording, on the dates they were played: never joined into one long session. */
function recordingChart(id, sel, base) {
  const dots = { showSymbol: true, symbolSize: 6, smooth: false, sampling: undefined };
  const points = (r, i) => r.trend.map((t, n) => [t[0] * 1000, t[i], n]).sort((a, b) => a[0] - b[0]);
  const series = [line("Average FPS", points(sel, 1), 0, dots), line("1% low", points(sel, 2), 1, dots)];
  if (base) series.push(line(`${base.name}, average`, points(base, 1), 9, { ...dots, symbolSize: 5, lineStyle: { width: 1.5, type: "dashed", color: INK.muted }, itemStyle: { color: INK.muted, borderColor: INK.panel, borderWidth: 1.5 } }));
  const sources = [sel, sel, base];
  chart(id, series, { fromZero: true, tooltip: { trigger: "item", formatter: (p) => {
    const r = sources[p.seriesIndex], t = r.trend[p.value[2]];
    const more = [t[4] && t[4] !== NO_VERSION ? `Version ${t[4]}` : "", multiPc() ? t[5] : ""].filter(Boolean).map(esc).join(" · ");
    return `<b>${esc(when(t[0]))}</b> · ${dur((t[3] - t[0]) / 60)}<br>${p.marker}${esc(p.seriesName)}: <b>${f0(p.value[1])}</b>${more ? `<br><span style="opacity:.75">${more}</span>` : ""}`;
  } } });
}
/** The full table, for more than the panel holds. */
function allColumns(by, base) {
  const [title] = BY[by];
  const cell = (m) => ({ k: m.k, label: m.label, opt: true, html: (r) => `${value(m, r)}${m.better && r !== base && base ? delta(r[m.k], base[m.k], m.better === "higher") : ""}` });
  return [{ k: "name", label: title, l: true, html: (r) => `${esc(entityName(by, r.name))}${r === base ? ` <span class="muted small">baseline</span>` : ""}` },
    { k: "count", label: "Recordings" }, { k: "minutes", label: "Played", html: (r) => dur(r.minutes) },
    { k: "display_configs", label: "Output settings", l: true, v: (r) => r.display_configs.join(), html: (r) => displaySummary(r.displays) },
    ...COMPARE_METRICS.map(cell),
    { k: "gpu_hotspot_avg", label: "Hotspot avg", opt: true, html: (r) => unit(f0(r.gpu_hotspot_avg), "°") }, { k: "gpu_fan_rpm_avg", label: "GPU fan", opt: true, html: (r) => unit(f0(r.gpu_fan_rpm_avg), " rpm") },
    { k: "cpu_power_avg", label: "CPU power", opt: true, html: (r) => unit(f0(r.cpu_power_avg), " W") }, { k: "first", label: "Used", l: true, html: usedDates }];
}
