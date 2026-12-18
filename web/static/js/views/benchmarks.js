"use strict";
// The Benchmarks page: 3DMark results the Windows app found on each PC.

async function viewBenchmarks() {
  const load = () => api(`/api/benchmarks?${query({ kind: "", test: state.benchTest || "" })}`);
  let d = await load();
  if (state.benchTest && !d.tests.includes(state.benchTest)) {
    state.benchTest = "";
    d = await load();
  }
  const picker = d.tests.length > 1 || state.benchTest
    ? `<select id="b-test" aria-label="Test">${options([["", "All tests"], ...d.tests.map((t) => [t, t])], state.benchTest || "")}</select>` : "";
  const controls = `<div class="controls"><button type="button" id="b-refresh" class="btn">Refresh</button>${picker}<div class="seg" id="f-days" role="group" aria-label="Date range">${RANGES.map(([v, l]) => `<button type="button" data-v="${v}" aria-pressed="${state.days === v}">${l}</button>`).join("")}</div></div>`;
  return {
    title: "Benchmarks",
    html: `${pageHead("Benchmarks", "3DMark scores appear here after each run. Find time in the app under <a href='#/sessions/play'>Play sessions</a>.", controls)}
      ${d.runs.length ? `${d.summary.map((t, i) => benchmarkSection(t, i)).join("")}
        <section class="section"><div class="section-head"><h2>All runs</h2></div><div id="b-runs"></div></section>` : noBenchmarks()}`,
    mount() {
      bindFilters();
      document.getElementById("b-refresh").onclick = refresh;
      const pick = document.getElementById("b-test");
      if (pick) pick.onchange = () => { state.benchTest = pick.value; refresh(); };
      d.summary.forEach((t, i) => {
        if (t.runs >= 3) benchmarkChart(`b-${i}`, t);
        if (showSetups(t)) dataTable(document.getElementById(`b-setups-${i}`), { rows: t.setups, key: "last", cols: [
          { k: "gpu_driver", label: "Driver", l: true }, { k: "profile", label: "Tuning", l: true }, { k: "runs", label: "Runs" },
          { k: "score_avg", label: "Average score", html: (r) => f0(r.score_avg) }, { k: "score_best", label: "Best score", html: (r) => f0(r.score_best) },
          { k: "last", label: "Last run", html: (r) => esc(day(r.last)) },
        ] });
      });
      if (d.runs.length) dataTable(document.getElementById("b-runs"), { rows: d.runs, key: "start", limit: 20, cols: [
        { k: "start", label: "Date", l: true, html: (r) => esc(when(r.start)) }, { k: "test", label: "Test", l: true },
        { k: "score", label: "Score", html: (r) => f0(r.score) }, { k: "graphics_score", label: "Graphics", opt: true, html: (r) => f0(r.graphics_score) },
        { k: "cpu_score", label: "CPU", opt: true, html: (r) => f0(r.cpu_score) }, { k: "gpu", label: "Graphics card", l: true, opt: true, sm: false },
        { k: "gpu_driver", label: "Driver", l: true }, { k: "profile", label: "Tuning", l: true, sm: false },
        multiPc() ? { k: "pc", label: "PC", l: true } : null,
      ] });
    },
  };
}
/** Worth a table once there is more than one setup, or one that was recorded. */
const showSetups = (t) => t.setups.length > 1 || t.setups[0]?.gpu_driver !== NO_BENCHMARK_DETAILS;
const NO_BENCHMARK_DETAILS = "Not recorded";
function benchmarkSection(t, i) {
  // Against the run before on the same PC: another PC's card says nothing about a change.
  const { latest, best } = t, previous = t.trend.slice(0, -1).filter((r) => r[6] === latest.pc).at(-1)?.[1] ?? null;
  const fps = [1, 2, 3, 4].map((n) => latest[`graphics_test_${n}_fps`]).filter(isNum);
  const setup = [latest.gpu_driver, latest.profile].filter((v) => v && v !== NO_BENCHMARK_DETAILS).map(esc).join(" · ");
  const rows = [["Latest score", `${f0(latest.score)}${delta(latest.score, previous)}`, "", `${esc(day(latest.start))}${setup ? ` · ${setup}` : ""}`],
    ["Best score", f0(best.score), "", esc(day(best.start))],
    ...(fps.length ? [["Graphics test", fps.map(f1).join(" / "), "fps", fps.length > 1 ? "Each graphics test, latest run" : "Latest run"]] : []),
    ...(isNum(latest.cpu_score) ? [["CPU score", f0(latest.cpu_score), "", "Latest run"]] : [])];
  const runPair = t.runs === 2 && t.trend.length === 2 ? (() => {
    const [a, b] = t.trend;
    const meta = (r) => [day(r[0]), r[4] && r[4] !== NO_BENCHMARK_DETAILS && `Driver ${r[4]}`, r[5] && r[5] !== NO_BENCHMARK_DETAILS && r[5], multiPc() && r[6]].filter(Boolean).map(esc).join(" · ");
    const diff = isNum(a[1]) && isNum(b[1]) && a[6] === b[6] ? `${b[1] >= a[1] ? "+" : "−"}${f0(Math.abs(b[1] - a[1]))} pts${delta(b[1], a[1])}` : "";
    return `<div class="bench-pair">
      <div class="bench-run"><div class="bench-tag">Previous run</div><div class="bench-score">${f0(a[1])}</div><div class="bench-meta">${meta(a)}</div></div>
      <div class="bench-run latest"><div class="bench-tag">Latest run</div><div class="bench-score">${f0(b[1])}${diff ? ` <span class="small">${diff}</span>` : ""}</div><div class="bench-meta">${meta(b)}</div></div>
    </div>`;
  })() : "";
  return `<section class="section${i ? "" : " mt-0"}"><div class="section-head"><h2>${esc(t.test)}</h2><span class="muted small">${t.runs === 1 ? "1 run" : `${t.runs} runs`}, last run ${day(latest.start)}${multiPc() ? ` on ${esc(latest.pc)}` : ""}</span></div>
    ${stats(rows)}${runPair}${t.runs >= 3 ? `<div class="panel mt-3"><h3>Score by run</h3><div class="chart" id="b-${i}" role="img" aria-label="${esc(t.test)} score for each run"></div></div>` : ""}
    ${showSetups(t) ? `<div class="panel mt-3"><h3>By driver and tuning</h3><div id="b-setups-${i}"></div></div>` : ""}</section>`;
}
function benchmarkChart(id, t) {
  const rows = t.trend, dots = { showSymbol: true, symbolSize: 6, smooth: false, sampling: undefined };
  // Time Spy and others have separate graphics and CPU scores; Steel Nomad and Port Royal score the graphics card only.
  // With several PCs, each gets its own line, since their cards score differently.
  const pcs = [...new Set(rows.map((r) => r[6]))];
  const extra = pcs.length > 1 ? [] : [[2, "Graphics score"], [3, "CPU score"]].filter(([k]) => rows.some((r) => isNum(r[k]) && r[k] !== r[1]));
  const series = pcs.length > 1
    ? pcs.map((pc, n) => line(pc, rows.filter((r) => r[6] === pc).map((r) => [r[0] * 1000, r[1], rows.indexOf(r)]), n, dots))
    : [line("Score", rows.map((r, i) => [r[0] * 1000, r[1], i]), 0, dots), ...extra.map(([k, name], n) => line(name, rows.map((r, i) => [r[0] * 1000, r[k], i]), n + 1, dots))];
  chart(id, series, { tooltip: { trigger: "item", formatter: (point) => {
    const r = rows[point.value[2]], points = [point];
    const details = [r[4], r[5]].filter((v) => v && v !== NO_BENCHMARK_DETAILS).map(esc).join(" · ");
    return `<b>${esc(when(r[0]))}</b>${multiPc() ? ` · ${esc(r[6])}` : ""}<br>${points.map((p) => `${p.marker}${esc(pcs.length > 1 ? "Score" : p.seriesName)}: <b>${f0(p.value[1])}</b>`).join("<br>")}${details ? `<br><span style="opacity:.75">${details}</span>` : ""}`;
  } } });
}
const noBenchmarks = () => (state.pcs.length ? `<section class="panel prose"><h2 style="margin-top:0">No 3DMark results ${state.days === "all" ? "yet" : "in this range"}</h2>
  <p>Run a 3DMark test on a PC with the PlayScope Windows app. It finds the result 3DMark saves in <code>Documents\\3DMark</code> and sends it here within a minute, with the graphics driver and tuning it ran with.</p>
  <p>Results saved before the app looked for them come in too, without the driver and tuning. Stress tests and feature tests have no score, so they aren’t shown.</p></section>`
  : nothing(""));
