const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const path = require('node:path');
// The dashboard's own scripts, in the order index.html loads them.
const appSource = () => [...fs.readFileSync(path.join(__dirname, '../static/index.html'), 'utf8').matchAll(/<script src="\/(js\/[^"]+)"/g)]
  .map((m) => fs.readFileSync(path.join(__dirname, '../static', m[1]), 'utf8')).join('\n');
const context = vm.createContext({ PlayScopeLocations: require("../static/locations.js"), localStorage: { getItem: () => null }, URLSearchParams, Intl });
vm.runInContext(appSource(), context);
const run = (expression) => vm.runInContext(expression, context);
const json = (expression) => JSON.parse(JSON.stringify(run(expression)));

test('a failed startup script offers a reload while unrelated image failures do not', () => {
  let onError, button, reloaded = false;
  const startup = { append: el => { button = el; }, setAttribute: () => {} };
  vm.runInNewContext(fs.readFileSync(path.join(__dirname, '../static/js/startup.js'), 'utf8'), {
    window: { addEventListener: (name, handler, capture) => {
      assert.equal(name, 'error');
      assert.equal(capture, true);
      onError = handler;
    } },
    document: { getElementById: id => id === 'startup' ? startup : null, createElement: tagName => ({ tagName }) },
    location: { reload: () => { reloaded = true; } },
  });
  onError({ target: { tagName: 'IMG' } });
  assert.equal(button, undefined);
  onError({ target: { tagName: 'SCRIPT' } });
  assert.equal(button.tagName, 'button');
  assert.equal(button.textContent, 'Reload dashboard');
  button.onclick();
  assert.equal(reloaded, true);
});

test('only visible Live pages renew viewing interest, including PC selection before data arrives', async () => {
  const calls = [];
  const sandbox = vm.createContext({ PlayScopeLocations: require("../static/locations.js"), localStorage: { getItem: () => null }, URLSearchParams, Intl,
    document: { hidden: false }, location: { hash: '#/live/Living%20room' }, AbortSignal,
    fetch: async (url, options) => { calls.push([url, JSON.parse(options.body).pc]); return { ok: true }; } });
  vm.runInContext(appSource(), sandbox);
  const exec = (code) => vm.runInContext(code, sandbox);
  await exec('watchLive()');
  await exec('document.hidden = true; watchLive()');
  await exec('document.hidden = false; location.hash = "#/overview"; watchLive()');
  await exec('location.hash = "#/live"; state.pc = "Bedroom"; watchLive()');
  await exec('state.pc = ""; watchLive()');
  await exec('location.hash = "#/gpu/gpu_power_avg/live%3ALiving%20room"; watchLive()');
  await exec('location.hash = "#/cpu/cpu_temp_avg"; watchLive()');
  assert.deepEqual(calls, [['/api/live/watch', 'Living room'], ['/api/live/watch', 'Bedroom'], ['/api/live/watch', ''], ['/api/live/watch', 'Living room']]);
  await exec('fetch = async () => { throw new Error("offline") }; watchLive()');
});

test('hardware graphs separate PCs and keep missing readings as gaps, including measured zero', () => {
  assert.deepEqual(json('hardwareHistory([{pc:"B",start:3,gpu_power_avg:0},{pc:"A",start:2,gpu_power_avg:null},{pc:"A",start:1,gpu_power_avg:150}], metricSpec("gpu_power_avg"))'), [
    {pc:'B',recordings:[{pc:'B',start:3,gpu_power_avg:0}],data:[[3000,0]]},
    {pc:'A',recordings:[{pc:'A',start:1,gpu_power_avg:150},{pc:'A',start:2,gpu_power_avg:null}],data:[[1000,150],[2000,null]]}
  ]);
});
test('hardware values use measured duration for averages and real maxima for peaks', () => {
  const rows = '[{minutes:1,gpu_power_avg:100,gpu_hotspot_max:70},{minutes:3,gpu_power_avg:200,gpu_hotspot_max:90},{minutes:40,gpu_power_avg:null}]';
  assert.equal(run(`hardwareValue(${rows},null,metricSpec("gpu_power_avg"))`),175);
  assert.equal(run(`hardwareValue(${rows},null,metricSpec("gpu_hotspot_max"))`),90);
  assert.equal(run('hardwareValue([], {gpu_power:[null,0,100]}, metricSpec("gpu_power_avg"))'),50);
  assert.equal(run('hardwareValue([], {}, metricSpec("gpu_power_avg"))'),null);
  assert.equal(run('hardwareValue([{stutter_gpu:2,minutes:1},{stutter_gpu:8,minutes:3}], null, metricSpec("stutter_gpu"))'),10);
  assert.equal(run('metricSpec("gpu_voltage_avg").unit'),'V');
  assert.equal(run('metricSpec("cpu_temp_max").source'),'cpu_temp');
  assert.equal(run('metricSpec("fps_1pct_low").source'),null); // no invented per-second percentile
});
test('hardware metric discovery includes live readings, excludes inventory and preserves unavailable deep links', () => {
  assert.deepEqual(json('hardwareMetrics("cpu",[{cpu_cores:8,cpu_threads:16,cpu_temp_avg:50,gpu_power_avg:200}],{cpu_clock_eff:[4200],ram_load:[30]},"cpu_power_avg").map((m)=>m.key)'), ['cpu_clock_eff_avg','cpu_power_avg','cpu_temp_avg','ram_load_avg']);
  assert.deepEqual(json('hardwareMetrics("gpu",[],{fps:[0],gpu_fan_pct:[50]},"gpu_memory_temp_avg").map((m)=>m.key)'), ['fps_avg','gpu_fan_pct_avg','gpu_memory_temp_avg']);
});
test('overview cards link to their exact metric and CPU sub-readings have their own destinations', () => {
  const html = run('summaryStats({count:1,match_count:1},null,[],true)');
  for(const path of ['#/gpu/fps_avg','#/gpu/gpu_hotspot_max','#/gpu/gpu_power_avg','#/cpu/cpu_temp_max','#/cpu/cpu_power_avg','#/cpu/pm_pc_latency_ms_avg','#/metrics/network/lost_per_hour']) assert.ok(html.includes(path),path);
  assert.ok(!run('summaryStats({},null)').includes('metric-link'));
});

test('rates read as how often something happened', () => {
  assert.deepEqual(json('[null, 0, 400, 50, 60, 2].map(every)'), ['–', 'none', 'every 9s', 'every 1m 12s', 'every 1m', 'every 30m']);
  assert.equal(run('perHour(5, 0)'), null);
});
test('a short or unrated match is not called smooth', () => {
  assert.ok(!run('rating(null)').includes('Smooth'));
  assert.ok(run('rating("rough")').includes('Unstable'));
});
test('trend breaks after a session gap, using match end rather than start', () => {
  assert.deepEqual(json('trendPoints([[1000,200,150,5000],[6000,210,160,6500],[10000,190,140,10500]],1,2700)'),
    [[1000000, 200], [6000000, 210], [6500001, null], [10000000, 190]]);
});
test('game charts space matches evenly by default and can show elapsed time', () => {
  const g = '{trend:[[1000,200,150,1100],[200000,210,160,200100]]}';
  assert.equal(run(`gameTrend(${g},45,"matches").x.data.length`), 2);
  assert.equal(run(`gameTrend(${g},45,"time").series[0].data[1][1]`), null);
});
test('live data keeps the seconds held, adds the new ones and drops the oldest', () => {
  assert.deepEqual(json('appendSeries({t:[1,2,3],fps:[10,20,30],old:[1,1,1]}, {t:[4],fps:[40],gpu:[7]}, 2)'),
    { t: [2, 3, 4], fps: [20, 30, 40], old: [1, 1, null], gpu: [null, null, 7] });
  assert.deepEqual(json('appendSeries({}, {t:[1],fps:[5]}, 0)'), { t: [1], fps: [5] });
});
test('missing values sort last in both directions', () => {
  assert.deepEqual(json('[true,false].map((asc) => sortRows([null,2,1].map((v) => ({v})), (r) => r.v, asc).map((r) => r.v))'), [[1, 2, null], [2, 1, null]]);
});
test('baseline defaults to stock and recovers when filtered out', () => {
  assert.equal(run('pickBaseline("profile", [{name:"undervolt"},{name:"stock"}]).name'), 'stock');
  assert.equal(run('pickBaseline("profile", [{name:"undervolt"}]).name'), 'undervolt');
});
test('compare opens on the game with something to compare', () => {
  assert.equal(run('gameToCompare({games:["A","B"],rows:[{game:"A",count:50},{game:"B",count:2},{game:"B",count:2}]})'), 'B');
});
test('names from the database are escaped in text and links', () => {
  assert.ok(run('pcFacts({cpu:"<script>"})').includes('&lt;script&gt;'));
  assert.ok(run('findingText({game:"<img src=x>",region:"R",count:3,finding:{region:"S",count:3}})').includes('&lt;img src=x&gt;'));
  assert.ok(run('verdict({status:"insufficient",label:"<script>"})').includes('&lt;script&gt;'));
  assert.deepEqual(json('parseHash(href("match", "5~Living room/2"))'), { page: 'match', args: ['5~Living room/2'] });
});
test('fans are shown by their own names, without the chip, and the graphics card fan only once', () => {
  const m = { gpu: 'RX 9070 XT', gpu_fan_rpm_avg: 900, fan_1_name: 'Nuvoton NCT6701D / Chassis', fan_1_rpm_avg: 800, fan_2_name: 'Nuvoton NCT6701D / Chipset / Disk', fan_2_rpm_max: 1200,
    fan_3_name: 'RX 9070 XT / GPU Fan', fan_3_rpm_avg: 900, fan_4_rpm_avg: 700 };
  const names = (x) => json(`((m) => fans(m).map((i) => fanName(m, i)))(${JSON.stringify(x)})`);
  assert.deepEqual(names(m), ['Chassis', 'Chipset / Disk', 'Fan 4']);
  assert.deepEqual(names({ ...m, gpu_fan_rpm_avg: null }), ['Chassis', 'Chipset / Disk', 'GPU Fan', 'Fan 4']);
  assert.deepEqual(names({ fan_1_name: 'A / Fan #1', fan_1_rpm_avg: 600, fan_2_name: 'B / Fan #1', fan_2_rpm_avg: 650 }), ['A / Fan #1', 'B / Fan #1']);
});
test('fan headers with nothing connected are not listed', () => {
  const m = { fan_1_name: 'Nuvoton NCT6701D / CPU', fan_1_rpm_avg: 950, fan_1_rpm_max: 1100, fan_2_name: 'Nuvoton NCT6701D / Fan #2', fan_2_rpm_avg: 0, fan_2_rpm_max: 0,
    fan_3_name: 'Nuvoton NCT6701D / Fan #3', fan_4_name: 'Nuvoton NCT6701D / Pump', fan_4_rpm_avg: 0, fan_4_rpm_max: 2400 };
  assert.deepEqual(json(`fans(${JSON.stringify(m)})`), [1, 4]);
});
test('a PC that is playing its first match is listed before the match is saved', () => {
  assert.deepEqual(json('mergePcs([{name:"A"}], [{name:"A",now:{t:1}},{name:"B",now:{t:2}}]).map((p) => p.name)'), ['A', 'B']);
});
test('charts have one y axis, and a legend only when there is more than one series', () => {
  assert.equal(run('Array.isArray(chartOption([line("a",[],0)]).yAxis)'), false);
  assert.deepEqual(json('[chartOption([line("a",[],0)]).legend.show, chartOption([line("a",[],0),line("b",[],1)]).legend.show]'), [false, true]);
});
test('theme changes update mounted chart colours without replacing data or zoom', () => {
  const result = json(`(() => {
    const original = INK;
    let patch;
    const before = { toolbox: [{ feature: { dataZoom: {} } }], series: [line("FPS", [100, 120], 0), bar("Low", [80, 90], 1)] };
    charts = [{ getOption: () => before, setOption: (v) => { patch = v; } }];
    globalThis.document = { documentElement: {} };
    globalThis.getComputedStyle = () => ({ getPropertyValue: (k) => ({
      "--s1": "blue", "--s2": "orange", "--muted": "grey", "--inactive": "slategrey", "--line": "silver", "--text": "black", "--raised": "white"
    })[k] || "green" });
    updateAppearance();
    const result = { line: patch.series[0].lineStyle.color, bar: patch.series[1].itemStyle.color,
      tooltip: patch.tooltip.backgroundColor, inactive: patch.legend.inactiveColor, brush: patch.toolbox.feature.dataZoom.brushStyle.color, keys: Object.keys(patch), seriesKeys: Object.keys(patch.series[0]) };
    charts = []; INK = original;
    delete globalThis.document; delete globalThis.getComputedStyle;
    return result;
  })()`);
  assert.equal(result.line, 'blue');
  assert.equal(result.bar, 'orange');
  assert.equal(result.tooltip, 'white');
  assert.equal(result.inactive, 'slategrey');
  assert.equal(result.brush, 'silver');
  assert.ok(!result.keys.includes('dataZoom'));
  assert.ok(!result.seriesKeys.includes('data'));
});
test('servers worth attention come first and missing ping is not a penalty', () => {
  assert.ok(run('serverConcern({count:5,assessment:{priority:3},flag_reasons:[]}) > serverConcern({count:900,assessment:{priority:1},flag_reasons:["x"]})'));
});
test('the Connect link carries scoped proxy settings', () => {
  const c = '{url:"http://nas:3060/api/ingest",org:"my home",bucket:"hopwatch",token:"a+b/c=="}';
  assert.equal(run(`connectLink(${c})`), 'playscope://connect?url=http%3A%2F%2Fnas%3A3060%2Fapi%2Fingest&org=my%20home&bucket=hopwatch&token=a%2Bb%2Fc%3D%3D');
  assert.ok(run(`connectLink(${c}, "http://nas:3060")`).endsWith('&dashboard=http%3A%2F%2Fnas%3A3060'));
});

test('upload tokens become labelled groups on small screens, like other tables', () => {
  const html = run(`tokenListHtml([{ id: "a", label: "Alex’s <PC>", pc: "", last_used_at: null, revoked_at: null }, { id: "b", label: "Old", pc: "Old PC", last_used_at: null, revoked_at: 5 }])`);
  assert.ok(html.startsWith('<div class="table in-panel') && html.endsWith('</table></div>'));
  for (const name of ['Label', 'PC pin', 'Last used', 'Status']) {
    assert.ok(html.includes(`<th class="l">${name}</th>`), name);
    assert.equal(html.split(`<td class="l" data-label="${name}">`).length - 1, 2, name);
  }
  assert.ok(html.includes('Alex’s &lt;PC&gt;'));
  assert.equal(html.split('token-revoke').length - 1, 1); // none for a revoked token
  assert.ok(html.includes('<td></td></tr>')); // which leaves no gap in its group
});

test('copying works when the dashboard is opened over HTTP, where browsers have no clipboard API', async () => {
  const log = [], button = { focus: () => log.push('focus') };
  const box = { style: {}, setAttribute() {}, select: () => log.push(`select ${box.value}`), remove: () => log.push('remove') };
  let works = true;
  const sandbox = vm.createContext({ PlayScopeLocations: require("../static/locations.js"), localStorage: { getItem: () => null }, URLSearchParams, Intl });
  vm.runInContext(appSource(), sandbox);
  sandbox.navigator = {};
  sandbox.document = { activeElement: button, createElement: () => box, body: { append() {} }, execCommand: (what) => { log.push(what); return works; } };
  const copy = () => vm.runInContext('copyText("playscope://connect")', sandbox);
  await copy();
  assert.deepEqual(log, ['select playscope://connect', 'copy', 'remove', 'focus']);
  works = false;
  await assert.rejects(copy());
  // Over HTTPS the browser's own clipboard is used.
  let copied = '';
  sandbox.navigator.clipboard = { writeText: async (text) => { copied = text; } };
  await copy();
  assert.equal(copied, 'playscope://connect');
});
test('the first install directs users to verify the GitHub attestation before elevation', () => {
  const html = run('(() => { globalThis.location = {hostname:"nas",origin:"http://nas"}; state.connect = {}; return addPcSteps(); })()');
  assert.ok(html.includes('docs/windows-app.md#verify-the-download'));
  assert.ok(html.includes('Verify the GitHub attestation'));
  assert.ok(html.includes('If verification fails, do not run the installer.'));
});
test('the version is beside the name, with a link only when there is an update', () => {
  assert.equal(run('versionTag({version:"",update:null})'), '');
  assert.equal(run('versionTag({version:"0.8.0",update:null})'), '<a href="#/updates" title="Updates">0.8.0</a>');
  assert.ok(run('versionTag({version:"0.8.0",update:{version:"0.9.0",url:"https://example.com"}})').includes('Update available'));
});
test('the Updates page only offers controls when the updater is there to act on them', () => {
  const page = (u) => run(`updatesPanel(${JSON.stringify({ version: '0.8.1', update: null, available: true, auto: true, requested: false, state: 'current', at: null, ...u })})`);
  assert.ok(page({}).includes('checked') && page({}).includes('Already up to date.'));
  assert.ok(!page({ auto: false }).includes('checked'));
  assert.ok(page({ requested: true }).includes('disabled'));
  assert.ok(!page({ available: false }).includes('<button'));
  assert.ok(page({ update: { version: '0.9.0', url: 'https://example.com' } }).includes('signed container release'));
  assert.ok(page({ state: '<script>' }).includes('Not checked yet.'));
});
test('the artwork setting can only be changed when the server allows it', () => {
  assert.ok(run('artworkPanel({allowed:true,on:true})').includes('checked'));
  assert.ok(!run('artworkPanel({allowed:true,on:false})').includes('checked'));
  const locked = run('artworkPanel({allowed:false,on:false})');
  assert.ok(!locked.includes('<input') && locked.includes('GAME_ARTWORK=false'));
});
test('insights say which part set the frame rate, and nothing when data is missing', () => {
  const ins = (m) => JSON.parse(run(`JSON.stringify(insights(${JSON.stringify(m)}))`));
  assert.deepEqual(ins({}), []);
  // 100 fps is 10 ms a frame.
  assert.match(ins({ fps_avg: 100, pm_gpu_busy_ms_avg: 9.5, pm_cpu_busy_ms_avg: 9 })[0][1], /evenly matched.*CPU 90%, GPU 95%/);
  assert.match(ins({ fps_avg: 100, pm_gpu_busy_ms_avg: 9.8, pm_cpu_busy_ms_avg: 4 })[0][1], /^The GPU set the frame rate \(/);
  assert.match(ins({ fps_avg: 100, pm_gpu_busy_ms_avg: 9.8, pm_cpu_busy_ms_avg: 7.5 })[0][1], /not far behind/);
  assert.match(ins({ fps_avg: 100, pm_gpu_busy_ms_avg: 3, pm_cpu_busy_ms_avg: 9.9 })[0][1], /^The CPU or the game/);
  assert.match(ins({ fps_avg: 100, pm_gpu_busy_ms_avg: 5, pm_cpu_busy_ms_avg: 5 })[0][1], /Neither/);
});
test('insights put the balance first, then problems, and stay short', () => {
  const ins = (m) => JSON.parse(run(`JSON.stringify(insights(${JSON.stringify(m)}))`));
  const busy = { fps_avg: 200, fps_1pct_low: 180, pm_gpu_busy_ms_avg: 4.9, pm_cpu_busy_ms_avg: 2, gpu_hotspot_max: 104, cpu_temp_max: 92,
    connection: "rough", spikes: 30, minutes: 30, loss_pct: 0.2, display: { refresh_hz: 144, mixed: false, range: { coverage_pct: 80, in_range_pct: 10, below_pct: 0 } },
    stutters: { method: "per-frame", count: 0, observed_seconds: 1800 } };
  const list = ins(busy);
  assert.equal(list.length, 5);
  assert.match(list[0][1], /GPU set the frame rate/);
  assert.deepEqual(list.slice(1, 4).map(([tone]) => tone), ["warn", "warn", "warn"]);
  assert.ok(list.some(([, text]) => /60 lag spikes an hour\.$/.test(text)));
  assert.ok(!ins({ ...busy, session_kind: "play" }).some(([, text]) => /connection/.test(text)));
  assert.match(ins({ fps_avg: 100, fps_1pct_low: 40 })[0][1], /uneven/);
  assert.match(ins({ fps_avg: 100, fps_1pct_low: 60 }).join(), /^$/);
  assert.equal(run('insightsPanel({})'), '');
  assert.ok(run('insightsPanel({fps_avg:100,fps_1pct_low:40})').includes('<li class="warn"><span class="sr">Worth a look: </span>'));
});
test('the summary has eight tiles, so its rows are always full', () => {
  const html = run('summaryStats({fps_avg:200,gpu_busy_pct:80,gpu_power_avg:260,cpu_power_avg:90,lost_packets:12,lost_per_hour:6})');
  assert.equal(html.match(/<dt>/g).length, 8);
  assert.ok(html.includes('GPU busy 80%') && html.includes('12 in all'));
});
test('the footer only mentions an update when there is one', () => {
  assert.equal(run('versionNote({version:"",update:null})'), '');
  assert.equal(run('versionNote({version:"0.6.0",update:null})'), 'PlayScope 0.6.0');
  assert.ok(run('versionNote({version:"0.6.0",update:{version:"0.7.0",url:"https://example.com"}})').includes('PlayScope 0.7.0 is available'));
});
test('stutter panels distinguish measured zero, legacy estimates and missing capture', () => {
  const panel = (s) => run(`stutterPanel({stutters:${JSON.stringify(s)}})`);
  assert.ok(panel(null).includes('Not recorded'));
  const measured = panel({method:'per-frame', count:0, gpu:0, cpu:0, unclear:0, per_hour:0, observed_frames:400, observed_seconds:4});
  assert.ok(measured.includes('4 seconds checked') && measured.includes('Likely CPU / game'));
  assert.ok(!measured.includes('Not recorded') && !measured.includes('estimate'));
  const estimate = panel({method:'estimate', count:2, per_hour:30, observed_seconds:240});
  assert.ok(estimate.includes('2 slow seconds') && estimate.includes('Slow seconds (estimate)'));
  assert.ok(!estimate.includes('Likely GPU'));
});
test('display details distinguish unknown, disabled and unsupported from activity', () => {
  assert.ok(run('displayPanel({})').includes('Not recorded by this version'));
  assert.deepEqual(json('[true,false,null,0,"false"].map((v) => knownFlag(v))'), ['On','Off','Not recorded','Not recorded','Not recorded']);
  const html = run('displayPanel({display:{width:2560,height:1440,refresh_hz:143.98,hdr:false,freesync_supported:true,freesync_enabled:false,status:"<script>"}})');
  assert.ok(html.includes('2560 × 1440') && html.includes('143.98 Hz'));
  assert.ok(html.includes('VRR active during gameplay') && html.includes('Not measured'));
  assert.ok(html.includes('FPS inside the range does not prove VRR was active'));
  assert.ok(html.includes('&lt;script&gt;') && !html.includes('<script>'));
  const limited = run('displayPanel({display:{mixed:true,limited:true}})');
  assert.ok(limited.includes('too many output changes') && !limited.includes('describe the most frequently sampled configuration'));
});
test('stutter charts stay separate from lag spikes and unavailable seconds stay gaps', () => {
  const panels = json('timePanels({t:[1,2],stutter_count:[0,null],stutter_gpu:[0,null],stutter_cpu:[0,null],stutter_unclear:[0,null]}, {})');
  assert.equal(panels.length, 1);
  assert.equal(panels[0][0], 'Frame stutters each second');
  assert.deepEqual(panels[0][2][0].data, [[1000,0],[2000,null]]);
  assert.equal(panels[0][2][0].stack, 'stutters');
  const cols = run('stutterCompareCols()');
  assert.equal(cols[0].k, 'stutter_per_hour');
  assert.equal(cols[1].k, 'slow_seconds_per_hour');
  assert.equal(cols[0].html({}), '–');
});
test('play sessions omit connection stats from summary, details, live view and charts', () => {
  const summary = run('summaryStats({count:1,play_count:1,match_count:0})');
  assert.equal(summary.match(/<dt>/g).length, 6);
  assert.ok(!summary.includes('Lag spikes') && !summary.includes('Lost packets'));
  assert.ok(!run('matchFacts({session_kind:"play",server:"offline"})').includes('offline'));
  assert.ok(!run('liveStats({t:[1],fps:[60]},true)').includes('Lag spikes'));
  const panels = json('timePanels({t:[1],fps:[60],rx_pps:[90],lost_packets:[9],max_rx_gap_ms:[100],spike:[1]}, {play:true,anySpikes:true,anyLost:true})');
  assert.deepEqual(panels.map((p) => p[0]), ['Frame rate (fps)']);
  assert.equal(run('recordingCount({count:2,play_count:2,match_count:0})'), '2 play sessions');
  assert.equal(run('recordingCount({count:2,play_count:1,match_count:1})'), '1 match + 1 play session');
});
test('live recording identity changes for kind, game and quick same-game restarts', () => {
  const held = '{server:"offline",kind:"play",game:"Flight",start:100}';
  const fresh = '{server:"offline",session_kind:"play",game:"Flight",session_start_unix:100}';
  assert.equal(run(`sameRecording(${held},${fresh})`), true);
  for (const change of ['game:"GTA"', 'session_start_unix:101', 'session_kind:"match"']) {
    assert.equal(run(`sameRecording(${held},{...${fresh},${change}})`), false);
  }
  assert.ok(!run('filters(null,true)').includes('f-kind'));
});
test('game icons use only local cached icons and keep escaped names or initials', () => {
  const html = run('gameLabel({game:"The <Finals>",icon_url:"/artwork/steam-icons/2073850.jpg"})');
  assert.ok(html.includes('src="/artwork/steam-icons/2073850.jpg"') && html.includes('The &lt;Finals&gt;'));
  assert.ok(run('gameLabel({game:"No artwork"})').includes('NA'));
  for (const url of ['https://example.com/art.jpg', '/artwork/steam-icons/../a.jpg', '/artwork/steam-icons/0.jpg']) {
    assert.ok(!run(`gameLabel({game:"A",icon_url:${JSON.stringify(url)}})`).includes('<img'));
  }
});

test('metric sparklines require real samples and preserve missing-data gaps', () => {
  assert.equal(run('metricSpark("Average FPS", [{fps_avg:200},{}])'), '');
  const svg = run('metricSpark("Average FPS", [{fps_avg:100},{},{fps_avg:200}])');
  assert.ok(svg.includes('M0.0,30.0  M100.0,6.0'));
  assert.ok(!svg.includes('NaN'));
  assert.equal(run('metricSpark("Lag spikes", [{spikes:1,minutes:0},{spikes:2,minutes:10}])'), '');
});
test('game proportions use recorded duration and escape database names', () => {
  const html = run('gameBreakdown([{game:"<script>",minutes:30,fps_avg:120},{game:"Other",minutes:10,fps_avg:null}],40)');
  assert.ok(html.includes('75.0%') && html.includes('25.0%'));
  assert.ok(html.includes('&lt;script&gt;') && !html.includes('<script>'));
  assert.ok(!run('gameBreakdown([{game:"A",minutes:0}],0)').includes('NaN'));
});
test('live polling is quick only while something is live', () => {
  const sandbox = vm.createContext({ PlayScopeLocations: require("../static/locations.js"), localStorage: { getItem: () => null }, URLSearchParams, Intl, location: { hash: '#/' } });
  vm.runInContext(appSource(), sandbox);
  const exec = (code) => vm.runInContext(code, sandbox);
  assert.equal(exec('pollDelay()'), 15000);
  assert.equal(exec('location.hash = "#/live"; pollDelay()'), 2000);
  assert.equal(exec('location.hash = "#/gpu/fps_avg/live%3APC"; pollDelay()'), 2000);
  assert.equal(exec('location.hash = "#/gpu"; state.live = [{name: "PC"}]; pollDelay()'), 2000);
});
test('recording mini charts do not invent bars for missing or zero FPS', () => {
  const html = run('sparkBars([{game:"A",start:1,fps_avg:null},{game:"A",start:2,fps_avg:0}])');
  assert.equal((html.match(/height:0%/g) || []).length, 2);
  assert.ok(!html.includes('NaN'));
});
test('recent session preview stays condensed and keeps escaped links to real sessions', () => {
  const html = run('recentSessionsPreview(Array.from({length:6},(_,i)=>({id:`${i}~PC/2`,start:100+i,end:200+i,games:["The <Finals>"],matches:[{game:"The <Finals>",start:100+i,fps_avg:120}],minutes:10,count:1})))');
  assert.equal((html.match(/<tr data-href=/g) || []).length, 4);
  assert.ok(html.includes('The &lt;Finals&gt;') && !html.includes('The <Finals>'));
  assert.ok(html.includes('0~PC%2F2'));
  assert.ok(html.includes('id="view-history"'));
});

test('sparkline fills close each measured stretch and never bridge missing telemetry', () => {
  const svg = run('metricSpark("Average FPS", [{fps_avg:100},{fps_avg:150},{},{fps_avg:120},{fps_avg:140}])');
  const area = svg.match(/class="spark-area" d="([^"]+)"/)[1];
  assert.equal((area.match(/M/g) || []).length, 2);
  assert.equal((area.match(/Z/g) || []).length, 2);
  assert.ok(area.includes('L25.0,36 L0.0,36 Z') && area.includes('L100.0,36 L75.0,36 Z'));
  const isolated = run('metricSpark("Average FPS", [{fps_avg:100},{},{fps_avg:150}])');
  assert.ok(!isolated.includes('class="spark-area"'));
  const another = run('metricSpark("Average FPS", [{fps_avg:100},{fps_avg:150}])');
  assert.notEqual(svg.match(/linearGradient id="([^"]+)/)[1], another.match(/linearGradient id="([^"]+)/)[1]);
});
test('metric history belongs to a definition value, including its accessible sparkline', () => {
  const html = run('summaryStats({fps_avg:120},null,[{fps_avg:100},{fps_avg:140}])');
  assert.ok(html.includes('<dd class="metric-history"><svg'));
  assert.ok(!html.includes('</dt><svg'));
});
test('session artwork prefers valid cached art for the same game and keeps multi-game names', () => {
  const session = '{games:["The <Finals>","Other"], matches:[{game:"The <Finals>",icon_url:"https://example.com/a.jpg"},{game:"Other",icon_url:"/artwork/steam-icons/9.jpg"},{game:"The <Finals>",icon_url:"/artwork/steam-icons/2073850.jpg"}]}';
  assert.equal(run(`sessionArtwork(${session},"The <Finals>").icon_url`), '/artwork/steam-icons/2073850.jpg');
  const html = run(`sessionBadges(${session})`);
  assert.ok(html.includes('+1') && html.includes('The &lt;Finals&gt;, Other') && !html.includes('https://example.com'));
});
test('session tooltips show genuine selected values and escape names from recordings', () => {
  const html = run('sessionTooltip([{game:"<script>",start:1}], [{dataIndex:0,seriesIndex:0,seriesName:"Average FPS",value:123},{dataIndex:0,seriesIndex:1,seriesName:"1% low",value:null}])');
  assert.ok(html.includes('&lt;script&gt;') && !html.includes('<script>'));
  assert.ok(html.includes('123 <small>FPS</small>') && html.includes('– <small>FPS</small>'));
  assert.equal(run('sessionTooltip([], [])'), '');
});
test('filter reading order matches its visual range, game and recording order', () => {
  const html = run('filters(["A","B"])');
  assert.ok(html.indexOf('id="f-days"') < html.indexOf('id="f-game"'));
  assert.ok(html.indexOf('id="f-game"') < html.indexOf('id="f-kind"'));
});

test('location flags retain escaped provider text and only use local reviewed assets', () => {
  const melbourne = run('regionLabel("Melbourne")');
  assert.ok(melbourne.includes('Melbourne') && melbourne.includes('src="/flags/au.svg"'));
  assert.ok(run('regionLabel("Tokyo")').includes('/flags/jp.svg'));
  assert.ok(!run('regionLabel("Unknown")').includes('<img'));
  const hostile = run('regionLabel("<script>, AU")');
  assert.ok(hostile.includes('&lt;script&gt;') && !hostile.includes('<script>'));
  assert.ok(!hostile.includes('src="http'));
});
test('store banners do not masquerade as the requested library-list icons', () => {
  assert.ok(!run('gameArtwork({game:"Game",artwork_url:"/artwork/steam/730.jpg"})').includes('<img'));
});

test('component cards are grouped and coloured like the Overview cards, and labels read naturally', () => {
  assert.deepEqual(json('["fps_1pct_low","gpu_hotspot_max","gpu_power_avg","gpu_voltage_avg","gpu_clock_avg","gpu_load_avg","gpu_vram_mb_avg","gpu_fan_rpm_max","pm_gpu_busy_ms_avg","stutter_gpu"].map((k) => metricLook(k).family)'),
    ['Frames', 'Temperatures', 'Power and voltage', 'Power and voltage', 'Clocks', 'Load', 'Memory', 'Fans', 'Frame timing and latency', 'Stutters']);
  assert.deepEqual(json('[metricLook("gpu_temp_avg").tone, metricLook("fps_avg").tone, metricLook("pm_pc_latency_ms_avg").tone]'), ['thermal', 'fps', 'latency']);
  assert.equal(run('metricSpec("ram_load_avg").label'), 'Average system memory load');
  assert.equal(run('metricSpec("gpu_clock_avg").label'), 'Average GPU clock');
  assert.equal(run('metricSpec("pm_pc_latency_ms_avg").label'), 'PC latency');
  assert.equal(run('hardwareValue([{fps_1pct_low:140}], {fps:[200]}, metricSpec("fps_1pct_low"))'), 140); // a chosen recording's own summary
  assert.equal(run('hardwareValue([{fps_1pct_low:140},{fps_1pct_low:150}], {fps:[200]}, metricSpec("fps_1pct_low"))'), null); // live readings have none
  assert.equal(run('sparkPoints(Array.from({length: 600}, (_, i) => i)).length'), 60);
  assert.equal(run('HARDWARE_HEADLINES.gpu.length + HARDWARE_HEADLINES.cpu.length'), 16);
});

test('graph points can show the game’s icon where the game changes, sized to fit', () => {
  assert.equal(run('state.gameMarks'), 'icons');
  assert.deepEqual(json('gameMarker({game:"Cyberpunk 2077", icon_url:"/artwork/steam-icons/1091500.jpg"}, 20)'), { symbol: 'image:///artwork/steam-icons/1091500.jpg', symbolSize: 20 });
  assert.deepEqual(json('gameMarker({game:"Some game", icon_url:"https://elsewhere.example/x.jpg"}, 20)'), { symbol: 'circle', symbolSize: 10 });
  assert.deepEqual(json('gameChanges([{game:"A"},{game:"A"},{game:"B"},{game:"B"},{game:"A"},{game:"C"}], [1, 2, null, 3, 4, null])'), [0, 3, 4]);
  assert.equal(run('markerSize(5, 900)'), 24);
  assert.equal(run('markerSize(45, 900)'), 20);
  assert.equal(run('markerSize(400, 900)'), 14);
});

test('game charts mark the first recording of each new game version', () => {
  const rows = '[[1,0,0,2,"Not recorded"],[3,0,0,4,"2.21"],[5,0,0,6,"2.21"],[7,0,0,8,"Not recorded"],[9,0,0,10,"2.3"],[11,0,0,12,"2.21"]]';
  assert.deepEqual(json(`versionChanges(${rows})`), [{ index: 1, start: 3, version: '2.21' }, { index: 4, start: 9, version: '2.3' }, { index: 5, start: 11, version: '2.21' }]);
});

test('output resolutions are named only when they match a known mode exactly', () => {
  assert.deepEqual(json('[[1920,1080],[2560,1440],[3840,2160],[3440,1440],[1280,720],[2560,1080],[5120,1440]].map(([w,h]) => resolutionName(w,h).label)'),
    ['1080p', '1440p', '4K', 'UWQHD', '720p', 'UWFHD', 'DQHD']);
  assert.equal(run('resolutionName(2048,1152).label'), '2048 × 1152');
  assert.equal(run('resolutionName(1080,1920).label'), '1080 × 1920'); // portrait is not 1080p
  assert.equal(run('resolutionName(null,1080)'), null);
});
test('output badges keep off, unknown and not recorded apart, and call the sync interval a request', () => {
  const parts = (d) => json(`displayParts(${JSON.stringify(d)}).map((p) => [p[0], p[2], p[4]])`);
  assert.deepEqual(parts({recorded:false}), [['none', 'Output not recorded', 'unknown']]);
  const full = parts({recorded:true,width:2560,height:1440,refresh_hz:239.96,hdr:false,freesync_enabled:true,vsync:'off',mixed:false});
  assert.deepEqual(full.map((p) => p[1]), ['1440p', '240 Hz', 'HDR off', 'FreeSync', 'VSync off']);
  assert.equal(full[3][2], 'on');
  assert.equal(full[2][2], 'off');
  const unknown = parts({recorded:true,hdr:null,freesync_enabled:null,vsync:null,mixed:true});
  assert.deepEqual(unknown.map((p) => p[1]), ['Resolution ?', '? Hz', 'HDR ?', 'VRR ?', 'VSync ?', 'Changed in play']);
  assert.deepEqual(parts({recorded:true,freesync_supported:false,freesync_enabled:false})[3].slice(1), ['No FreeSync', 'off']);
  assert.ok(run('displayParts({recorded:true,vsync:"off"})[4][3]').includes('requested'));
  assert.ok(run('displayParts({recorded:true,width:1920,height:1080})[0][3]').includes('render at a different resolution'));
  assert.ok(run('displayBadges({recorded:true,width:"<b>"})').indexOf('<b>') === -1);
});
test('comparison changes know which way is better, leave clocks and power unjudged and grey out noise', () => {
  const c = (k, a, b, margin = 1) => json(`change(metric(${JSON.stringify(k)}), ${a}, ${b}, ${margin})`);
  assert.equal(c('fps_avg', 110, 100).cls, 'better');
  assert.equal(c('fps_1pct_low', 90, 100).cls, 'worse');
  assert.equal(c('pc_latency_ms', 9, 10, 0.5).cls, 'better');
  assert.equal(c('stutter_per_hour', 12, 10).cls, 'worse');
  for (const k of ['gpu_clock_avg', 'gpu_voltage_avg', 'gpu_power_avg']) assert.equal(c(k, 120, 100).cls, 'neutral');
  assert.equal(c('fps_avg', 100.2, 100).cls, 'same');
  assert.equal(c('fps_avg', 104, 100, 5).cls, 'noise'); // inside run-to-run variation
  assert.equal(c('fps_avg', 110, 100, null).cls, 'untested'); // too few recordings to tell
  assert.equal(c('fps_avg', null, 100), null);
  assert.equal(c('fps_avg', 100, 0), null);
  assert.equal(c('fps_avg', 105.2, 100).text, '+5.2%');
});
const part = (key, count, minutes, fps, points) => ({ key, count, minutes, fps_avg: fps, points: points.map((v, i) => [i, minutes / count, v]) });
test('like-for-like compares only what both sides share, weighted by both', () => {
  // Driver B looks faster overall only because it was mostly played on the faster PC.
  const a = { name: 'A', count: 6, minutes: 60, contexts: [part(['Desk'], 2, 20, 200, [199, 201]), part(['Den'], 4, 40, 100, [99, 101, 100, 100])] };
  const b = { name: 'B', count: 6, minutes: 60, contexts: [part(['Desk'], 4, 40, 202, [201, 203, 202, 202]), part(['Den'], 2, 20, 101, [100, 102])] };
  const r = json(`compareSides(${JSON.stringify(b)}, ${JSON.stringify(a)})`);
  assert.equal(r.pairs.length, 2);
  // Each part weighs 20·40/60 alike, so both sides are averaged over the same mix of PCs.
  assert.equal(r.sel.fps_avg, 151.5);
  assert.equal(r.base.fps_avg, 150);
  assert.ok(r.margin.fps_avg > 0 && r.margin.fps_avg < 2);
  assert.deepEqual([r.sel.count, r.base.count], [6, 6]);
  const only = { ...b, contexts: [part(['Den'], 2, 20, 101, [100, 102])] };
  assert.deepEqual(json(`compareSides(${JSON.stringify(only)}, ${JSON.stringify(a)}).pairs.map((p) => p[0].key)`), [['Den']]);
  const none = { ...b, contexts: [part(['Laptop'], 2, 20, 101, [100, 102])] };
  assert.equal(run(`compareSides(${JSON.stringify(none)}, ${JSON.stringify(a)}).pairs.length`), 0);
  assert.equal(run(`compareSides(${JSON.stringify(none)}, ${JSON.stringify(a)}, true).pairs.length`), 1);
});
test('run-to-run variation needs repeat recordings and shrinks with more of them', () => {
  const side = (vals) => [part(['x'], vals.length, vals.length * 10, 0, vals)];
  const margin = (x, y) => run(`variation(pairsOf({contexts:${JSON.stringify(side(x))}}, {contexts:${JSON.stringify(side(y))}}), "fps_avg")`);
  assert.equal(margin([100], [110]), null); // one recording each: nothing to measure noise from
  const few = margin([95, 105], [100, 110]), many = margin([95, 105, 95, 105, 95, 105], [100, 110, 100, 110, 100, 110]);
  assert.ok(few > many && many > 0);
  assert.equal(run('variation([], "gpu_clock_avg")'), null);
});
test('the driver shown in detail is never also the baseline', () => {
  run('state.selected = {}; state.baseline = {}');
  const rows = '[{name:"stock",last:1},{name:"uv",last:3},{name:"oc",last:2}]';
  assert.deepEqual(json(`(() => { const r = ${rows}; const b = pickBaseline("profile", r, state.selected.profile); return [b.name, pickSelected("profile", r, b).name]; })()`), ['stock', 'uv']);
  run('state.selected.profile = "stock"');
  assert.deepEqual(json(`(() => { const r = ${rows}; const b = pickBaseline("profile", r, state.selected.profile); return [b.name, pickSelected("profile", r, b).name]; })()`), ['uv', 'stock']);
  assert.equal(run('(() => { const r = [{name:"only",last:1}]; return pickSelected("driver", r, pickBaseline("driver", r)).name; })()'), 'only');
});
test('cautions flag thin data, changed settings and different stutter methods', () => {
  const d = '{context:["display_config"],displays:{k:{mixed:true}}}';
  const cmp = (n, stutter) => `{all:false,pairs:[[{key:["k"]},{key:["k"]}]],sel:{name:"A",count:${n},minutes:${n * 10},stutter_per_hour:1},base:{name:"B",count:5,minutes:60,stutter_per_hour:${stutter}}}`;
  assert.deepEqual(json(`cautions(${d}, ${cmp(1, 2)}, {}, {}).map((n) => n[1])`), ['Not much data', 'Settings changed during play']);
  assert.deepEqual(json(`cautions({context:["display_config"],displays:{k:{}}}, ${cmp(5, null)}, {}, {}).map((n) => n[1])`), ['Stutters measured differently']);
});
test('the panel says what was matched, and why nothing could be', () => {
  const d = '{context:["pc","version"],displays:{}}';
  const a = '{name:"A",count:3,contexts:[{key:["Desk","2.1"],count:3,minutes:30,points:[]}]}', b = '{name:"B",count:2,contexts:[{key:["Desk","Not recorded"],count:2,minutes:20,points:[]}]}';
  const why = run(`noMatch(${d}, "driver", ${a}, ${b})`);
  assert.ok(why.includes('never recorded with the same game version') && why.includes('Compare all recordings anyway'));
  const same = '{name:"B",count:2,contexts:[{key:["Desk","2.1"],count:2,minutes:20,points:[]}]}';
  const html = run(`matchSummary(${d}, "driver", compareSides(${a}, ${same}), ${a}, ${same})`);
  assert.ok(html.includes('Like-for-like') && html.includes('Desk') && html.includes('Version 2.1') && !html.includes('left out'));
  assert.ok(run(`comparisonPanel(${d}, "driver", ${a}, ${same}, compareSides(${a}, ${same}), [${a}, ${same}], false)`).includes('Maps, modes'));
});
test('the overview never shows a change without a second driver to compare with', () => {
  const sel = '{name:"26.11.1",count:2,minutes:40,first:1,last:2,pcs:["Desk"],displays:[],trend:[[1,100,80,60,"Not recorded","Desk"]],fps_avg:100}';
  const html = run(`overview("driver", ${sel}, null, [${sel}])`);
  assert.ok(!html.includes('class="chg') && html.includes('One recording so far'));
  const empty = run(`(state.compare.game = "G", comparisonPanel({context:[]}, "driver", ${sel}, null, null, [${sel}], false))`);
  assert.ok(empty.includes('Nothing to compare yet') && !empty.includes('<table'));
});

test('The Finals: rounds group into matches and resolution badges hide Unknown once one is known', () => {
  const rows = '[{id:"r1",match:"m",start:10,minutes:10,fps:200,connection:"smooth",spikes:1,hotspot:80,res:"1920×1080"},{id:"r2",match:"m",start:20,minutes:30,fps:100,connection:"rough",spikes:2,hotspot:90},{id:"x",start:5,minutes:5,fps:50,unclear:"No finals.id round at this time"}]';
  const groups = json(`finalsMatches(${rows}, {m:{kind:"ranked"}})`);
  assert.deepEqual(groups.map((g) => [g.id, g.rounds.length, g.fps, g.spikes, g.hotspot, g.connection]), [['m', 2, 125, 3, 90, 'rough'], ['x', 1, 50, 0, null, null]]);
  assert.equal(groups[0].info.kind, 'ranked');
  const badges = run(`resBadges(${rows})`);
  assert.ok(badges.includes('>1080p<') && !badges.includes('Unknown'));
  assert.ok(run('resBadges([{minutes:1}])').includes('Unknown'));
  assert.equal(run('resShort("3840×2160")'), '4K');
  assert.equal(run('modeName("PowerShift")'), 'Power Shift');
});

test('Notes and tags panel is off by default and controlled by the Settings toggle', () => {
  assert.equal(run('state.showNotes'), false);
  assert.equal(run('matchMetaPanel({id:"1",tags:[],note:""})'), '');
  assert.ok(!run('notesPanel()').includes('checked'));
  assert.ok(run('(state.showNotes = true, matchMetaPanel({id:"1",tags:["UV"],note:"hi"}))').includes('Notes and tags'));
  assert.ok(run('notesPanel()').includes('checked'));
  run('state.showNotes = false');
});

test('FPS timeline marks lag spikes, PC freezes and frame stutters, omitting network spikes for play sessions', () => {
  const m = json('fpsEventMarkers([1000, 2000, 3000], { spike: [true, false, false], pc_freeze: [false, true, false], stutter_count: [0, 0, 2] }, false)');
  assert.equal(m.markLine.data.length, 3);
  assert.ok(m.sub.includes('lag spikes') && m.sub.includes('PC freezes') && m.sub.includes('frame stutters'));
  const play = json('fpsEventMarkers([1000, 2000, 3000], { spike: [true, false, false], pc_freeze: [false, false, false], stutter_count: [0, 0, 1] }, true)');
  assert.equal(play.markLine.data.length, 1);
  assert.ok(!play.sub.includes('lag spikes') && play.sub.includes('frame stutters'));
});

test('Matches table and timeline include ping for online matches and omit it for play sessions', () => {
  assert.ok(run('matchColumns("match").some((c) => c.k === "ping")'));
  assert.ok(run('matchColumns("match").some((c) => c.k === "arena")'));
  assert.ok(!run('matchColumns("play").some((c) => c.k === "ping")'));
  assert.ok(!run('matchColumns("play").some((c) => c.k === "arena")'));
  assert.ok(run('timePanels({ t: [1, 2], ping_ms: [22, null] }, {}).some(([title]) => title === "Ping (ms)")'));
  assert.ok(!run('timePanels({ t: [1, 2], ping_ms: [22, null] }, { play: true }).some(([title]) => title === "Ping (ms)")'));
});

test('Fan curve insights highlight high hotspot headroom, large deltas, and balanced thermals', () => {
  assert.equal(run('fanCurveAnalysis("gpu", [{ minutes: 10, gpu_hotspot_max: 80 }])'), '');
  const hot = run('fanCurveAnalysis("gpu", [{ minutes: 10, gpu_temp_avg: 65, gpu_hotspot_avg: 90, gpu_hotspot_max: 98, gpu_fan_rpm_avg: 1500, gpu_fan_rpm_max: 1900, gpu_fan_pct_max: 65 }])');
  assert.ok(hot.includes('Fan curve insights') && hot.includes('98°C') && hot.includes('Fan Control'));
  const balanced = run('fanCurveAnalysis("gpu", [{ minutes: 10, gpu_temp_avg: 65, gpu_hotspot_avg: 78, gpu_hotspot_max: 82, gpu_fan_rpm_avg: 1400, gpu_fan_rpm_max: 1650 }])');
  assert.ok(balanced.includes('well balanced'));
  const cpu = run('fanCurveAnalysis("cpu", [{ minutes: 10, cpu_temp_avg: 68, cpu_temp_max: 70, fan_1_name: "Board / CPU Fan", fan_1_rpm_avg: 1600, fan_1_rpm_max: 1700 }])');
  assert.ok(cpu.includes('quieter curve'));
});

test('Session highlights detect best/lowest FPS, thermal drift, and rough matches', () => {
  assert.equal(run('sessionHighlights({ games: ["The Finals"], matches: [{ start: 1, game: "The Finals", fps_avg: 200 }] })'), '');
  const html = run('sessionHighlights({ games: ["The Finals"], matches: [{ start: 1000, game: "The Finals", fps_avg: 220, gpu_hotspot_max: 74 }, { start: 2000, game: "The Finals", fps_avg: 215, gpu_hotspot_max: 75 }, { start: 3000, game: "The Finals", fps_avg: 195, gpu_hotspot_max: 81 }, { start: 4000, game: "The Finals", fps_avg: 190, gpu_hotspot_max: 83, connection: "rough" }] })');
  assert.ok(html.includes('Session highlights') && html.includes('Best FPS') && html.includes('drifted down') && html.includes('unstable connection'));
  const summary = run('discordSummary({ game: "The Finals", arena: "Seoul", mode: "Ranked", minutes: 15, fps_avg: 198, fps_1pct_low: 145, ping_samples: 10, ping_sum_ms: 240, ping_estimated: false })');
  assert.ok(summary.includes('Seoul') && summary.includes('24 ms'));
});

test('Ping vs performance insights work on Servers and The Finals pages', () => {
  const tiers = '[{tier:"low",label:"Low ping (< 35 ms)",count:10,ping_ms:18,rough:0,rated:10,spikes_per_hour:4,pc_latency_ms:16},{tier:"high",label:"High ping (> 75 ms)",count:5,ping_ms:95,rough:3,rated:5,spikes_per_hour:40,pc_latency_ms:21}]';
  const net = run(`pingTierPanel(${tiers})`);
  assert.ok(net.includes('Ping vs performance') && net.includes('60%') && net.includes('10.0×'));
  const fin = run('finalsPingInsights([{ping:18,info:{placed:1,kills:10,deaths:5}},{ping:20,info:{placed:1,kills:8,deaths:4}},{ping:90,info:{placed:3,kills:5,deaths:5}},{ping:95,info:{placed:4,kills:5,deaths:6}}])');
  assert.ok(fin.includes('Ping vs in-game performance') && fin.includes('2.00') && fin.includes('0.91') && fin.includes('100%') && fin.includes('0%'));
});

test('Compare overview shows matched KPIs with overall average as secondary when like-for-like is active', () => {
  const html = run(`(() => {
    const sel = { name: "26.11.1", count: 11, minutes: 100, first: 1700000000, last: 1700086400, pcs: ["Desk", "Lounge"],
      fps_avg: 162, fps_1pct_low: 110, fps_01pct_low: 80, pc_latency_ms: 17.5, displays: [], trend: [] };
    const cmp = { all: false, pairs: [[{}, {}]],
      sel: { name: "26.11.1", count: 6, minutes: 60, fps_avg: 189, fps_1pct_low: 135, fps_01pct_low: 95, pc_latency_ms: 15.2 },
      base: { name: "26.10.1", count: 6, minutes: 60, fps_avg: 190, fps_1pct_low: 136, fps_01pct_low: 96, pc_latency_ms: 15.0 },
      margin: { fps_avg: 5 } };
    return overview("driver", sel, cmp, [sel, { name: "26.10.1" }]);
  })()`);
  assert.ok(html.includes('>189<'), 'headline FPS should show matched value 189');
  assert.ok(html.includes('Overall: 162'), 'secondary overall average should show 162');
  assert.ok(html.includes('Matched 6 recordings'), 'subtitle should clearly indicate matched scope');
});

test('Benchmarks adapts presentation for 1, 2, and 3+ runs', () => {
  const two = run(`benchmarkSection({ test: "Steel Nomad", runs: 2, latest: { score: 7181, start: 1795000000, pc: "Desk", gpu_driver: "26.11.1", profile: "UV" }, best: { score: 7181, start: 1795000000 }, setups: [{ gpu_driver: "26.11.1" }], trend: [[1794000000, 7000, null, null, "26.10.1", "Stock", "Desk"], [1795000000, 7181, null, null, "26.11.1", "UV", "Desk"]] }, 0)`);
  assert.ok(two.includes('bench-pair') && two.includes('Previous run') && two.includes('Latest run') && two.includes('+181 pts'));
  assert.ok(!two.includes('id="b-0"'), '2 runs should show compact comparison instead of empty trend chart');
  const three = run(`benchmarkSection({ test: "Steel Nomad", runs: 3, latest: { score: 7181, start: 1795000000, pc: "Desk", gpu_driver: "26.11.1", profile: "UV" }, best: { score: 7181, start: 1795000000 }, setups: [{ gpu_driver: "26.11.1" }], trend: [[1793000000, 6900, null, null, "26.9.1", "Stock", "Desk"], [1794000000, 7000, null, null, "26.10.1", "Stock", "Desk"], [1795000000, 7181, null, null, "26.11.1", "UV", "Desk"]] }, 0)`);
  assert.ok(three.includes('id="b-0"') && !three.includes('bench-pair'), '3+ runs should render trend chart');
});

test('matched averages retain overall context even when all recordings have a partner', () => {
  const html = run(`(() => {
    const part = (key, minutes, fps_avg) => ({key:[key], minutes, fps_avg, count:1, points:[]});
    const sel = {name:'new', count:2, minutes:100, first:1, last:2, pcs:['Desk'], trend:[], displays:[], fps_avg:110,
      contexts:[part('A',90,100),part('B',10,200)]};
    const base = {name:'old', count:2, minutes:100, contexts:[part('A',10,100),part('B',90,200)]};
    return overview('driver',sel,compareSides(sel,base),[sel,base]);
  })()`);
  assert.ok(html.includes('>150<'));
  assert.ok(html.includes('Overall: 110'));
  assert.ok(html.includes('time both sides played'));
});

test('Sessions tabs and legacy routes use the same list and exports ignore the global kind', async () => {
  const calls = [];
  const sandbox = vm.createContext({ PlayScopeLocations: require('../static/locations.js'), localStorage: { getItem:()=>null }, URLSearchParams, Intl,
    fetch: async url => { calls.push(url); return {ok:true,json:async()=>({games:['Game'],matches:[
      {id:'old',game:'Game',minutes:5}, {id:'play',game:'Game',minutes:10,session_kind:'play'}]})}; } });
  vm.runInContext(appSource(),sandbox);
  const exec = code => vm.runInContext(code,sandbox);
  exec('state.kind="play"; state.pc="Desk"; state.days="7"');
  for (const [page,args,kind,count] of [['sessions',[], '',2],['sessions',['matches'],'match',1],['sessions',['play'],'play',1],['matches',[],'match',1],['play',[],'play',1]]) {
    const view = await exec(`VIEWS[${JSON.stringify(page)}](${JSON.stringify(args)})`);
    assert.equal(view.page,'sessions');
    assert.ok(view.html.includes(`${count} ${kind==='match'?'match':kind==='play'?'play session':'sessions'}`));
    const exportUrl = new URL(view.html.match(/href="([^\"]*format=csv[^\"]*)"/)[1],'http://localhost');
    assert.equal(exportUrl.searchParams.get('kind') || '',kind);
    assert.equal(exportUrl.searchParams.get('pc'),'Desk');
  }
  for(const url of calls) assert.equal(new URL(url,'http://localhost').searchParams.has('kind'),false);
});

test('confirmation settles once, ignores padding clicks and cleans up every dismissal path', async () => {
  const focused = [];
  const opener = {isConnected:true,focus:options=>focused.push(['opener',options])};
  const elements = Object.fromEntries(['confirm-dialog','confirm-title','confirm-message','confirm-cancel','confirm-ok'].map(id=>[id,{focus:()=>focused.push([id])}]));
  const dlg = elements['confirm-dialog'];
  Object.assign(dlg,{open:false,showModal(){this.open=true;},close(){this.open=false;this.onclose?.();},getBoundingClientRect:()=>({left:10,top:10,right:200,bottom:200})});
  const sandbox = vm.createContext({localStorage:{getItem:()=>null},Intl,URLSearchParams,document:{activeElement:opener,getElementById:id=>elements[id]}});
  vm.runInContext(appSource(),sandbox);
  const exec = code=>vm.runInContext(code,sandbox);
  const first = exec('confirmDialog({title:"Delete?",message:"<unsafe>",danger:true})');
  assert.equal(elements['confirm-message'].textContent,'<unsafe>');
  assert.equal(focused.at(-1)[0],'confirm-cancel');
  assert.equal(await exec('confirmDialog()'),false);
  dlg.onclick({target:dlg,clientX:20,clientY:20});
  assert.equal(dlg.open,true);
  elements['confirm-ok'].onclick();
  assert.equal(await first,true);
  assert.equal(focused.at(-1)[0],'opener');
  assert.equal(focused.at(-1)[1].preventScroll,true);
  for(const dismiss of [()=>dlg.oncancel({preventDefault(){}}),()=>dlg.close(),()=>dlg.onclick({target:dlg,clientX:0,clientY:0}),()=>exec('dismissConfirmation()')]) {
    const promise = exec('confirmDialog({danger:true})');
    dismiss();
    assert.equal(await promise,false);
    for(const key of ['onclick','oncancel','onclose']) assert.equal(dlg[key],null);
    assert.equal(exec('dismissConfirmation'),null);
  }
});

test('polling defers a transition during text entry and applies it once editing ends', async () => {
  let editing=true, changed=true, refreshes=0;
  const sandbox=vm.createContext({localStorage:{getItem:()=>null},Intl,URLSearchParams,
    document:{hidden:false,activeElement:{matches:()=>editing},getElementById:()=>null},location:{hash:'#/overview'},
    loadChange:()=>{const result=changed; changed=false; return result;},onRefresh:()=>refreshes++});
  vm.runInContext(appSource(),sandbox);
  const exec=code=>vm.runInContext(code,sandbox);
  exec('watchLive=async()=>{}; loadLive=async()=>loadChange(); drawHeader=()=>{}; drawLive=()=>{}; feedLive=async()=>{}; schedulePoll=()=>{}; route=async()=>onRefresh()');
  await exec('pollLive()');
  assert.equal(refreshes,0);
  editing=false;
  await exec('pollLive()');
  await exec('pollLive()');
  assert.equal(refreshes,1);
});

test('compact PC status updates without replacing the open PC selector', () => {
  const dot={}, barDot={}, nav={classList:{toggle(){}}}, box={dataset:{},querySelector:()=>null};
  const els={status:{},'last-recording':{},pc:box,'bar-pc':{querySelector:selector=>selector==='.pc-dot'?barDot:null}};
  const sandbox=vm.createContext({localStorage:{getItem:()=>null},Intl,URLSearchParams,
    document:{getElementById:id=>els[id],querySelector:selector=>selector==='.who .pc-dot'?dot:nav}});
  vm.runInContext(appSource(),sandbox);
  const exec=code=>vm.runInContext(code,sandbox);
  exec('state.pcs=[{name:"Desk",last:100}]; drawHeader(); state.live=[{name:"Desk",now:{game:"Game",fps:60}}]; drawHeader()');
  assert.equal(barDot.className,'pc-dot live');
  assert.equal(dot.className,'pc-dot live');
  exec('drawHeader(true)');
  assert.equal(barDot.className,'pc-dot down');
  exec('state.live=[]; drawHeader()');
  assert.equal(els.status.innerHTML,'Not recording');
  exec('state.connected=["Desk"]; drawHeader()');
  assert.equal(els.status.innerHTML,'Connected · Idle');
  assert.equal(dot.className,'pc-dot live');
  assert.equal(barDot.className,'pc-dot live');
  exec('state.pc="Laptop"; drawHeader()');
  assert.equal(dot.className.trim(),'pc-dot');
  exec('state.pc="Desk"; state.connected=[]; drawHeader()');
  assert.equal(els.status.innerHTML,'No recent check-in');
  assert.equal(barDot.className.trim(),'pc-dot');
  assert.deepEqual(json('mergePcs([{name:"Desk"}], [], ["Laptop","Desk"]).map(p=>[p.name,p.matches])'), [['Desk',null],['Laptop',0]]);
});

test('Live distinguishes unavailable telemetry from measured zero and does not reuse stale current readings', () => {
  const missing = run('liveStats({t:[1,2],fps:[60,null]})');
  assert.ok(missing.includes('>–</dd>'));
  assert.ok(missing.includes('Not recorded'));
  assert.ok(!missing.includes('>0</dd>'));
  const zero = run('liveStats({t:[1,2],fps:[60,0],max_rx_gap_ms:[20,20],spike:[0,0],lost_packets:[0,0]})');
  assert.equal((zero.match(/>0<\/dd>/g) || []).length,3);
  assert.ok(!zero.includes('Not recorded'));
});

test('Compare caveat link focuses its explanation without entering the hash router', () => {
  const calls=[];
  const caveat={focus:()=>calls.push('focus'),scrollIntoView:()=>calls.push('scroll')};
  const sandbox=vm.createContext({localStorage:{getItem:()=>null},Intl,URLSearchParams,document:{getElementById:id=>id==='cmp-caveat'?caveat:null},event:{preventDefault:()=>calls.push('preventDefault')}});
  vm.runInContext(appSource(),sandbox);
  vm.runInContext('showCompareCaveat(event)',sandbox);
  assert.deepEqual(calls,['preventDefault','focus','scroll']);
  assert.equal(caveat.tabIndex,-1);
});

test('filtered session links preserve game names and type after a reload', () => {
  const parsed = json('parseHash(sessionLink("123~Living room", "A/B & C", "play"))');
  assert.equal(parsed.args[0], '123~Living room');
  const filters = new URLSearchParams(parsed.args[1]);
  assert.equal(filters.get('game'), 'A/B & C');
  assert.equal(filters.get('kind'), 'play');
  assert.equal(run('sessionLink(123, "", "")'), '#/session/123');
  assert.match(run('overviewInsights([{recording_id:"123~Living room",title:"Hot",detail:"Peak"}])'), /#\/match\/123~Living%20room/);
});

const diagnose = (series, match = {}) => json(`recordingMoments(${JSON.stringify({start:100, end:300, ...match})}, ${JSON.stringify(series)})`);

test('moments rank distinct interruptions, keep simultaneous signals and ignore query margins', () => {
  const {moments} = diagnose({
    t:[99,105,110,120,170,190,230,300],
    spike:[1,1,1,0,1,0,1,1], max_rx_gap_ms:[900,200,500,0,240,15,320,990],
    stutter_count:[0,0,1,1,0,1,0,0], max_frametime_ms:[5,5,55,280,9,40,8,4],
  });
  assert.deepEqual(moments.map(m=>m.t),[110,230,170]);
  assert.equal(moments[0].title,'Frame and network issues');
  assert.match(moments[0].evidence,/55.0 ms longest frame.*500 ms packet gap/);
  assert.match(moments[1].detail,/server pause/);
});

test('only measured majorities identify a likely busy component', () => {
  const series = {t:[105,130,150,170],stutter_count:[3,1,2,null],stutter_gpu:[2,0,1,1],
    stutter_cpu:[0,1,1,null],slow_second_estimate:[null,null,null,1],max_frametime_ms:[60,50,45,35]};
  const {moments} = diagnose(series);
  assert.deepEqual(moments.map(m=>m.title),['Likely GPU stutter','Likely CPU or game stutter','Frame stutter']);
  const older=diagnose({t:[150],slow_second_estimate:[1],stutter_gpu:[1],max_frametime_ms:[33]});
  assert.equal(older.moments[0].title,'Slow second (estimate)');
  assert.match(older.coverage,/estimated/);
});

test('PC freezes take precedence over gaps, and offline play never gets network diagnoses', () => {
  const s={t:[125,170],spike:[1,1],pc_freeze:[1,0],max_rx_gap_ms:[400,240],max_frametime_ms:[250,12]};
  assert.equal(diagnose(s).moments[0].title,'Likely PC freeze');
  const offline=diagnose(s,{session_kind:'play'});
  assert.deepEqual(offline.moments,[]);
  assert.doesNotMatch(offline.coverage,/network/i);
});

test('sharp drops need five consecutive positive FPS samples and allow a measured zero', () => {
  const t=[100,101,102,103,104,105], fps=[94,100,102,120,100,50];
  assert.equal(diagnose({t,fps}).moments[0].title,'Sharp FPS drop');
  assert.equal(diagnose({t:[...t.slice(0,5),108],fps}).moments.length,0);
  for (const last of [51,null,0]) {
    fps[5]=last;
    assert.equal(diagnose({t,fps}).moments.length,last===0?1:0);
  }
  fps[3]=null;
  assert.equal(diagnose({t,fps}).moments.length,0);
});

test('unavailable timing and measured zero have distinct explanations', () => {
  const missing=diagnose({}), measured=diagnose({t:[100],stutter_count:[0],max_rx_gap_ms:[12]}, {end:101});
  assert.equal(missing.measured,false);
  assert.match(missing.coverage,/Frame stutter capture unavailable.*Network timing unavailable/);
  assert.equal(measured.measured,true);
  assert.equal(measured.coverage,'');
  assert.deepEqual(measured.moments,[]);
  const partial=diagnose({t:[100,101],stutter_count:[0,0]});
  assert.match(partial.coverage,/2 of 200 seconds/);
  assert.match(run(`momentPanel(${JSON.stringify(partial)}, {spikes:2})`),/summary reports interruptions/);
});

test('latest summary uses the right PC, escapes labels and omits unavailable actions', () => {
  const html = run('lastRecording({start:100, minutes:5, game:"<tag>", pc:"A & B", id:"100~A/B",spikes:1,worst_spike_ms:210})');
  assert.match(html,/#\/match\/100~A%2FB\/key-moments">Explore key moments<\/a>/);
  assert.match(html,/&lt;tag&gt;/);
  assert.match(html,/A &amp; B/);
  assert.match(html,/Frame stutter capture unavailable/);
  const play=run('lastRecording({start:100,id:100,session_kind:"play",game:"Solo",minutes:3,stutters:{method:"per-frame",count:0,observed_seconds:180}})');
  assert.doesNotMatch(play,/Connection|spikes|key-moments/);
  assert.match(play,/Latest play session/);
  assert.equal(run('lastRecording(null)'),'');
});

test('zoom uses elapsed timestamps even with a long capture gap', () => {
  const data='[[100,1],[110,2],[10000,3],[10010,4]]';
  assert.equal(run(`timeIndex(${data},9999)`),2);
  assert.equal(run(`timeIndex(${data},10000)`),2);
  assert.equal(run(`timeIndex(${data},11000)`),4);
  assert.equal(run('momentTime(3723)'),'1:02:03');
});

test('a jump near either edge clips to the timeline without shifting the opposite edge', () => {
  assert.deepEqual(json('momentWindow(106,{min:101000,max:180000})'),{startValue:101000,endValue:116000});
  assert.deepEqual(json('momentWindow(178,{min:101000,max:180000})'),{startValue:168000,endValue:180000});
});

test('a shared moment zooms the timeline on touch and reset preserves existing markers', () => {
  const actions=[], marks=[], detail={}, reset={};
  let hash;
  const button={setAttribute(name,v){ this[name]=v; },focus(){}};
  const panel={isConnected:true,querySelectorAll:()=>[button],querySelector:()=>detail,scrollIntoView(){}};
  const plot={setOption(o){if(o.series) marks.push(o.series[0].markLine.data);},
    dispatchAction(a){actions.push(a);},on(){}};
  const sandbox=vm.createContext({
    localStorage:{getItem:()=>null}, Intl, URLSearchParams, matchMedia:()=>({matches:true}),
    document:{getElementById:id=>id==='moments'?panel:reset,addEventListener(){}},
    requestAnimationFrame:fn=>fn(), history:{replaceState:(_,__,url)=>{hash=url;}},
    plot,
  });
  vm.runInContext(appSource(),sandbox);
  sandbox.echarts={connect(){}};
  vm.runInContext(`bindMoments({id:"100~Living room",start:100}, {moments:[{t:130,detail:"Evidence"}]}, "30",
    [plot], [["FPS","",[{markLine:{data:[{xAxis:102000}]}}]]], {min:100000,max:300000})`,sandbox);
  assert.equal(hash,'#/match/100~Living%20room/30');
  assert.equal(button['aria-pressed'],'true');
  assert.equal(detail.textContent,'00:30 · Evidence');
  assert.equal(actions[0].startValue,120000);
  assert.equal(actions[0].endValue,140000);
  assert.equal(marks[0][1].xAxis,130000);
  reset.onclick();
  assert.equal(hash,'#/match/100~Living%20room');
  assert.equal(button['aria-pressed'],'false');
  assert.equal(marks[1].length,1);
  assert.equal(marks[1][0].xAxis,102000);
  assert.equal(actions[1].end,100);
});

test('ping comparisons distinguish zero, missing data and small samples', () => {
  const low = {label:'Low', count:12, timed:2, spikes_per_hour:0, rated:0};
  const high = {label:'High', count:10, timed:2, spikes_per_hour:18, estimates:1, rated:0};
  const panel = (a,b) => run('pingTierPanel('+JSON.stringify([a,b])+')');
  const html = panel(low,high);
  assert.match(html,/None were measured/);
  assert.match(html,/Includes estimated ping/);
  assert.doesNotMatch(html,/×|Infinity|NaN/);
  for (const row of [{...low,timed:1},{...low,spikes_per_hour:null}]) {
    assert.match(panel(row,high),/Collecting data/);
    assert.doesNotMatch(panel(row,high),/similar|No clear increase|×|None were measured/);
  }
});

test('before and after uses measured samples and requires separated ranges for a trend', () => {
  const compare = (a,b,dir=1) => json('reviewChange('+[a,b].map(rows=>JSON.stringify(rows.map(x=>({x})))).join(',')+',"x",'+dir+')');
  assert.equal(compare([99,100,101],[107,108,109]).trend,'Improvement');
  assert.equal(compare([99,100,101],[107,108,109],-1).trend,'Regression');
  assert.equal(compare([99,100,101],[106,107,108]).trend,'');
  assert.equal(compare([99,100,109],[109,110,111]).trend,'');
  assert.equal(compare([99,100,null],[109,110,111]).trend,'');
  assert.equal(compare([0,0,0],[109,110,111]).pct,null);
  assert.deepEqual(compare([null],[0]),{from:null,to:0,pct:null,n:0,m:1,trend:''});
  assert.match(run('(()=>{ const r={id:4}; return reviewResults([r],[r],"single") })()'),/different recordings/);
});

test('hardware detection ignores missing components and separates driver rollbacks', () => {
  const rows = [{id:1,start:1,gpu:'A',gpu_driver:'1'}, {id:2,start:2,gpu:'A',cpu:'X',gpu_driver:'2'},
    {id:3,start:3,gpu:'unknown',cpu:'X',gpu_driver:'unknown'}, {id:4,start:4,gpu:'B',cpu:'X',gpu_driver:'1'}];
  const changes = mode => json('changePoints('+JSON.stringify(rows.slice().reverse())+',"'+mode+'").map(p=>[p.id,p.before.length,p.after.length])');
  assert.deepEqual(changes('hardware'),[['4',3,1]]);
  assert.deepEqual(changes('driver'),[['4',1,1],['2',1,1]]);
});

test('play activity uses local days, duration weighting and best recorded FPS per game', () => {
  const stats=json(`(()=>{
    const row=(d,minutes,fps_avg)=>({start:+new Date(2026,4,d,12)/1000,game:"A",minutes,fps_avg});
    return activityStats([row(13,20,null),row(14,5,100),row(15,15,200)],new Date(2026,4,20));
  })()`);
  assert.deepEqual(stats.current,{minutes:20,fps:175});
  assert.deepEqual(stats.previous,{minutes:20,fps:null});
  assert.equal(stats.best[0].fps_avg,200);
  assert.equal(stats.cells.at(-1).key,'2026-05-20');
  assert.match(run('recordingHealth({})'),/No temperature data.*Network not measured.*No frame timing/);
});

test('unrated and unmapped locations remain visible without implying a rating', () => {
  const card=run('regionPanel({regions:["Sydney, AU","Unknown"].map(region=>({region,game:"<test>",count:1,rated:0,rough:0,network_metrics:{}})),history:[]})');
  assert.equal(card.match(/class="map-pin/g).length,1);
  assert.match(card,/Unmapped locations/);
  assert.match(card,/Unrated/);
  assert.doesNotMatch(card,/0\/0|<test>/);
  assert.equal(run('fileSize(null)'),'Not reported');
});

test('the region map centres on the viewer and wraps markers across the date line', () => {
  const home = 'mapCentre("Pacific/Auckland").point';
  assert.deepEqual(json(home), [175,-37]);
  assert.deepEqual(json(`mapPoint(regionLocation("Auckland, NZ"),${home})`), [50,50]);
  assert.ok(run(`mapPoint(regionLocation("Sydney, AU"),${home})[0] < 50`));
  assert.ok(run(`mapPoint(regionLocation("Honolulu, US"),${home})[0] > 50`));
  assert.deepEqual(json('mapPoint([0,52], mapCentre("Europe/London").point)'),[50,50]);
  assert.deepEqual(json('mapCentre("Asia/Calcutta")'), json('mapCentre("Asia/Kolkata")'));
  assert.deepEqual(json('mapCentre("UTC")'), {point:[0,12.5],city:""});
  assert.ok(run('Object.values(ZONE_CENTRES).every(home => Object.values(REGION_CENTRES).every(p => mapPoint(p,home).every(n => n>=0 && n<=100)))'));
});

test('idle check-ins change the PC light without reporting a live recording', async () => {
  const sandbox = vm.createContext({ localStorage:{getItem:()=>null}, Intl, URLSearchParams });
  vm.runInContext(appSource(),sandbox);
  const exec = code => vm.runInContext(code,sandbox);
  exec('state.pcs=[{name:"Desk",matches:1}]; let connected=["Desk"]; api=async path=>{if(path!=="/api/live") throw Error(path);return {pcs:[],connected}}');
  assert.equal(await exec('loadLive()'),false);
  assert.equal(exec('state.connected[0]'),'Desk');
  assert.equal(exec('livePcs().length'),0);
  assert.equal(await exec('connected=[]; loadLive()'),false);
  assert.equal(exec('state.connected.length'),0);
});

test('switching PCs clears a missing 3DMark test and displays the available results immediately', async () => {
  const sandbox = vm.createContext({localStorage:{getItem:()=>null}, Intl, URLSearchParams});
  vm.runInContext(appSource(),sandbox);
  const exec = code => vm.runInContext(code,sandbox);
  exec(`state.benchTest="Time Spy"; state.pc="Desk"; api=async path=>({
    tests:["Steel Nomad"],summary:[],runs:path.includes("test=")?[]:[{test:"Steel Nomad"}]
  })`);
  const view = await exec('viewBenchmarks()');
  assert.equal(exec('state.benchTest'),'');
  assert.match(view.html,/id="b-runs"/);
  assert.match(view.html,/#\/sessions\/play/);
});

test('tuning advice escapes settings and stays reviewed when acknowledged', () => {
  const advice = {title:'<tag>',action:'Repeat',changes:['<driver>'],limitations:['Unknown'],signature:'x',quality:'Limited'};
  const markup = (reviewed) => run(`tuneAdvice(${JSON.stringify({...advice,acknowledged:reviewed})})`);
  assert.match(markup(false), /data-tune="ack"/);
  assert.doesNotMatch(markup(true), /data-tune="ack"|<tag>|<driver>/);
  assert.match(markup(true), /&lt;driver&gt;/);
});

test('tuning renders empty and unsupported GPU states without suggesting writes', async () => {
  const local = vm.createContext({PlayScopeLocations:require('../static/locations.js'),localStorage:{getItem:()=>null},URLSearchParams,Intl});
  vm.runInContext(appSource(),local);
  const page = (gpu) => vm.runInContext(`api=async()=>({gpu:"${gpu}",devices:{id:"Intel Arc"},configs:{},groups:{},records:[],sessions:[],incidents:[]});viewTuning([])`,local);
  assert.match((await page("")).html,/No GPU recordings/);
  assert.match((await page("id")).html,/No readable tuning settings/);
});
