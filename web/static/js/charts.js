"use strict";
// ECharts setup shared by every graph: colours from the stylesheet, sizes and linked zoom.

// ---------- charts ----------
let charts = [];
/** Phones and tablets: a finger scrolling past a chart must not open its tooltip or select a range to zoom. */
const TOUCH = typeof matchMedia === "function" && matchMedia("(hover: none) and (pointer: coarse)").matches;
let INK = { series: ["#338ced", "#9b7bf0", "#00a888", "#d28e05"], muted: "#a0a7b4", inactive: "#87909f", line: "#2a2f39", text: "#e8eaee", panel: "#1a1a2e", raised: "#20242c" };
function readInk() {
  const v = (name) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  INK = { series: ["--s1", "--s2", "--s3", "--s4"].map(v), muted: v("--muted"), inactive: v("--inactive"), line: v("--line"), text: v("--text"), panel: v("--panel"), raised: v("--raised") };
}
/** Recolour mounted charts without fetching data or resetting the selected zoom. */
function updateAppearance() {
  const previous = INK;
  readInk();
  charts.slice().forEach((c) => {
    if (c.redraw) return c.redraw(); // drawn in a card's colour
    const option = c.getOption();
    const series = option.series.map((s, i) => {
      const fill = s.itemStyle?.color, gradient = fill && typeof fill === "object" && Array.isArray(fill.colorStops);
      const slot = previous.series.indexOf(gradient ? fill.colorStops[0]?.color : fill);
      const color = c._tones?.[i] ? toneColor(c._tones[i]) : (INK.series[slot] ?? INK.muted);
      const hasArea = Boolean(s.areaStyle?.color);
      return {
        itemStyle: { color: gradient ? barFill(color) : color, ...(s.type === "line" ? { borderColor: INK.panel } : {}) },
        ...(s.type === "line" ? { lineStyle: { color }, ...(hasArea ? { areaStyle: { color: areaFill(color, 0.2) } } : {}) } : {}),
      };
    });
    const base = chartOption([]);
    c.setOption({ textStyle: base.textStyle, legend: { textStyle: base.legend.textStyle, inactiveColor: INK.inactive },
      tooltip: { backgroundColor: INK.raised, borderColor: INK.line, textStyle: base.tooltip.textStyle, axisPointer: base.tooltip.axisPointer },
      xAxis: { axisLabel: base.xAxis.axisLabel, axisLine: base.xAxis.axisLine },
      yAxis: { axisLabel: base.yAxis.axisLabel, splitLine: base.yAxis.splitLine }, series,
      ...(option.toolbox?.some((t) => t.feature?.dataZoom) ? {
        toolbox: { feature: { dataZoom: { brushStyle: { color: INK.line } } } },
      } : {}),
    });
  });
}
/** A card's colour, as the stylesheet has it for this theme. */
const toneColor = (tone) => (typeof getComputedStyle === "function" && typeof document !== "undefined" ? getComputedStyle(document.documentElement).getPropertyValue(tone === "default" ? "--accent" : `--m-${tone}`).trim() : "") || INK.series[0];
const fade = (color, alpha) => /^#[0-9a-f]{6}$/i.test(color) ? `${color}${Math.round(alpha * 255).toString(16).padStart(2, "0")}` : color;
const areaFill = (color, alpha = 0.2) => ({ type: "linear", x: 0, y: 0, x2: 0, y2: 1,
  colorStops: [{ offset: 0, color: fade(color, alpha) }, { offset: 1, color: fade(color, 0) }] });
const line = (name, data, slot, o = {}) => {
  const { tone, ...rest } = o;
  const color = tone ? toneColor(tone) : (INK.series[slot] ?? INK.muted);
  return {
    name, type: "line", data, showSymbol: false, symbol: "circle", symbolSize: 6, smooth: 0.4, smoothMonotone: "x", sampling: "average", connectNulls: false,
    lineStyle: { width: 1.8, cap: "round", join: "round", color },
    itemStyle: { color, borderColor: INK.panel, borderWidth: 1.25 },
    emphasis: { focus: "series", itemStyle: { borderWidth: 2 } },
    ...(tone ? { _tone: tone } : {}),
    ...rest,
  };
};
const barFill = (color) => ({ type: "linear", x: 0, y: 0, x2: 0, y2: 1,
  colorStops: [{offset: 0, color}, {offset: 1, color: /^#[0-9a-f]{6}$/i.test(color) ? `${color}b0` : color}] });
const bar = (name, data, slot, o = {}) => ({ name, type: "bar", data, itemStyle: { color: INK.series[slot], borderRadius: [3, 3, 0, 0] }, barMaxWidth: 28, ...o });
/** One y axis per chart, always. The unit goes in the panel title, so nothing has to share space with the legend. */
function chartOption(series, { x, digits = 0, fromZero = false, ticks, narrow = false, tooltip: tooltipOverrides, ...rest } = {}) {
  const legend = series.length > 1;
  const fontSize = narrow ? 11 : 12, margin = narrow ? 6 : 10, splitNumber = ticks ?? (narrow ? 3 : 4);
  // Single-series line charts get a soft gradient fill under the curve, matching the GPU/CPU chart and card sparklines.
  const styled = series.length === 1 && series[0]?.type === "line" && series[0].areaStyle === undefined
    ? [{ ...series[0], areaStyle: { color: areaFill(series[0].lineStyle?.color || series[0].itemStyle?.color || INK.series[0], 0.2) } }]
    : series;
  return {
    animation: false, textStyle: { fontFamily: 'system-ui, -apple-system, "Segoe UI", Roboto, sans-serif', color: INK.muted },
    grid: { left: narrow ? 2 : 4, right: narrow ? 8 : 12, top: legend ? (narrow ? 28 : 34) : 10, bottom: 4, containLabel: true },
    legend: { show: legend, inactiveColor: INK.inactive, type: "scroll", top: 0, left: 0, itemWidth: 12, itemHeight: 8, icon: "roundRect", textStyle: { color: INK.muted, fontSize } },
    tooltip: { trigger: "axis", triggerOn: TOUCH ? "click" : "mousemove|click", confine: true, padding: [8, 12], extraCssText: "border-radius:10px;box-shadow:0 10px 28px rgba(0,0,0,.28);backdrop-filter:blur(8px);max-width:100%;", backgroundColor: INK.raised, borderColor: INK.line, textStyle: { color: INK.text, fontSize: 12, lineHeight: 20 }, axisPointer: { type: "line", animation: false, lineStyle: { color: INK.muted, type: "solid", width: 1, opacity: .35 } },
      valueFormatter: (v) => (isNum(v) ? v.toFixed(digits) : "–"), ...tooltipOverrides },
    xAxis: { type: "time", axisLabel: { color: INK.muted, fontSize, hideOverlap: true, margin, alignMinLabel: "left", alignMaxLabel: "right" }, axisLine: { show: false, lineStyle: { color: INK.line } }, axisTick: { show: false }, splitLine: { show: false }, ...x },
    yAxis: { type: "value", scale: !fromZero, splitNumber, axisLabel: { color: INK.muted, fontSize, margin }, axisLine: {show: false}, axisTick: {show: false}, splitLine: { lineStyle: { color: INK.line, type: "dashed", opacity: .4 } } },
    series: styled, ...rest,
  };
}
/** Redraws a chart whenever its own box changes size: a window resize, a split view on a tablet or the layout switching. */
const sizes = typeof ResizeObserver === "function" ? new ResizeObserver((entries) => entries.forEach((e) => echarts.getInstanceByDom(e.target)?.resize())) : null;
/** Buckets dense time-series [ms, value] pairs so lines stay smooth instead of jagged 1px stair-steps,
 * while keeping null gaps intact and preserving peaks when mode is "max". */
function bucketTime(data, maxPoints, mode = "avg") {
  if (!Array.isArray(data) || data.length <= maxPoints || !Array.isArray(data[0])) return data;
  const step = data.length / maxPoints, out = [];
  for (let i = 0; i < maxPoints; i++) {
    const from = Math.floor(i * step), to = Math.min(data.length, Math.floor((i + 1) * step));
    let sum = 0, peak = -Infinity, count = 0;
    for (let j = from; j < to; j++) {
      const v = data[j]?.[1];
      if (isNum(v)) { sum += v; if (v > peak) peak = v; count++; }
    }
    const mid = data[Math.min(data.length - 1, Math.floor((from + to) / 2))];
    out.push([mid[0], count ? (mode === "max" ? peak : sum / count) : null]);
  }
  return out;
}
/** Missing samples make elapsed time a poor proxy for the index of a point. */
function timeIndex(points, t) {
  let lo = 0, hi = points.length;
  while (lo < hi) {
    const mid = Math.floor((hi + lo) / 2);
    if (points[mid][0] < t) lo = mid + 1;
    else hi = mid;
  }
  return lo;
}
/** Adapts bars, line strokes, dense time-series bucketing and point markers to the chart's actual pixel width. */
function fitChart(c) {
  const o = c.getOption();
  if (!o?.series?.length) return;
  let changed = false;
  const isTime = o.xAxis?.[0]?.type === "time";
  let second = NaN;
  if (isTime) {
    const t = o.xAxis[0].min ?? 0;
    second = c.convertToPixel({ xAxisIndex: 0 }, t + 1000) - c.convertToPixel({ xAxisIndex: 0 }, t);
  }
  const plotWidth = Math.max(120, (c.getWidth?.() || 600) - 56);
  const maxPoints = Math.max(45, Math.round(plotWidth / 6));
  const z = o.dataZoom?.[0], zStart = z?.start ?? 0, zEnd = z?.end ?? 100;
  const next = o.series.map((s, i) => {
    const patch = {};
    if (isTime && isFinite(second) && second > 0 && s.type === "bar" && typeof s.barWidth === "number") {
      const width = second >= 1.5 ? 3 : second >= 0.75 ? 2 : 1;
      if (s.barWidth !== width) { patch.barWidth = width; changed = true; }
    }
    if (!c.redraw && isTime && isFinite(second) && second > 0 && s.type === "line" && s.lineStyle?.type !== "dashed") {
      const width = second < 1.5 ? 1.5 : 1.9;
      if (s.lineStyle?.width !== width) { patch.lineStyle = { width }; changed = true; }
    }
    if (isTime && c._raw?.[i] && c._raw[i].length > maxPoints) {
      const raw = c._raw[i];
      const a = zStart > 0 && isNum(z.startValue) ? Math.max(0, timeIndex(raw, z.startValue) - 1) : 0;
      const b = zEnd < 100 && isNum(z.endValue) ? Math.min(raw.length, timeIndex(raw, z.endValue) + 2) : raw.length;
      const key = `${a}:${b}:${maxPoints}`;
      if (c._bucketKey?.[i] !== key) {
        c._bucketKey[i] = key;
        const before = a > 0 ? [raw[0]] : [], after = b < raw.length ? [raw.at(-1)] : [];
        patch.data = [...before, ...bucketTime(raw.slice(a, b), maxPoints, c._bucketMode[i]), ...after];
        changed = true;
      }
    }
    if (c._hadDots?.[i] && s.type === "line") {
      const n = (s.data || []).filter((p) => Array.isArray(p) ? isNum(p[1]) : isNum(p?.value ?? p)).length;
      const gap = n > 1 ? plotWidth / (n - 1) : plotWidth;
      const showSymbol = gap >= 18, symbolSize = gap >= 28 ? 6 : 5;
      if (s.showSymbol !== showSymbol) { patch.showSymbol = showSymbol; changed = true; }
      if (showSymbol && s.symbolSize !== symbolSize) { patch.symbolSize = symbolSize; changed = true; }
    }
    return patch;
  });
  if (changed) c.setOption({ series: next });
}
function chart(id, series, opts) {
  const el = document.getElementById(id), c = echarts.init(el);
  const width = el?.clientWidth || 800, narrow = width < 520;
  const maxPoints = Math.max(45, Math.round(Math.max(120, width - 56) / 6));
  const isTime = !opts?.x?.type || opts.x.type === "time";
  c._hadDots = series.map((s) => s.type === "line" && s.showSymbol === true && (!s.symbol || s.symbol === "circle"));
  c._tones = series.map((s) => s._tone || null);
  c._raw = series.map((s) => (isTime && s.type === "line" && Array.isArray(s.data) && Array.isArray(s.data[0]) ? s.data : null));
  c._bucketMode = series.map((s) => (s.sampling === "max" ? "max" : "avg"));
  c._bucketKey = series.map((s, i) => (c._raw[i] && c._raw[i].length > maxPoints ? `0:${c._raw[i].length}:${maxPoints}` : ""));
  const initial = series.map((s, i) => (c._raw[i] && c._raw[i].length > maxPoints ? { ...s, data: bucketTime(c._raw[i], maxPoints, c._bucketMode[i]) } : s));
  c.setOption(chartOption(initial, { narrow, ...opts }));
  c.on("finished", () => fitChart(c)); // after every draw: resizes, zooms and live updates
  charts.push(c);
  sizes?.observe(el);
  return c;
}
/** Replaces a mounted time-series chart's data (e.g. Live updates) while keeping adaptive bucketing in sync. */
function updateChartSeries(c, series, extra = {}) {
  const maxPoints = Math.max(45, Math.round(Math.max(120, (c.getWidth?.() || 600) - 56) / 6));
  c._raw = series.map((s) => (s.type === "line" && Array.isArray(s.data) && Array.isArray(s.data[0]) ? s.data : null));
  c._bucketMode = series.map((s) => (s.sampling === "max" ? "max" : "avg"));
  c._bucketKey = series.map((s, i) => (c._raw[i] && c._raw[i].length > maxPoints ? `0:${c._raw[i].length}:${maxPoints}` : ""));
  const next = series.map((s, i) => (c._raw[i] && c._raw[i].length > maxPoints ? { ...s, data: bucketTime(c._raw[i], maxPoints, c._bucketMode[i]) } : s));
  c.setOption({ ...extra, series: next });
}
/** Closes the tooltips of every chart except the one tapped. */
function hideTips(except) { charts.forEach((c) => { if (c !== except) c.dispatchAction({ type: "hideTip" }); }); }
if (TOUCH) document.addEventListener("pointerdown", (e) => { const hit = charts.find((c) => c.getDom().contains(e.target)); hideTips(hit); }, { passive: true });
/** Removes a chart from the page's list and stops watching its size. */
function dropChart(c) {
  const i = charts.indexOf(c);
  if (i >= 0) charts.splice(i, 1);
  sizes?.unobserve(c.getDom());
  c.dispose();
}
const categories = (data) => ({ type: "category", data });
/** Drag selects a time range on every chart of the match; double-click or the button goes back.
 * Not on touch screens, where the same drag is a scroll and a zoomed chart was hard to get out of. */
function linkZoom(list, button, clearMoment = null) {
  if (TOUCH && !clearMoment) { button.hidden = true; return; }
  const reset = () => {
    clearMoment?.();
    list[0]?.dispatchAction({ type: "dataZoom", start: 0, end: 100 });
  };
  list.forEach((c) => {
    c.group = "match";
    // A hidden slider holds the zoom that dragging and reset both change. (An "inside" zoom would capture the mouse wheel and stop the page scrolling.)
    c.setOption({ dataZoom: [{ type: "slider", show: false }] });
    if (!TOUCH) {
      c.setOption({ toolbox: { top: -100, feature: { dataZoom: { yAxisIndex: "none", brushStyle: { color: INK.line, opacity: 0.5 } } } } });
      c.dispatchAction({ type: "takeGlobalCursor", key: "dataZoomSelect", dataZoomSelectActive: true });
      c.getZr().on("dblclick", reset);
    }
    c.on("dataZoom", () => { const z = c.getOption().dataZoom[0]; button.hidden = !z || (z.start <= 0.01 && z.end >= 99.99); });
  });
  echarts.connect("match");
  button.onclick = reset;
}
