"use strict";
// Output settings as a row of small badges, and the tooltips that explain them. Any page can use these.
// A reading comes from display.describe() on the server: unknown values are null and stay separate from off.

/** Common output modes by name. Anything else is shown by its exact size rather than rounded to the nearest name. */
const RESOLUTIONS = {
  "1280x720": ["720p", "16:9", "hd"], "1280x800": ["800p", "16:10", "hd"], "1600x900": ["900p", "16:9", "hd"],
  "1920x1080": ["1080p", "16:9", "fhd"], "1920x1200": ["1200p", "16:10", "fhd"],
  "2560x1440": ["1440p", "16:9", "qhd"], "2560x1600": ["1600p", "16:10", "qhd"], "3200x1800": ["1800p", "16:9", "uhd"],
  "3840x2160": ["4K", "16:9", "uhd"], "5120x2880": ["5K", "16:9", "uhd"], "7680x4320": ["8K", "16:9", "uhd"],
  "2560x1080": ["UWFHD", "21:9 ultrawide", "wide"], "3440x1440": ["UWQHD", "21:9 ultrawide", "wide"],
  "3840x1600": ["UWQHD+", "21:9 ultrawide", "wide"], "5120x2160": ["UW5K", "21:9 ultrawide", "wide"],
  "3840x1080": ["DFHD", "32:9 super ultrawide", "wide"], "5120x1440": ["DQHD", "32:9 super ultrawide", "wide"],
  "7680x2160": ["DUHD", "32:9 super ultrawide", "wide"],
};
/** { label, size, kind, family }: label is a short name when the size is a known mode, otherwise the size itself. */
function resolutionName(width, height) {
  if (!isNum(width) || !isNum(height)) return null;
  const size = `${width} × ${height}`, known = RESOLUTIONS[`${width}x${height}`];
  return known ? { label: known[0], size, kind: known[1], family: known[2] } : { label: size, size, kind: "", family: "other" };
}
const hz = (v) => (Math.abs(v - Math.round(v)) < 0.1 ? f0(v) : f2(v));
const OUTPUT_NOTE = "What Windows sends to the monitor. The game can render at a different resolution.";
const SYNC_NOTE = "This is what the game asked for when presenting frames (PresentMon’s sync interval). A driver setting can override it, and the effective setting isn’t recorded.";

/** The parts of a reading, each [key, icon, short label, explanation, state]. State is on, off, unknown or warn. */
function displayParts(d) {
  if (!d || !d.recorded) return [["none", "monitor", "Output not recorded", "No output settings were recorded. Older versions of the Windows app didn’t record them.", "unknown"]];
  const parts = [], res = resolutionName(d.width, d.height);
  parts.push(res ? ["resolution", "", res.label, `Output resolution ${res.size}${res.kind ? `, ${res.kind}` : ""}. ${OUTPUT_NOTE}`, `res-${res.family}`]
    : ["resolution", "", "Resolution ?", `The output resolution couldn’t be read. ${OUTPUT_NOTE}`, "unknown"]);
  parts.push(isNum(d.refresh_hz) ? ["refresh", "monitor", `${hz(d.refresh_hz)} Hz`, `Output refresh rate ${f2(d.refresh_hz)} Hz.`, "off"]
    : ["refresh", "monitor", "? Hz", "The refresh rate couldn’t be read.", "unknown"]);
  parts.push(d.hdr === true ? ["hdr", "sun", "HDR on", "Windows HDR was on for this output.", "on"]
    : d.hdr === false ? ["hdr", "sun", "HDR off", "Windows HDR was off for this output.", "off"]
    : ["hdr", "sun", "HDR ?", "Whether Windows HDR was on couldn’t be read.", "unknown"]);
  const active = " Whether variable refresh was active during play isn’t measured.";
  parts.push(d.freesync_enabled === true ? ["sync", "sync", "FreeSync", `FreeSync was enabled in AMD’s driver at recording start.${active}`, "on"]
    : d.freesync_supported === false ? ["sync", "sync", "No FreeSync", "AMD’s driver reports that this monitor doesn’t support FreeSync.", "off"]
    : d.freesync_enabled === false ? ["sync", "sync", "FreeSync off", "FreeSync was turned off in AMD’s driver at recording start.", "off"]
    : ["sync", "sync", "VRR ?", `FreeSync wasn’t read${d.freesync_status && d.freesync_status !== "Not recorded" ? ` (${d.freesync_status})` : ""}. G-Sync and other variable refresh settings aren’t recorded.`, "unknown"]);
  const some = d.vsync_partial ? " Some requests were unknown." : "";
  parts.push(d.vsync === "off" ? ["vsync", "layers", "VSync off", `The game requested VSync off (sync interval 0).${some} ${SYNC_NOTE}`, "off"]
    : d.vsync === "on" ? ["vsync", "layers", "VSync on", `The game requested VSync on (sync interval 1 or more).${some} ${SYNC_NOTE}`, "off"]
    : d.vsync === "mixed" ? ["vsync", "layers", "VSync mixed", `The game requested VSync on in some seconds and off in others.${some} ${SYNC_NOTE}`, "warn"]
    : ["vsync", "layers", "VSync ?", `${d.vsync === "unknown" ? "PresentMon couldn’t tell which sync interval the game requested." : "The game’s VSync request wasn’t recorded."} ${SYNC_NOTE}`, "unknown"]);
  if (d.mixed || d.limited) parts.push(["changed", "alert", "Changed in play", d.limited
    ? "The output changed too often to keep a full summary. These are the most often tracked settings; compare shorter recordings."
    : "The output, refresh rate or HDR changed during at least one recording. These are the settings sampled most often.", "warn"]);
  return parts;
}
/** One line of text for a reading, for option lists and tooltips. */
const displayText = (d) => displayParts(d).map((p) => p[2]).join(" · ");
const badge = ([key, ic, label, tip, tone]) => `<span class="dbadge ${key === "resolution" ? "dres" : ""} ${esc(tone)}" tabindex="0" data-tip="${esc(tip)}">${ic ? icon(ic) : ""}${esc(label)}</span>`;
/** Badges for one reading. `more` adds a last badge for other configurations, as [count, tooltip]. */
function displayBadges(d, more) {
  const extra = more && more[0] > 0 ? `<span class="dbadge more" tabindex="0" data-tip="${esc(more[1])}">+${f0(more[0])}</span>` : "";
  return `<span class="display-badges" role="group" aria-label="Output settings">${displayParts(d).map(badge).join("")}${extra}</span>`;
}
/** A group of recordings: its most played configuration, with the others counted in a last badge. */
function displaySummary(list) {
  const all = list && list.length ? list : [{ recorded: false }], [first, ...rest] = all;
  const line = (d) => `${displayText(d)} (${plural(d.count, "recording")})`;
  return displayBadges(first, [rest.length, `Also recorded with: ${rest.map(line).join("; ")}. The first badges show the settings played longest.`]);
}

// ---------- tooltips ----------
// Any element with data-tip gets a tooltip on hover or keyboard focus, which screen readers hear as its description.
// One floating box for the page, kept inside the window.
const tipBox = typeof document === "undefined" || typeof document.createElement !== "function" ? null : Object.assign(document.createElement("div"), { id: "tip", className: "tip-box", hidden: true });
if (tipBox) tipBox.setAttribute("role", "tooltip");
let tipFor = null;
function showTip(el) {
  if (!tipBox) return;
  if (!tipBox.isConnected) document.body.append(tipBox);
  tipFor = el;
  tipBox.textContent = el.dataset.tip;
  tipBox.hidden = false;
  el.setAttribute("aria-describedby", "tip");
  const r = el.getBoundingClientRect(), b = tipBox.getBoundingClientRect(), gap = 8;
  const left = Math.min(Math.max(8, r.left + r.width / 2 - b.width / 2), innerWidth - b.width - 8);
  const below = r.bottom + gap + b.height <= innerHeight - 8;
  tipBox.style.left = `${left + scrollX}px`;
  tipBox.style.top = `${(below ? r.bottom + gap : r.top - gap - b.height) + scrollY}px`;
}
function hideTip() {
  if (!tipBox || tipBox.hidden) return;
  tipBox.hidden = true;
  tipFor?.removeAttribute("aria-describedby");
  tipFor = null;
}
if (tipBox) {
  const target = (e) => e.target instanceof Element ? e.target.closest("[data-tip]") : null;
  document.addEventListener("mouseover", (e) => { const el = target(e); if (el && el !== tipFor) showTip(el); else if (!el && tipFor && (tipFor !== document.activeElement || !tipFor.isConnected)) hideTip(); });
  document.addEventListener("focusin", (e) => { const el = target(e); if (el) showTip(el); else hideTip(); });
  document.addEventListener("focusout", (e) => { if (target(e) === tipFor) hideTip(); });
  document.addEventListener("keydown", (e) => { if (e.key === "Escape") hideTip(); });
  addEventListener("scroll", hideTip, { passive: true });
  addEventListener("hashchange", hideTip);
}
