const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const path = require('node:path');
const source = fs.readFileSync(path.join(__dirname, '../static/app.js'), 'utf8');
const context = vm.createContext({ document: {getElementById: () => ({})}, window: {addEventListener() {}}, localStorage: {getItem() {return null;}} });
vm.runInContext(source.slice(0, source.indexOf('document.querySelector(".skip").addEventListener')), context);
const run = expression => vm.runInContext(expression, context);

test('trend breaks after a session gap, using match end rather than start', () => {
  const result = JSON.parse(JSON.stringify(run('trendPoints([[1000,200,150,5000],[6000,210,160,6500],[10000,190,140,10500]],1)')));
  assert.deepEqual(result, [[1000000,200],[6000000,210],[6500001,null],[10000000,190]]);
});
test('missing input latency does not infer absence of input', () => {
  assert.equal(run('c2p(null)'), 'Mouse click latency unavailable');
  assert.equal(run('c2p(0)'), 'Mouse click→display 0.0 ms');
});
test('comparison baseline defaults to stock and recovers when filtered out', () => {
  run('comparisonControls("profiles", {}, [{profile:"undervolt"},{profile:"stock"}], "profile")');
  assert.equal(run('state.baseline.profiles'), 'stock');
  run('comparisonControls("profiles", {}, [{profile:"undervolt"}], "profile")');
  assert.equal(run('state.baseline.profiles'), 'undervolt');
});
test('callouts escape game names and diagnostic inventory escapes metadata', () => {
  const output = run('observations([{id:1,start:1000,game:"<img src=x>",minutes:5,lost_packets:20,stalls:2}])');
  assert.ok(output.includes('&lt;img src=x&gt;'));
  assert.ok(!output.includes('<img src=x>'));
  assert.ok(run('diagnosticsPanel({cpu:"<script>"})').includes('&lt;script&gt;'));
});
test('old matches have a clear diagnostic inventory state', () => {
  assert.ok(run('diagnosticsPanel({})').includes('This match predates diagnostic inventory'));
});

test('game charts omit inactive days by default and preserve an elapsed-time option', () => {
  const option = run('gameTrendOption({game:"Test",trend:[[1000,200,150,1100],[200000,210,160,200100]]},45,"matches")');
  assert.equal(option.xAxis.type, 'category');
  assert.equal(option.xAxis.data.length, 2);
  assert.equal(option.series[0].data.length, 2);
  const timed = run('gameTrendOption({game:"Test",trend:[[1000,200,150,1100],[200000,210,160,200100]]},45,"time")');
  assert.equal(timed.xAxis.type, 'time');
  assert.equal(timed.series[0].data[1][1], null);
});

test('server ordering prioritises avoidance evidence without penalising missing ping', () => {
  const result=run('sortedServers([{count:1,last:1,assessment:{priority:1},network_metrics:{loss_pct:null,ping_ms:null}},{count:5,last:2,assessment:{priority:3},network_metrics:{loss_pct:2,ping_ms:null}},{count:5,last:3,assessment:{priority:0},network_metrics:{loss_pct:0,ping_ms:0}}],"worst")');
  assert.equal(result[0].assessment.priority,3);
  assert.equal(result[2].assessment.priority,0);
  const best=run('sortedServers([{count:5,last:1,assessment:{priority:2},network_metrics:{loss_pct:2,ping_ms:10}},{count:5,last:1,assessment:{priority:0},network_metrics:{loss_pct:0,ping_ms:null}}],"best")');
  assert.equal(best[0].assessment.priority,0);
});
test('recommendations explain their status without invented health percentages', () => {
  const output=run('serverAssessment({status:"avoid",label:"Consider blocking",matches:6,sessions:3})');
  assert.ok(output.includes('Consider blocking'));
  assert.ok(output.includes('6 measured matches'));
  assert.ok(!output.includes('/100'));
  assert.ok(!output.includes('score-track'));
  assert.ok(run('serverAssessment({status:"insufficient",label:"<script>",matches:1,sessions:1})').includes('&lt;script&gt;'));
});
