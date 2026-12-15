"use strict";
// Representative hosting locations. No IP or player coordinates go to an external map service.
const REGION_CENTRES = {
  "sydney":[151,-34], "alexandria, au":[151,-34],"melbourne":[145,-38],"port melbourne":[145,-38],
  "singapore":[104,1],"tokyo":[140,36],"shinagawa-ku":[140,36],"osaka":[135,35],"seoul":[127,38],
  "taiwan":[121,24],"hong kong":[114,22],"bangkok":[101,14],"jakarta":[107,-6],
  "delhi":[77,29],"noida":[77,29],"mumbai":[73,19],"bangalore":[78,13],
  "dubai":[55,25],"dammam":[50,26],"doha":[52,25],"tel aviv":[35,32],"rosh haayin":[35,32],
  "johannesburg":[28,-26],"isando gauteng":[28,-26],"amsterdam":[5,52],"netherlands":[5,52],
  "frankfurt":[9,50],"berlin":[13,53],"belgium":[4,51],"london":[0,51],"swinton":[-2,53],
  "paris":[2,49],"aubervilliers":[2,49],"madrid":[-4,40],"milan":[9,45],"turin":[8,45],
  "warsaw":[21,52],"stockholm":[18,59],"spanga":[18,59],"finland":[26,62],"zurich":[9,47],
  "sao paulo":[-47,-24],"osasco":[-47,-24],"santiago":[-71,-33],"queretaro":[-100,21],"santiago de queretaro":[-100,21],
  "montreal":[-74,46],"toronto":[-79,44],"chicago":[-88,42],"dallas":[-97,33],"atlanta":[-84,34],
  "los angeles":[-118,34],"santa clara":[-122,37],"miami":[-80,26],"honolulu":[-158,21],"piscataway":[-74,41],
  "las vegas":[-115,36],"salt lake city":[-112,41],"oregon":[-121,44],"iowa":[-94,42],"northern virginia":[-78,39],
  "south carolina":[-81,34],"kansas city":[-95,39],"elk grove village":[-88,42],"maryland heights":[-90,39],"eagan":[-93,45]
};
function regionLocation(name) {
  const key=name.trim().toLowerCase(), city=key.split(",")[0];
  return Object.hasOwn(REGION_CENTRES,key) ? REGION_CENTRES[key] : Object.hasOwn(REGION_CENTRES,city) ? REGION_CENTRES[city] : null;
}
const serverTagKey = (game,ip) => JSON.stringify([game,ip]);
const serverTag = (game,ip) => preference("serverNotes",{})[serverTagKey(game,ip)] || {};
function serverName(s) {
  const tag = serverTag(s.game,s.server_ip);
  return `${tag.star ? "★ " : ""}${tag.name ? `${esc(tag.name)}<span class="sub">${esc(s.server_ip)}</span>` : esc(s.server_ip)}`;
}
function serverEditor(s) {
  const tag = serverTag(s.game,s.server_ip);
  return `<details class="panel mb-4"><summary>${tag.star ? "★ Favourite" : "Save server"}${tag.name ? " · "+esc(tag.name) : ""}</summary>
    <form class="form-stack mt-3" id="host-tag"><label class="check"><input type="checkbox" name="star" ${tag.star?"checked":""}>Favourite</label>
    <label class="form-field">Display name<input name="alias" maxlength="64" value="${esc(tag.name)}"></label>
    <label class="form-field">Notes<textarea name="memo" maxlength="800">${esc(tag.note)}</textarea></label>
    <div class="controls"><button class="btn primary">Save on this device</button><button type="button" class="btn">Remove</button></div></form></details>`;
}
function bindServerEditor(s) {
  const form = document.getElementById("host-tag");
  function save(value) {
    const tags=preference("serverNotes",{}), key=serverTagKey(s.game,s.server_ip);
    if (value) tags[key]=value; else delete tags[key];
    store("serverNotes",JSON.stringify(tags)); refresh();
  }
  form.onsubmit=e=>{e.preventDefault();save({star:form.elements.star.checked,name:form.elements.alias.value.trim(),note:form.elements.memo.value.trim()});};
  form.querySelector('[type="button"]').onclick=()=>save(null);
}
function serverEvidence(a) {
  const level = a.status==="insufficient" ? "Limited" : a.loss_matches >= 5 && a.sessions >= 3 && a.compared_sessions >= 2 ? "Strong" : "Some";
  return `${level} evidence · ${plural(a.sessions,"session")}`;
}
function regionPanel(d) {
  const rows=[...d.regions].sort((a,b)=>b.count-a.count), placed=new Set();
  const cards = rows.map(r=>{
    const net=r.network_metrics, name=r.region || "Unknown";
    return `<button type="button" class="region-choice" data-area="${esc(name)}" data-game="${esc(r.game)}">
      <span><b>${regionLabel(name)}</b><small>${esc(r.game)} · ${plural(r.count,"match","matches")}</small></span>
      <span><b>${pingText(net.ping_ms,net.ping_estimated)}</b><small>${r.rated ? `${r.rough}/${r.rated} unstable` : "Unrated"}</small></span></button>`;
  });
  const pins = rows.map(r=>{
    const name=r.region, point=regionLocation(name || "");
    if(!point || placed.has(name)) return "";
    placed.add(name);
    const group=rows.filter(g=>g.region===name), rated=group.reduce((n,g)=>n+g.rated,0), rough=group.reduce((n,g)=>n+g.rough,0);
    const label=`${name} · ${group.map(g=>`${g.game} ${pingText(g.network_metrics.ping_ms,g.network_metrics.ping_estimated)}`).join(", ")} · ${rated ? `${rough}/${rated} unstable` : "Unrated"}`;
    return `<button class="map-pin ${rated ? rough ? "has-lag":"rated" : ""}" style="left:${(point[0]+180)/3.6}%;top:${(85-point[1])/1.45}%" type="button" data-area="${esc(name)}" title="${esc(label)}" aria-label="${esc(label)}"></button>`;
  }).join("");
  return `<section class="panel region-overview mb-4">
    <div class="section-head"><h2>Hosting regions</h2><span class="muted small">Select a region to filter · ~ estimated ping</span></div>
    <div class="atlas">${pins ? `<div><div class="land">${pins}</div><p id="pin-note" class="muted small" aria-live="polite">Approximate locations · Green for no unstable ratings, amber for one or more, grey for unrated.</p></div>` : ""}
    <div class="region-list">${cards.join("")}</div></div>
    ${placed.size<new Set(rows.map(r=>r.region)).size ? '<p class="muted small mt-2">Unmapped locations are listed without pins.</p>' : ""}</section>
    ${historyPanel(d.history)}`;
}
function bindRegions(d) {
  document.querySelectorAll("[data-area]").forEach(b=>{
    b.onclick=()=>{state.region=b.dataset.area;if(b.dataset.game)state.game=b.dataset.game;refresh();};
    if(b.title) b.onfocus=b.onmouseenter=()=>{document.getElementById("pin-note").textContent=b.title;};
  });
  bindConnectionHistory(d.history);
}
const HISTORY_METRICS = {ping_ms:"Ping (ms)",loss_pct:"Packet loss (%)",spikes:"Lag spikes per match"};
function historyPanel(rows) {
  const entries=Object.entries(HISTORY_METRICS).filter(([key])=>rows.some(r=>isNum(r[key])));
  if (!entries.length) return "";
  return `<section class="panel mb-4"><div class="section-head"><h2>Connection history</h2>
    <select id="history-metric" aria-label="Connection metric">${options(entries,entries[0][0])}</select></div>
    <p class="muted small">One point per match · Select a point to open its recording.</p>
    <div id="history-graph" class="chart" role="img" aria-label="Connection history by match"></div></section>`;
}
function bindConnectionHistory(rows) {
  const picker=document.getElementById("history-metric");
  if(!picker) return;
  let plot;
  function draw() {
    const key=picker.value;
    if(plot) dropChart(plot);
    const split = key==="ping_ms" && rows.some(r=>r.ping_estimated);
    const series = (split ? [false,true] : [false]).map(estimated=>line(
      estimated ? "Estimated ping" : HISTORY_METRICS[key], rows.map(r=> split && !!r.ping_estimated!==estimated ? null : r[key] ?? null),
      estimated?1:0,{showSymbol:true,showAllSymbol:true,smooth:false,connectNulls:false,sampling:"none"}));
    plot=chart("history-graph",series,{x:categories(rows.map(r=>when(r.start))),fromZero:true,digits:key==="loss_pct"?2:0});
    plot.on("click",e=>{if(rows[e.dataIndex]) location.hash=matchLink(rows[e.dataIndex]);});
  }
  picker.onchange=draw;draw();
}
