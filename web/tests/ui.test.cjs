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
  assert.equal(run('c2p(null)'), 'Click→photon unavailable');
  assert.equal(run('c2p(0)'), 'Click→photon 0.0 ms');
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
