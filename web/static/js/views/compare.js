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
/** Percentage change from the baseline, and whether that is better, worse or only different. Null when either is missing. */
function change(m, a, b) {
  if (!isNum(a) || !isNum(b) || b === 0) return null;
  const p = ((a - b) / b) * 100, size = Math.abs(p);
  if (size < 0.5) return { p, cls: "same", text: "±0%", arrow: "" };
  return { p, cls: !m.better ? "neutral" : (p > 0) === (m.better === "higher") ? "better" : "worse", text: `${p > 0 ? "+" : "−"}${size.toFixed(size < 10 ? 1 : 0)}%`, arrow: p > 0 ? "up" : "down" };
}
function changeChip(m, sel, base) {
  const c = change(m, sel[m.k], base[m.k]);
  if (!c) return "";
  const how = c.cls === "same" ? "About the same as" : `${Math.abs(c.p).toFixed(1)}% ${c.p > 0 ? "higher" : "lower"} than`;
  const judged = c.cls === "better" ? " Better." : c.cls === "worse" ? " Worse." : c.cls === "neutral" ? " Neither better nor worse on its own." : "";
  return `<span class="chg ${c.cls}" tabindex="0" data-tip="${esc(`${how} ${base.name} (${value(m, base)}).${judged}`)}">${c.arrow ? icon(c.arrow) : ""}${c.text}</span>`;
}
const entityName = (by, name) => (by === "version" && name === NO_VERSION ? "Version not recorded" : by === "profile" && name === "unlabelled" ? "Unlabelled" : name);
const usedDates = (r) => (day(r.first) === day(r.last) ? day(r.first) : `${day(r.first)} – ${day(r.last)}`);
const checked = (r, prefix) => (r[`${prefix}_observed_seconds`] < 1 ? "less than 1 second" : dur(r[`${prefix}_observed_seconds`] / 60));
/** Why a value is missing, or how it was measured. */
function metricTip(m, r) {
  if (m.k === "stutter_per_hour") return isNum(r[m.k]) ? `Unusually slow frames, counted one by one over ${checked(r, "stutter")} of checked time in ${plural(r.stutter_matches, "recording")}. Separate from network lag spikes.`
    : "Not recorded: these recordings were made before the Windows app counted stutters frame by frame.";
  if (m.k === "slow_seconds_per_hour") return isNum(r[m.k]) ? `Estimated from each second’s longest frame, over ${checked(r, "slow_seconds")} in ${plural(r.slow_seconds_matches, "older recording")}. Can’t count single stutters, so it isn’t mixed with stutter counts.`
    : "Only estimated for older recordings without frame-by-frame stutter counts.";
  return isNum(r[m.k]) ? `Average over ${dur(r.minutes)} played, weighted by recording length.` : "Not recorded for these recordings.";
}

async function viewCompare([by = "driver", game]) {
  if (!BY[by]) by = "driver";
  if (game) state.compare.game = game;
  const { game: _, ...held } = state.compare;
  const d = await api(`/api/compare?${query({ by, ...held })}`);
  if (!d.games.includes(state.compare.game)) state.compare.game = gameToCompare(d);
  const rows = d.rows.filter((r) => r.game === state.compare.game).sort((a, b) => a.first - b.first);
  const base = pickBaseline(by, rows, state.selected[by]), sel = pickSelected(by, rows, base), other = rows.length > 1 && sel !== base ? base : null;
  const filtered = Object.values(held).some(Boolean);
  const art = d.rows.find((r) => r.game === state.compare.game && r.icon_url) || { game: state.compare.game };
  return {
    title: "Compare",
    html: `${pageHead("Compare", "Compare performance across drivers, tuning profiles, PCs and game versions.", filters())}
      ${compareTabs(by)}
      ${d.games.length ? `${compareFilters(d, by, held, art)}
        ${rows.length ? `<div class="cmp-grid">${overview(by, sel, other, rows)}${comparisonPanel(by, sel, other, rows, filtered)}</div>
          ${rows.length > 1 ? `<details class="panel cmp-all"><summary>Full table <span class="muted">· ${plural(rows.length, BY[by][1], BY[by][2])} · ${esc(state.compare.game)}</span></summary><div id="rows"></div></details>` : ""}`
        : `<section class="panel cmp-none"><p>No recordings of ${esc(state.compare.game)} match these filters.</p>${filtered ? `<button type="button" class="btn" id="c-clear">Clear filters</button>` : ""}</section>`}`
      : nothing("No recordings in this range.")}`,
    mount() {
      bindFilters();
      const on = (id, fn) => { const el = document.getElementById(id); if (el) el.onchange = () => { fn(el.value); refresh(); }; };
      on("c-game", (v) => { state.compare.game = v; if (game) history.replaceState(null, "", href("compare", by)); });
      on("c-base", (v) => { state.baseline[by] = v; });
      on("c-sel", (v) => { state.selected[by] = v; });
      document.querySelectorAll("[data-held]").forEach((el) => el.onchange = () => { state.compare[el.dataset.held] = el.value; refresh(); });
      const clear = document.getElementById("c-clear");
      if (clear) clear.onclick = () => { Object.keys(held).forEach((k) => { state.compare[k] = ""; }); refresh(); };
      document.querySelectorAll("[data-pick]").forEach((b) => b.onclick = () => { state.selected[by] = b.dataset.pick; refresh(); });
      document.querySelectorAll("#c-bar button").forEach((b) => b.onclick = () => { state.compareBar = b.dataset.v; drawBars(by, sel, other, rows); });
      if (sel) drawBars(by, sel, other, rows);
      if (sel && sel.trend.length > 1) recordingChart("c-trend", sel, other);
      const table = document.getElementById("rows");
      if (table) dataTable(table, { rows, key: "first", asc: true, cols: allColumns(by, base) });
    },
  };
}

function compareTabs(by) {
  return `<div class="cmp-tabs" role="navigation" aria-label="Compare by">${Object.entries(BY).map(([k, [label, , , ic]]) =>
    `<a href="${href("compare", k)}"${k === by ? ` aria-current="page"` : ""}>${icon(ic)}${label.includes(" ") ? `<span class="label-wide">${label}</span><span class="label-short">${label.split(" ").at(-1).replace(/^./, (c) => c.toUpperCase())}</span>` : `<span>${label}</span>`}</a>`).join("")}</div>`;
}
/** A labelled select with an icon inside it. */
const field = (label, lead, select, cls = "") => `<label class="cmp-field ${cls}"><span>${label}</span><span class="cmp-select">${lead}${select}</span></label>`;
function compareFilters(d, by, held, art) {
  const labels = { region: ["Region", "globe", "All regions"], profile: ["Tuning profile", "sliders", "All profiles"], gpu_driver: ["Driver", "driver", "All drivers"], display_config: ["Output configuration", "monitor", "All configurations"] };
  // Two configurations can read the same in short form (240 Hz and 239.96 Hz); those keep their full description.
  const short = (v) => displayText(d.displays?.[v]);
  const counts = {};
  d.options.display_config?.forEach((v) => { counts[short(v)] = (counts[short(v)] || 0) + 1; });
  const label = (k, v) => (k === "region" ? v : k === "display_config" ? (counts[short(v)] > 1 ? v : short(v)) : entityName(k === "profile" ? "profile" : "", v));
  return `<div class="cmp-filters">
    ${field("Game", gameArtwork(art), `<select id="c-game">${options(d.games.map((g) => [g, g]), state.compare.game)}</select>`, "game")}
    ${Object.entries(d.options).map(([k, list]) => field(labels[k][0], icon(labels[k][1]), `<select data-held="${k}">${options([["", labels[k][2]], ...list.filter(Boolean).map((v) => [v, label(k, v)])], held[k])}</select>`, k === "display_config" ? "wide" : "")).join("")}
  </div>`;
}

/** The selected driver, profile, PC or version in detail. */
function overview(by, sel, other, rows) {
  const [, noun, , ic, word] = BY[by], name = entityName(by, sel.name);
  const pcs = by !== "pc" && sel.pcs.length > 1 ? `<span class="warn-text" tabindex="0" data-tip="${esc(`These recordings come from ${sel.pcs.join(", ")}. Choose a PC in the sidebar to compare one PC at a time.`)}">${icon("alert")}${plural(sel.pcs.length, "PC")}</span>` : "";
  const title = rows.length > 1
    ? `<label class="cmp-pick"><span class="sr">Show ${noun}</span><select id="c-sel">${options(rows.map((r) => [r.name, `${word} ${entityName(by, r.name)}`]), sel.name)}</select></label>`
    : `<h2>${by === "version" && sel.name === NO_VERSION ? "" : `${word} `}${esc(name)}</h2>`;
  return `<section class="panel cmp-main" aria-label="${esc(`${word} ${name}`)}">
    <div class="cmp-head">
      <span class="cmp-icon">${icon(ic)}</span>
      <div class="cmp-title">${title}<p>${plural(sel.count, "recording")} · ${dur(sel.minutes)} played · ${usedDates(sel)}${pcs ? ` · ${pcs}` : ""}</p></div>
      ${displaySummary(sel.displays)}
    </div>
    <dl class="kpis">${PRIMARY.map((m) => `<div class="kpi tone-${m.tone}"><dt>${m.label}</dt><dd><span class="kpi-value" tabindex="0" data-tip="${esc(metricTip(m, sel))}">${isNum(sel[m.k]) ? m.f(sel[m.k]) : "–"}${m.u && isNum(sel[m.k]) ? `<small>${m.u}</small>` : ""}</span>${other ? changeChip(m, sel, other) : ""}</dd></div>`).join("")}</dl>
    <dl class="kpis minor">${SECONDARY.map((m) => `<div>${icon(m.icon)}<dt>${m.label}${m.estimate ? ` <span class="muted">(est.)</span>` : ""}</dt><dd tabindex="0" data-tip="${esc(metricTip(m, sel))}">${value(m, sel)}</dd></div>`).join("")}</dl>
    <div class="cmp-chart">
      <div class="cmp-chart-head"><h3>FPS by recording</h3><span class="muted small">${sel.trend.length > 1 ? `Each point is one recording${other ? `, with ${esc(entityName(by, other.name))} for reference` : ""}` : ""}</span></div>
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
    <p class="muted small cmp-fine">Averages are weighted by how long each recording was. Each recording is labelled by the output settings sampled most often; FreeSync was read at recording start. Output settings are separate from the game’s render resolution, graphics quality, map, mode and in-game frame cap, so play similar matches with each. Stutter rates use only checked time; slow-second estimates are kept separate. <a href="#/help">What the numbers mean</a></p>
  </details>`;
}

/** Notes on whether the two can be compared fairly, each [tone, label, explanation]. */
function validity(by, sel, base) {
  const out = [], list = (r) => (r.displays || []).map((c) => displayText(c)).join("; ");
  const keys = (r) => (r.displays || []).map((c) => c.key).sort().join("|");
  const all = [...(sel.displays || []), ...(base.displays || [])];
  if (keys(sel) !== keys(base)) out.push(["warn", "Output settings differ", `${sel.name}: ${list(sel)}. ${base.name}: ${list(base)}. Use the Output configuration filter to compare recordings with the same settings.`]);
  if (all.some((c) => c.mixed || c.limited)) out.push(["warn", "Settings changed during play", "The output, refresh rate or HDR changed during some recordings. Each is labelled by the settings sampled most often."]);
  if (all.some((c) => !c.recorded || !isNum(c.width) || !isNum(c.refresh_hz) || c.hdr == null || c.mixed == null)) out.push(["info", "Settings not fully recorded", "Some recordings are missing output settings, usually because they were made by an older Windows app. Unknown readings are kept as unknown, never counted as off."]);
  const few = [sel, base].filter(thin);
  if (few.length) out.push(["warn", "Not much data", `${few.map((r) => `${r.name} has ${plural(r.count, "recording")} (${dur(r.minutes)})`).join("; ")}. Differences of a few percent may come from the maps and matches played.`]);
  const pcs = new Set([...sel.pcs, ...base.pcs]);
  if (by !== "pc" && pcs.size > 1) out.push(["warn", "More than one PC", `These recordings come from ${[...pcs].join(", ")}. Choose a PC in the sidebar to compare one PC at a time.`]);
  if (isNum(sel.stutter_per_hour) !== isNum(base.stutter_per_hour)) out.push(["info", "Stutters measured differently", "One side has frame-by-frame stutter counts and the other only older slow-second estimates. The two aren’t compared with each other."]);
  if (!out.length) out.push(["good", "Same output settings", "Both were recorded with the same output settings, unchanged during play."]);
  return out;
}
function comparisonPanel(by, sel, base, rows, filtered) {
  const [label, noun, nouns] = BY[by];
  const head = `<div class="cmp-side-head"><span class="cmp-icon">${icon("bars")}</span><div><h2>${label} comparison</h2><p>${base ? `How ${esc(entityName(by, sel.name))} did against another ${noun}.` : `Compare this ${noun} with another one.`}</p></div></div>`;
  if (!base) {
    const noVersions = by === "version" && rows.every((r) => r.name === NO_VERSION);
    const text = noVersions ? `No game versions recorded for ${esc(state.compare.game)} yet. Recordings made before the Windows app recorded game versions show as ${NO_VERSION}.`
      : by === "pc" ? `Only one PC has recordings of ${esc(state.compare.game)}. Matches from a second PC will show up here. <a href="#/pcs">Add a PC</a>`
      : `Only one ${noun} has been recorded for ${esc(state.compare.game)}${state.days === "all" ? "" : " in this range"}. Play with another ${noun}${state.days === "all" ? "" : ", or choose a longer range"}${filtered ? " or clear a filter" : ""}, and the two can be compared here.`;
    return `<aside class="panel cmp-side">${head}<div class="cmp-empty">${icon("bars")}<h3>Nothing to compare yet</h3><p>${text}</p></div></aside>`;
  }
  const shown = COMPARE_METRICS.filter((m) => isNum(sel[m.k]) || isNum(base[m.k]));
  const cell = (m, r) => `<span${isNum(r[m.k]) ? "" : ` class="muted" tabindex="0" data-tip="${esc(metricTip(m, r))}"`}>${value(m, r)}</span>`;
  return `<aside class="panel cmp-side">${head}<div class="cmp-side-body"><div>
    ${field("Compare with", "", `<select id="c-base">${options(rows.filter((r) => r !== sel).map((r) => [r.name, `${entityName(by, r.name)} (${plural(r.count, "recording")})`]), base.name)}</select>`, "inline")}
    <ul class="cmp-notes">${validity(by, sel, base).map(([tone, text, tip]) => `<li class="${tone}" tabindex="0" data-tip="${esc(tip)}">${icon(tone === "good" ? "check" : tone === "warn" ? "alert" : "info")}${text}</li>`).join("")}</ul>
    <div class="cmp-table"><table>
      <thead><tr><th scope="col" class="l">Metric</th><th scope="col" title="${esc(base.name)}">${esc(entityName(by, base.name))}</th><th scope="col" title="${esc(sel.name)}">${esc(entityName(by, sel.name))}</th><th scope="col">Change</th></tr></thead>
      <tbody>${shown.map((m) => `<tr><th scope="row" class="l">${m.label}${m.estimate ? " (est.)" : ""}</th><td>${cell(m, base)}</td><td class="sel">${cell(m, sel)}</td><td>${changeChip(m, sel, base) || `<span class="muted">–</span>`}</td></tr>`).join("")}</tbody>
    </table></div>
    <p class="muted small cmp-key">Green is better and red is worse. Clocks, voltage and power are only shown as different.</p>
    </div><div class="cmp-side-bars"><div class="cmp-bars-head"><h3 id="c-bar-title">${rows.length > 2 ? `Every ${noun}` : "Side by side"}</h3>
      <div class="seg" id="c-bar" role="group" aria-label="Metric">${PRIMARY.map((m) => `<button type="button" data-v="${m.k}" aria-pressed="${(state.compareBar || "fps_avg") === m.k}">${m.bar}</button>`).join("")}</div></div>
    <div id="c-bars"></div>
    ${rows.length > 2 ? `<p class="muted small">Choose a ${noun} to show it in detail.</p>` : ""}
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
  const dots = { showSymbol: true, symbolSize: 6 };
  const points = (r, i) => r.trend.map((t, n) => [t[0] * 1000, t[i], n]);
  const series = [line("Average FPS", points(sel, 1), 0, dots), line("1% low", points(sel, 2), 1, dots)];
  if (base) series.push(line(`${base.name}, average`, points(base, 1), 9, { ...dots, symbolSize: 5, lineStyle: { width: 1.5, type: "dashed", color: INK.muted }, itemStyle: { color: INK.muted } }));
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
