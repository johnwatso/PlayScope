"use strict";
// Fetching data, and the summary cards several pages share.

// ---------- views ----------
async function api(path) {
  const r = await fetch(path);
  const j = await r.json().catch(() => ({ error: `HTTP ${r.status}` }));
  if (!r.ok || j.error) throw new Error(j.error || `HTTP ${r.status}`);
  return j;
}
/** The same answer for `ttl` ms, so going back and forth between pages and recordings doesn't download it again. Never change what it returns. */
const apiCache = new Map();
function cachedApi(path, ttl) {
  const hit = apiCache.get(path);
  if (hit && Date.now() - hit.at < ttl) return hit.value;
  const value = api(path);
  apiCache.set(path, { at: Date.now(), value });
  value.catch(() => apiCache.delete(path));
  if (apiCache.size > 30) apiCache.delete(apiCache.keys().next().value);
  return value;
}
const latencyStat = (s, against) => ["PC latency", `${f1(s.pc_latency_ms)}${against ? delta(s.pc_latency_ms, against.pc_latency_ms, false) : ""}`, "ms",
  isNum(s.until_displayed_ms) ? `Frame on screen in ${f1(s.until_displayed_ms)}&nbsp;ms` : ""];
const gpuBusy = (pct) => (isNum(pct) ? `GPU busy ${f0(pct)}%` : "");
const summaryStats = (s, against, recordings = [], linked = false) => stats([
  ["Average FPS", `${f0(s.fps_avg)}${against ? delta(s.fps_avg, against.fps_avg) : ""}`, "", gpuBusy(s.gpu_busy_pct)],
  ["1% low", `${f0(s.fps_1pct_low)}${against ? delta(s.fps_1pct_low, against.fps_1pct_low) : ""}`, "fps", `0.1% low ${f0(s.fps_01pct_low)}`],
  latencyStat(s, against),
  ["GPU hotspot peak", f0(s.gpu_hotspot_max), "°C", linked ? `<a href="${href("cpu", "cpu_temp_max")}">CPU peak ${unit(f0(s.cpu_temp_max), "°C")}</a>` : `CPU peak ${unit(f0(s.cpu_temp_max), "°C")}`],
  ["GPU power", f0(s.gpu_power_avg), "W", linked ? `<a href="${href("cpu", "cpu_power_avg")}">CPU ${unit(f0(s.cpu_power_avg), " W")}</a>` : `CPU ${unit(f0(s.cpu_power_avg), " W")}`],
  ["GPU clock", f0(s.gpu_clock_avg), "MHz", isNum(s.gpu_voltage_avg) ? `Average ${f2(s.gpu_voltage_avg)} V` : ""],
  ...(s.match_count === 0 ? [] : [["Lag spikes", every(s.spikes_per_hour), "", s.worst_gap_ms ? `Longest ${f0(s.worst_gap_ms)} ms` : ""],
  ["Lost packets", f0(s.lost_per_hour), "per hour", `${f0(s.lost_packets)} in all`]]),
], recordings, linked ? METRIC_DESTINATIONS : {});
