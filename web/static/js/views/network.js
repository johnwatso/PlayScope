"use strict";
// Network and server pages.

/** Compares telemetry across ping tiers (low <35 ms, mid 35–75 ms, high >75 ms). */
function pingTierPanel(tiers = []) {
  const usable = tiers.filter((t) => t.count >= 2);
  if (usable.length < 2) return "";
  const lo = usable[0], hi = usable.at(-1), notes = [];
  const loRough = lo.rated ? (lo.rough / lo.rated) * 100 : null, hiRough = hi.rated ? (hi.rough / hi.rated) * 100 : null;
  if (isNum(loRough) && isNum(hiRough) && hiRough - loRough >= 15) {
    notes.push(["warn", `${hi.label} matches were rough ${f0(hiRough)}% of the time (${hi.rough} of ${hi.rated}), compared with ${f0(loRough)}% on ${lo.label.toLowerCase()} (${lo.rough} of ${lo.rated}).`]);
  }
  if (isNum(lo.spikes_per_hour) && isNum(hi.spikes_per_hour) && hi.spikes_per_hour >= lo.spikes_per_hour * 2 && hi.spikes_per_hour >= 15) {
    notes.push(["warn", `Lag spikes were ${f1(hi.spikes_per_hour / Math.max(1, lo.spikes_per_hour))}× more frequent on ${hi.label.toLowerCase()} (${f0(hi.spikes_per_hour)}/h vs ${f0(lo.spikes_per_hour)}/h).`]);
  }
  if (isNum(lo.pc_latency_ms) && isNum(hi.pc_latency_ms) && hi.pc_latency_ms - lo.pc_latency_ms >= 3) {
    notes.push(["info", `PC latency averaged ${f1(hi.pc_latency_ms - lo.pc_latency_ms)} ms higher on ${hi.label.toLowerCase()} (${f1(hi.pc_latency_ms)} ms vs ${f1(lo.pc_latency_ms)} ms).`]);
  }
  if (!notes.length) {
    notes.push(["good", `Connection stability and latency held up similarly between ${lo.label.toLowerCase()} (${plural(lo.count, "match", "matches")}) and ${hi.label.toLowerCase()} (${plural(hi.count, "match", "matches")}).`]);
  }
  return `<section class="panel section insights mt-0 mb-4"><h2>Ping vs performance</h2><ul>${notes.map(([tone, text]) => `<li class="${tone}"><span class="sr">${INSIGHT_LABELS[tone]}: </span>${esc(text)}</li>`).join("")}</ul>
    <div id="ping-tiers" class="mt-3"></div></section>`;
}

const findingText = (r) => `<p><b>${esc(r.game)}</b> loses far more packets in <b>${regionLabel(r.region)}</b>: ${f0(r.lost_per_hour)} an hour, against ${f0(r.finding.lost_per_hour)} in ${regionLabel(r.finding.region)} (${r.count} and ${r.finding.count} matches).${r.finding.worst_match_share >= 33 ? ` One match accounts for ${r.finding.worst_match_share}% of that, but it still stands out without it.` : ""}</p>`;
async function viewNetwork() {
  const d = await api(`/api/network?${query({ game: state.game, ...state.rules })}`), found = d.regions.filter((r) => r.finding);
  return {
    title: "Servers", page: "servers",
    html: `${pageHead("Servers", "", filters(d.games, true))}
      ${d.regions.length ? `${found.length ? `<div class="note">${found.map(findingText).join("")}</div>` : ""}
      ${pingTierPanel(d.ping_tiers)}
      <section><div class="section-head"><h2>Regions</h2><span class="muted small">A lag spike is a moment the game server goes quiet. <a href="#/help">More</a></span></div><div id="regions"></div></section>
      <section class="section"><div class="section-head"><h2>Servers</h2><div class="controls"><label class="check"><input type="checkbox" id="flagged"${state.serverFlagged ? " checked" : ""}> Only ones to watch</label><input type="search" id="search" aria-label="Find a server" placeholder="IP, game or region" value="${esc(state.serverSearch)}"></div></div><div id="servers"></div></section>
      <details class="panel"><summary>Repeat-problem thresholds</summary><form id="rules" class="controls">
        <label>Matches, at least<input name="minimum" type="number" min="3" max="100" value="${esc(state.rules.minimum)}" required></label>
        <label>Lag spikes per hour<input name="spikes" type="number" min="1" max="1000000" value="${esc(state.rules.spikes)}" required></label>
        <label>Lost packets per hour<input name="loss" type="number" min="1" max="1000000" value="${esc(state.rules.loss)}" required></label><button class="btn btn-primary">Apply</button></form>
        <p class="muted small mt-3">A server is marked as a repeat problem when two-thirds of its matches pass one of these. This doesn’t change the advice column. <a href="#/help">How the advice works</a></p></details>` : nothing("No servers recorded in this range.")}`,
    mount() {
      bindFilters();
      if (!d.regions.length) return;
      const tierEl = document.getElementById("ping-tiers");
      if (tierEl && d.ping_tiers?.length) {
        dataTable(tierEl, { rows: d.ping_tiers, key: "ping_ms", asc: true, cols: [
          { k: "label", label: "Ping tier", l: true }, { k: "count", label: "Matches" },
          { k: "ping_ms", label: "Avg ping", html: (r) => pingText(r.ping_ms, r.ping_estimated) },
          { k: "rough", label: "Rough", v: (r) => (r.rated ? r.rough / r.rated : null), html: (r) => (r.rated ? `${r.rough} of ${r.rated}` : "–") },
          { k: "spikes_per_hour", label: "Lag spikes", html: (r) => every(r.spikes_per_hour) },
          { k: "loss_pct", label: "Packet loss", opt: true, html: (r) => unit(f2(r.loss_pct), "%") },
          { k: "pc_latency_ms", label: "PC latency", opt: true, html: (r) => unit(f1(r.pc_latency_ms), " ms") },
          COL.fps] });
      }
      dataTable(document.getElementById("regions"), { rows: d.regions, key: "lost_per_hour", cols: [
        { k: "region", label: "Region", l: true, html: (r) => regionLabel(r.region || "Unknown") }, { k: "game", label: "Game", l: true }, { k: "count", label: "Matches" },
        { k: "rough", label: "Rough matches", v: (r) => (r.rated ? r.rough / r.rated : null), html: (r) => (r.rated ? `${r.rough} of ${r.rated}` : "–") },
        COL.spikes, COL.lost, COL.loss, COL.ping, COL.worst, COL.fps, { k: "servers", label: "Servers", sm: false }, COL.last] });
      const search = document.getElementById("search"), flagged = document.getElementById("flagged");
      const draw = () => {
        state.serverSearch = search.value;
        state.serverFlagged = flagged.checked;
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
  const s = d.servers.find((x) => x.server_ip === ip), a = s?.assessment, back = `<a class="back" href="#/servers">← Servers</a>`;
  if (!s) return { title: ip, page: "servers", html: `${pageHead(esc(ip), esc(game), filters(null, true), back)}<p class="empty">No matches on this server in this range.</p>`, mount: bindFilters };
  return {
    title: ip, page: "servers",
    html: `${pageHead(esc(ip), [esc(game), regionLabel(s.region || "Unknown region"), esc(s.region_provider)].filter(Boolean).join(" · "), filters(null, true), back)}
      <div class="note"><p><b>${verdict(a)}</b></p>${a.reasons.map((r) => `<p>${esc(r)}</p>`).join("")}${s.flag_reasons.map((r) => `<p>${esc(r)}</p>`).join("")}</div>
      ${stats([["Matches", f0(s.count), "", `${plural(s.sessions, "session")}, ${dur(s.minutes)}`], ["Lag spikes", every(s.spikes_per_hour), "", s.worst_gap_ms ? `Longest ${f0(s.worst_gap_ms)} ms` : ""], ["Lost packets", f0(s.lost_per_hour), "per hour"],
        ["Packet loss", f2(s.network_metrics.loss_pct), "%", s.network_metrics.loss_pct == null ? "Not recorded" : "Estimated"], ["Ping", `${s.network_metrics.ping_estimated && isNum(s.network_metrics.ping_ms) ? "~" : ""}${f0(s.network_metrics.ping_ms)}`, "ms", s.network_metrics.ping_ms == null ? "Not recorded" : s.network_metrics.ping_estimated ? why(ESTIMATED_PING, "Why is ping estimated?", "Estimated") : `${f0(s.network_metrics.ping_coverage_pct)}% of pings answered`]])}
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
