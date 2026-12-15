"use strict";
// The recording endpoint validates frame counters and classifies network gaps.
// Keep simultaneous signals together. A one-second sample can't establish causality.
function frameSuspect(count, gpu, cpu) {
  if (!(count > 0)) return "";
  if (gpu > count / 2) return "GPU";
  if (cpu > count / 2) return "CPU or game";
  return "";
}

function momentTime(seconds) {
  const pad = (n) => String(Math.floor(n) % 60).padStart(2, "0");
  return (seconds >= 3600 ? Math.floor(seconds / 3600) + ":" : "") + pad(seconds / 60) + ":" + pad(seconds);
}

function hasReportedMoment(m) {
  return m.stutters?.count > 0 || (!isPlay(m) && (m.spikes > 0 || m.pc_freezes > 0));
}

function recordingMoments(m, s) {
  const play = isPlay(m), candidates = [], recent = [];
  let previous, frames = false, network = false, estimated = false, fpsSeen = false, samples = 0;
  for (const [i, t] of (s.t || []).entries()) {
    if (!isNum(t) || t < m.start || t >= m.end) continue; // exclude query margins
    if (previous !== t) samples++;
    const fps = s.fps?.[i], frame = s.max_frametime_ms?.[i], gap = s.max_rx_gap_ms?.[i];
    const count = s.stutter_count?.[i], slow = s.slow_second_estimate?.[i];
    frames ||= isNum(count);
    estimated ||= isNum(slow);
    network ||= !play && isNum(gap);

    // A drop needs a local baseline. Never bridge gaps or infer zero FPS from missing capture.
    if (previous !== t - 1) recent.length = 0;
    previous = t;
    const baseline = recent.length === 5 ? [...recent].sort((a, b) => a - b)[2] : null;
    const drop = baseline > 0 && isNum(fps) && fps >= 0 && fps <= baseline / 2;
    if (isNum(fps) && fps > 0) {
      fpsSeen = true;
      recent.push(fps);
      if (recent.length > 5) recent.shift();
    } else recent.length = 0;

    const freeze = !play && !!s.pc_freeze?.[i];
    const spike = !play && !freeze && !!s.spike?.[i];
    const stutter = count > 0, legacy = !isNum(count) && slow === 1;
    if (!(freeze || spike || stutter || legacy || drop)) continue;
    const suspect = frameSuspect(count, s.stutter_gpu?.[i], s.stutter_cpu?.[i]);
    const evidence = [];
    if (stutter) evidence.push(plural(count, "stutter"));
    if (legacy && spike) evidence.push("Estimated slow second");
    if ((stutter || legacy || freeze) && frame > 0) evidence.push(`${f1(frame)} ms longest frame`);
    if (drop) evidence.push(`${f0(fps)} FPS vs ${f0(baseline)} before`);
    if ((spike || freeze) && gap > 0) evidence.push(`${f0(gap)} ms packet gap`);
    let title, detail;
    if (spike && (stutter || legacy || drop)) {
      title = "Frame and network issues";
      detail = "Both signals appeared in the same second. Their order is unknown.";
    } else if (freeze) {
      title = "Likely PC freeze";
      detail = "A long frame and a packet gap occurred in the same second. This gap is excluded from network spikes.";
    } else if (spike) {
      title = "Network interruption";
      detail = "Incoming updates paused. These readings can’t distinguish a server pause from a network delay.";
    } else if (stutter) {
      title = suspect ? `Likely ${suspect} stutter` : "Frame stutter";
      detail = suspect ? `${suspect === "GPU" ? "GPU" : "CPU"} busy time rose on ${count === 1 ? "the slow frame" : "most slow frames"}.`
        : "Frame timing confirms a stutter. The busy-time readings don’t point to one cause.";
    } else if (legacy) {
      title = "Slow second (estimate)";
      detail = "Older frame timing can flag a slowdown but can’t identify individual stutters.";
    } else {
      title = "Sharp FPS drop";
      detail = "FPS fell by at least half compared with the previous five seconds. The cause is unclear.";
    }
    const duration = Math.max(spike ? gap || 0 : 0, (freeze || stutter || legacy) ? frame || 0 : 0);
    candidates.push({ t, title, detail, evidence: evidence.join(" · "), duration, count: count || 0, drop: drop ? 1 - fps / baseline : 0 });
  }
  // Rank measured interruptions by duration first. Do not invent a millisecond value for FPS drops.
  candidates.sort((a, b) => b.duration - a.duration || b.count - a.count || b.drop - a.drop || a.t - b.t);
  const moments = [];
  for (const event of candidates) {
    if (moments.every(other => Math.abs(other.t - event.t) > 10)) moments.push(event);
    if (moments.length === 3) break;
  }
  const coverage = [];
  const duration = m.end - m.start;
  if (samples > 0 && samples < duration * 0.9) coverage.push(`Timeline covers ${f0(samples)} of ${f0(duration)} seconds.`);
  if (!frames) coverage.push(estimated ? "Only estimated slow seconds are available." : "Frame stutter capture unavailable.");
  if (!play && !network) coverage.push("Network timing unavailable.");
  return { moments, coverage: coverage.join(" "), measured: frames || estimated || network || fpsSeen };
}

const momentExplanation = (m, event) => event ? `${momentTime(event.t - m.start)} · ${event.detail}` : "";

function momentPanel(report, m) {
  const { moments, coverage, measured } = report;
  const empty = hasReportedMoment(m) ? "The summary reports interruptions, but the available samples don’t locate them."
    : measured ? "No major interruptions found in the available samples." : "No usable timing samples.";
  return `<section class="panel moments" id="moments" aria-labelledby="moments-heading">
    <div class="section-head"><h2 id="moments-heading">Key moments</h2>
      ${moments.length ? '<span class="small muted">Select a time to zoom all charts</span>' : ""}</div>
    ${moments.length ? `<div class="moment-list">${moments.map((event, i) => `<button type="button" class="moment" aria-pressed="false" data-moment="${i}">
      <span class="moment-time">${momentTime(event.t - m.start)}</span>
      <span><strong>${esc(event.title)}</strong><span class="moment-evidence">${esc(event.evidence)}</span></span>
    </button>`).join("")}</div>` : `<p>${empty}</p>`}
    <p class="moment-detail" role="status">${esc(momentExplanation(m, moments[0]))}</p>
    ${coverage ? `<p class="muted small">${coverage}</p>` : ""}
  </section>`;
}

function momentWindow(t, extent) {
  // ECharts shifts an out-of-bounds range to retain its width. Clip it first.
  return { startValue: Math.max(extent.min, (t - 10) * 1000), endValue: Math.min(extent.max, (t + 10) * 1000) };
}

function bindMoments(m, report, requested, list, panels, extent) {
  const panel = document.getElementById("moments"), reset = document.getElementById("zoom-reset");
  const buttons = panel.querySelectorAll("[data-moment]"), detail = panel.querySelector(".moment-detail");
  const { moments } = report;
  let selected = null;
  const select = (event) => {
    if (selected === event) return;
    selected = event;
    buttons.forEach((button, i) => button.setAttribute("aria-pressed", String(moments[i] === event)));
    const shown = event || moments[0];
    detail.textContent = momentExplanation(m, shown);
    history.replaceState(null, "", event ? href("match", m.id, event.t - m.start) : matchLink(m));
    // Preserve the FPS chart's original event markers on reset.
    list.forEach((chart, i) => {
      const data = panels[i][2][0].markLine?.data || [];
      const markers = event ? [...data, { xAxis: event.t * 1000, lineStyle: { color: toneColor("default"), type: "solid", width: 2 } }] : data;
      chart.setOption({ series: [{ markLine: { silent: true, symbol: "none", label: { show: false }, data: markers } }] });
    });
  };
  const jump = (event) => {
    select(event);
    list[0].dispatchAction({ type: "dataZoom", ...momentWindow(event.t, extent) });
    reset.hidden = false;
    panel.scrollIntoView({ block: "start" });
  };
  linkZoom(list, reset, moments.length ? () => select(null) : null);
  buttons.forEach((button, i) => button.onclick = () => jump(moments[i]));
  if (requested) requestAnimationFrame(() => {
    if (!panel.isConnected) return;
    // Keep links from earlier dashboard previews working.
    const first = requested === "key-moments" || requested === "worst";
    const event = first ? moments[0] : moments.find(e => String(e.t - m.start) === requested);
    if (event) {
      jump(event);
      buttons[moments.indexOf(event)].focus({ preventScroll: true });
    } else if (moments.length) {
      detail.textContent = "This moment is unavailable. Showing the full recording.";
      panel.scrollIntoView({ block: "start" });
    }
  });
}
