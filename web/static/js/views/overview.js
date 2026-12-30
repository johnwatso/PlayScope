"use strict";
// Overview and session pages.

/** Grouped endpoint uses the same duration-weighted summaries as the rest of the UI. */
function gameBreakdown(games, total) {
  return `<section class="panel game-breakdown"><div class="section-head"><h2>Games <span class="period-note">(${esc(RANGE_NAMES[state.days].toLowerCase())})</span></h2><span class="muted small">Avg</span></div>${[...games].sort((a, b) => b.minutes - a.minutes).map((g) => {
    const pct = total > 0 ? Math.min(100, Math.max(0, g.minutes / total * 100)) : 0;
    return `<div class="game-row">${gameLabel(g)}<div class="game-share"><div class="game-row-meta"><span>${dur(g.minutes)} (${f1(pct)}%)</span></div><div class="proportion" role="img" aria-label="${esc(g.game)}: ${f1(pct)}% of playtime"><i style="width:${pct}%"></i></div></div><span class="game-fps">${f0(g.fps_avg)} <small class="muted">FPS</small></span></div>`;
  }).join("")}</section>`;
}
/** One artwork tile plus a count keeps multi-game sessions readable in compact rows. */
function sessionBadges(s) {
  const names = s.games.join(", ");
  return `<span class="session-game-list" role="img" aria-label="${esc(names)}" title="${esc(names)}">${gameArtwork(sessionArtwork(s, s.games[0]))}${s.games.length > 1 ? `<span class="game-extra" aria-hidden="true">+${s.games.length - 1}</span>` : ""}</span>`;
}
// Keep the game and recording type in the link, including after a reload.
function sessionLink(id, game = state.game, kind = state.kind) {
  return game || kind ? href("session", id, new URLSearchParams({ game: game || "", kind: kind || "" }).toString()) : href("session", id);
}
/** A compact entry point; the complete sortable metrics stay in session history. */
function recentSessionsPreview(sessions) {
  return `<section class="panel recent-preview"><div class="section-head"><h2>Recent sessions</h2><button type="button" class="text-btn" id="view-history">View all →</button></div><div class="recent-table"><table><thead><tr><th scope="col" class="l"><span class="sr">Session</span></th><th scope="col"><span class="sr">Games</span></th><th scope="col">Played</th><th scope="col"><span class="label-wide">Recordings</span><abbr class="label-short" title="Recordings">Rec.</abbr></th><th scope="col" class="l">FPS</th></tr></thead><tbody>${sessions.slice(0, 4).map((r) => `<tr data-href="${sessionLink(r.id)}"><td class="l"><a href="${sessionLink(r.id)}" aria-label="${esc(when(r.start))} · ${esc(r.games.join(", "))} · ${esc(dur(r.minutes))}" title="${esc(when(r.start))}${multiPc() ? ` · ${esc(r.pc)}` : ""}"><span class="session-date">${day(r.start)}</span><span class="session-time">${clock(r.start)}</span></a></td><td class="l">${sessionBadges(r)}</td><td>${dur(r.minutes)}</td><td>${f0(r.count)}</td><td class="l">${sparkBars(r.matches)}</td></tr>`).join("")}</tbody></table></div></section>`;
}
function overviewInsights(list) {
  if (!list || !list.length) return "";
  const tone = (s) => (s === "bad" || s === "warn" ? "warn" : s === "good" ? "good" : "info");
  return `<section class="panel section insights"><h2>What changed</h2><ul>${list.map((i) => `<li class="${tone(i.severity)}"><b>${esc(i.title)}</b> — ${esc(i.detail)}${i.evidence ? ` <span class="small muted">${esc(i.evidence)}</span>` : ""}${i.recording_id != null ? ` <a href="${href("match", i.recording_id)}">View recording</a>` : ""}</li>`).join("")}</ul></section>`;
}
/** Summary only. Per-second samples are fetched when the player opens the recording. */
function lastRecording(m) {
  if (!m) return "";
  const st = m.stutters, play = isPlay(m), legacy = st?.method === "estimate";
  const known = hasReportedMoment(m);
  const evidence = [];
  if (st?.method === "per-frame" && st.count) {
    const causes = [[st.gpu, "likely GPU"], [st.cpu, "likely CPU or game"], [st.unclear, "unclear"]];
    evidence.push(causes.filter(([n]) => n > 0).map(([n, label]) => `${f0(n)} ${label}`).join(" · "));
  }
  if (!play && m.spikes > 0) evidence.push(`${plural(m.spikes, "lag spike")} · longest ${f0(m.worst_spike_ms)} ms`);
  if (!play && m.pc_freezes > 0) evidence.push(plural(m.pc_freezes, "likely PC freeze"));
  if (!play && !isNum(m.spikes)) evidence.push("Network timing unavailable.");
  if (!st) evidence.push("Frame stutter capture unavailable.");
  else if (legacy) evidence.push("Slow seconds are estimated from older frame timing.");
  else if (st.observed_seconds < m.minutes * 60 * 0.9) evidence.push(`Frame coverage ${f0(st.observed_seconds / (m.minutes * 60) * 100)}%`);
  if (!evidence.length) evidence.push(play ? "No stutters in the frames checked." : "No stutters or lag spikes in the samples checked.");
  const metrics = [
    ["Average FPS", f0(m.fps_avg)], ["1% low", f0(m.fps_1pct_low)],
    [legacy ? "Slow sec. (est.)" : "Stutters", st ? f0(st.count) : "–"],
    ...(play ? [] : [["Connection", m.connection ? rating(m.connection) : (isNum(m.spikes) ? "Unrated" : "–")]]),
  ];
  return `<section class="panel last-recording" aria-labelledby="last-title">
    <div class="last-game">${gameArtwork(m, true)}<div>
      <div class="last-title"><span class="last-label">Latest ${play ? "play session" : "match"}</span><h2 id="last-title">${esc(m.game)}</h2></div>
      <p class="muted small">${esc([m.pc, when(m.start), dur(m.minutes)].filter(Boolean).join(" · "))}</p>
    </div></div>
    <dl>${metrics.map(([k,v]) => `<div><dt>${k}</dt><dd>${v}</dd></div>`).join("")}</dl>
    <div class="last-actions">
      <p class="small last-evidence">${esc(evidence.join(" · "))}</p>
      <a class="btn${known ? "" : " primary"}" href="${matchLink(m)}">View recording</a>
      ${known ? `<a class="btn primary" href="${href("match", m.id, "key-moments")}">Explore key moments</a>` : ""}
    </div>
  </section>`;
}

// Move existing nodes so switching layouts preserves the chart, history and filters.
function arrangeOverview() {
  const top = document.querySelector(".overview-lead");
  if (!top) return;
  const glass = window.playScopeAppearance.ui === "glass";
  const recording = top.querySelector(".last-recording");
  if (recording) {
    const actions = recording.querySelector(".last-actions");
    const evidence = recording.querySelector(".last-evidence");
    const health = top.querySelector(".capture-strip");
    if (glass) {
      actions.before(evidence);
      recording.append(health);
    } else {
      actions.prepend(evidence);
      recording.after(health);
    }
  }
  const latest = document.querySelector(".overview-grid .latest");
  if (latest) {
    const head = latest.querySelector(".latest-head");
    const score = latest.querySelector(".latest-score");
    const link = head.querySelector(".btn");
    link.classList.toggle("primary", !glass);
    if (glass) {
      head.after(score);
      top.append(latest);
    } else {
      link.before(score);
      document.querySelector(".overview-aside").before(latest);
    }
  }
}

async function viewOverview() {
  const [d, games] = await Promise.all([api(`/api/overview?${query({ game: state.game })}`), api(`/api/games?${query({ game: state.game })}`)]), s = d.summary;
  const recordings = d.sessions.flatMap((session) => session.matches).sort((a, b) => a.start - b.start).slice(-40);
  return {
    title: "Overview",
    html: `<div class="overview-head">${pageHead("Overview", s.count ? `${recordingCount(s)} · ${dur(s.minutes)} played · ${RANGE_NAMES[state.days]}` : RANGE_NAMES[state.days], filters(d.games))}</div>${livePanels()}
      <div class="overview-grid overview-lead">${lastRecording(d.latest)}${recordingHealth(d.latest)}</div>
      ${s.count ? `<div class="section-head"><h2>Performance <span class="period-note">· ${RANGE_NAMES[state.days]}</span></h2>
        <button type="button" class="text-btn" id="customise">${icon("sliders")} Edit cards</button></div>
        <div id="my-metrics">${summaryStats(s, null, recordings, true)}</div>
        ${activityPanel(d.activity || [], games.games)}` : nothing("No recordings in this range.")}
      ${overviewInsights(d.insights)}
      ${d.sessions.length ? `<div class="overview-grid">${latestSession(d.sessions[0])}<div class="overview-aside">${gameBreakdown(games.games, s.minutes)}${recentSessionsPreview(d.sessions)}</div></div>` : ""}
      ${d.sessions.length ? `<details class="panel section session-history" id="session-history"><summary>Session history <span class="muted small">All metrics and recordings</span></summary><div class="section-head"><h2>Sessions</h2><span class="small"><a href="#/matches">Matches</a> · <a href="#/play">Play sessions</a></span></div><p class="muted small session-note">${d.session_total > d.sessions.length ? `Latest ${d.sessions.length} of ${d.session_total} sessions. ` : ""}A break of ${d.session_gap_min} minutes starts a new session.</p><div id="sessions"></div>${d.session_total > d.sessions.length ? `<button class="btn more" id="earlier-sessions" type="button">Load earlier sessions</button><p id="history-status" class="small muted" role="status"></p>` : ""}</details>` : ""}`,
    mount() {
      bindFilters(); drawLive();
      arrangeOverview();
      bindDashboard();
      if (!d.sessions.length) return;
      sessionChart("c-latest", d.sessions[0]);
      document.getElementById("view-history").onclick = () => {
        const history = document.getElementById("session-history");
        history.open = true;
        history.scrollIntoView({ block: "start", behavior: "auto" });
        history.querySelector("summary").focus({ preventScroll: true });
      };
      document.querySelectorAll(".recent-table tr[data-href]").forEach((tr) => tr.onclick = (e) => {
        if (!e.target.closest("a") && !String(getSelection())) location.hash = tr.dataset.href;
      });
      const drawSessions = (limit = 6) => dataTable(document.getElementById("sessions"), { rows: d.sessions, key: "start", limit, link: (r) => sessionLink(r.id), cols: [
        { k: "start", label: "Session", l: true, html: (r) => `${day(r.start)}, ${clock(r.start)}<span class="sub">${clock(r.start)}–${clock(r.end)}</span>` }, COL.pc(),
        { k: "games", label: "Games", l: true, v: (r) => r.games.join(), html: sessionGames },
        { k: "minutes", label: "Played", html: (r) => dur(r.minutes) }, { k: "count", label: "Recordings" },
        { k: "trend", label: "FPS by recording", l: true, v: (r) => r.fps_avg, html: (r) => sparkBars(r.matches) },
        COL.fps, COL.low, COL.latency, COL.hotspot, COL.spikes, COL.lost] });
      drawSessions();
      const earlier = document.getElementById("earlier-sessions"), historyStatus = document.getElementById("history-status");
      if (earlier) earlier.onclick = async () => {
        earlier.disabled = true; historyStatus.textContent = "Loading earlier sessions…";
        try {
          const more = await api(`/api/sessions?${query({ game: state.game, offset: d.sessions.length, limit: 20 })}`);
          if (!earlier.isConnected) return;
          const known = new Set(d.sessions.map((s) => s.id));
          d.sessions.push(...more.sessions.filter((s) => !known.has(s.id))); drawSessions(Infinity);
          const remaining = Math.max(0, more.session_total - d.sessions.length);
          earlier.hidden = !remaining || !more.sessions.length;
          historyStatus.textContent = remaining && more.sessions.length ? `${remaining} earlier sessions remaining.` : "All sessions in this range are shown.";
        } catch (e) { historyStatus.textContent = `Couldn’t load earlier sessions: ${e.message}. Try again.`; }
        finally { earlier.disabled = false; }
      };
    },
  };
}
const latestSession = (s) => `<section class="panel latest"><div class="latest-head"><div class="latest-summary">
  <div class="latest-title">${gameArtwork(sessionArtwork(s, s.games[0]))}<h2>Latest session <span aria-hidden="true">—</span> <span class="session-games">${esc(s.games.join(", "))}</span></h2></div>
  <p class="muted small">${day(s.start)}, ${clock(s.start)}–${clock(s.end)} · ${recordingCount(s)} · ${dur(s.minutes)}${multiPc() ? ` · ${esc(s.pc)}` : ""}</p></div>
  <div class="latest-score"><span>Average FPS</span><strong>${f0(s.fps_avg)}</strong></div>
  <a class="btn primary" href="${sessionLink(s.id)}">View session →</a></div>
  <div class="chart" id="c-latest" role="img" aria-label="Average FPS and 1% low for each recording in the latest session"></div>
  <div class="sr">${s.matches.map((m) => `<a href="${matchLink(m)}">${esc(m.game)}, ${when(m.start)}: ${f0(m.fps_avg)} FPS, 1% low ${f0(m.fps_1pct_low)}</a>`).join(" ")}</div></section>`;
/** A tooltip uses the selected recording's real samples and escapes all database text. */
function sessionTooltip(matches, points) {
  const items = Array.isArray(points) ? points : [points], m = matches[items[0]?.dataIndex];
  if (!m) return "";
  return `<div class="chart-tooltip-title">${esc(m.game)}</div><div class="chart-tooltip-sub">${esc(when(m.start))}${multiPc() ? ` · ${esc(m.pc)}` : ""}</div>${items.map((p) => `<div class="chart-tooltip-row"><span class="chart-tooltip-dot" style="background:var(--s${p.seriesIndex === 1 ? 2 : 1})"></span><span>${esc(p.seriesName)}</span><strong>${f0(p.value)} <small>FPS</small></strong></div>`).join("")}`;
}
/** Average and 1% low for each match of a session. Click a bar to open its match. */
function sessionChart(id, s) {
  const ms = s.matches;
  chart(id, [bar("Average FPS", ms.map((m) => m.fps_avg), 0, {itemStyle: {color: barFill(INK.series[0]), borderRadius: [3, 3, 0, 0]}}), bar("1% low", ms.map((m) => m.fps_1pct_low), 1, {itemStyle: {color: barFill(INK.series[1]), borderRadius: [3, 3, 0, 0]}})],
    { x: categories(ms.map((m) => (s.games.length > 1 && ms.length <= 6 ? `${clock(m.start)}\n${m.game}` : clock(m.start)))), fromZero: true, tooltip: {formatter: (points) => sessionTooltip(ms, points)} })
    .on("click", (e) => { if (ms[e.dataIndex]) location.hash = matchLink(ms[e.dataIndex]); });
}
function sparkBars(ms) {
  const max = Math.max(...ms.map((m) => m.fps_avg || 0), 1);
  return `<span class="bars" style="gap:${ms.length > 40 ? 0 : 2}px" role="img" aria-label="Average FPS by match: ${ms.map((m) => f0(m.fps_avg)).join(", ")}">${ms.map((m) => `<i title="${esc(m.game)}, ${clock(m.start)}: ${f0(m.fps_avg)} fps" style="height:${isNum(m.fps_avg) ? Math.max(0, m.fps_avg / max * 100) : 0}%"></i>`).join("")}</span>`;
}

/** Quick highlights across a multi-match session: best/lowest FPS, thermal soak, and rough matches. */
function sessionHighlights(s) {
  const ms = (s.matches || []).filter((m) => isNum(m.fps_avg));
  if (ms.length < 2) return "";
  const notes = [];
  const sortedFps = [...ms].sort((a, b) => b.fps_avg - a.fps_avg);
  const best = sortedFps[0], worst = sortedFps.at(-1);
  if (best && worst && best !== worst) {
    notes.push(["info", `Best FPS: ${f0(best.fps_avg)} fps (${clock(best.start)}, ${best.game}) · Lowest: ${f0(worst.fps_avg)} fps (${clock(worst.start)}, ${worst.game}).`]);
  }
  // Check for thermal soak or FPS drift across the session when playing one game.
  if (s.games.length === 1 && ms.length >= 4) {
    const ordered = [...ms].sort((a, b) => a.start - b.start), mid = Math.floor(ordered.length / 2);
    const avg = (arr, k) => { const v = arr.map((m) => m[k]).filter(isNum); return v.length ? v.reduce((a, b) => a + b, 0) / v.length : null; };
    const f1v = avg(ordered.slice(0, mid), "fps_avg"), f2v = avg(ordered.slice(mid), "fps_avg");
    const h1 = avg(ordered.slice(0, mid), "gpu_hotspot_max"), h2 = avg(ordered.slice(mid), "gpu_hotspot_max");
    if (isNum(f1v) && isNum(f2v) && f1v > 0 && (f2v - f1v) / f1v <= -0.05) {
      const pct = Math.abs(((f2v - f1v) / f1v) * 100);
      notes.push(["warn", `Average FPS drifted down ${f0(pct)}% over the session (${f0(f1v)} → ${f0(f2v)} fps)${isNum(h1) && isNum(h2) && h2 - h1 >= 3 ? ` as GPU hotspot climbed from ${f0(h1)}°C to ${f0(h2)}°C` : ""}.`]);
    } else if (isNum(h1) && isNum(h2) && h2 - h1 >= 5) {
      notes.push(["info", `GPU hotspot warmed by ${f0(h2 - h1)}°C over the session (${f0(h1)}°C → ${f0(h2)}°C) without losing FPS.`]);
    }
  }
  const rough = (s.matches || []).filter((m) => m.connection === "rough");
  if (rough.length) {
    notes.push(["warn", `${plural(rough.length, "match", "matches")} had an unstable connection (${rough.map((m) => clock(m.start)).join(", ")}).`]);
  }
  return notes.length ? `<section class="panel section insights"><h2>Session highlights</h2><ul>${notes.map(([tone, text]) => `<li class="${tone}"><span class="sr">${INSIGHT_LABELS[tone]}: </span>${esc(text)}</li>`).join("")}</ul></section>` : "";
}

async function viewSession([id, filters]) {
  const params = new URLSearchParams(filters);
  const game = params.get("game") || "", kind = params.get("kind") || "";
  const s = await api(`/api/session/${encodeURIComponent(id)}?${new URLSearchParams({game, kind})}`), p = s.previous, ms = s.matches;
  return {
    title: `Session, ${day(s.start)}`, page: "overview",
    html: `${pageHead(day(s.start), [`${clock(s.start)}–${clock(s.end)}`, `${recordingCount(s)}, ${dur(s.minutes)} played`, multiPc() && s.pc, s.games.join(", ")].filter(Boolean).map(esc).join(" · "), "", `<a class="back" href="#/">← Overview</a>`)}
      ${game || kind ? `<p class="small muted mb-2">Filtered session · <a href="${href("session", s.id)}">Show full session</a></p>` : ""}
      ${summaryStats(s, p)}
      ${p ? `<p class="muted small" style="margin-top:8px">Percentages compare with <a href="${sessionLink(p.id, game, kind)}">${day(p.start)}</a>, the last session with the same games, driver and tuning.</p>` : ""}
      ${sessionHighlights(s)}
      <section class="panel section"><h3>FPS by recording</h3><div class="chart" id="c-session"></div></section>
      <section class="section"><div class="section-head"><h2>Recordings</h2></div><div id="matches"></div></section>`,
    mount() {
      sessionChart("c-session", s);
      dataTable(document.getElementById("matches"), { rows: ms, key: "start", asc: true, link: matchLink, cols: matchColumns() });
    },
  };
}
