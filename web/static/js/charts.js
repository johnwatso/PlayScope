"use strict";
// ECharts setup shared by every graph: colours from the stylesheet, sizes and linked zoom.

// ---------- charts ----------
let charts = [];
/** Phones and tablets: a finger scrolling past a chart must not open its tooltip or select a range to zoom. */
const TOUCH = typeof matchMedia === "function" && matchMedia("(hover: none) and (pointer: coarse)").matches;
let INK = { series: ["#338ced", "#e76624", "#00a888", "#d28e05"], muted: "#a0a7b4", inactive: "#87909f", line: "#2a2f39", text: "#e8eaee", raised: "#20242c" };
function readInk() {
  const v = (name) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  INK = { series: ["--s1", "--s2", "--s3", "--s4"].map(v), muted: v("--muted"), inactive: v("--inactive"), line: v("--line"), text: v("--text"), raised: v("--raised") };
}
/** Recolour mounted charts without fetching data or resetting the selected zoom. */
function updateAppearance() {
  const previous = INK;
  readInk();
  charts.slice().forEach((c) => {
    if (c.redraw) return c.redraw(); // drawn in a card's colour
    const option = c.getOption();
    const series = option.series.map((s) => {
      const fill = s.itemStyle?.color, gradient = fill && typeof fill === "object" && Array.isArray(fill.colorStops);
      const slot = previous.series.indexOf(gradient ? fill.colorStops[0]?.color : fill);
      const color = INK.series[slot] ?? INK.muted;
      return { itemStyle: { color: gradient ? barFill(color) : color }, ...(s.type === "line" ? { lineStyle: { color } } : {}) };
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
const toneColor = (tone) => getComputedStyle(document.documentElement).getPropertyValue(tone === "default" ? "--accent" : `--m-${tone}`).trim() || INK.series[0];
const fade = (color, alpha) => /^#[0-9a-f]{6}$/i.test(color) ? `${color}${Math.round(alpha * 255).toString(16).padStart(2, "0")}` : color;
const line = (name, data, slot, o = {}) => ({ name, type: "line", data, showSymbol: false, sampling: "lttb", connectNulls: false,
  lineStyle: { width: 2, color: INK.series[slot] ?? INK.muted }, itemStyle: { color: INK.series[slot] ?? INK.muted }, ...o });
const barFill = (color) => ({ type: "linear", x: 0, y: 0, x2: 0, y2: 1,
  colorStops: [{offset: 0, color}, {offset: 1, color: /^#[0-9a-f]{6}$/i.test(color) ? `${color}b0` : color}] });
const bar = (name, data, slot, o = {}) => ({ name, type: "bar", data, itemStyle: { color: INK.series[slot], borderRadius: [3, 3, 0, 0] }, barMaxWidth: 28, ...o });
/** One y axis per chart, always. The unit goes in the panel title, so nothing has to share space with the legend. */
function chartOption(series, { x, digits = 0, fromZero = false, ticks = 4, tooltip: tooltipOverrides, ...rest } = {}) {
  const legend = series.length > 1;
  return {
    animation: false, textStyle: { fontFamily: 'system-ui, -apple-system, "Segoe UI", Roboto, sans-serif', color: INK.muted },
    grid: { left: 4, right: 12, top: legend ? 34 : 10, bottom: 4, containLabel: true },
    legend: { show: legend, inactiveColor: INK.inactive, type: "scroll", top: 0, left: 0, itemWidth: 12, itemHeight: 8, icon: "roundRect", textStyle: { color: INK.muted, fontSize: 12 } },
    tooltip: { trigger: "axis", triggerOn: TOUCH ? "click" : "mousemove|click", confine: true, padding: [10, 12], extraCssText: "border-radius:10px;box-shadow:0 8px 24px rgba(0,0,0,.18);max-width:100%;", backgroundColor: INK.raised, borderColor: INK.line, textStyle: { color: INK.text, fontSize: 12, lineHeight: 20 }, axisPointer: { type: "line", lineStyle: { color: INK.muted, type: "dashed", opacity: .5 } },
      valueFormatter: (v) => (isNum(v) ? v.toFixed(digits) : "–"), ...tooltipOverrides },
    xAxis: { type: "time", axisLabel: { color: INK.muted, fontSize: 12, hideOverlap: true, margin: 10 }, axisLine: { lineStyle: { color: INK.line } }, axisTick: { show: false }, splitLine: { show: false }, ...x },
    yAxis: { type: "value", scale: !fromZero, splitNumber: ticks, axisLabel: { color: INK.muted, fontSize: 12, margin: 10 }, axisLine: {show: false}, axisTick: {show: false}, splitLine: { lineStyle: { color: INK.line, type: "dashed", opacity: .65 } } },
    series, ...rest,
  };
}
/** Redraws a chart whenever its own box changes size: a window resize, a split view on a tablet or the layout switching. */
const sizes = typeof ResizeObserver === "function" ? new ResizeObserver((entries) => entries.forEach((e) => echarts.getInstanceByDom(e.target)?.resize())) : null;
/** Bars that mark single seconds on a time axis are 3px wide, thinner when seconds are closer together than that
 * (a long match on a phone), so frequent bars stay apart instead of merging into blocks. */
function fitBars(c) {
  const o = c.getOption();
  if (o.xAxis?.[0]?.type !== "time" || !o.series.some((s) => s.type === "bar" && typeof s.barWidth === "number")) return;
  const t = o.xAxis[0].min ?? 0, second = c.convertToPixel({ xAxisIndex: 0 }, t + 1000) - c.convertToPixel({ xAxisIndex: 0 }, t);
  if (!isFinite(second)) return;
  const width = second >= 1.5 ? 3 : second >= 0.75 ? 2 : 1;
  if (o.series.every((s) => s.type !== "bar" || typeof s.barWidth !== "number" || s.barWidth === width)) return;
  c.setOption({ series: o.series.map((s) => (s.type === "bar" && typeof s.barWidth === "number" ? { barWidth: width } : {})) });
}
function chart(id, series, opts) {
  const el = document.getElementById(id), c = echarts.init(el);
  c.setOption(chartOption(series, opts));
  c.on("finished", () => fitBars(c)); // after every draw: resizes, zooms and live updates
  charts.push(c);
  sizes?.observe(el);
  return c;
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
function linkZoom(list, button) {
  if (TOUCH) { button.hidden = true; return; }
  const reset = () => list[0]?.dispatchAction({ type: "dataZoom", start: 0, end: 100 });
  list.forEach((c) => {
    c.group = "match";
    // A hidden slider holds the zoom that dragging and reset both change. (An "inside" zoom would capture the mouse wheel and stop the page scrolling.)
    c.setOption({ dataZoom: [{ type: "slider", show: false }], toolbox: { top: -100, feature: { dataZoom: { yAxisIndex: "none", brushStyle: { color: INK.line, opacity: 0.5 } } } } });
    c.dispatchAction({ type: "takeGlobalCursor", key: "dataZoomSelect", dataZoomSelectActive: true });
    c.getZr().on("dblclick", reset);
    c.on("dataZoom", () => { const z = c.getOption().dataZoom[0]; button.hidden = !z || (z.start <= 0.01 && z.end >= 99.99); });
  });
  echarts.connect("match");
  button.onclick = reset;
}
