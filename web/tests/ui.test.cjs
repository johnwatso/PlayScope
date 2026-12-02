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

test('server score ordering puts missing values last and preserves zero', () => {
  const result = run('sortedServers([{count:1,last:1,network_score:{value:null}},{count:1,last:1,network_score:{value:0}},{count:1,last:1,network_score:{value:100}}],"worst")');
  assert.equal(result[0].network_score.value,0);
  assert.equal(result[2].network_score.value,null);
  const best = run('sortedServers([{count:1,last:1,network_score:{value:10}},{count:1,last:1,network_score:{value:90}}],"best")');
  assert.equal(best[0].network_score.value,90);
});
test('score presentation distinguishes missing measurements from a score of zero', () => {
  assert.ok(run('serverScore({value:null})').includes('Needs packet loss and ping'));
  const output=run('serverScore({value:0,grade:"Poor",history:"Limited history",provisional:true,matches:1,minutes:10})');
  assert.ok(output.includes('Provisional'));
  assert.ok(output.includes('>0<'));
});

test('health is displayed as a percentage with measurement coverage', () => {
  const output=run('serverScore({value:95.5,grade:"Good",history:"Limited history",provisional:true,matches:1,minutes:10,coverage_pct:90})');
  assert.ok(output.includes('95.5<small>%'));
  assert.ok(output.includes('90.0% probe coverage'));
  assert.ok(!output.includes('/100'));
});
