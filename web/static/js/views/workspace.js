"use strict";
// Browser preferences never leave this device.
function preference(key, fallback) {
  try {
    const value = JSON.parse(stored(key, "null"));
    return value && typeof value === "object" && Array.isArray(value) === Array.isArray(fallback) ? value : fallback;
  } catch { return fallback; }
}

function bindStyleSwitch(group) {
  group.onclick = event => {
    const choice = event.target.closest("[data-ui-choice]")?.dataset.uiChoice;
    if (choice && choice !== window.playScopeAppearance.ui) window.playScopeAppearance.set("ui", choice);
  };
}

function initWorkspace() {
  bindStyleSwitch(document.getElementById("ui"));
  const find = document.getElementById("find"), collapse = document.getElementById("collapse");
  const dialog = document.getElementById("finder"), input = dialog.querySelector("input"), found = document.getElementById("found");
  find.innerHTML = `${icon("search")}<span>Search PlayScope</span><kbd>${/Mac|iPhone|iPad/.test(navigator.platform) ? "⌘ K" : "Ctrl K"}</kbd>`;
  let style, sidebarKey;
  const setRail = compact => {
    document.body.classList.toggle("rail", compact);
    collapse.title = compact ? "Expand sidebar" : "Collapse sidebar";
    collapse.setAttribute("aria-label", collapse.title);
    collapse.setAttribute("aria-expanded", String(!compact));
  };
  const applyStyle = () => {
    if (style === window.playScopeAppearance.ui) return;
    style = window.playScopeAppearance.ui;
    document.querySelectorAll("[data-ui-choice]").forEach(button => {
      button.setAttribute("aria-pressed", String(button.dataset.uiChoice === style));
    });
    const glass = style === "glass";
    sidebarKey = glass ? "glassCompactNav" : "compactNav";
    if (glass) document.getElementById("nav").append(collapse);
    else document.querySelector(".who").prepend(collapse);
    collapse.innerHTML = icon(glass ? "chevron" : "menu");
    setRail(stored(sidebarKey, glass ? "yes" : "no") === "yes");
    arrangeOverview();
  };
  applyStyle();
  window.addEventListener("appearancechange", applyStyle);
  collapse.onclick = () => {
    const compact = !document.body.classList.contains("rail");
    setRail(compact); store(sidebarKey, compact ? "yes" : "no");
  };
  document.querySelectorAll("#nav a").forEach(a => { a.title = a.dataset.page === "finals" ? "The Finals" : a.textContent.trim(); a.setAttribute("aria-label", a.title); });
  document.getElementById("quick-nav").innerHTML = ["overview","live","sessions","servers","compare"].map(key =>
    `<a href="${href(key)}" data-tab="${key}">${icon(key)}${key[0].toUpperCase() + key.slice(1)}</a>`).join("");
  let results = [];
  input.oninput = () => {
    const q = input.value.trim().toLowerCase();
    const matches = results.filter(([kind,title]) => (kind+" "+title).toLowerCase().includes(q));
    // Leave room for recordings even when a game has hundreds of servers.
    const hits = ["Game","PC","Server","Recording"].flatMap(type=>matches.filter(([kind])=>kind===type).slice(0,12));
    found.innerHTML = hits.map(([type, title, url]) => `<a href="${url}"><b>${esc(title)}</b><small>${type}</small></a>`).join("") || "<p>No results in visible history.</p>";
  };
  input.onkeydown = e => { if (e.key === "Enter") found.querySelector("a")?.click(); };
  found.onclick = e => { if (e.target.closest("a")) dialog.close(); };
  find.onclick = async () => {
    if (dialog.open) return;
    dialog.showModal(); input.value = ""; input.focus();
    found.textContent = "Loading history…";
    results = [];
    try {
      const rows = await api("/api/search");
      const entries = new Map();
      for (const m of rows) {
        entries.set(href("games", m.game), ["Game", m.game]);
        entries.set(href("pcs", m.pc), ["PC", m.pc]);
        if (m.ip) entries.set(href("server", m.game, m.ip, "all"), ["Server", [serverTag(m.game, m.ip).name, m.ip, m.region, m.game].filter(Boolean).join(" · ")]);
      }
      results = [...Array.from(entries, ([url, row]) => [...row, url]), ...rows.map(m =>
        ["Recording", `${m.game} · ${m.pc} · ${when(m.start)}`, matchLink(m)])];
      input.oninput();
    } catch { found.textContent = "Couldn’t load history. Close and try again."; }
  };
  document.addEventListener("keydown", e => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k" && !document.querySelector("dialog[open]")) {
      e.preventDefault(); find.click();
    }
    if (e.key === "Escape" && !document.querySelector("dialog[open]")) document.querySelector(".expanded-plot .expand-plot")?.click();
  });
}

function enhancePage(page) {
  document.querySelectorAll("#quick-nav a").forEach(a => {
    if (a.dataset.tab === page) a.setAttribute("aria-current","page");
    else a.removeAttribute("aria-current");
  });
  const app = document.getElementById("app");
  document.body.classList.remove("plot-open");
  function attach() {
    for (const el of app.querySelectorAll(".chart:not([data-expand])")) {
      const panel = el.closest(".panel, .cmp-chart");
      if (!panel || panel.querySelector(".expand-plot")) continue;
      el.dataset.expand = "true";
      const button = document.createElement("button");
      button.type = "button"; button.className = "icon-btn expand-plot";
      const label = () => {
        const open = panel.classList.contains("expanded-plot");
        button.title = open ? "Exit full screen" : "Full screen";
        button.setAttribute("aria-label", `${button.title} · ${el.getAttribute("aria-label") || "Chart"}`);
        button.innerHTML = icon(open ? "close" : "expand");
      };
      label();
      button.onclick = () => {
        const open = panel.classList.toggle("expanded-plot");
        document.body.classList.toggle("plot-open", open);
        label(); button.focus({preventScroll:true});
        echarts.getInstanceByDom(el)?.resize();
      };
      el.before(button);
    }
  }
  attach();
  app._chartObserver?.disconnect();
  if (page === "live") {
    app._chartObserver = new MutationObserver(attach);
    app._chartObserver.observe(app, {childList:true, subtree:true});
  }
}

const fileSize = bytes => !isNum(bytes) ? "Not reported" : bytes >= 1073741824 ? `${f1(bytes / 1073741824)} GiB` : `${f1(bytes / 1048576)} MiB`;
const healthTime = t => t ? esc(when(t)) : "Not reported";
async function viewHealth() {
  const h = await api("/api/health"), u = h.updater;
  const card = (name, value, sub) => `<div><dt>${esc(name)}</dt><dd>${esc(value)}</dd><p class="small muted">${esc(sub)}</p></div>`;
  const retention = !isNum(h.retention) ? "Not reported" : h.retention ? `${f1(h.retention / 86400)} days` : "Unlimited";
  return { title:"System health", html:`${pageHead("System health", "Dashboard, storage and collector reports across all PCs.",'<button class="btn" id="health-refresh">Refresh</button>')}
    <dl class="health-grid panel">
      ${card("Dashboard", h.version ? `v${h.version}` : "Local build", `Uptime ${h.uptime < 60 ? `${h.uptime}s` : dur(h.uptime / 60)}`)}
      ${card("Updates", h.update?.version ? `v${h.update.version} available` : u.available ? u.state || "Ready" : "Updater unavailable", u.available ? (u.auto ? "Automatic updates" : "Manual updates") : "See Settings")}
      ${card("InfluxDB", h.database, `Retention · ${retention}`)}
      ${card("Database storage", fileSize(h.storage?.bytes), h.storage ? `Measured ${when(h.storage.at)}` : "Requires the Compose updater")}
      ${card("Last installer backup", h.backup ? when(h.backup.at) : "Not reported", h.backup ? fileSize(h.backup.bytes) : "Full backups only")}
    </dl>
    <div class="section-head mt-4"><h2>Gaming PCs</h2><a href="#/settings">Update settings</a></div>
    <p class="small muted mb-3">Check-ins and uploads are reported by collectors. Older apps may omit queue details. Sensors reflect the latest visible recording.</p>
    ${h.history_unavailable ? `<p class="note">Recording history is unavailable. Check the database connection.</p>` : ""}
    ${h.pcs.map(pc => {
      const fresh = pc.seen && Date.now()/1000 - pc.seen < 30;
      const sensors = Object.entries(pc.sensors || {});
      return `<section class="panel mb-3"><div class="section-head"><h2>${esc(pc.name)}</h2>
        ${pc.id != null ? `<a href="${matchLink(pc)}">${esc(pc.game)} · ${healthTime(pc.recorded)}</a>` : "Awaiting recording"}</div>
        <dl class="health-grid">
        ${card("Last check-in", pc.seen ? ago(pc.seen) : "Not reported", fresh ? "Recent heartbeat" : "No recent heartbeat")}
        ${card("Collector", pc.collector || pc.version || "Not reported", pc.collector ? "From heartbeat" : pc.version ? "From recording" : "No version available")}
        ${card("Last successful upload", pc.uploaded ? when(pc.uploaded) : "Not reported", "Current connection")}
        ${card("Pending uploads", isNum(pc.queued) ? plural(pc.queued,"row") : "Not reported", fresh ? "At latest check-in" : "No current reading")}
        </dl>${[true,false].map(ok => {
          const labels = sensors.filter(([,v])=>v===ok).map(([k])=>k);
          return labels.length ? `<p class="mt-2 small"><b>${ok ? "Recorded" : "Missing"}</b> · ${esc(labels.join(", "))}</p>` : "";
        }).join("")}</section>`;
    }).join("") || `<p class="empty">No PC reports yet.</p>`}`,
    mount(){document.getElementById("health-refresh").onclick = refresh;}
  };
}

// Render a local, shareable PNG without server addresses, PC names or notes.
function savePerformanceImage(title, subtitle, rows) {
  const canvas = document.createElement("canvas");
  canvas.width = 1200; canvas.height = 630;
  const ctx = canvas.getContext("2d");
  ctx.fillStyle = INK.panel; ctx.fillRect(0,0,1200,630);
  const text = (value,x,y,size,color,width) => {
    ctx.font = `600 ${size}px system-ui`; ctx.fillStyle=color;
    ctx.fillText(String(value),x,y,width);
  };
  text("PlayScope",60,76,32,INK.series[0],500);
  text(title,60,168,60,INK.text,1080); text(subtitle,60,220,28,INK.muted,1080);
  rows.slice(0,6).forEach(([label,value],i)=>{
    const x=60+i%3*365, y=310+Math.floor(i/3)*160;
    ctx.fillStyle=INK.line; ctx.fillRect(x,y-36,325,2);
    text(label,x,y+12,24,INK.muted,325); text(value,x,y+80,50,INK.text,325);
  });
  const link=document.createElement("a");
  link.download="playscope-performance.png"; link.href=canvas.toDataURL("image/png"); link.click();
}
