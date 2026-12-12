"use strict";
// GPU, CPU and connection metric pages.

// ---------- component metrics ----------
// The same metric key is used in card links and in historical graphs. Per-second views use its source reading.
const SENSOR_METRICS = {
  gpu_temp: ["GPU core temperature", "°C"], gpu_hotspot: ["GPU hotspot", "°C"], gpu_memory_temp: ["GPU memory temperature", "°C"],
  gpu_power: ["GPU power", "W"], gpu_load: ["GPU load", "%"], gpu_clock: ["GPU clock", "MHz"], gpu_mem_clock: ["GPU memory clock", "MHz"],
  gpu_voltage: ["GPU voltage", "V", 3], gpu_vram_mb: ["GPU memory used", "MB"], gpu_fan_rpm: ["GPU fan", "rpm"], gpu_fan_pct: ["GPU fan speed", "%"],
  cpu_temp: ["CPU temperature", "°C"], cpu_power: ["CPU power", "W"], cpu_load: ["CPU load", "%"], cpu_clock: ["CPU clock", "MHz"],
  cpu_clock_eff: ["CPU effective clock", "MHz"], cpu_vid_max: ["CPU requested VID", "V", 3], ram_load: ["System memory load", "%"],
};
const EXTRA_METRICS = {
  fps_avg: ["Average FPS", "fps", "fps"], fps_1pct_low: ["1% low", "fps", null], fps_01pct_low: ["0.1% low", "fps", null],
  fps_displayed_avg: ["Displayed FPS", "fps", "fps_displayed"], dropped_pct: ["Dropped frames", "%", null],
  pm_pc_latency_ms_avg: ["PC latency", "ms", "pm_pc_latency_ms", 2],
  spikes_per_hour: ["Lag spikes per hour", "per hour", null], lost_per_hour: ["Lost packets per hour", "per hour", null],
  stutter_gpu: ["Total likely GPU stutters", "frames", "stutter_gpu"], stutter_cpu: ["Total likely CPU / game stutters", "frames", "stutter_cpu"],
};
const metricBase = (key) => key.replace(/_(avg|max|min)$/, "");
function metricGroup(key) {
  if (key === "spikes_per_hour" || key === "lost_per_hour") return "network";
  if (/^(gpu_|pm_gpu_|fps(?:_|$)|dropped_pct)/.test(key) || key === "stutter_gpu") return "gpu";
  if (/^(cpu_|pm_cpu_|ram_load(?:_|$)|fan_[1-8]_rpm(?:_|$)|pm_pc_latency)/.test(key) || key === "stutter_cpu") return "cpu";
  return "";
}
function metricSpec(key) {
  if (EXTRA_METRICS[key]) {
    const [label, unit, source, digits = 0] = EXTRA_METRICS[key];
    return { key, label, unit, source, digits };
  }
  const base = metricBase(key), known = SENSOR_METRICS[base];
  const name = known?.[0] || base.replace(/^pm_/, "").replace(/_/g, " ").replace(/\b(gpu|cpu|ram|vid)\b/g, (s) => s.toUpperCase()).replace(/ ms$/, "");
  const unit = known?.[1] || (base.endsWith("_ms") ? "ms" : base.endsWith("_rpm") ? "rpm" : "");
  // "Average system memory load", but "Average GPU clock".
  const inner = /^[A-Z][a-z]/.test(name) ? name[0].toLowerCase() + name.slice(1) : name;
  const label = key.endsWith("_max") ? `Peak ${inner}` : key.endsWith("_min") ? `Minimum ${inner}` : key.endsWith("_avg") ? `Average ${inner}` : name;
  return { key, label, unit, source: base, digits: known?.[2] ?? (unit === "ms" ? 2 : 0) };
}
function hardwareMetrics(group, rows, series, wanted) {
  const keys = new Set(rows.flatMap((r) => Object.keys(r).filter((k) => isNum(r[k]) && metricGroup(k) === group)));
  for (const key of Object.keys(series || {})) {
    if (metricGroup(key) === group && series[key].some?.(isNum)) keys.add(key.startsWith("stutter_") ? key : key === "fps" ? "fps_avg" : `${key}_avg`);
  }
  // Inventory describes the device; it is not a sampled measurement.
  ["cpu_cores", "cpu_threads"].forEach((k) => keys.delete(k));
  // The app lists every fan header the board reports, connected or not; a fan that never turned is not shown.
  for (const key of [...keys]) {
    const fan = key.match(/^fan_[1-8]_rpm/)?.[0];
    if (fan && key !== wanted && !rows.some((r) => Object.keys(r).some((k) => k.startsWith(fan) && isNum(r[k]) && r[k] > 0))
      && !(series?.[fan] || []).some?.((v) => isNum(v) && v > 0)) keys.delete(key);
  }
  if (wanted && metricGroup(wanted) === group) keys.add(wanted);
  return [...keys].sort().map(metricSpec);
}
function hardwareValue(rows, series, metric) {
  // Summary-only metrics, such as 1% low, come from the chosen recording itself. Live readings have none.
  if (metric.source === null && rows.length === 1) series = null;
  const values = series ? (series[metric.source] || []).filter(isNum) : rows.map((r) => r[metric.key]).filter(isNum);
  if (!values.length) return null;
  if (["stutter_gpu", "stutter_cpu"].includes(metric.key)) return values.reduce((a, b) => a + b, 0);
  if (metric.key.endsWith("_max")) return Math.max(...values);
  if (metric.key.endsWith("_min")) return Math.min(...values);
  if (series) return values.reduce((a, b) => a + b, 0) / values.length;
  const measured = rows.filter((r) => isNum(r[metric.key]) && isNum(r.minutes) && r.minutes > 0);
  const total = measured.reduce((n, r) => n + r.minutes, 0);
  return total ? measured.reduce((n, r) => n + r[metric.key] * r.minutes, 0) / total : values.reduce((a, b) => a + b, 0) / values.length;
}
function hardwareHistory(rows, metric) {
  const pcs = [...new Set(rows.map((r) => r.pc))];
  return pcs.map((pc) => {
    const recordings = rows.filter((r) => r.pc === pc).sort((a, b) => a.start - b.start);
    return { pc, recordings, data: recordings.map((r) => [r.start * 1000, isNum(r[metric.key]) ? r[metric.key] : null]) };
  });
}
const hardwareHref = (group, key, source = "") => group === "network" ? href("metrics", group, key, source) : href(group, key, source);
/** The cards at the top of each page, in order. Others are listed below the graph. */
const HARDWARE_HEADLINES = {
  gpu: ["fps_avg", "fps_1pct_low", "gpu_temp_avg", "gpu_hotspot_max", "gpu_power_avg", "gpu_clock_avg", "gpu_load_avg", "gpu_vram_mb_avg"],
  cpu: ["cpu_temp_avg", "cpu_temp_max", "cpu_power_avg", "cpu_load_avg", "cpu_clock_avg", "cpu_clock_eff_avg", "pm_pc_latency_ms_avg", "ram_load_avg"],
  network: ["spikes_per_hour", "lost_per_hour"],
};
/** Colour, icon and the group a metric is listed under, as on the Overview cards. */
function metricLook(key) {
  const looks = [
    [/^fps_(1pct|01pct)_low/, "consistency", "low", "Frames"], [/^(fps|dropped)/, "fps", "pulse", "Frames"],
    [/stutter/, "spike", "spike", "Stutters"], [/^(spikes|lost)_per_hour/, "spike", "spike", "Connection"],
    [/temp|hotspot/, "thermal", "thermometer", "Temperatures"], [/power/, "power", "power", "Power and voltage"],
    [/voltage|vid/, "power", "power", "Power and voltage"], [/fan/, "default", "fan", "Fans"],
    [/vram|mem_clock|ram_load|_mb_/, "default", "memory", "Memory"], [/clock/, "clock", "pulse", "Clocks"],
    [/latency|_ms_/, "latency", "clock", "Frame timing and latency"], [/load/, "default", "gauge", "Load"],
  ];
  const [, tone, glyph, family] = looks.find(([re]) => re.test(key)) || [null, "default", "", "Other"];
  return { tone, glyph, family };
}
const HARDWARE_FAMILIES = ["Frames", "Temperatures", "Power and voltage", "Clocks", "Load", "Memory", "Fans", "Frame timing and latency", "Stutters", "Connection", "Other"];
/** A second-by-second series as at most 60 averages, for a card's sparkline. */
function sparkPoints(values) {
  if (values.length <= 60) return values;
  const size = values.length / 60;
  return Array.from({ length: 60 }, (_, i) => {
    const part = values.slice(Math.floor(i * size), Math.floor((i + 1) * size)).filter(isNum);
    return part.length ? part.reduce((a, b) => a + b, 0) / part.length : null;
  });
}
/** Analyses GPU or CPU temperatures alongside fan speeds across recordings and suggests fan curve improvements. */
function fanCurveAnalysis(group, rows) {
  if ((group !== "gpu" && group !== "cpu") || !rows.length) return "";
  const wAvg = (k) => {
    const timed = rows.filter((r) => isNum(r[k]) && (r.minutes || 0) > 0);
    if (timed.length) return timed.reduce((s, r) => s + r[k] * r.minutes, 0) / timed.reduce((s, r) => s + r.minutes, 0);
    const plain = rows.filter((r) => isNum(r[k]));
    return plain.length ? plain.reduce((s, r) => s + r[k], 0) / plain.length : null;
  };
  const peak = (k) => {
    const vals = rows.map((r) => r[k]).filter(isNum);
    return vals.length ? Math.max(...vals) : null;
  };
  const notes = [];
  if (group === "gpu") {
    const hotAvg = wAvg("gpu_hotspot_avg"), hotMax = peak("gpu_hotspot_max"), coreAvg = wAvg("gpu_temp_avg");
    const rpmAvg = wAvg("gpu_fan_rpm_avg"), rpmMax = peak("gpu_fan_rpm_max"), pctMax = peak("gpu_fan_pct_max");
    if (!isNum(rpmAvg) || (!isNum(hotMax) && !isNum(coreAvg))) return "";
    if (isNum(hotMax) && hotMax >= 95 && ((isNum(pctMax) && pctMax < 85) || (!isNum(pctMax) && isNum(rpmMax) && rpmMax < 2200))) {
      const cap = isNum(pctMax) ? `${f0(pctMax)}%` : `${f0(rpmMax)} rpm`;
      notes.push(["warn", `GPU hotspot peaked at ${f0(hotMax)}°C while the fan stayed at or below ${cap}. Raising the top of your fan curve above 80°C should pull peaks down.`]);
    }
    if (isNum(hotAvg) && isNum(coreAvg) && hotAvg - coreAvg >= 22) {
      notes.push(["info", `Hotspot averaged ${f0(hotAvg - coreAvg)}°C above GPU core (${f0(hotAvg)}°C vs ${f0(coreAvg)}°C). In Fan Control, driving the curve from Hotspot (or a Core + Hotspot mix) reacts faster than core temperature alone.`]);
    }
    if (isNum(rpmMax) && rpmMax - rpmAvg >= 900 && (!isNum(hotAvg) || hotAvg < 82)) {
      notes.push(["info", `GPU fan swung by ${f0(rpmMax - rpmAvg)} rpm (avg ${f0(rpmAvg)}, peak ${f0(rpmMax)} rpm) while average hotspot stayed at ${f0(hotAvg)}°C. Adding 3–5°C hysteresis or a gentler mid-range slope in Fan Control can reduce audible ramping.`]);
    }
    if (isNum(hotMax) && hotMax < 78 && rpmAvg >= 1800) {
      notes.push(["good", `GPU hotspot stayed cool (peak ${f0(hotMax)}°C) with the fan averaging ${f0(rpmAvg)} rpm. You likely have room to lower the curve for quieter play.`]);
    }
    if (!notes.length) {
      notes.push(["good", `GPU thermals (peak ${isNum(hotMax) ? `${f0(hotMax)}°C hotspot` : `${f0(coreAvg)}°C core`}) and fan speed (avg ${f0(rpmAvg)} rpm) look well balanced across these recordings.`]);
    }
  } else {
    const cpuAvg = wAvg("cpu_temp_avg"), cpuMax = peak("cpu_temp_max");
    const headers = [1, 2, 3, 4, 5, 6, 7, 8].map((i) => ({
      i, name: rows.find((r) => r[`fan_${i}_name`])?.[`fan_${i}_name`] || `Fan ${i}`,
      avg: wAvg(`fan_${i}_rpm_avg`), max: peak(`fan_${i}_rpm_max`),
    })).filter((h) => isNum(h.avg) && h.avg > 0);
    const fan = headers.find((h) => /\bcpu\b/i.test(h.name)) || headers.sort((a, b) => b.avg - a.avg)[0];
    if (!fan || (!isNum(cpuMax) && !isNum(cpuAvg))) return "";
    const label = shortFan(fan.name);
    if (isNum(cpuMax) && cpuMax >= 88 && isNum(fan.max) && fan.max < 1800) {
      notes.push(["warn", `CPU peaked at ${f0(cpuMax)}°C while ${label} topped out at ${f0(fan.max)} rpm. Raising the upper curve above 75°C can give more thermal headroom.`]);
    }
    if (isNum(fan.max) && fan.max - fan.avg >= 600 && (!isNum(cpuAvg) || cpuAvg < 76)) {
      notes.push(["info", `${label} swung by ${f0(fan.max - fan.avg)} rpm (avg ${f0(fan.avg)}, peak ${f0(fan.max)} rpm) even though average CPU temp was ${f0(cpuAvg)}°C. Adding hysteresis or response delay in Fan Control helps smooth out short CPU boost spikes.`]);
    }
    if (isNum(cpuMax) && cpuMax < 72 && fan.avg >= 1400) {
      notes.push(["good", `CPU stayed cool (peak ${f0(cpuMax)}°C) with ${label} averaging ${f0(fan.avg)} rpm. You likely have room to run a quieter curve.`]);
    }
    if (!notes.length) {
      notes.push(["good", `CPU thermals (peak ${isNum(cpuMax) ? `${f0(cpuMax)}°C` : `${f0(cpuAvg)}°C`}) and ${label} (avg ${f0(fan.avg)} rpm) look well balanced across these recordings.`]);
    }
  }
  return `<section class="panel section insights"><h2>Fan curve insights</h2><ul>${notes.map(([tone, text]) => `<li class="${tone}"><span class="sr">${INSIGHT_LABELS[tone]}: </span>${esc(text)}</li>`).join("")}</ul>
    <p class="muted small">Worked out from recorded temperatures and fan speeds across the selected recordings.</p></section>`;
}
let hardwareFeed = null;
async function viewHardware(group, [wanted, source = ""] = []) {
  // Recordings don't change once saved, and switching metric never fetches anything.
  const d = await cachedApi(`/api/matches?${query({ game: state.game, fields: "*numbers,pc,game,gpu,cpu,icon_url,session_kind" })}`, 30000), rows = d.matches.map((r) => ({ ...r, spikes_per_hour: perHour(r.spikes, r.minutes), lost_per_hour: perHour(r.lost_packets, r.minutes) }));
  const livePc = source.startsWith("live:") ? source.slice(5) : null;
  const detail = source && livePc === null ? await cachedApi(`/api/match/${encodeURIComponent(source)}`, 300000) : null;
  const liveData = livePc !== null && state.live.some((p) => p.name === livePc) ? await liveSeries(livePc) : null;
  let series = detail?.series || liveData?.series || (livePc !== null ? {} : null);
  const selectedRows = detail ? [detail.match] : rows;
  const recent = [...rows].sort((a, b) => a.start - b.start).slice(-40);
  const defaultKey = HARDWARE_HEADLINES[group]?.[0] || "spikes_per_hour";
  const wantedKey = wanted || defaultKey;
  const metrics = hardwareMetrics(group, selectedRows, series, wantedKey);
  let metric = metrics.find((m) => m.key === wantedKey) || metrics.find((m) => m.key.endsWith("_avg")) || metrics[0];
  const byKey = new Map(metrics.map((m) => [m.key, m]));
  const headlines = (HARDWARE_HEADLINES[group] || []).map((k) => byKey.get(k)).filter(Boolean);
  const rest = metrics.filter((m) => !headlines.includes(m));
  const title = group === "gpu" ? "GPU" : group === "cpu" ? "CPU" : "Connection metrics";
  const choices = [["", "Across recordings"], ...(group === "network" ? [] : livePcs().map((p) => [`live:${p.name}`, `Live · ${p.name}`])), ...(group === "network" ? [] : rows.map((r) => [r.id, `${r.pc} · ${r.game} · ${when(r.start)}`]))];
  if (source && !choices.some(([v]) => v === source)) choices.push([source, livePc !== null ? `Live · ${livePc}` : `${detail.match.pc} · ${detail.match.game} · ${when(detail.match.start)}`]);
  const devices = [...new Set(selectedRows.map((r) => r[group]).filter(Boolean))];
  const note = series ? "Second-by-second readings. Missing readings stay as gaps." : "Each point is a recording, oldest on the left, as on the card. Select one to see it second by second.";
  const emptyText = () => series && metric?.source === null ? "This metric was recorded as a summary. Choose Across recordings to see its graph." : "No readings were recorded for this metric. Choose another metric or recording.";

  /** Overview's card, for one metric: its value here, a note and its history. */
  const card = (m, { spark = true } = {}) => {
    const { tone, glyph } = metricLook(m.key), value = fixed(m.digits)(hardwareValue(selectedRows, series, m));
    const twin = m.key.endsWith("_avg") ? byKey.get(m.key.replace(/_avg$/, "_max")) : m.key.endsWith("_max") ? byKey.get(m.key.replace(/_max$/, "_avg")) : null;
    const twinValue = twin && hardwareValue(selectedRows, series, twin);
    const sub = isNum(twinValue) ? `${twin.key.endsWith("_max") ? "Peak" : "Average"} ${esc(fixed(twin.digits)(twinValue))}${twin.unit ? `&nbsp;${esc(twin.unit)}` : ""}` : "";
    const points = !spark ? [] : series ? sparkPoints(series[m.source] || []) : recent.map((r) => r[m.key]);
    const line = spark ? sparkline(m.label, points) : "";
    const selected = m.key === metric?.key;
    return `<div class="metric-${tone} linked${selected ? " selected" : ""}" data-metric="${esc(m.key)}"><dt><a class="metric-link" href="${hardwareHref(group, m.key, source)}" data-metric="${esc(m.key)}"${selected ? ' aria-current="true"' : ""}>${esc(m.label)}</a>${icon(glyph)}</dt>
      <dd class="metric-value">${value}${m.unit && value !== "–" ? `<small>${esc(m.unit)}</small>` : ""}</dd>${sub ? `<dd class="sub">${sub}</dd>` : ""}${line ? `<dd class="metric-history">${line}</dd>` : ""}</div>`;
  };
  const headlineCards = () => headlines.map((m) => card(m)).join("");
  const restCards = () => HARDWARE_FAMILIES.map((family) => {
    const list = rest.filter((m) => metricLook(m.key).family === family);
    return list.length ? `<section class="hardware-family"><h3>${esc(family)}</h3><dl class="stats compact">${list.map((m) => card(m, { spark: false })).join("")}</dl></section>` : "";
  }).join("");

  let plot;
  // The graph is the card's sparkline made large: its colour, a soft fill, recordings side by side, and the card's value as a dashed line.
  const ordered = [...rows].sort((a, b) => a.start - b.start);
  const draw = () => {
    const empty = document.getElementById("hardware-empty"), el = document.getElementById("hardware-chart");
    if (!metric) { el.hidden = true; return; }
    const values = series ? (series.t || []).map((t, i) => [t * 1000, isNum(series[metric.source]?.[i]) ? series[metric.source][i] : null]) : ordered.map((r) => isNum(r[metric.key]) ? r[metric.key] : null);
    const has = values.some((v) => isNum(Array.isArray(v) ? v[1] : v));
    empty.textContent = emptyText();
    empty.hidden = has;
    el.hidden = !has;
    if (plot) { dropChart(plot); plot = null; }
    if (!has) return;
    const color = toneColor(metricLook(metric.key).tone), format = (v) => `${fixed(metric.digits)(v)}${metric.unit ? ` ${metric.unit}` : ""}`;
    const shown = hardwareValue(selectedRows, series, metric), total = metric.key.startsWith("stutter_");
    const mark = isNum(shown) && !total ? { silent: true, symbol: "none", lineStyle: { color, type: "dashed", width: 1, opacity: .7 },
      label: { position: "insideEndTop", color: INK.muted, fontSize: 12, formatter: `${metric.key.endsWith("_max") ? "Peak" : metric.key.endsWith("_min") ? "Lowest" : "Average"} ${format(shown)}` },
      data: [{ yAxis: shown }] } : undefined;
    const days = ordered.map((r) => day(r.start));
    // The game's icon marks where play switches to another game, so it is clear which game each stretch of the line came from.
    const icons = !series && state.gameMarks === "icons", changes = icons ? gameChanges(ordered, values) : [];
    const narrow = (el.clientWidth || 800) < 520;
    const size = narrow ? Math.round(Math.max(12, Math.min(18, (el.clientWidth || 320) / Math.max(1, changes.length)))) : markerSize(changes.length, el.clientWidth), marked = new Set(changes);
    const data = icons ? values.map((v, i) => marked.has(i) ? { value: v, ...gameMarker(ordered[i], size) } : { value: v, symbol: "none" }) : values;
    const toggle = document.getElementById("hardware-marks");
    if (toggle) toggle.hidden = !!series;
    plot = chart("hardware-chart", [{ name: metric.label, type: "line", data, showAllSymbol: icons ? true : "auto", smooth: 0.4, smoothMonotone: "x", connectNulls: false, showSymbol: icons, symbol: "circle", symbolSize: narrow ? 5 : 7,
      sampling: series ? "average" : undefined, lineStyle: { width: narrow ? 1.75 : 2.2, cap: "round", join: "round", color }, itemStyle: { color, borderColor: INK.panel, borderWidth: 2 },
      areaStyle: { color: { type: "linear", x: 0, y: 0, x2: 0, y2: 1, colorStops: [{ offset: 0, color: fade(color, .28) }, { offset: 1, color: fade(color, 0) }] } },
      markLine: mark }], {
      digits: metric.digits, grid: { left: narrow ? 2 : 4, right: narrow ? 8 : 12, top: 24, bottom: 4, containLabel: true }, // room for the dashed line's label
      // Recordings sit side by side, as in the cards, so days without play don't stretch the line. Each day is named once.
      x: series ? {} : { type: "category", data: days, boundaryGap: false, axisLabel: { color: INK.muted, fontSize: narrow ? 11 : 12, hideOverlap: true, margin: narrow ? 6 : 10, interval: 0, formatter: (v, i) => (i && days[i - 1] === v ? "" : v) } },
      tooltip: { formatter: (points) => {
        const p = (Array.isArray(points) ? points : [points])[0];
        if (!p) return "";
        if (series) return `<div>${esc(when(p.value[0] / 1000))}</div><b>${esc(format(p.value[1]))}</b>`;
        const r = ordered[p.dataIndex];
        return `<div>${esc(when(r.start))}${multiPc() ? ` · ${esc(r.pc)}` : ""}</div><div class="muted">${esc(r.game)}</div><b>${esc(format(p.value))}</b>`;
      } } });
    plot.redraw = draw;
    plot.on("click", (e) => {
      const recording = series ? null : ordered[e.dataIndex];
      if (recording) location.hash = group === "network" || metric.source === null ? matchLink(recording) : hardwareHref(group, metric.key, recording.id);
    });
    const reset = document.getElementById("hardware-reset");
    reset.hidden = true;
    linkZoom([plot], reset);
  };
  /** Shows another metric without loading the page again. */
  const choose = (key) => {
    const next = byKey.get(key);
    if (!next || next === metric) return;
    metric = next;
    history.replaceState(null, "", hardwareHref(group, key, source));
    document.querySelectorAll("#app [data-metric]").forEach((el) => {
      const on = el.dataset.metric === key;
      if (el.tagName === "DIV") el.classList.toggle("selected", on); else if (on) el.setAttribute("aria-current", "true"); else el.removeAttribute("aria-current");
    });
    document.getElementById("hardware-title").textContent = `${metric.label}${metric.unit ? ` (${metric.unit})` : ""}`;
    document.getElementById("hardware-metric").value = key;
    draw();
  };
  return { title, page: group === "network" ? "servers" : group,
    html: `${pageHead(`${group === "network" ? "" : `<span class="page-icon">${icon(group)}</span>`}${title}`, devices.map(esc).join(" · ") || "All recorded metrics for the selected PC and games", source ? "" : filters(d.games))}
      ${headlines.length ? `<dl class="stats of${headlines.length} hardware-headlines" id="hardware-headlines">${headlineCards()}</dl>` : ""}
      <section class="panel hardware-panel"><div class="section-head"><h2 id="hardware-title">${esc(metric?.label || "Metrics")}${metric?.unit ? ` (${esc(metric.unit)})` : ""}</h2><div class="controls"><div class="seg" id="hardware-marks" role="group" aria-label="Points on the graph"${series ? " hidden" : ""}>${[["icons", "Game icons"], ["line", "Line only"]].map(([v, l]) => `<button type="button" data-v="${v}" aria-pressed="${state.gameMarks === v}">${l}</button>`).join("")}</div><button type="button" class="btn" id="hardware-reset" hidden>Reset zoom</button></div></div>
      <div class="hardware-controls"><label>Readings<select id="hardware-source">${options(choices, source)}</select></label>${metric ? `<label>Metric<select id="hardware-metric">${options(metrics.map((m) => [m.key, `${m.label}${m.unit ? ` (${m.unit})` : ""}`]), metric.key)}</select></label>` : ""}${livePc !== null ? `<label>Time shown<select id="hardware-span">${options(LIVE_SPANS, state.liveSpan)}</select></label>` : ""}</div>
      <p class="muted small" id="hardware-status">${livePc !== null ? (liveData ? `Live from ${esc(livePc)} · ` : `${esc(livePc)} isn’t recording. Waiting for data. `) : ""}${note}</p>
      <div class="chart" id="hardware-chart" role="img" aria-label="${esc(metric?.label || title)} over time"></div><p class="empty" id="hardware-empty" hidden></p></section>
      ${!series ? fanCurveAnalysis(group, selectedRows) : ""}
      ${rest.length ? `<h2 class="hardware-heading">${headlines.length ? "More" : "All"} ${group === "network" ? "connection" : title} metrics</h2><p class="muted small">${series ? "Averages and peaks within the chart’s time window." : "Averages are weighted by recorded play time; peaks are the highest recorded value; stutter counts are totals."} Choose one to see its graph.</p>
      <div id="hardware-readings">${restCards()}</div>` : ""}${group === "network" ? '<p><a href="#/servers">Servers &amp; regions →</a></p>' : ""}`,
    mount() {
      bindFilters(); draw();
      document.getElementById("app").onclick = (e) => {
        const link = e.target.closest?.("a.metric-link[data-metric]");
        if (!link || e.ctrlKey || e.metaKey || e.shiftKey) return;
        e.preventDefault();
        choose(link.dataset.metric);
      };
      document.querySelectorAll("#hardware-marks button").forEach((b) => b.onclick = () => {
        state.gameMarks = b.dataset.v; store("gameMarks", state.gameMarks);
        document.querySelectorAll("#hardware-marks button").forEach((x) => x.setAttribute("aria-pressed", String(x === b)));
        draw();
      });
      document.getElementById("hardware-source").onchange = (e) => { location.hash = hardwareHref(group, metric?.key || wantedKey, e.target.value); };
      const span = document.getElementById("hardware-span");
      if (span) span.onchange = (e) => { state.liveSpan = e.target.value; store("liveSpan", state.liveSpan); refresh(); };
      const selector = document.getElementById("hardware-metric");
      if (selector) selector.onchange = (e) => choose(e.target.value);
      if (livePc !== null) {
        const el = document.getElementById("hardware-chart");
        let identity = liveData;
        hardwareFeed = async () => {
          if (!el.isConnected) return;
          const active = state.live.some((p) => p.name === livePc);
          document.getElementById("hardware-status").textContent = active ? `Live from ${livePc} · ${note}` : `${livePc} isn’t recording. Waiting for data.`;
          if (!active) return;
          const latest = await liveSeries(livePc, series.t?.at(-1) || 0);
          if (!el.isConnected) return;
          if (latest.series.t?.length) {
            series = identity && ["server", "session_kind", "game", "session_start_unix"].every((k) => identity[k] === latest[k]) ? appendSeries(series, latest.series, latest.series.t.at(-1) - state.liveSpan * 60) : latest.series;
            identity = latest;
            if (hardwareMetrics(group, selectedRows, series, wantedKey).map((m) => m.key).join() !== metrics.map((m) => m.key).join()) return refresh();
            const top = document.getElementById("hardware-headlines"), more = document.getElementById("hardware-readings");
            if (top) top.innerHTML = headlineCards();
            if (more) more.innerHTML = restCards();
            draw();
          }
        };
      }
    } };
}
