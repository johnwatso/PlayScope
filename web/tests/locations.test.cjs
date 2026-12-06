const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const path = require('node:path');

const web = path.join(__dirname, '..');
const window = {};
vm.runInContext(fs.readFileSync(path.join(web, 'static/locations.js'), 'utf8'), vm.createContext({ window }));
const { countryCode, flagUrl, supported } = window.PlayScopeLocations;

test('bare provider city names', () => {
  assert.equal(countryCode('Melbourne'), 'AU');
  assert.equal(countryCode('Sydney'), 'AU');
  assert.equal(countryCode('Tokyo'), 'JP');
  assert.equal(countryCode('Singapore'), 'SG');
  assert.equal(countryCode('Hong Kong'), 'HK');
  assert.equal(flagUrl('Melbourne'), '/flags/au.svg');
});

test('explicit country after the last comma', () => {
  assert.equal(countryCode('Port Melbourne, AU'), 'AU');
  assert.equal(countryCode('Singapore, SG'), 'SG');
  assert.equal(countryCode('Dallas, US'), 'US');
  assert.equal(countryCode('Santiago de Queretaro, MX'), 'MX');
  assert.equal(countryCode('Dallas,us'), 'US');
  assert.equal(flagUrl('London, GB'), '/flags/gb.svg');
});

test('case and spacing do not matter', () => {
  assert.equal(countryCode('  tokyo '), 'JP');
  assert.equal(countryCode('SAO   PAULO'), 'BR');
  assert.equal(countryCode('Northern Virginia,   us'), 'US');
});

test('labels older collectors recorded', () => {
  assert.equal(countryCode('US West'), 'US');
  assert.equal(countryCode('US East (S. Carolina)'), 'US');
  assert.equal(countryCode('US Central (Iowa)'), 'US');
  assert.equal(countryCode('Czech Republic'), 'CZ');
  assert.equal(countryCode('Saudi Arabia'), 'SA');
  assert.equal(countryCode('us-east7'), 'US');
});

test('unknown, ambiguous and regional labels get no flag', () => {
  for (const label of ['', ' ', 'Unknown', 'Europe', 'Asia', 'Global', 'europe-west15', 'northamerica-northeast3',
    'Springfield', 'Columbus', 'Portland', 'Melbourne, FL, US', 'Sydney, NSW', 'Sydney: NSW', 'Melbourne:AU',
    'Paris, TX', 'London, UK', 'Somewhere, EU', 'Somewhere, XX', 'US', 'US North', 'us-east', 'constructor',
    'toString', '__proto__', 'hasOwnProperty']) {
    assert.equal(countryCode(label), null, label);
    assert.equal(flagUrl(label), null, label);
  }
});

test('hostile input never becomes a path or URL', () => {
  for (const label of ['../../etc/passwd, AU', 'x/../au', 'Tokyo/../../x', 'https://evil.example/a.svg',
    '<img src=x onerror=alert(1)>', 'Tokyo\u0000', 'A'.repeat(81) + ', AU', null, undefined, 42, {}, ['Tokyo'],
    { toString: () => 'Tokyo' }]) {
    const url = flagUrl(label);
    assert.ok(url === null || /^\/flags\/[a-z]{2}\.svg$/.test(url), String(label));
  }
  assert.equal(flagUrl({ toString: () => 'Tokyo' }), null);
});

test('every supported code has a bundled flag, and nothing else is bundled', () => {
  const files = fs.readdirSync(path.join(web, 'static/flags')).filter((f) => f.endsWith('.svg')).sort();
  assert.deepEqual(files, [...supported].map((c) => `${c.toLowerCase()}.svg`).sort());
  for (const f of files) {
    const svg = fs.readFileSync(path.join(web, 'static/flags', f), 'utf8');
    assert.match(svg, /^<svg xmlns="http:\/\/www\.w3\.org\/2000\/svg"/, f);
    assert.doesNotMatch(svg, /<script|\son[a-z]+=|href|foreignObject|url\(/i, f);
  }
});

test('every country in the bundled location data and every reviewed name has a flag', () => {
  const labels = new Set(fs.readFileSync(path.join(web, 'regions.tsv'), 'utf8').split('\n')
    .filter((l) => l && !l.startsWith('#')).map((l) => l.split('\t')[1]));
  for (const label of labels) {
    if (/, [A-Z]{2}$/.test(label)) assert.ok(countryCode(label), label);
  }
  // A name added to region_data.py NAMES needs a country here too.
  const names = fs.readFileSync(path.join(web, 'region_data.py'), 'utf8').match(/NAMES = \{([\s\S]*?)\n\}/)[1];
  for (const [, name] of names.matchAll(/'[^']+':'([^']+)'/g)) assert.ok(countryCode(name), name);
});
