"use strict";
// Turns the address into a page, and starts everything once the page has loaded.

// ---------- router ----------
const VIEWS = { tuning: viewTuning, health: viewHealth, review: viewReview, gpu: (args) => viewHardware("gpu", args), cpu: (args) => viewHardware("cpu", args), metrics: ([group, ...args]) => viewHardware(group === "network" ? "network" : "gpu", args), overview: viewOverview, live: viewLive, session: viewSession, sessions: ([tab]) => viewRecordings(tab === "matches" ? "match" : tab === "play" ? "play" : ""), matches: () => viewRecordings("match"), play: () => viewRecordings("play"), match: viewMatch, games: viewGames, benchmarks: viewBenchmarks, servers: viewNetwork, network: viewNetwork, server: viewServer, compare: viewCompare, pcs: viewPcs, updates: viewUpdates, settings: viewUpdates, help: viewHelp, finals: viewFinals };
const MOVED = { drivers: "#/compare/driver", profiles: "#/compare/profile" };
function parseHash(hash) {
  const [page, ...args] = hash.replace(/^#\/?/, "").split("/").filter(Boolean).map((p) => { try { return decodeURIComponent(p); } catch { return p; } });
  return { page: page || "overview", args };
}
const currentPage = () => parseHash(location.hash).page;
let visit = 0;
async function route({ keepScroll = false } = {}) {
  dismissConfirmation?.();
  const mine = ++visit, { page, args } = parseHash(location.hash), app = document.getElementById("app");
  void watchLive();
  if (!Object.hasOwn(VIEWS, page)) { location.replace(Object.hasOwn(MOVED, page) ? MOVED[page] : "#/"); return; }
  app.setAttribute("aria-busy", "true");
  hideTip(); // its element is about to be replaced
  let view;
  const loading = setTimeout(() => {
    if (mine === visit && !keepScroll) app.classList.add("pending");
  }, 180);
  try { view = await VIEWS[page](args); } catch (e) {
    view = { title: "Error", html: `<div class="note" role="alert"><p><b>This page couldn’t load.</b></p><p>${esc(e.message)}</p><p><button type="button" class="btn" id="retry">Try again</button></p></div>`, mount() { document.getElementById("retry").onclick = () => refresh(); } };
  }
  clearTimeout(loading);
  if (mine !== visit) return;
  app.classList.remove("pending"); // a newer navigation owns the page
  pendingLiveRefresh = false;
  charts.slice().forEach(dropChart);
  const focused = keepScroll && document.activeElement?.id;
  document.title = `${view.title} · PlayScope`;
  document.querySelectorAll("#nav a").forEach((a) => { if (a.dataset.page === (view.page || page)) a.setAttribute("aria-current", "page"); else a.removeAttribute("aria-current"); });
  app.dataset.page = view.page || page;
  hardwareFeed = null;
  if (typeof closeLiveStream === "function") closeLiveStream();
  app.onclick = null;
  app.innerHTML = view.html;
  app.removeAttribute("aria-busy");
  view.mount();
  enhancePage(view.page || page);
  if (focused) document.getElementById(focused)?.focus({ preventScroll: true });
  if (!keepScroll) {
    window.scrollTo(0, 0);
    // Screen readers start reading the new page from its heading, wherever the link that opened it was.
    const heading = app.querySelector("h1");
    if (heading && started) { heading.tabIndex = -1; heading.focus({ preventScroll: true }); }
  }
  announce(keepScroll ? `${view.title} updated. ${app.querySelector(".head p")?.textContent || ""}` : "");
  started = true;
  schedulePoll();
}
let started = false;
/** Read out by screen readers without moving focus. */
function announce(text) {
  const el = document.getElementById("announce");
  if (el) el.textContent = text.trim();
}
/** Reload the current page's data after a filter change, without losing your place. */
const refresh = () => route({ keepScroll: true });

async function start() {
  // A cache miss is a transparent local image. Retry briefly while the server downloads it.
  document.addEventListener("load", (e) => {
    const img = e.target;
    if (!img.matches?.(".game-art img") || img.naturalWidth > 1) return;
    const retry = Number(img.dataset.retry || 0) + 1;
    if (retry > 8) { img.remove(); return; }
    img.dataset.retry = retry;
    setTimeout(() => { if (img.isConnected) img.src = `${img.dataset.artSrc}?retry=${retry}`; }, 3000);
  }, true);
  document.addEventListener("error", (e) => { if (e.target.matches?.(".game-art img")) e.target.remove(); }, true);
  readInk();
  initWorkspace();
  const appearance = window.playScopeAppearance;
  for (const key of ["theme", "accent"]) {
    const control = document.getElementById(key);
    control.value = appearance[key];
    control.onchange = () => appearance.set(key, control.value);
  }
  window.addEventListener("appearancechange", updateAppearance);
  const settings = document.getElementById("appearance-panel"), settingsButton = document.getElementById("settings-toggle");
  const nativePopover = typeof settings.showPopover === "function";
  const settingsOpen = () => nativePopover ? settings.matches(":popover-open") : !settings.hidden;
  const closeSettings = () => {
    if (nativePopover) { if (settingsOpen()) settings.hidePopover(); }
    else { settings.hidden = true; settingsButton.setAttribute("aria-expanded", "false"); }
  };
  if (nativePopover) {
    settings.hidden = false; // Native popovers remain hidden until their trigger is used.
    settings.addEventListener("toggle", (e) => settingsButton.setAttribute("aria-expanded", String(e.newState === "open")));
  } else {
    // Older tablet browsers keep the same appearance controls and full settings access.
    settings.removeAttribute("popover");
    settingsButton.removeAttribute("popovertarget");
    settingsButton.onclick = () => {
      if (settingsOpen()) closeSettings();
      else { settings.hidden = false; settingsButton.setAttribute("aria-expanded", "true"); settings.querySelector('[aria-pressed="true"]').focus(); }
    };
    settings.querySelector('[popovertargetaction="hide"]').onclick = () => { closeSettings(); settingsButton.focus(); };
    document.addEventListener("pointerdown", (e) => {
      if (settingsOpen() && !settings.contains(e.target) && !settingsButton.contains(e.target)) closeSettings();
    });
  }
  document.getElementById("timezone").textContent = `Times in ${Intl.DateTimeFormat().resolvedOptions().timeZone.replaceAll("_", " ")}`;
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && settingsOpen()) {
      e.preventDefault(); e.stopImmediatePropagation(); closeSettings(); settingsButton.focus();
    }
  });
  document.querySelectorAll("#nav a").forEach((a) => a.insertAdjacentHTML("afterbegin", icon(a.dataset.page)));
  document.querySelector(".skip").onclick = (e) => { e.preventDefault(); document.getElementById("app").focus(); };
  const toggle = document.getElementById("nav-toggle"), shell = document.querySelector(".top"), scrim = document.getElementById("nav-scrim");
  toggle.innerHTML = icon("menu");
  document.querySelector(".settings-link").innerHTML = icon("settings");
  document.querySelector("#appearance-panel .icon-btn").innerHTML = icon("close");
  const setContentInert = (open) => {
    document.getElementById("app").inert = open;
    document.querySelector("footer").inert = open;
  };
  const closeNav = () => { setContentInert(false); shell.dataset.open = "false"; toggle.setAttribute("aria-expanded", "false"); toggle.setAttribute("aria-label", "Open navigation"); scrim.hidden = true; };
  document.querySelectorAll("#nav a").forEach((a) => a.addEventListener("click", () => { closeNav(); document.getElementById("app").focus({ preventScroll: true }); }));
  toggle.onclick = () => {
    const open = shell.dataset.open !== "true";
    shell.dataset.open = String(open); toggle.setAttribute("aria-expanded", String(open));
    toggle.setAttribute("aria-label", open ? "Close navigation" : "Open navigation"); scrim.hidden = !open;
    setContentInert(open);
    if (open) document.querySelector("#nav a[aria-current], #nav a").focus();
  };
  scrim.onclick = () => { closeNav(); toggle.focus(); };
  shell.addEventListener("keydown", (e) => {
    if (e.key !== "Tab" || shell.dataset.open !== "true" || settingsOpen()) return;
    const focusable = [...shell.querySelectorAll('a, button, select')].filter((el) => el.getClientRects().length);
    const first = focusable[0], last = focusable[focusable.length - 1];
    if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus(); }
    else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
  });
  window.matchMedia("(min-width: 1101px)").addEventListener("change", (e) => { if (e.matches) closeNav(); });
  document.addEventListener("keydown", (e) => { if (e.key === "Escape" && shell.dataset.open === "true") { closeNav(); toggle.focus(); } });
  window.addEventListener("hashchange", () => { closeSettings(); closeNav(); route(); });
  if (!sizes) window.addEventListener("resize", () => charts.forEach((c) => c.resize()));
  document.addEventListener("visibilitychange", () => { if (document.hidden) clearTimeout(nextPoll); else pollLive(); });
  try { await loadPcs(); drawHeader(); } catch { drawHeader(true); }
  await route();
  pollLive();
  api("/api/finals/settings").then(showFinals, () => {});
  api("/api/version").then((v) => { document.getElementById("version").innerHTML = versionNote(v); document.getElementById("release").innerHTML = versionTag(v); }, () => {});
}
if (typeof echarts !== "undefined") start(); // the tests load this file without a page
