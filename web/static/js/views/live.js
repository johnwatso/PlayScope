"use strict";
// The Live page, updated second by second.

/** Adds newer seconds to what is already held and drops those before `from`. A metric missing from either part is a gap. */
function appendSeries(held, newer, from) {
  const a = held.t || [], b = newer.t || [], skip = a.filter((t) => t < from).length;
  return Object.fromEntries([...new Set([...Object.keys(held), ...Object.keys(newer)])].map((k) =>
    [k, [...(held[k] || a.map(() => null)).slice(skip), ...(newer[k] || b.map(() => null))]]));
}
const LIVE_SPANS = [["2", "2 min"], ["10", "10 min"], ["30", "30 min"]];
const liveSeries = (name, since = 0) => api(`/api/live/series?${new URLSearchParams({ pc: name, minutes: state.liveSpan, since })}`);
let feed = null; // what the Live page is showing; mount() replaces it
let liveStream = null;
function closeLiveStream() {
  if (liveStream) { try { liveStream.close(); } catch {} liveStream = null; }
}
function applyLiveData(f, d) {
  const held = f.series.t || [], fresh = d.series.t || [];
  if (fresh.length) {
    if (held.length && (!sameRecording(f, d) || fresh[0] - held.at(-1) > 60)) return refresh(); // a new match
    Object.assign(f, { server: d.server, kind: d.session_kind, game: d.game, start: d.session_start_unix, series: appendSeries(f.series, d.series, fresh.at(-1) - state.liveSpan * 60), arrived: Date.now() });
  }
  drawFeed(fresh.length > 0);
}
function openLiveStream(f) {
  closeLiveStream();
  if (typeof EventSource !== "function") return;
  const since = (f.series.t || []).at(-1) || 0;
  const es = new EventSource(`/api/live/stream?${new URLSearchParams({ pc: f.name, minutes: state.liveSpan, since })}`);
  liveStream = es;
  es.addEventListener("series", (e) => {
    if (f !== feed || !f.el.isConnected) { closeLiveStream(); return; }
    try { applyLiveData(f, JSON.parse(e.data)); } catch {}
  });
  es.onerror = () => { if (f !== feed || !f.el.isConnected) closeLiveStream(); };
}
async function viewLive([name]) {
  await loadLive();
  drawHeader();
  const playing = name ? state.live : livePcs(), p = name ? playing.find((p) => p.name === name) : playing[0];
  const tabs = playing.length > 1 || (playing.length && !p) ? `<div class="seg" role="group" aria-label="PC">${playing.map((o) => `<a href="${href("live", o.name)}" ${o === p ? 'aria-current="true"' : ""}>${esc(o.name)}</a>`).join("")}</div>` : "";
  if (!p) {
    const last = (await api(`/api/matches?${new URLSearchParams({ days: "all", pc: name || state.pc, limit: 1, fields: "game,region,start,session_kind" })}`)).matches[0];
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
      document.querySelectorAll("#live-span button").forEach((b) => { b.onclick = () => { state.liveSpan = b.dataset.v; store("liveSpan", b.dataset.v); closeLiveStream(); refresh(); }; });
      drawFeed();
      openLiveStream(feed);
    },
  };
}
const sameRecording = (held, fresh) => held.server === fresh.server && held.kind === fresh.session_kind && held.game === fresh.game && held.start === fresh.session_start_unix;
/** Fetches only the seconds that are new. Runs on every poll while the Live page is open. */
async function feedLive() {
  const f = feed;
  if (!f?.el.isConnected) { closeLiveStream(); return; }
  if (liveStream && liveStream.readyState === 1) { drawFeed(false); return; } // SSE is active
  const held = f.series.t || [], d = await liveSeries(f.name, held.at(-1) || 0);
  if (f !== feed || !f.el.isConnected) return; // moved on while this was loading
  applyLiveData(f, d);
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
    (f.charts || []).forEach(dropChart);
    f.el.innerHTML = `<div id="live-stats"></div>${panelGrid(panels)}`;
    f.charts = panels.map(([, , series, { wide, ...o }], i) => chart(`c-${i}`, series, o));
    f.shape = shape;
  }
  document.getElementById("live-stats").innerHTML = liveStats(s, f.kind === "play");
  const end = (s.t?.at(-1) || 0) * 1000, x = { min: Math.max((s.t?.[0] || 0) * 1000, end - state.liveSpan * 60000), max: end };
  f.charts.forEach((c, i) => updateChartSeries(c, panels[i][2], { xAxis: x }));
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
