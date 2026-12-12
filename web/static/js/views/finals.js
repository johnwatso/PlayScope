"use strict";
// THE FINALS: each recording's arena and mode from finals.id, and frame rates per arena. Shown once a finals.id key is saved in Settings.

const FINALS_MODES = { QuickCash: "Quick Cash", Ranked: "Ranked", PointBreak: "Point Break" };
const ROUND_NAMES = { 1: "Round 1", 2: "Round 2", 3: "Final" };
const finals = { mode: "all", res: "all", arena: null, open: new Set(), hideUnclear: stored("finalsHideUnclear", "") === "1" };

/** Shows or hides The Finals in the menu. */
function showFinals(info) {
  document.querySelectorAll("[data-finals]").forEach((el) => { el.hidden = !info?.on; });
}
const modeName = (m) => FINALS_MODES[m] || (m ? String(m).replace(/([a-z])([A-Z])/g, "$1 $2") : "–");
const arenaArt = (url) => (url ? `url('${encodeURI(url)}')` : "none");
/** Average weighted by minutes played, as everywhere else on the dashboard. */
function finalsAvg(rows, key) {
  const ok = rows.filter((r) => isNum(r[key]) && isNum(r.minutes));
  const minutes = ok.reduce((a, r) => a + r.minutes, 0);
  return minutes ? ok.reduce((a, r) => a + r[key] * r.minutes, 0) / minutes : null;
}
const finalsSum = (rows, key) => rows.reduce((a, r) => a + (isNum(r[key]) ? r[key] : 0), 0);
/** "1920×1080" → "1080p", "3840×2160" → "4K". */
function resShort(res) {
  const h = Number(String(res).split("×")[1]);
  return h === 2160 ? "4K" : h ? `${h}p` : "?";
}
/** One badge per resolution played, with its rounds and FPS on hover. Unknown only shows when no resolution is known. */
function resBadges(rows) {
  const by = new Map();
  rows.forEach((r) => { const k = r.res || ""; if (!by.has(k)) by.set(k, []); by.get(k).push(r); });
  const unknown = by.get("")?.length || 0;
  if (by.size > 1) by.delete("");
  const older = unknown && by.size && !by.has("") ? ` ${plural(unknown, "older round")} without a resolution recorded.` : "";
  return [...by.entries()].sort(([a], [b]) => b.localeCompare(a)).map(([res, rs]) => res
    ? `<span class="res" title="${esc(res)}: ${plural(rs.length, "round")}, ${f0(finalsAvg(rs, "fps"))} FPS average.${older}">${resShort(res)}</span>`
    : `<span class="res unknown" title="${plural(rs.length, "round")} recorded before the Windows app saved the resolution">Unknown</span>`).join("");
}
/** One value when every round agrees, else the first and how many others. */
function sameOr(values, show = esc) {
  const u = [...new Set(values.filter((v) => v != null && v !== ""))];
  return !u.length ? `<span class="muted">–</span>` : u.length === 1 ? show(u[0]) : `${show(u[0])} <span class="muted small">+${u.length - 1}</span>`;
}
/** Rounds grouped into the match they belong to, newest first. A recording without a clear round stays on its own. */
function finalsMatches(rows, info) {
  const groups = new Map();
  rows.forEach((r) => { const k = r.match || r.id; if (!groups.has(k)) groups.set(k, []); groups.get(k).push(r); });
  return [...groups.entries()].map(([id, rounds]) => {
    rounds.sort((a, b) => a.start - b.start);
    const hot = rounds.map((r) => r.hotspot).filter(isNum);
    return { id, info: info[id] || null, rounds, start: rounds[0].start, minutes: finalsSum(rounds, "minutes"), fps: finalsAvg(rounds, "fps"), low: finalsAvg(rounds, "low"),
      latency: finalsAvg(rounds, "latency"), ping: finalsAvg(rounds, "ping"), hotspot: hot.length ? Math.max(...hot) : null, spikes: finalsSum(rounds, "spikes"), lost: finalsSum(rounds, "lost"),
      connection: rounds.some((r) => r.connection === "rough") ? "rough" : rounds.some((r) => r.connection === "some") ? "some" : rounds.some((r) => r.connection === "smooth") ? "smooth" : null };
  }).sort((a, b) => b.start - a.start);
}

/** Groups THE FINALS matches with recorded ping into Low (<35 ms), Mid (35–75 ms), and High (>75 ms) tiers with K/D and win rate. */
function finalsPingTiers(matches) {
  const buckets = { low: [], mid: [], high: [] };
  matches.forEach((m) => {
    if (!isNum(m.ping) || !m.info) return;
    buckets[m.ping < 35 ? "low" : m.ping <= 75 ? "mid" : "high"].push(m);
  });
  const labels = { low: "Low ping (< 35 ms)", mid: "Mid ping (35–75 ms)", high: "High ping (> 75 ms)" };
  return ["low", "mid", "high"].map((k) => {
    const list = buckets[k];
    if (!list.length) return null;
    const placed = list.filter((m) => isNum(m.info.placed));
    const kills = list.filter((m) => isNum(m.info.kills));
    const kdRows = list.filter((m) => isNum(m.info.kills) && isNum(m.info.deaths));
    const totalK = kdRows.reduce((a, m) => a + m.info.kills, 0), totalD = kdRows.reduce((a, m) => a + m.info.deaths, 0);
    return {
      tier: k, label: labels[k], count: list.length,
      ping: list.reduce((a, m) => a + m.ping, 0) / list.length,
      win_pct: placed.length ? (placed.filter((m) => m.info.placed === 1).length / placed.length) * 100 : null,
      placed_n: placed.length,
      avg_placed: placed.length ? placed.reduce((a, m) => a + m.info.placed, 0) / placed.length : null,
      kd: kdRows.length ? (totalD > 0 ? totalK / totalD : totalK) : null,
      kd_n: kdRows.length,
      avg_kills: kills.length ? kills.reduce((a, m) => a + m.info.kills, 0) / kills.length : null,
      kills_n: kills.length,
      fps: finalsAvg(list, "fps"),
    };
  }).filter(Boolean);
}

/** Compares K/D, win rate, and eliminations across ping tiers on THE FINALS matches. */
function finalsPingInsights(matches) {
  const tiers = finalsPingTiers(matches), usable = tiers.filter((t) => t.count >= 2);
  if (usable.length < 2) return "";
  const lo = usable[0], hi = usable.at(-1), notes = [];
  if (isNum(lo.kd) && isNum(hi.kd) && lo.kd_n >= 2 && hi.kd_n >= 2) {
    const diff = lo.kd - hi.kd;
    const tone = diff >= 0.25 ? "warn" : diff <= -0.25 ? "info" : "good";
    notes.push([tone, `K/D: ${f2(lo.kd)} on ${lo.label.toLowerCase()} (${plural(lo.kd_n, "match", "matches")}) vs ${f2(hi.kd)} on ${hi.label.toLowerCase()} (${plural(hi.kd_n, "match", "matches")}).`]);
  }
  if (isNum(lo.win_pct) && isNum(hi.win_pct) && lo.placed_n >= 2 && hi.placed_n >= 2) {
    const diff = lo.win_pct - hi.win_pct;
    const tone = diff >= 15 ? "warn" : diff <= -15 ? "info" : "good";
    notes.push([tone, `Win rate: ${f0(lo.win_pct)}% on ${lo.label.toLowerCase()} vs ${f0(hi.win_pct)}% on ${hi.label.toLowerCase()}.`]);
  }
  if (isNum(lo.avg_kills) && isNum(hi.avg_kills) && lo.kills_n >= 2 && hi.kills_n >= 2) {
    const diff = lo.avg_kills - hi.avg_kills;
    const tone = diff >= 2 ? "warn" : "info";
    notes.push([tone, `Average eliminations: ${f1(lo.avg_kills)} per match on ${lo.label.toLowerCase()} vs ${f1(hi.avg_kills)} on ${hi.label.toLowerCase()}.`]);
  }
  return notes.length ? `<section class="panel section insights"><h2>Ping vs in-game performance</h2><ul>${notes.map(([tone, text]) => `<li class="${tone}"><span class="sr">${INSIGHT_LABELS[tone]}: </span>${esc(text)}</li>`).join("")}</ul>
    <div id="finals-ping-tiers" style="margin-top:12px"></div>
    <p class="muted small" style="margin-top:10px">Combines your own finals.id match results with PlayScope’s recorded ping.</p></section>` : "";
}
function arenaCell(m) {
  const named = m.rounds.filter((r) => r.map);
  if (!named.length) return `<div class="r-arena"><span class="r-thumb none"></span><span class="unmatched">${esc(m.rounds[0].unclear)}</span></div>`;
  const names = [...new Set(named.map((r) => r.map))], twist = named[0].twist;
  const thumbs = named.map((r, i) => `<span class="r-thumb" style="--art:${arenaArt(r.art)};--i:${i}"></span>`).join("");
  const sub = named.length > 1 ? plural(named.length, "round") : twist ? esc(twist) : "&nbsp;";
  return `<div class="r-arena"><span class="r-stack" style="--n:${named.length}">${thumbs}</span><span><b>${names.map(esc).join(" · ")}</b><span class="sub">${sub}</span></span></div>`;
}

async function viewFinals() {
  const data = await api(`/api/finals?${query({ kind: "" })}`);
  showFinals(data);
  if (!data.on) return { title: "The Finals", html: `${pageHead("The Finals", "")}<section class="panel prose"><p>This page shows the arena and mode of each match of THE FINALS, and your frame rate in each arena. It needs a finals.id key, which you can add in <a href="#/settings">Settings</a>.</p></section>`, mount() {} };
  const waiting = !data.synced && (data.syncing || !data.error);
  return {
    title: "The Finals",
    html: `<div class="finals" id="finals"></div>`,
    mount() {
      const el = document.getElementById("finals");
      if (waiting) {
        el.innerHTML = `${pageHead("The Finals", "")}<section class="panel"><p role="status">Reading your matches from finals.id. This takes a few seconds the first time.</p></section>`;
        setTimeout(() => { if (el.isConnected) refresh(); }, 3000);
        return;
      }
      drawFinals(el, data);
    },
  };
}

function drawFinals(el, data) {
  const s = finals, allRounds = data.rounds;
  const all = allRounds.filter((r) => (!s.hideUnclear || r.map) && (s.mode === "all" || r.mode === s.mode) && (s.res === "all" || (r.res || "") === s.res));
  const matched = all.filter((r) => r.map), hidden = s.hideUnclear ? allRounds.filter((r) => !r.map).length : 0;
  const avg = finalsAvg(matched, "fps"), low = finalsAvg(matched, "low");
  const by = {};
  matched.forEach((r) => (by[r.arena] ??= { name: r.map, slug: r.arena, art: r.art, rows: [] }).rows.push(r));
  const arenas = Object.values(by).map((a) => ({ ...a, fps: finalsAvg(a.rows, "fps"), low: finalsAvg(a.rows, "low"), minutes: finalsSum(a.rows, "minutes") }))
    .sort((a, b) => (b.fps ?? -1) - (a.fps ?? -1));
  if (s.arena && !by[s.arena]) s.arena = null;
  const top = Math.max(...arenas.map((a) => a.fps || 0), 1), most = [...arenas].sort((a, b) => b.rows.length - a.rows.length)[0];
  const solid = arenas.filter((a) => a.rows.length >= 3 && isNum(a.fps)), best = solid[0], worst = solid[solid.length - 1];
  const modes = [...new Set(matched.map((r) => r.mode))].map((k) => { const rows = matched.filter((r) => r.mode === k); return { k, rows, fps: finalsAvg(rows, "fps"), low: finalsAvg(rows, "low") }; })
    .sort((a, b) => b.rows.length - a.rows.length);
  const modeTop = Math.max(...modes.map((m) => m.fps || 0), 1);
  const modeChoices = [...new Set(allRounds.map((r) => r.mode).filter(Boolean))];
  const resChoices = [...new Set(allRounds.map((r) => r.res || ""))];
  const games = finalsMatches(all, data.matches).filter((m) => !s.arena || m.rounds.some((r) => r.arena === s.arena));
  const multi = games.filter((m) => m.rounds.length > 1);
  const last = matched.slice().sort((a, b) => b.start - a.start)[0], lastArena = last && arenas.find((a) => a.slug === last.arena);
  const unclear = all.length - matched.length;
  const where = state.pc || (multiPc() ? "all PCs" : state.pcs[0]?.name || "");

  el.innerHTML = `
    <section class="f-hero" style="--hero:${arenaArt(most?.art)}">
      <div>
        <div class="f-kicker"><span>Arena performance</span></div>
        <h1>The <em>Finals</em></h1>
        <p><b>${esc(data.player)}</b>${where ? ` on <b>${esc(where)}</b>` : ""} · ${plural(matched.length, "round")} matched to finals.id · ${esc(RANGE_NAMES[state.days] || "")}</p>
      </div>
      <div class="controls">
        <div class="seg" id="f-days" role="group" aria-label="Date range">${RANGES.map(([v, l]) => `<button type="button" data-v="${v}" aria-pressed="${state.days === v}">${l}</button>`).join("")}</div>
        ${modeChoices.length > 1 ? `<div class="f-modes" role="group" aria-label="Game mode">${[["all", "All modes"], ...modeChoices.map((m) => [m, modeName(m)])].map(([v, l]) => `<button type="button" data-mode="${esc(v)}" aria-pressed="${s.mode === v}">${esc(l)}</button>`).join("")}</div>` : ""}
        ${resChoices.length > 1 ? `<label>Resolution<select id="f-res">${options([["all", "All resolutions"], ...resChoices.map((v) => [v, v ? `${resShort(v)} (${v})` : "Unknown"])], s.res)}</select></label>` : ""}
        <label class="check"><input type="checkbox" id="f-unclear"${s.hideUnclear ? " checked" : ""}> Hide unclear matches</label>
      </div>
    </section>
    ${data.error ? `<div class="note" role="alert"><p>${esc(data.error)}${data.synced ? ` Showing matches read ${ago(data.synced)}.` : ""}</p></div>` : ""}

    <dl class="f-stats">
      <div class="f-stat"><dt>Average FPS</dt><dd>${f0(avg)}</dd><span class="sub">Weighted by time played</span></div>
      <div class="f-stat"><dt>1% low</dt><dd>${f0(low)}<small>fps</small></dd><span class="sub">${avg && low ? `${Math.round(low / avg * 100)}% of average` : "&nbsp;"}</span></div>
      <div class="f-stat"><dt>Smoothest arena</dt><dd class="f-name">${best ? esc(best.name) : "–"}</dd><span class="sub">${best ? `${f0(best.fps)} fps over ${plural(best.rows.length, "round")}` : "Needs 3 rounds in an arena"}</span></div>
      <div class="f-stat"><dt>Hardest arena</dt><dd class="f-name">${worst && worst !== best ? esc(worst.name) : "–"}</dd><span class="sub">${worst && worst !== best && avg ? `${f0(worst.fps)} fps, ${Math.round((1 - worst.fps / avg) * 100)}% below average` : "Needs two arenas with 3 rounds"}</span></div>
      <div class="f-stat"><dt>Matches</dt><dd>${f0(finalsMatches(matched, data.matches).length)}<small>${plural(matched.length, "round")}</small></dd><span class="sub">${hidden ? `${plural(hidden, "unclear recording")} hidden` : unclear ? `${plural(unclear, "recording")} without a clear finals.id round` : "Every recording matched"}</span></div>
    </dl>
    ${finalsPingInsights(games)}

    <div class="f-head"><h2>Arenas</h2><p>Fastest first. Choose an arena to see its matches.</p></div>
    <div class="arenas">${arenas.map((a, i) => {
      const d = avg && a.fps ? (a.fps / avg - 1) * 100 : 0;
      return `<button type="button" class="arena${a.rows.length < 3 ? " few" : ""}" data-arena="${esc(a.slug)}" aria-pressed="${s.arena === a.slug}" style="--art:${arenaArt(a.art)}" aria-label="${esc(a.name)}: ${f0(a.fps)} FPS average over ${plural(a.rows.length, "round")}">
        <span class="rank${i === 0 ? " lead" : ""}">#${i + 1}</span>
        <span class="badges">${a.rows.length < 3 ? `<span class="res few" title="Fewer than 3 rounds, so this average can swing a lot">Not much data</span>` : ""}${resBadges(a.rows)}</span>
        <h3>${esc(a.name)}</h3>
        <div class="fps"><strong>${f0(a.fps)}</strong><span>fps</span><span class="delta ${d >= 2 ? "up" : d <= -2 ? "down" : ""}" title="This arena’s average FPS against your average of ${f0(avg)} FPS across every arena shown">${d >= 0 ? "+" : "−"}${Math.abs(d).toFixed(0)}% vs avg</span></div>
        <div class="meta">1% low ${f0(a.low)} · ${plural(a.rows.length, "round")} · ${dur(a.minutes)}</div>
        <div class="bar"><i style="width:${((a.fps || 0) / top * 100).toFixed(1)}%"></i></div>
      </button>`; }).join("") || `<p class="empty">No rounds of THE FINALS match these filters.</p>`}</div>

    <div class="f-split">
      <section>
        <div class="f-head"><h2>By mode</h2><p>The line marks your overall average.</p></div>
        <div class="panel">${modes.map((m) => `<div class="mode-row"><b>${esc(modeName(m.k))}<span class="sub">${plural(m.rows.length, "round")}</span></b>
          <div class="track"><i style="width:${((m.fps || 0) / modeTop * 100).toFixed(1)}%"></i>${avg ? `<u style="left:${(avg / modeTop * 100).toFixed(1)}%"></u>` : ""}</div>
          <div class="num">${f0(m.fps)}<small>1% low ${f0(m.low)}</small></div></div>`).join("") || `<p class="muted">No rounds.</p>`}</div>
      </section>
      <section>
        <div class="f-head"><h2>Last round</h2><p>What the dashboard knows about it.</p></div>
        <div class="panel callout">${last ? `<p class="q">${day(last.start)}, ${clock(last.start)}: <em>${esc(last.map)}</em>, ${esc(modeName(last.mode))}</p>
          <p class="muted small">${f0(last.fps)} FPS here against ${f0(lastArena?.fps)} on average in ${esc(last.map)} (${plural(lastArena?.rows.length || 0, "round")})${last.res ? ` at ${esc(last.res)}` : ""}${last.twist ? `, with the ${esc(last.twist)} twist` : ""}. ${last.region ? `${esc(last.region)} server, ` : ""}${RATINGS[last.connection]?.toLowerCase() || "connection not judged"}, ${plural(last.spikes || 0, "lag spike")}. Driver ${esc(last.driver)}${last.profile && last.profile !== "unlabelled" ? `, ${esc(last.profile)}` : ""}.</p>
          <p class="small"><a href="${href("match", last.id)}">Open the recording →</a></p>` : `<p class="muted">No rounds.</p>`}</div>
      </section>
    </div>

    <div class="f-head"><h2>Matches</h2>${s.arena ? `<p class="f-filter-note">Matches with a round in ${esc(by[s.arena]?.name)} · <button type="button" class="text-btn" id="f-clear">Show all arenas</button></p>` : ""}
      ${multi.length ? `<button type="button" class="text-btn" id="f-toggle">${multi.every((m) => s.open.has(m.id)) ? "Close all rounds" : "Show all rounds"}</button>` : ""}</div>
    ${games.length ? `<div class="panel f-table">
      <table class="rounds">
        <thead><tr><th>Started</th><th>Arena</th><th>Mode</th><th>Region</th><th>Length</th><th>Avg FPS</th><th>1% low</th><th>PC latency</th><th>GPU hotspot</th><th>Connection</th><th>Lag spikes</th><th>Lost packets</th><th>Resolution</th><th>Profile</th><th>Driver</th></tr></thead>
        ${games.map((m) => {
          const first = m.rounds[0], many = m.rounds.length > 1, open = many && s.open.has(m.id);
          const cells = (x, rows) => `<td>${sameOr(rows.map((r) => r.region), regionLabel)}</td><td>${dur(x.minutes)}</td><td>${f0(x.fps)}</td><td>${f0(x.low)}</td>
            <td>${unit(f1(x.latency), " ms")}</td><td>${unit(f0(x.hotspot), "°")}</td><td>${rating(x.connection)}</td>
            <td>${every(perHour(x.spikes, x.minutes))}</td><td>${f0(x.lost)}</td><td><span class="badges">${resBadges(rows)}</span></td>
            <td>${sameOr(rows.map((r) => r.profile), profileText)}</td><td>${sameOr(rows.map((r) => r.driver))}</td>`;
          const started = many ? `<b>${day(m.start)}</b>` : `<a href="${href("match", first.id)}"><b>${day(m.start)}</b></a>`;
          return `<tbody class="match${open ? " open" : ""}"><tr class="match-row">
          <td class="r-when"><div class="when">${many ? `<button type="button" class="expand" data-match="${esc(m.id)}" aria-expanded="${open}" aria-label="${open ? "Hide" : "Show"} the ${m.rounds.length} rounds of this match"></button>` : `<span class="expand-space"></span>`}<span>${started}<span class="sub">${clock(m.start)}</span></span></div></td>
          <td>${arenaCell(m)}</td>
          <td>${first.mode ? `<span class="pill ${esc(first.mode.toLowerCase())}">${esc(modeName(first.mode))}</span>` : "–"}</td>
          ${cells(m, m.rounds)}</tr>
          ${many ? m.rounds.map((r) => `<tr class="round-row${s.arena && r.arena !== s.arena ? " dim" : ""}"${open ? "" : " hidden"}>
            <td class="r-when"><div class="when"><span class="expand-space"></span><span><a href="${href("match", r.id)}"><b class="round-name">${ROUND_NAMES[r.round_no] || `Round ${r.round_no}`}</b></a><span class="sub">${clock(r.start)}</span></span></div></td>
            <td><div class="r-arena"><span class="r-thumb" style="--art:${arenaArt(r.art)}"></span><span><b>${esc(r.map)}</b><span class="sub">${r.twist ? esc(r.twist) : "&nbsp;"}</span></span></div></td>
            <td></td>
            ${cells(r, [r])}</tr>`).join("") : ""}</tbody>`; }).join("")}
      </table>
    </div>` : `<p class="empty">No matches of THE FINALS in this range.</p>`}

    <p class="f-credit"><span>Match data from <a href="https://finals.id" target="_blank" rel="noopener">Finals.ID</a>, under <a href="https://creativecommons.org/licenses/by-nc-sa/4.0/" target="_blank" rel="noopener">CC BY-NC-SA 4.0</a>.</span><span>Arena pictures from <a href="https://www.thefinals.wiki" target="_blank" rel="noopener">THE FINALS Wiki</a>.</span><span>PlayScope is not affiliated with Embark Studios.</span></p>`;

  const pingTierEl = el.querySelector("#finals-ping-tiers");
  if (pingTierEl) {
    dataTable(pingTierEl, { rows: finalsPingTiers(games), key: "ping", asc: true, cols: [
      { k: "label", label: "Ping tier", l: true }, { k: "count", label: "Matches" },
      { k: "ping", label: "Avg ping", html: (r) => `${f0(r.ping)} ms` },
      { k: "win_pct", label: "Win rate", opt: true, html: (r) => isNum(r.win_pct) ? `${f0(r.win_pct)}%` : "–" },
      { k: "kd", label: "K/D", opt: true, html: (r) => f2(r.kd) },
      { k: "avg_kills", label: "Avg kills", opt: true, html: (r) => f1(r.avg_kills) },
      { k: "avg_placed", label: "Avg place", opt: true, html: (r) => isNum(r.avg_placed) ? `#${f1(r.avg_placed)}` : "–" },
      { k: "fps", label: "Avg FPS", opt: true, html: (r) => f0(r.fps) },
    ] });
  }
  // Narrow screens show each row as a card, labelled by its column, as the dashboard's other tables do.
  const labels = [...el.querySelectorAll(".rounds thead th")].map((t) => t.textContent);
  el.querySelectorAll(".rounds tbody tr").forEach((tr) => [...tr.children].forEach((td, i) => { td.dataset.label = labels[i]; }));
  const redraw = (focus) => { drawFinals(el, data); if (focus) el.querySelector(focus)?.focus(); };
  el.querySelectorAll("#f-days button").forEach((b) => b.onclick = () => { state.days = b.dataset.v; store("days", state.days); refresh(); });
  el.querySelectorAll("[data-mode]").forEach((b) => b.onclick = () => { s.mode = b.dataset.mode; s.arena = null; redraw(`[data-mode="${CSS.escape(b.dataset.mode)}"]`); });
  const res = el.querySelector("#f-res");
  if (res) res.onchange = () => { s.res = res.value; s.arena = null; redraw("#f-res"); };
  el.querySelector("#f-unclear").onchange = (e) => { s.hideUnclear = e.target.checked; store("finalsHideUnclear", s.hideUnclear ? "1" : ""); redraw("#f-unclear"); };
  el.querySelectorAll(".arena").forEach((b) => b.onclick = () => {
    s.arena = s.arena === b.dataset.arena ? null : b.dataset.arena;
    redraw(`.arena[data-arena="${CSS.escape(b.dataset.arena)}"]`);
    el.querySelector(".rounds")?.scrollIntoView({ behavior: "smooth", block: "nearest" });
  });
  el.querySelector("#f-clear")?.addEventListener("click", () => { s.arena = null; redraw(); });
  el.querySelectorAll(".expand").forEach((b) => b.onclick = () => { const id = b.dataset.match; s.open.has(id) ? s.open.delete(id) : s.open.add(id); redraw(`.expand[data-match="${CSS.escape(id)}"]`); });
  el.querySelector("#f-toggle")?.addEventListener("click", () => { const shut = multi.every((m) => s.open.has(m.id)); multi.forEach((m) => shut ? s.open.delete(m.id) : s.open.add(m.id)); redraw("#f-toggle"); });
}
