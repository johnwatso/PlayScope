"use strict";
// The sidebar's PC and status, and polling the server for games in progress.

// ---------- live and header ----------
const versionNote = (v) => (v.update ? `<a class="update" href="${esc(v.update.url)}" target="_blank" rel="noopener">PlayScope ${esc(v.update.version)} is available</a> (this is ${esc(v.version)}).`
  : v.version ? `PlayScope ${esc(v.version)}` : "");
/** Beside the name at the top of every page. */
const versionTag = (v) => (v.version ? `<a href="#/updates" title="Updates">${esc(v.version)}</a>${v.update ? ` <a class="update" href="#/updates">Update available</a>` : ""}` : "");
const livePcs = () => state.live.filter((p) => !state.pc || p.name === state.pc);
function drawHeader(error) {
  const el = document.getElementById("status"), playing = livePcs();
  const last = state.pcs.filter((p) => !state.pc || p.name === state.pc).sort((a, b) => b.last - a.last)[0];
  const lastEl = document.getElementById("last-recording");
  lastEl.textContent = last?.last ? `Last: ${ago(last.last)}` : "No recordings yet";
  lastEl.title = last?.last ? `Last recording ${when(last.last)}` : "";
  // Older dashboards only reported PCs with a live recording.
  const online = state.connected?.filter(name => !state.pc || name === state.pc).length ?? playing.length;
  const dotClass = `pc-dot ${error ? "down" : online ? "live" : ""}`;
  const connection = error ? "Connection unavailable" : online ? "Connected" : "No recent check-in";
  const dot = document.querySelector(".who .pc-dot");
  dot.className = dotClass;
  dot.title = connection;
  el.className = `status ${error ? "down" : playing.length ? "live" : ""}`;
  el.innerHTML = error ? "Can’t reach the database"
    : playing.length > 1 ? `<a href="#/live">${playing.length} PCs playing</a>`
    : playing.length ? `<a href="#/live">${esc(playing[0].now.game)} · ${f0(playing[0].now.fps)} fps</a>`
    : online ? `${online > 1 ? online + " PCs connected" : "Connected"} · Idle`
    : last ? (state.connected ? "No recent check-in" : "Not recording") : "Connect a gaming PC";
  document.querySelector('#nav [data-page="live"]').classList.toggle("on", playing.length > 0);
  const names = state.pcs.map((p) => p.name), box = document.getElementById("pc"), barPc = document.getElementById("bar-pc");
  const barDot = barPc?.querySelector(".pc-dot");
  if (barDot) { barDot.className = dotClass; barDot.title = connection; }
  const wanted = names.join("\n") + `\n${state.pc}`;
  if (box.dataset.shown === wanted) return; // don't close a select someone has open
  box.dataset.shown = wanted;
  const onPcChange = (val) => {
    state.pc = val; store("pc", state.pc); drawHeader();
    const { page, args } = parseHash(location.hash);
    if (page === "live" && args[0]) {
      location.hash = state.pc ? href("live", state.pc) : href("live");
    } else if (["gpu", "cpu"].includes(page) && args[1]) {
      const source = args[1].startsWith("live:") && state.pc ? `live:${state.pc}` : "";
      location.hash = hardwareHref(page, args[0], source);
    } else refresh();
  };
  box.innerHTML = names.length > 1 ? `<select aria-label="PC">${options([["", "All PCs"], ...names.map((n) => [n, n])], state.pc)}</select>` : esc(names[0] || "No PC connected");
  const select = box.querySelector("select");
  if (select) select.onchange = () => onPcChange(select.value);
  if (barPc) {
    barPc.hidden = !names.length;
    const light = `<span class="${dotClass}" title="${connection}" aria-hidden="true"></span>`;
    barPc.innerHTML = names.length > 1
      ? `${light}<select aria-label="Active PC">${options([["", "All PCs"], ...names.map((n) => [n, n])], state.pc)}</select>`
      : names.length === 1 ? `<span class="bar-pc-pill">${light}${esc(names[0])}</span>` : "";
    const barSelect = barPc.querySelector("select");
    if (barSelect) barSelect.onchange = () => onPcChange(barSelect.value);
  }
}
function mergePcs(recorded, live, connected = []) {
  const pcs = new Map(recorded.map(p => [p.name, p]));
  for (const name of [...live.map(p => p.name), ...connected]) {
    if (!pcs.has(name)) pcs.set(name, { name, matches: 0, last: 0, gpu: null });
  }
  return [...pcs.values()];
}
async function loadPcs() {
  const [recorded, connect] = await Promise.all([api("/api/pcs"), api("/api/connect")]);
  state.connect = connect;
  state.connected = recorded.connected ?? null;
  state.pcs = mergePcs(recorded.pcs, state.live, state.connected ?? []);
  if (state.pc && !state.pcs.some((p) => p.name === state.pc)) { state.pc = ""; store("pc", ""); }
}
/** Returns whether a match has started or ended since the last look. */
async function loadLive() {
  const names = () => state.live.map((p) => [p.name, p.now.game, p.now.session_kind, p.now.server, p.now.session_start_unix].join("|")).join("\n"), before = names();
  const live = await api("/api/live");
  state.connected = live.connected ?? null;
  state.live = live.pcs;
  const changed = before !== names();
  // A PC can check in before its first recording. Otherwise changing just the light needs no history query.
  const known = new Set(state.pcs.map(p => p.name));
  const missing = state.connected?.some(name => !known.has(name));
  const expired = state.pcs.some(p => !p.matches && !state.live.some(l => l.name === p.name) && !state.connected?.includes(p.name));
  if (changed || missing || expired) await loadPcs();
  return changed;
}
let polling = false, nextPoll = 0, pendingLiveRefresh = false;
/** Every 2 seconds while a PC is playing or a live page is open; every 15 otherwise, to notice a match starting. */
function pollDelay() {
  const { page, args } = parseHash(location.hash);
  return state.live.length || page === "live" || (["gpu", "cpu"].includes(page) && args[1]?.startsWith("live:")) ? 2000 : 15000;
}
function schedulePoll() {
  clearTimeout(nextPoll);
  if (!document.hidden) nextPoll = setTimeout(pollLive, pollDelay());
}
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
    // A match just started or ended, so the lists are out of date — avoid interrupting active text entry.
    const editing = document.activeElement?.matches?.("input, textarea, select");
    if (changed && ["overview", "pcs", "live", "sessions", "play", "benchmarks"].includes(currentPage())) pendingLiveRefresh = true;
    if (pendingLiveRefresh && !editing && !document.getElementById("confirm-dialog")?.open) {
      pendingLiveRefresh = false;
      await refresh();
    } else { drawLive(); await feedLive(); }
    if (hardwareFeed) await hardwareFeed();
  } catch { drawHeader(true); }
  polling = false;
  schedulePoll();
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
    if (c) updateChartSeries(c, series); else chart(`live-${i}`, series, { ticks: 1 });
  });
}
