"use strict";
// Before/after comparisons use actual observations, never a zero for an absent metric.
const REVIEW_METRICS = [
  ["fps_avg","Average FPS","",1], ["fps_1pct_low","1% low"," FPS",1],["fps_01pct_low","0.1% low"," FPS",1],
  ["pm_pc_latency_ms_avg","PC latency"," ms",-1], ["gpu_hotspot_max","GPU hotspot peak","°C",0],
  ["cpu_temp_max","CPU peak","°C",0], ["gpu_power_avg","GPU power"," W",0],["cpu_power_avg","CPU power"," W",0]
];
const hardwareLabel = m => [m.gpu,m.cpu].filter(revisionKnown).join(" / ");
const revisionKnown = v => v && !/^(unknown|not recorded|unlabelled)$/i.test(v);
function changePoints(rows,mode) {
  const sorted = [...rows].sort((a,b)=>a.start-b.start), groups=[];
  for (const row of sorted) {
    const keys = mode === "driver" ? ["gpu_driver"] : ["gpu","cpu"];
    const known = keys.filter(k=>revisionKnown(row[k]));
    if (!known.length) continue;
    const last = groups.at(-1);
    // A newly detected (or missing) component alone is not a hardware change.
    if (!last || known.some(k=>last.parts[k] && last.parts[k]!==row[k])) groups.push({parts:{},rows:[]});
    const group = groups.at(-1);
    for (const key of known) group.parts[key] = row[key];
    group.label = mode==="driver" ? row.gpu_driver : hardwareLabel(group.parts);
    group.rows.push(row);
  }
  return groups.slice(1).map((group,i)=>({id:String(group.rows[0].id), before:groups[i].rows, after:group.rows,
    title:`${day(group.rows[0].start)} · ${groups[i].label} → ${group.label}`})).reverse();
}

function reviewChange(left, right, key, direction) {
  const values = rows=>rows.map(r=>r[key]).filter(isNum).sort((a,b)=>a-b);
  const a=values(left), b=values(right);
  const median = v=>v.length ? (v[Math.floor((v.length-1)/2)]+v[Math.floor(v.length/2)])/2 : null;
  const from=median(a), to=median(b);
  const pct = from>0 && isNum(to) ? (to-from)*100/from : null;
  const separated = a.at(-1)<b[0] || b.at(-1)<a[0];
  const clear = direction && Math.min(a.length,b.length)>=3 && Math.abs(pct)>=8 && separated;
  return {from,to,pct,n:a.length,m:b.length,trend: clear ? (pct*direction>0 ? "Improvement" : "Regression") : ""};
}

function reviewResults(before,after,mode) {
  if (!before.length || !after.length) return `<p class="empty">Choose two sets with recorded data.</p>`;
  const included = new Set(after);
  if (before.some(m=>included.has(m))) return `<p class="note">Choose different recordings or non-overlapping date ranges.</p>`;
  const both=[...before,...after];
  const fields = [["pc","PC"],["gpu_driver","driver"],["gpu","GPU"],["cpu","CPU"],["version","game version"],["profile","tuning"],["session_kind","recording type"],["display_config","output settings"]];
  const differences = fields.filter(([key])=>new Set(both.map(m=>m[key])).size>1);
  const other=differences.filter(([k])=>!(mode==="driver" && k==="gpu_driver" || mode==="hardware" && ["gpu","cpu"].includes(k)));
  const unknown=fields.filter(([key])=>both.some(m=>!revisionKnown(m[key]))).map(([,label])=>label);
  const summary=(label,rows)=>`<div><h3>${label} · ${plural(rows.length,"recording")}</h3>
    <p class="muted small">${day(rows[0].start)}${rows.length===1 ? ` · ${clock(rows[0].start)}` : day(rows[0].start)!==day(rows.at(-1).start) ? ` – ${day(rows.at(-1).start)}` : ""}</p>
    <p>${esc([...new Set(rows.map(hardwareLabel).filter(Boolean))].join(" · ") || "Hardware not recorded")}</p>
    <p class="muted small">Driver ${esc([...new Set(rows.map(m=>m.gpu_driver || "unknown"))].join(", "))}</p>
    <details><summary>View recordings</summary>${rows.map(m=>`<p><a href="${matchLink(m)}">${esc(m.pc)} · ${when(m.start)} · ${unit(f0(m.fps_avg)," FPS")}</a></p>`).join("")}</details></div>`;
  return `<div class="review-pair">${summary("Before",before)}${summary("After",after)}</div>
    ${other.length ? `<p class="note">Also different or mixed across these recordings · ${other.map(([,k])=>k).join(", ")}. Individual effects can’t be separated.</p>` : ""}
    ${unknown.length ? `<p class="small muted mb-2">Incomplete details · ${unknown.join(", ")}.</p>` : ""}
    <div class="review-metrics"><div><b>Median</b><b>Before</b><b>After</b><b>Change</b></div>
    ${REVIEW_METRICS.map(([key,name,u,dir])=>{
      const r=reviewChange(before,after,key,dir);
      const cell=(v,n)=>`<span>${unit(f1(v),u)}<small>${plural(n,"sample")}</small></span>`;
      return `<div><b>${name}</b>${cell(r.from,r.n)}${cell(r.to,r.m)}
        <span class="${r.trend==="Improvement"?"better":r.trend?"worse":""}">${r.pct==null?"–":`${r.pct>0?"+":""}${f1(r.pct)}%`}<small>${r.trend}</small></span></div>`;
    }).join("")}</div>
    <p class="muted small mt-3">Each recording counts once. An improvement or regression needs at least three readings per side, no overlap in the measured ranges and an 8% median change. This describes the sample and cannot establish the cause.</p>`;
}

async function viewReview() {
  const fields="start,game,pc,session_kind,gpu,cpu,gpu_driver,profile,version,display_config,"+REVIEW_METRICS.map(m=>m[0]).join(",");
  const {matches}=await api(`/api/matches?${new URLSearchParams({fields,days:"all",summary:"1"})}`);
  matches.reverse();
  const games=[...new Set(matches.map(r=>r.game))].sort(), pcs=[...new Set(matches.map(r=>r.pc))].sort();
  const select=(name,label,values,current)=>`<label>${label}<select name="${name}">${options(values.map(v=>Array.isArray(v)?v:[v,v]),current)}</select></label>`;
  return {title:"Before and after",page:"compare",html:`${pageHead("Before and after","Choose recordings or dates from all history. Driver and hardware changes use one PC.")}${compareTabs("review")}
    ${matches.length ? `<section class="panel review-panel"><div class="controls" id="review-input">
      ${select("mode","Compare", [["single","Two recordings"],["dates","Date ranges"],["driver","Driver update"],["hardware","Hardware change"]])}
      ${select("game","Game",games,state.game || matches.at(-1).game)}
      ${select("pc","PC",[["","All PCs"],...pcs],state.pc)}
      <div id="review-picks" class="controls"></div></div>
      <div id="review-output" class="mt-4"></div>
      <form id="save-review" class="controls mt-4"><label>Comparison name<input name="title" required maxlength="60" placeholder="e.g. New GPU"></label><button class="btn primary">Save comparison</button></form>
      </section><section class="panel mt-4"><h2>Saved on this device</h2><div id="saved-reviews"></div></section>` : nothing("No recordings yet.")}`,
    mount() {
      if (!matches.length) return;
      const root=document.getElementById("review-input"), picks=document.getElementById("review-picks"), out=document.getElementById("review-output");
      const input=k=>root.querySelector(`[name="${k}"]`);
      const settings=()=>Object.fromEntries([...root.querySelectorAll("select,input")].map(el=>[el.name,el.value]));
      const saved=preference("savedReviews",[]);
      const form=document.getElementById("save-review");
      function draw(restore={}) {
        const {mode,game,pc}=settings();
        const changes=mode==="driver" || mode==="hardware";
        const available=matches.filter(m=>m.game===game);
        const pcPick=input("pc");
        const devices=[...new Set(available.map(r=>r.pc))];
        pcPick.innerHTML=options([...(changes?[]:[["","All PCs"]]),...devices.map(v=>[v,v])],restore.pc ?? pc);
        const rows=available.filter(m=>!pcPick.value || m.pc===pcPick.value);
        const pairs=changes?changePoints(rows,mode):[];
        const date=row=>localDay(new Date(row.start*1000));
        const dateInput=(key,label,value)=>`<label>${label}<input type="date" name="${key}" value="${value}"></label>`;
        if (mode==="single") {
          const choices=[...rows].reverse().map(m=>[String(m.id),`${when(m.start)} · ${m.pc} · ${unit(f0(m.fps_avg)," FPS")}`]);
          picks.innerHTML=select("before","Before",choices,choices[1]?.[0])+select("after","After",choices,choices[0]?.[0]);
        } else if (changes) {
          picks.innerHTML=pairs.length ? select("change","Change",pairs.map(p=>[p.id,p.title])) : "";
        } else if(rows.length) {
          const days=[...new Set(rows.map(date))], middle=Math.max(1,Math.floor(days.length/2));
          picks.innerHTML=dateInput("a","Before from",days[0])+dateInput("b","Through",days[middle-1])+dateInput("c","After from",days[middle]||days[0])+dateInput("d","Through",days.at(-1));
        }
        for (const el of picks.querySelectorAll("select,input")) if(Object.hasOwn(restore,el.name))el.value=restore[el.name];
        function update() {
          const v=settings(), pair=pairs.find(p=>p.id===v.change);
          const left = changes ? pair?.before : rows.filter(m=>mode==="single" ? String(m.id)===v.before : v.a && v.b && date(m)>=v.a && date(m)<=v.b);
          const right = changes ? pair?.after : rows.filter(m=>mode==="single" ? String(m.id)===v.after : v.c && v.d && date(m)>=v.c && date(m)<=v.d);
          if (mode==="dates" && v.a<=v.d && v.c<=v.b) {
            out.innerHTML='<p class="note">Choose non-overlapping date ranges.</p>';
          } else out.innerHTML=changes && !pair ? '<p class="muted">No recorded change for this game and PC. Try another selection.</p>' : reviewResults(left,right,mode);
          form.hidden=!out.querySelector(".review-pair");
        }
        picks.onchange=update;update();
      }
      function renderSaved() {
        const area=document.getElementById("saved-reviews");
        area.innerHTML=saved.map((s,i)=>`<div class="section-head mt-2"><button class="text-btn" data-open="${i}">${esc(s.title)}</button><button class="btn" data-remove="${i}">Remove</button></div>`).join("")||'<p class="muted">No saved comparisons.</p>';
        area.querySelectorAll("[data-open]").forEach(b=>b.onclick=()=>{
          const v=saved[b.dataset.open].settings;
          if (!games.includes(v.game) || (v.pc && !matches.some(m=>m.game===v.game&&m.pc===v.pc))) {
            out.textContent="Saved recordings are no longer available.";form.hidden=true;return;
          }
          input("game").value=v.game; input("mode").value=v.mode;
          draw(v);root.scrollIntoView({block:"center"});
        });
        area.querySelectorAll("[data-remove]").forEach(b=>b.onclick=()=>{saved.splice(+b.dataset.remove,1);persist();});
      }
      const persist=()=>{store("savedReviews",JSON.stringify(saved));renderSaved();};
      form.onsubmit=e=>{
        e.preventDefault();
        const title=form.elements.title.value.trim();if(!title)return;
        saved.unshift({title,settings:settings()});persist();form.reset();
      };
      root.querySelectorAll(":scope > label select").forEach(el=>el.onchange=()=>draw());
      draw();renderSaved();
    }};
}
