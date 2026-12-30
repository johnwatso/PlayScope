"use strict";
function recordingHealth(m) {
  if (!m) return "";
  const temperatures = [["GPU hotspot",m.gpu_hotspot_max],["CPU",m.cpu_temp_max]].filter(([,v])=>isNum(v));
  const frame = m.stutters, seconds = m.minutes * 60;
  const coverage = frame?.method === "per-frame" && isNum(frame.observed_seconds) && seconds > 0 ? `${f0(Math.min(100,100 * frame.observed_seconds / seconds))}% frame coverage`
    : frame?.method === "estimate" ? "Estimated frame timing" : "No frame timing";
  const readings = [temperatures.map(([k,v])=>`${k} ${f0(v)}°C`).join(" · ") || "No temperature data",
    !isPlay(m) && (isNum(m.spikes) ? plural(m.spikes,"lag spike").replace(" ", "\u00a0") : "Network not measured"), coverage];
  return `<div class="capture-strip small"><span>${readings.filter(Boolean).join(" · ")}</span><a href="#/health">System health →</a></div>`;
}

function localDay(date) {
  return `${date.getFullYear()}-${String(date.getMonth()+1).padStart(2,"0")}-${String(date.getDate()).padStart(2,"0")}`;
}
function activityStats(rows, today = new Date()) {
  const days = new Map(), best = new Map();
  for (const m of rows) {
    const date = localDay(new Date(m.start * 1000));
    const d = days.get(date) || { minutes:0, games:new Set(), fps:0, timed:0 };
    d.minutes += m.minutes || 0;
    d.games.add(m.game);
    if (isNum(m.fps_avg)) {
      if (m.minutes > 0) { d.fps += m.fps_avg * m.minutes; d.timed += m.minutes; }
      if (!best.has(m.game) || best.get(m.game).fps_avg < m.fps_avg) best.set(m.game,m);
    }
    days.set(date,d);
  }
  const cells = Array.from({length:84},(_,i)=>{
    const date = new Date(today);
    date.setDate(date.getDate() - 83 + i);
    const key = localDay(date);
    return {key, date, ...days.get(key)};
  });
  const week = offset => {
    const part = cells.slice(70+offset,77+offset);
    const sum = k=>part.reduce((total,c)=>total+(c[k] || 0),0);
    return {minutes:sum("minutes"),fps:sum("timed") ? sum("fps")/sum("timed") : null};
  };
  return {cells, best:[...best.values()].sort((a,b)=>b.start-a.start), current:week(7), previous:week(0)};
}
function activityPanel(rows, games = []) {
  if (!rows.length) return "";
  const {cells,best,current,previous} = activityStats(rows);
  const artwork = new Map(games.map(g => [g.game, g]));
  const length = Math.min(84, (Number(state.days) || 84) + 1);
  const range = cells.slice(-length);
  const change = (a,b) => isNum(a) && b > 0 ? ` (${a>=b?"+":""}${f1(100*(a-b)/b)}%)` : "";
  const recent = [...range].reverse().find(c=>c.minutes);
  return `<div class="activity-grid">
    <section class="panel"><div class="section-head"><h2>Play activity</h2><span class="small muted">${length===84?"Last 12 weeks":RANGE_NAMES[state.days]}</span></div>
    <div class="heat" style="--columns:${Math.min(7,length)}">
      ${range.slice(0,7).map(c=>`<span aria-hidden="true">${c.date.toLocaleDateString(undefined,{weekday:"short"})}</span>`).join("")}${range.map(c=>{
      const label = `${c.key} · ${dur(c.minutes || 0)}${c.games ? " · "+[...c.games].join(", ") : ""}`;
      return `<button type="button" class="heat-${!c.minutes?0:c.minutes<30?1:c.minutes<60?2:c.minutes<120?3:4}" title="${esc(label)}" aria-label="${esc(label)}"></button>`;
    }).join("")}</div>
    <p class="small muted mt-2" id="day-info" aria-live="polite">${recent ? `${recent.key} · ${dur(recent.minutes)} played` : "No recent activity"}</p>
    ${length>=14 ? `<p class="week small">Last 7 days · ${dur(current.minutes)}${change(current.minutes,previous.minutes)} · ${unit(f0(current.fps)," FPS")}${change(current.fps,previous.fps)}<span class="muted"> vs previous week</span></p>` : ""}
    </section>
    <section class="panel"><div class="section-head"><h2>Personal bests</h2><span class="small muted">Average FPS · ${RANGE_NAMES[state.days]}</span></div>
    <div class="best-list">${best.map(m=>`<a href="${matchLink(m)}">${gameArtwork(artwork.get(m.game) || m)}<span>${esc(m.game)}<small>${esc(m.pc)} · ${day(m.start)}</small></span><b>${f0(m.fps_avg)}</b></a>`).join("") || "No FPS data"}</div></section>
  </div>`;
}

function bindDashboard() {
  document.querySelectorAll(".heat button").forEach(b => {
    b.onclick = b.onfocus = b.onmouseenter = () => { document.getElementById("day-info").textContent = b.title; };
  });
  const list = document.querySelector("#my-metrics .stats"), edit = document.getElementById("customise");
  if (!list || !edit) return;
  const key = `cards-${list.children.length}`, layout = preference(key,{}), original = [...list.children];
  let cards = [...original];
  const apply = () => {
    cards.forEach(card => list.append(card));
    const count = cards.filter(c=>!c.hidden).length;
    list.className = `stats of${count}`;
    list.hidden = !count;
  };
  if (Array.isArray(layout.order) && layout.order.length===cards.length && new Set(layout.order).size===cards.length && layout.order.every(i=>Number.isInteger(i)&&original[i])) {
    cards = layout.order.map(i=>original[i]);
    original.forEach((c,i)=>c.hidden = layout.hidden?.includes?.(i) || false);
  }
  apply();
  edit.onclick = () => {
    const dialog = document.createElement("dialog");
    dialog.className = "modal card-editor";
    dialog.innerHTML = `<h2>Edit cards</h2><p>Drag to reorder or use the arrows. Saved in this browser.</p>
      <div class="edit-rows"></div><form method="dialog" class="modal-actions"><button type="button" class="btn">Restore defaults</button><button class="btn primary">Done</button></form>`;
    document.body.append(dialog);
    const box = dialog.querySelector(".edit-rows");
    const save = () => {
      apply();
      store(key,JSON.stringify({order:cards.map(c=>original.indexOf(c)),hidden:original.flatMap((c,i)=>c.hidden?[i]:[])}));
    };
    let source;
    const move = (from,to) => {
      if (from==null || to<0 || to>=cards.length) return;
      cards.splice(to,0,cards.splice(from,1)[0]); save(); draw();
      box.children[to].querySelector("input").focus();
    };
    function draw() {
      box.replaceChildren();
      cards.forEach((card,i)=>{
        const name=esc(card.querySelector("dt").textContent.trim()), row=document.createElement("div");
        row.draggable=true;
        row.innerHTML=`<label><input type="checkbox" ${card.hidden?"":"checked"}> ${name}</label>
          <button class="btn" aria-label="Move ${name} up" ${i?"":"disabled"}>↑</button>
          <button class="btn" aria-label="Move ${name} down" ${i===cards.length-1?"disabled":""}>↓</button>`;
        row.querySelector("input").onchange=e=>{card.hidden=!e.target.checked;save();};
        row.querySelectorAll("button").forEach((b,j)=>b.onclick=()=>move(i,i+(j?1:-1)));
        row.ondragstart=e=>{source=i;e.dataTransfer.setData("text/plain",String(i));};
        row.ondragover=e=>e.preventDefault();
        row.ondrop=e=>{e.preventDefault();move(source,i);source=null;};
        row.ondragend=()=>{source=null;};
        box.append(row);
      });
    }
    dialog.querySelector("form button").onclick=()=>{cards=[...original];cards.forEach(c=>c.hidden=false);save();draw();};
    dialog.onclose=()=>dialog.remove();
    draw();dialog.showModal();
  };
}
