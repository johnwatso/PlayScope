"use strict";
// The Games page.

async function viewGames([title] = []) {
  const d = await api(`/api/games?${title ? new URLSearchParams({days:"all",game:title}) : query()}`);
  if (title) d.games = d.games.filter(g => g.game === title);
  const jump = d.games.length > 2 ? `<div class="game-jump" role="navigation" aria-label="Jump to game">${d.games.map((g, i) => `<button type="button" data-jump="game-${i}">${gameArtwork(g)}<span>${esc(g.game)}</span></button>`).join("")}</div>` : "";
  return {
    title: "Games",
    html: `${pageHead("Games", "", `<div class="controls"><div class="seg" id="axis" role="group" aria-label="Chart spacing">${[["matches", "Recording by recording"], ["time", "By date"]].map(([v, l]) => `<button type="button" data-v="${v}" aria-pressed="${state.gameAxis === v}">${l}</button>`).join("")}</div></div>${title ? '<a href="#/games">All games</a> · All time' : filters()}`)}
      ${jump}
      ${d.games.length ? d.games.map((g, i) => `<section class="section${i ? "" : " mt-0"}" id="game-${i}"><div class="section-head"><h2>${gameLabel(g, true)}</h2><span class="muted small">${recordingCount(g)}, ${dur(g.minutes)}, last played ${day(g.last)} · ${g.versions > 1 ? `<a href="${href("compare", "version", g.game)}">Compare versions</a> · ` : ""}<a href="${href("compare", "driver", g.game)}">Compare drivers</a></span></div>
        ${summaryStats(g)}<div class="panel mt-3"><h3>FPS by recording</h3><div class="chart" id="g-${i}"></div></div></section>`).join("") : nothing("No recordings in this range.")}`,
    mount() {
      bindFilters();
      document.querySelectorAll("#axis button").forEach((b) => b.onclick = () => { state.gameAxis = b.dataset.v; store("gameAxis", state.gameAxis); refresh(); });
      document.querySelectorAll("[data-jump]").forEach((b) => b.onclick = () => { document.getElementById(b.dataset.jump)?.scrollIntoView({ behavior: window.matchMedia("(prefers-reduced-motion: reduce)").matches ? "instant" : "smooth", block: "start" }); });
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
  const dots = { showSymbol: true, symbolSize: 6, smooth: false, sampling: undefined };
  const data = (i) => (byDate ? trendPoints(rows, i, gapMinutes * 60) : rows.map((r) => r[i]));
  // A dashed line where each version was first played, so a change in FPS after an update is easy to see.
  const marks = versionChanges(rows).map((c) => ({ xAxis: byDate ? c.start * 1000 : c.index, label: { formatter: c.version } }));
  const markLine = marks.length ? { silent: true, symbol: "none", lineStyle: { color: INK.muted, type: "dashed", width: 1, opacity: .6 },
    label: { position: "end", distance: 4, color: INK.muted, fontSize: 12 }, data: marks } : undefined;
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
