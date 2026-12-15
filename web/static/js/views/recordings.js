"use strict";
// Matches and Play sessions lists, and the page for one recording.

/** What the Matches and Play sessions tables show, so the list downloads only those. */
const LIST_FIELDS = "start,end,pc,game,session_kind,region,arena,mode,minutes,fps_avg,fps_1pct_low,pm_pc_latency_ms_avg,gpu_hotspot_max,connection,spikes,lost_packets,ping_samples,ping_sum_ms,ping_estimated,profile,gpu_driver,icon_url,tags,note,hidden";
let activeTag = "";
let showHiddenRecordings = false;
/** Consolidated Sessions list: All, Matches, or Play sessions. */
async function viewRecordings(kind = "") {
  const params = { game: state.game, kind: "", fields: LIST_FIELDS, ...(activeTag ? { tag: activeTag } : {}), ...(showHiddenRecordings ? { hidden: "1" } : {}) };
  const d = await api(`/api/matches?${query(params)}`);
  const all = d.matches, matchRows = all.filter((m) => !isPlay(m)), playRows = all.filter((m) => isPlay(m));
  const rows = kind === "match" ? matchRows : kind === "play" ? playRows : all;
  const play = kind === "play", isMatch = kind === "match";
  const count = play ? plural(rows.length, "play session") : isMatch ? plural(rows.length, "match", "matches") : plural(rows.length, "session");
  const empty = play
    ? "No play sessions in this range. The Windows app records Steam games that Steam lists as single-player, and time in other games outside online matches. Choose other games in its settings."
    : isMatch ? "No online matches in this range." : "No sessions in this range.";
  const minutes = rows.reduce((sum, m) => sum + (m.minutes || 0), 0);
  const exportQuery = query({ game: state.game, kind, ...(activeTag ? { tag: activeTag } : {}), ...(showHiddenRecordings ? { hidden: "1" } : {}) });
  const tabs = `<div class="seg" role="navigation" aria-label="Session type">
    <a href="#/sessions"${!kind ? ' aria-current="page"' : ""}>All<span class="seg-count">${f0(all.length)}</span></a>
    <a href="#/sessions/matches"${isMatch ? ' aria-current="page"' : ""}>Matches<span class="seg-count">${f0(matchRows.length)}</span></a>
    <a href="#/sessions/play"${play ? ' aria-current="page"' : ""}>Play sessions<span class="seg-count">${f0(playRows.length)}</span></a>
  </div>`;
  const tagSelect = d.tags?.length ? `<select id="f-tag" aria-label="Tag"><option value="">All tags</option>${d.tags.map((t) => `<option value="${esc(t)}"${activeTag === t ? " selected" : ""}>${esc(t)}</option>`).join("")}</select>` : "";
  const extraControls = `<div class="controls mt-2">${tabs}${tagSelect}<label class="check small"><input type="checkbox" id="f-hidden"${showHiddenRecordings ? " checked" : ""}> Show hidden</label><a class="btn" href="/api/export?format=csv&${exportQuery}" download>Export CSV</a><a class="btn" href="/api/export?format=json&${exportQuery}" download>Export JSON</a></div>`;
  return {
    title: "Sessions", page: "sessions",
    html: `${pageHead("Sessions", rows.length ? `${count} · ${dur(minutes)} played` : "", `${filters(d.games, false, false)}${extraControls}`)}${rows.length ? `<div id="matches"></div>` : nothing(empty)}`,
    mount() {
      bindFilters();
      const tagEl = document.getElementById("f-tag");
      if (tagEl) tagEl.onchange = () => { activeTag = tagEl.value; refresh(); };
      const hidEl = document.getElementById("f-hidden");
      if (hidEl) hidEl.onchange = () => { showHiddenRecordings = hidEl.checked; refresh(); };
      if (rows.length) dataTable(document.getElementById("matches"), { rows, key: "start", link: matchLink, cols: matchColumns(kind), limit: innerWidth <= 1100 ? 15 : 100 });
    },
  };
}

/** How much of each frame the CPU and GPU were busy for, 0 to 1, or null without the data. */
function busyShares(m) {
  const frame = 1000 / m.fps_avg, share = (v) => (isNum(v) && isFinite(frame) && frame > 0 ? Math.min(1, v / frame) : null);
  const gpu = share(m.pm_gpu_busy_ms_avg), cpu = share(m.pm_cpu_busy_ms_avg);
  return gpu == null || cpu == null ? null : { gpu, cpu };
}
/** Which part of the PC held the frame rate back, from how much of each frame it was busy for. */
function bottleneck(m) {
  const b = busyShares(m);
  if (!b) return null;
  const { gpu, cpu } = b;
  const who = gpu >= 0.85 && cpu >= 0.85 ? "CPU and GPU about equally" : gpu >= 0.85 ? "GPU" : cpu >= 0.85 ? "CPU" : "Neither (a frame cap, or a mix)";
  return `${who}. Busy for ${f0(cpu * 100)}% (CPU) and ${f0(gpu * 100)}% (GPU) of each frame`;
}
/** A few plain sentences about the match, from figures already on the page. Each is [tone, text]; nothing is guessed when data is missing. */
function insights(m) {
  const out = [], pct = (v) => `${f0(v * 100)}%`;
  const b = busyShares(m);
  if (b) {
    const { gpu, cpu } = b, busy = `CPU ${pct(cpu)}, GPU ${pct(gpu)} of each frame`;
    if (gpu >= 0.85 && cpu >= 0.85) out.push(["info", `The CPU and GPU were evenly matched: both were busy for almost all of each frame (${busy}).`]);
    else if (gpu >= 0.85) out.push(["info", `The GPU set the frame rate${cpu >= 0.7 ? ", with the CPU not far behind" : ""} (${busy}).`]);
    else if (cpu >= 0.85) out.push(["info", `The CPU or the game set the frame rate${gpu >= 0.7 ? ", with the GPU not far behind" : ""} (${busy}).`]);
    else out.push(["info", `Neither the CPU nor the GPU was busy for most of each frame (${busy}), so something else limited FPS, such as a frame rate cap, V-Sync or the game itself.`]);
  }
  if (isNum(m.gpu_hotspot_max) && m.gpu_hotspot_max >= 100) out.push(["warn", `The GPU hotspot peaked at ${f0(m.gpu_hotspot_max)}°C. Many graphics cards slow down to protect themselves at around 105–110°C.`]);
  if (isNum(m.cpu_temp_max) && m.cpu_temp_max >= 90) out.push(["warn", `The CPU peaked at ${f0(m.cpu_temp_max)}°C, close to where many CPUs slow down to protect themselves.`]);
  if (!isPlay(m) && m.connection === "rough") {
    const rate = perHour(m.spikes, m.minutes);
    out.push(["warn", `The connection was unstable${isNum(rate) && rate > 0 ? `, with ${f0(rate)} lag spikes an hour` : ""}${isNum(m.loss_pct) && m.loss_pct >= 2 ? ` and ${f2(m.loss_pct)}% packet loss` : ""}.`]);
  }
  if (isNum(m.fps_avg) && m.fps_avg > 0 && isNum(m.fps_1pct_low)) {
    const ratio = m.fps_1pct_low / m.fps_avg;
    if (ratio < 0.5) out.push(["warn", `Frame times were uneven: the 1% low (${f0(m.fps_1pct_low)} fps) was less than half the average (${f0(m.fps_avg)} fps).`]);
    else if (ratio >= 0.7) out.push(["good", `Frame times were steady: the 1% low (${f0(m.fps_1pct_low)} fps) was ${f0(ratio * 100)}% of the average.`]);
  }
  const st = m.stutters;
  if (st?.method === "per-frame" && st.observed_seconds >= 180) {
    if (st.count === 0) out.push(["good", `No frame stutters in ${f0(st.observed_seconds / 60)} minutes of checked frames.`]);
    else if (st.per_hour >= 30) {
      const cause = st.gpu > st.count / 2 ? ", mostly when the GPU was busy" : st.cpu > st.count / 2 ? ", mostly when the CPU or game was busy" : "";
      out.push(["warn", `Frame stutters were frequent: ${f0(st.per_hour)} an hour${cause}.`]);
    }
  }
  const d = m.display;
  if (d && !d.mixed && isNum(d.refresh_hz) && isNum(m.fps_avg) && m.fps_avg > d.refresh_hz * 1.1)
    out.push(["info", `Average FPS (${f0(m.fps_avg)}) was above the ${f0(d.refresh_hz)} Hz refresh rate. Extra frames can still lower latency, but the screen refreshes ${f0(d.refresh_hz)} times a second.`]);
  const r = d?.range;
  if (r && isNum(r.coverage_pct) && r.coverage_pct >= 50) {
    if (r.below_pct >= 25) out.push(["warn", `FPS was below the monitor’s FreeSync range for ${f0(r.below_pct)}% of checked frame time.`]);
    else if (r.in_range_pct >= 90) out.push(["good", `FPS stayed inside the monitor’s FreeSync range for ${f0(r.in_range_pct)}% of checked frame time.`]);
  }
  // The balance line first, then problems, then the rest; five at most.
  const order = { warn: 0, info: 1, good: 2 };
  return b ? [out[0], ...out.slice(1).sort((x, y) => order[x[0]] - order[y[0]])].slice(0, 5) : out.sort((x, y) => order[x[0]] - order[y[0]]).slice(0, 5);
}
const INSIGHT_LABELS = { warn: "Worth a look", info: "Note", good: "Good" };
const insightsPanel = (m) => {
  const list = insights(m);
  return list.length ? `<section class="panel section insights"><h2>Insights</h2><ul>${list.map(([tone, text]) => `<li class="${tone}"><span class="sr">${INSIGHT_LABELS[tone]}: </span>${esc(text)}</li>`).join("")}</ul>
    <p class="muted small">Worked out from this match’s own figures. <a href="#/help">What the numbers mean</a></p></section>` : "";
};
const pair = (a, b, f, u) => (isNum(a) || isNum(b) ? `${f(a)} / ${f(b)}${u}` : null);
// The app names fans "chip / fan", such as "Nuvoton NCT6701D / Chipset / Disk". Only the fan's own name is shown, unless two share it.
const shortFan = (name) => (name || "").replace(/^.*? \/ /, "");
const fanName = (m, i) => {
  const full = m[`fan_${i}_name`], short = shortFan(full);
  return !full ? `Fan ${i}` : fans(m).some((j) => j !== i && shortFan(m[`fan_${j}_name`]) === short) ? full : short;
};
// The app lists every fan header the board reports, connected or not, so a fan that never turned in the recording is left out.
// The graphics card's fan has its own row and chart, so it is left out here when those have data.
const spun = (v) => isNum(v) && v > 0;
const fans = (m) => Array.from({ length: 8 }, (_, i) => i + 1).filter((i) => (spun(m[`fan_${i}_rpm_max`]) || spun(m[`fan_${i}_rpm_avg`]))
  && !(isNum(m.gpu_fan_rpm_avg) && m.gpu && m[`fan_${i}_name`] === `${m.gpu} / GPU Fan`));
function stutterPanel(m) {
  const s = m.stutters;
  if (!s) return `<section class="panel section"><h2>Frame stutters</h2><p class="muted">Not recorded. There wasn’t enough usable frame capture to count stutters in this match.</p></section>`;
  const coverage = s.observed_seconds < 1 ? "Less than 1 second checked" : `${Number.isInteger(s.observed_seconds) ? f0(s.observed_seconds) : f1(s.observed_seconds)} seconds checked`;
  const shortCapture = s.observed_seconds < 180 ? " Short capture; the per-hour rate may be unrepresentative." : "";
  if (s.method === "estimate") return `<section class="panel section"><h2>Slow seconds (estimate)</h2>
    <p><b>${plural(s.count, "slow second")}</b> · ${f1(s.per_hour)} per hour · ${coverage}.</p>
    <p class="muted small">Estimated from each second’s longest frame. This cannot count individual stutters or identify their cause, and is kept separate from measured frame stutters.${shortCapture}</p></section>`;
  return `<section class="panel section"><h2>Frame stutters</h2>
    <p class="muted small" style="margin:4px 0 12px">${coverage} · ${f0(s.observed_frames)} frames checked. Each unusually slow frame counts once. These are separate from network lag spikes.${shortCapture}</p>
    ${stats([["Stutters", f0(s.count), "", `${f1(s.per_hour)} per hour of checked time`],
      ["Likely GPU", f0(s.gpu)], ["Likely CPU / game", f0(s.cpu)], ["Cause unclear", f0(s.unclear)]])}
    <p class="muted small" style="margin-top:10px">Likely causes need a busy-time jump in the same frame; they aren’t proof of the cause. <a href="#/help">How stutters are counted</a></p></section>`;
}
const stutterCompareCols = () => [["stutter", "Stutters / h"], ["slow_seconds", "Slow seconds / h (est.)"]].map(([prefix, label]) => ({
  k: `${prefix}_per_hour`, label, opt: true,
  html: (r) => isNum(r[`${prefix}_per_hour`]) ? `${f1(r[`${prefix}_per_hour`])}<span class="sub">${r[`${prefix}_observed_seconds`] < 1 ? "&lt;1" : f0(r[`${prefix}_observed_seconds`])}s checked · ${plural(r[`${prefix}_matches`], "match", "matches")}</span>` : "–",
}));
function matchFacts(m) {
  return facts([
    ["Held back by", bottleneck(m)],
    ["Frame time", unit(f2(1000 / m.fps_avg), " ms")], ["GPU busy", unit(f2(m.pm_gpu_busy_ms_avg), " ms")], ["CPU busy", unit(f2(m.pm_cpu_busy_ms_avg), " ms")],
    ["Dropped frames", isNum(m.pm_dropped) ? `${f0(m.pm_dropped)} of ${f0(m.pm_frames)}` : null], ["Displayed FPS", f0(m.fps_displayed_avg)], ["Present mode", m.pm_present_mode_mode],
    ["Display latency", unit(f1(m.pm_display_latency_avg), " ms")], ["Until displayed", unit(f1(m.pm_until_displayed_ms_avg), " ms")],
    ["Render to present", unit(f2(m.pm_render_present_latency_ms_avg), " ms")], ["GPU latency", unit(f2(m.pm_gpu_latency_ms_avg), " ms")],
    ["Mouse click to display, average", unit(f1(m.pm_click_to_photon_latency_ms_avg), " ms")], ["Keyboard or mouse to display, average", unit(f1(m.pm_all_input_to_photon_latency_ms_avg), " ms")],
    ["GPU hotspot, average / peak", pair(m.gpu_hotspot_avg, m.gpu_hotspot_max, f0, "°C")], ["CPU, average / peak", pair(m.cpu_temp_avg, m.cpu_temp_max, f0, "°C")],
    ["GPU power, average", unit(f0(m.gpu_power_avg), " W")], ["CPU power, average", unit(f0(m.cpu_power_avg), " W")],
    ["GPU clock, average / max", pair(m.gpu_clock_avg, m.gpu_clock_max, f0, " MHz")], ["GPU memory clock", unit(f0(m.gpu_mem_clock_avg), " MHz")], ["CPU effective clock", unit(f0(m.cpu_clock_eff_avg), " MHz")],
    ["GPU voltage, average / max", pair(m.gpu_voltage_avg, m.gpu_voltage_max, f2, " V")], ["CPU VID, average / max", pair(m.cpu_vid_max_avg, m.cpu_vid_max_max, f2, " V")],
    ["GPU fan, average / max", pair(m.gpu_fan_rpm_avg, m.gpu_fan_rpm_max, f0, " rpm")],
    ["Server", isPlay(m) ? null : m.server], ["Hosting", [m.region_provider, m.region_code].filter(Boolean).join(", ")], ["Times packets were lost", f0(m.loss_events)],
    ["Packet loss", unit(f2(m.loss_pct), "%")], ["Times this PC froze", isNum(m.pc_freezes) ? f0(m.pc_freezes) : null],
    m.ping_samples > 0 ? (m.ping_estimated ? ["Ping, average (estimated)", pingText(m.ping_sum_ms / m.ping_samples, true), why(ESTIMATED_PING, "Why is ping estimated?")]
      : ["Ping, average", pingText(m.ping_sum_ms / m.ping_samples, false)]) : ["Ping, average", null],
  ]);
}
const knownFlag = (v, yes = "On", no = "Off") => v === true ? yes : v === false ? no : "Not recorded";
/** Display settings describe the output, not the game's internal render resolution. */
function displayPanel(m) {
  const d = m.display;
  if (!d) return `<section class="panel section"><h2>Display and sync</h2><p class="muted">Not recorded by this version of the Windows app.</p></section>`;
  const range = d.range;
  return `<section class="panel section"><h2>Display and sync</h2>
    <p class="muted small">${esc(d.scope || "Most frequently sampled output settings")}. The game’s render resolution and graphics quality can differ.</p>
    ${d.mixed ? `<p class="note">The output, mode or HDR state changed during this recording. ${d.limited ? "Only a limited summary is available." : "The settings below describe the most frequently sampled configuration."}</p>` : ""}
    ${d.limited ? `<p class="note">There were too many output changes to keep a complete summary. These settings describe the tracked samples; use a shorter recording for comparisons.</p>` : ""}
    ${facts([
      ["Output resolution", d.width && d.height ? `${d.width} × ${d.height}` : "Not recorded"],
      ["Output refresh rate", isNum(d.refresh_hz) ? `${f2(d.refresh_hz)} Hz` : "Not recorded"],
      ["Windows HDR", knownFlag(d.hdr)],
      ["Windows Advanced Color", knownFlag(d.advanced_color_enabled)],
      ["Game window", d.game_window_width && d.game_window_height ? `${d.game_window_width} × ${d.game_window_height}` : "Not recorded"],
      ["FreeSync supported", knownFlag(d.freesync_supported, "Yes", "No")],
      ["FreeSync enabled at recording start", knownFlag(d.freesync_enabled)],
      ["G-Sync / other VRR", "Not recorded"],
      ["VRR active during gameplay", "Not measured"],
      ["Monitor-advertised FreeSync range", isNum(d.vrr_min_hz) && isNum(d.vrr_max_hz) ? `${f2(d.vrr_min_hz)}–${f2(d.vrr_max_hz)} Hz` : "Not recorded"],
      ["V-Sync request", d.vsync_request || "Not recorded"],
      ["Frame rate limit", d.frame_limit || "Not recorded"],
      ["Display capture", d.status], ["FreeSync capture", d.freesync_status],
    ])}
    ${range ? `<p><b>${f1(range.in_range_pct)}% of checked frame time inside the FreeSync range${d.mixed ? " (across sampled monitors and modes)" : ""}</b> · ${f1(range.observed_seconds)} seconds checked${isNum(range.coverage_pct) ? ` (${f1(range.coverage_pct)}% of captured frame time)` : ""}.</p>
      <p class="muted small">${f1(range.below_pct)}% below · ${f1(range.above_pct)}% above. Each eligible frame is checked against its monitor’s advertised range. Driver range overrides and low frame rate compensation aren’t measured.</p>` : `<p class="muted">Time inside the FreeSync range: not recorded.</p>`}
    <p class="muted small">Support, enabled status and actual VRR activity are different. FPS inside the range does not prove VRR was active; low frame rate compensation can operate below it. A V-Sync request does not establish the driver’s effective setting. <a href="#/help">What these measurements mean</a></p>
    </section>`;
}
function pcFacts(m) {
  return facts([["GPU", m.gpu], ["GPU driver", m.gpu_driver], ["CPU", m.cpu], ["Cores / threads", m.cpu_cores && m.cpu_threads ? `${m.cpu_cores} / ${m.cpu_threads}` : null], ["Memory", m.ram_gb ? `${m.ram_gb} GB usable` : null],
    ["Windows", m.windows], ["Power plan", m.power_plan], ["Tuning tools installed", m.tools_installed], ["Tuning tools running", m.tools_running], ["Sensors", m.sensors_status],
    ["Tuning profile", m.profile === "unlabelled" ? null : m.profile], ["Tuning status", m.tuning_status], ["Tuned GPU", m.tuning_gpu], ["AMD factory settings", m.tuning_factory], ["AMD preset", m.tuning_preset],
    ["Automatic GPU undervolt", m.tuning_auto_uv], ["Automatic GPU overclock", m.tuning_auto_oc], ["Automatic VRAM overclock", m.tuning_auto_vram_oc],
    ["Set voltage or offset (mV)", m.tuning_voltage_mv], ["Default voltage or offset (mV)", m.tuning_default_voltage_mv],
    ["Set max GPU frequency or offset (MHz)", m.tuning_max_frequency_mhz], ["Default max GPU frequency or offset (MHz)", m.tuning_default_max_frequency_mhz],
    ["Set max VRAM frequency (MHz)", m.tuning_vram_max_mhz], ["Default max VRAM frequency (MHz)", m.tuning_default_vram_max_mhz],
    ["VRAM timing", m.tuning_memory_timing], ["Set power limit (%)", m.tuning_power_limit_pct], ["Default power limit (%)", m.tuning_default_power_limit_pct],
    ...fans(m).map((i) => [`${fanName(m, i)}, average / peak`, pair(m[`fan_${i}_rpm_avg`], m[`fan_${i}_rpm_max`], f0, " rpm")]),
    ["PlayScope app version", m.collector_version], ["Sensor read time, average / max", pair(m.sensor_poll_ms_avg, m.sensor_poll_ms_max, f1, " ms")]]);
}

/** Subtle vertical markers on the FPS chart where lag spikes, PC freezes, or frame stutters occurred. */
function fpsEventMarkers(t, s, play) {
  const spikes = [], freezes = [], stutters = [];
  for (let i = 0; i < t.length; i++) {
    if (s.pc_freeze?.[i]) freezes.push(t[i]);
    else if (!play && s.spike?.[i]) spikes.push(t[i]);
    else if ((s.stutter_count?.[i] || 0) > 0) stutters.push(t[i]);
  }
  // Cap evenly so a very rough match doesn't turn the FPS chart into a solid curtain of lines.
  const cap = (arr, limit) => arr.length <= limit ? arr : Array.from({ length: limit }, (_, i) => arr[Math.floor((i * arr.length) / limit)]);
  const data = [
    ...cap(freezes, 12).map((x) => ({ xAxis: x, lineStyle: { color: toneColor("lost"), type: "solid", width: 1.25, opacity: 0.55 } })),
    ...cap(spikes, 16).map((x) => ({ xAxis: x, lineStyle: { color: toneColor("spike"), type: "dashed", width: 1, opacity: 0.45 } })),
    ...cap(stutters, 16).map((x) => ({ xAxis: x, lineStyle: { color: toneColor("consistency"), type: "dotted", width: 1, opacity: 0.45 } })),
  ];
  const kinds = [
    spikes.length ? "dashed lines mark lag spikes" : "",
    freezes.length ? "solid red lines mark PC freezes" : "",
    stutters.length ? "dotted lines mark frame stutters" : "",
  ].filter(Boolean);
  const sub = kinds.length ? `${kinds[0][0].toUpperCase()}${kinds[0].slice(1)}${kinds.length > 1 ? `; ${kinds.slice(1).join("; ")}` : ""}.` : "";
  return { markLine: data.length ? { silent: true, symbol: "none", label: { show: false }, data } : undefined, sub };
}

/** The per-second charts, for a finished match or one in progress. Each is [title, what it shows, series, options]. */
function timePanels(s, { anySpikes, anyLost, fanList = [], fanName = String, play = false }) {
  const t = (s.t || []).map((x) => x * 1000);
  const has = (k) => (s[k] || []).some(isNum);
  const col = (k) => (s[k] || []).map((v, i) => [t[i], isNum(v) ? v : null]);
  const lines = (list) => list.filter(([, k]) => has(k)).map(([name, k, slot, o]) => line(name, col(k), slot, o));
  const display = has("pm_display_latency") ? ["Display latency", "pm_display_latency", 1] : ["Until displayed", "pm_until_displayed_ms", 1];
  // The height of a bar is how long updates stopped for. Seconds without one stay empty.
  const gaps = (kind) => t.map((x, i) => [x, s[kind]?.[i] ? s.max_rx_gap_ms?.[i] ?? null : null]);
  const froze = (s.pc_freeze || []).some(Boolean);
  const fpsMarks = fpsEventMarkers(t, s, play);
  return [
    ["Frame rate (fps)", fpsMarks.sub, has("fps") ? [line("FPS", col("fps"), 0, { tone: "fps", markLine: fpsMarks.markLine })] : [], { wide: true }],
    ["Lag spikes (ms)", `Each bar marks a gap in incoming updates. Taller means longer.${froze ? " Moments when this PC froze are shown separately and aren’t counted." : ""}`,
      anySpikes || froze ? [bar("Gap in updates", gaps("spike"), 3, { barWidth: 3, barGap: "-100%" }), ...(froze ? [bar("This PC froze", gaps("pc_freeze"), 1, { barWidth: 3 })] : [])] : [], { wide: true, fromZero: true }],
    ["Frame time (ms)", "Whichever of CPU or GPU sits closest to frame time is holding the frame rate back.", lines([["Frame time", "pm_between_presents_ms", -1], ["GPU busy", "pm_gpu_busy_ms", 0], ["CPU busy", "pm_cpu_busy_ms", 1]]), { digits: 2 }],
    ["Longest frame each second (ms)", "Tall peaks show long frames; the stutter counts below use the surrounding frame times.", has("max_frametime_ms") ? [line("Longest frame", col("max_frametime_ms"), 0, { tone: "spike", sampling: "max", smooth: 0.2 })] : [], { digits: 1, fromZero: true }],
    ["Frame stutters each second", "Each unusually slow frame counts once; possible causes use busy-time changes in the same frame.",
      has("stutter_count") ? [["Likely GPU", "stutter_gpu", 0], ["Likely CPU / game", "stutter_cpu", 1], ["Cause unclear", "stutter_unclear", 3]]
        .filter(([, k]) => has(k)).map(([name, k, slot]) => bar(name, col(k), slot, { stack: "stutters" })) : [], { fromZero: true }],
    ["Slow seconds (estimate)", "A slow second may contain several stutters. This estimate cannot identify the cause.",
      has("slow_second_estimate") ? [bar("Slow second", col("slow_second_estimate"), 3)] : [], { fromZero: true }],
    ["Latency (ms)", "", lines([["PC latency", "pm_pc_latency_ms", 0], display, ["Render to present", "pm_render_present_latency_ms", 2], ["GPU latency", "pm_gpu_latency_ms", 3]]), { digits: 1 }],
    ["Temperature (°C)", "", lines([["GPU core", "gpu_temp", 0], ["CPU", "cpu_temp", 1], ["GPU hotspot", "gpu_hotspot", 3]]), {}],
    ["Power (W)", "", lines([["GPU", "gpu_power", 0, { tone: "power" }], ["CPU", "cpu_power", 1]]), { fromZero: true }],
    ["Load (%)", "", lines([["GPU", "gpu_load", 0], ["CPU", "cpu_load", 1]]), { fromZero: true }],
    ["Clock speed (MHz)", "", lines([["GPU", "gpu_clock", 0, { tone: "clock" }], ["CPU, effective", "cpu_clock_eff", 1]]), {}],
    ["GPU voltage (V)", "", lines([["GPU voltage", "gpu_voltage", 0, { tone: "power" }]]), { digits: 3 }],
    ["Packets from the server (per second)", "", lines([["Packets", "rx_pps", 0, { tone: "latency" }]]), { fromZero: true }],
    ["Ping (ms)", (s.ping_estimated || []).some(Boolean) ? "Estimated from the last router before the server that answers ping." : "", lines([["Ping", "ping_ms", 0, { tone: "latency", connectNulls: true }]]), { digits: 0, fromZero: true }],
    ["Lost packets (per second)", "", anyLost ? [bar("Lost packets", col("lost_packets").map(([x, v]) => [x, v || null]), 3, { barWidth: 3 })] : [], { fromZero: true }],
    // One panel per fan group of four, so a colour is never reused within a chart.
    ...[0, 4].map((from) => ["Fans (rpm)", "", lines(fanList.slice(from, from + 4).map((i, n) => [fanName(i), `fan_${i}_rpm`, n])), {}]),
    ["GPU fan (rpm)", "", lines([["GPU fan", "gpu_fan_rpm", 0, { tone: "clock" }]]), {}],
  ].filter(([title, , series]) => series.length && !(play && ["Lag spikes (ms)", "Packets from the server (per second)", "Ping (ms)", "Lost packets (per second)"].includes(title)));
}
const panelGrid = (panels) => `<div class="charts">${panels.map(([title, sub, , o], i) => `<section class="panel${o.wide ? " wide" : ""}"><h3>${title}</h3>${sub ? `<p>${sub}</p>` : ""}<div class="chart" id="c-${i}" role="img" aria-label="${esc(title)} over time"></div></section>`).join("")}</div>`;

function discordSummary(m) {
  const title = [m.game, m.arena, m.mode].filter(Boolean).join(" · ");
  const parts = [`**${title}** (${dur(m.minutes)})`];
  if (isNum(m.fps_avg)) parts.push(`FPS: ${f0(m.fps_avg)} avg / ${f0(m.fps_1pct_low)} 1% low`);
  if (isNum(m.pm_pc_latency_ms_avg)) parts.push(`PC latency: ${f1(m.pm_pc_latency_ms_avg)} ms`);
  if (!isPlay(m) && m.ping_samples > 0) parts.push(`Ping: ${pingText(m.ping_sum_ms / m.ping_samples, m.ping_estimated)}${m.ping_estimated ? " est." : ""}`);
  if (isNum(m.gpu_hotspot_max)) parts.push(`GPU hotspot: ${f0(m.gpu_hotspot_max)}°C`);
  if (!isPlay(m) && m.connection) parts.push(`Connection: ${m.connection}${isNum(m.loss_pct) ? ` (${f2(m.loss_pct)}% loss)` : ""}`);
  if (m.gpu_driver && m.gpu_driver !== "unknown") parts.push(`Driver ${m.gpu_driver}${m.profile && m.profile !== "unlabelled" ? ` · ${m.profile}` : ""}`);
  return parts.join(" · ");
}
function matchMetaPanel(m) {
  if (!state.showNotes) return "";
  const tags = (m.tags || []).join(", ");
  return `<section class="panel section"><h2>Notes and tags</h2>
    <form id="meta-form" class="form-stack">
      <label class="form-field"><span>Tags <span class="muted">(comma-separated, e.g. DLSS Quality, -30mV UV)</span></span><input type="text" id="meta-tags" value="${esc(tags)}" placeholder="DLSS Quality, new router"></label>
      <label class="form-field"><span>Note</span><textarea id="meta-note" rows="2" placeholder="What changed for this recording?">${esc(m.note || "")}</textarea></label>
      <div class="controls"><button type="submit" class="btn">Save</button><button type="button" class="btn" id="meta-hide">${m.hidden ? "Restore recording" : "Hide recording"}</button><button type="button" class="btn" id="copy-summary">Copy Discord summary</button><span id="meta-status" class="small muted" role="status"></span></div>
    </form></section>`;
}
async function viewMatch([id, requested]) {
  const { match: m, series: s } = await api(`/api/match/${encodeURIComponent(id)}`);
  const report = recordingMoments(m, s);
  const panels = timePanels(s, { play: isPlay(m), anySpikes: m.spikes, anyLost: m.lost_packets, fanList: fans(m), fanName: (i) => fanName(m, i) });
  const spikeRate = perHour(m.spikes, m.minutes);
  return {
    title: `${m.game}, ${day(m.start)}`, page: "sessions",
    html: `${pageHead(`${isPlay(m) ? "Play session: " : ""}${gameLabel(m, true)}${m.region ? ` in ${regionLabel(m.region)}` : ""}`, [m.arena, m.mode, `${day(m.start)}, ${clock(m.start)}–${clock(m.end)}`, dur(m.minutes), multiPc() && m.pc, m.version && m.version !== NO_VERSION && `Version ${m.version}`, `Driver ${m.gpu_driver}`, m.profile !== "unlabelled" && m.profile].filter(Boolean).map(esc).join(" · "), `<div class="controls"><button class="btn" id="save-card">Save image</button><button type="button" class="btn" id="head-copy-summary">Copy summary</button><button type="button" class="btn btn-danger" id="head-delete">Delete</button><span id="head-action-status" class="small muted" role="status"></span></div>`, `<a class="back" href="#/${recordingsPage(m)}">← ${isPlay(m) ? "Play sessions" : "Matches"}</a>`)}
      ${stats([["Average FPS", f0(m.fps_avg), "", gpuBusy(isNum(m.fps_avg) && isNum(m.pm_gpu_busy_ms_avg) ? Math.min(100, (m.fps_avg * m.pm_gpu_busy_ms_avg) / 10) : null)], ["1% low", f0(m.fps_1pct_low), "fps", `0.1% low ${f0(m.fps_01pct_low)}`],
        latencyStat({ pc_latency_ms: m.pm_pc_latency_ms_avg, until_displayed_ms: m.pm_until_displayed_ms_avg }),
        ["GPU hotspot peak", f0(m.gpu_hotspot_max), "°C", `CPU peak ${unit(f0(m.cpu_temp_max), "°C")}`],
        ...(isPlay(m) ? [] : [["Connection", rating(m.connection), "", [m.ping_samples > 0 ? `${pingText(m.ping_sum_ms / m.ping_samples, m.ping_estimated)}${m.ping_estimated ? " est." : ""}` : "", isNum(m.loss_pct) ? `${f2(m.loss_pct)}% packet loss` : `${f0(m.lost_packets)} lost packets`].filter(Boolean).join(" · ")],
        ["Lag spikes", every(spikeRate), "", m.spikes ? `${f0(m.spikes)} in all, longest ${f0(m.worst_spike_ms)} ms` : ""]])])}
      ${insightsPanel(m)}
      ${momentPanel(report, m)}
      ${panels.length ? `<div class="section-head mt-4"><span class="muted small zoom-hint">Drag across a chart to zoom in on all of them.</span><button type="button" class="btn" id="zoom-reset" hidden>Reset zoom</button></div>
      ${panelGrid(panels)}` : `<p class="empty">No per-second data was uploaded for this match.</p>`}
      ${displayPanel(m)}
      ${stutterPanel(m)}
      ${matchMetaPanel(m)}
      <section class="panel section"><h3 class="mb-2">${isPlay(m) ? "Play session" : "Match"} details</h3>${matchFacts(m)}</section>
      <section class="panel mt-4"><h3 class="mb-2">PC at recording start</h3>${pcFacts(m)}</section>
      <details class="panel"><summary>Every PresentMon metric</summary><div id="raw"></div></details>`,
    mount() {
      const x = { min: s.t?.[0] * 1000, max: s.t?.at(-1) * 1000 }; // same extent everywhere, so linked zooms line up
      const list = panels.map(([, , series, { wide, ...o }], i) => chart(`c-${i}`, series, { x, ...o }));
      if (list.length) bindMoments(m, report, requested, list, panels, x);
      document.getElementById("save-card").onclick = () => savePerformanceImage(m.game, `${when(m.start)} · ${dur(m.minutes)}`, [
        ["Average FPS", f0(m.fps_avg)], ["1% low", f0(m.fps_1pct_low)], ["PC latency", unit(f1(m.pm_pc_latency_ms_avg)," ms")],
        [m.stutters?.method === "estimate" ? "Slow seconds (est.)" : "Stutters", f0(m.stutters?.count)],
        ["GPU hotspot", unit(f0(m.gpu_hotspot_max),"°C")], isPlay(m) ? ["CPU peak", unit(f0(m.cpu_temp_max),"°C")] : ["Connection", RATINGS[m.connection] || "Unrated"]
      ]);
      const headStatus = document.getElementById("head-action-status");
      const headCopy = document.getElementById("head-copy-summary");
      if (headCopy) headCopy.onclick = async () => {
        try { await navigator.clipboard.writeText(discordSummary(m)); if (headStatus) headStatus.textContent = "Copied summary."; }
        catch { if (headStatus) headStatus.textContent = "Couldn’t copy to clipboard."; }
      };
      const headDel = document.getElementById("head-delete");
      if (headDel) headDel.onclick = async () => {
        const ok = await confirmDialog({
          title: `Delete ${isPlay(m) ? "play session" : "match"}?`,
          message: `Permanently delete this ${m.game} recording from ${when(m.start)}? This cannot be undone.`,
          confirmLabel: "Delete recording",
          cancelLabel: "Cancel",
          danger: true,
        });
        if (!ok) return;
        headDel.disabled = true;
        if (headStatus) headStatus.textContent = "Deleting…";
        try {
          const r = await fetch(`/api/match/${encodeURIComponent(m.id)}`, { method: "DELETE" });
          const j = await r.json().catch(() => ({}));
          if (!r.ok) throw new Error(j.error || "Delete failed.");
          location.hash = `#/${recordingsPage(m)}`;
        } catch (e) { headDel.disabled = false; if (headStatus) headStatus.textContent = e.message || "Couldn’t delete."; }
      };
      const metaForm = document.getElementById("meta-form");
      if (metaForm) {
        const metaStatus = document.getElementById("meta-status");
        const saveMeta = async (payload) => {
          metaStatus.textContent = "Saving…";
          try {
            const r = await fetch(`/api/match/${encodeURIComponent(m.id)}/meta`, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(payload) });
            const j = await r.json();
            if (!r.ok) throw new Error(j.error);
            m.note = j.note; m.tags = j.tags; m.hidden = j.hidden;
            document.getElementById("meta-hide").textContent = m.hidden ? "Restore recording" : "Hide recording";
            metaStatus.textContent = "Saved.";
          } catch (e) { metaStatus.textContent = e.message || "Couldn’t save."; }
        };
        metaForm.onsubmit = (e) => {
          e.preventDefault();
          const tags = document.getElementById("meta-tags").value.split(",").map((t) => t.trim()).filter(Boolean);
          saveMeta({ note: document.getElementById("meta-note").value, tags });
        };
        document.getElementById("meta-hide").onclick = () => saveMeta({ hidden: !m.hidden });
        document.getElementById("copy-summary").onclick = async () => {
          try { await navigator.clipboard.writeText(discordSummary(m)); metaStatus.textContent = "Copied summary."; }
          catch { metaStatus.textContent = "Couldn’t copy to clipboard."; }
        };
      }
      dataTable(document.getElementById("raw"), { rows: rawMetrics(s), key: "name", asc: true, empty: "No PresentMon data for this match. PresentMon.exe was not installed, or the game showed no frames.", cols: [
        { k: "name", label: "Metric", l: true }, { k: "mean", label: "Mean", html: (r) => r.text ? esc(r.text) : f2(r.mean) }, { k: "min", label: "Lowest second", html: (r) => f2(r.min) }, { k: "max", label: "Highest", html: (r) => f2(r.max) }, { k: "unit", label: "Unit", l: true }] });
    },
  };
}
