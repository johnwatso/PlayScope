"use strict";
// The Compare page.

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
