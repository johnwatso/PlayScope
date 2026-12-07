const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const path = require('node:path');

function page(saved = {}, { light = false, blocked = false } = {}) {
  const events = [];
  const dataset = {};
  const metas = [{ content: '', removeAttribute() { this.media = null; } }];
  const media = { matches: light, addEventListener: (_, fn) => { media.change = fn; } };
  const window = { matchMedia: () => media, dispatchEvent: (e) => events.push(e.type) };
  const context = vm.createContext({ window, document: { documentElement: { dataset }, querySelectorAll: () => metas }, Event,
    localStorage: {
      getItem: (k) => { if (blocked) throw Error('blocked'); return saved[k] ?? null; },
      setItem: (k, v) => { if (blocked) throw Error('blocked'); saved[k] = v; },
    },
  });
  vm.runInContext(fs.readFileSync(path.join(__dirname, '../static/appearance.js'), 'utf8'), context);
  return { appearance: window.playScopeAppearance, dataset, media, events, saved, metas };
}

test('first visit follows the device, including changes while the page is open', () => {
  const p = page({}, { light: true });
  assert.equal(p.dataset.theme, 'light');
  assert.equal(p.appearance.theme, 'system');
  p.media.matches = false;
  p.media.change();
  assert.equal(p.dataset.theme, 'dark');
  assert.deepEqual(p.events, ['appearancechange', 'appearancechange']);
});

test('explicit choices survive reload and override device changes', () => {
  const p = page();
  p.appearance.set('theme', 'light');
  p.appearance.set('accent', 'purple');
  p.media.change();
  assert.deepEqual(p.dataset, { theme: 'light', accent: 'purple' });
  assert.deepEqual(page(p.saved).dataset, p.dataset);
  p.appearance.set('theme', 'system');
  assert.equal(p.dataset.theme, 'dark');
});

test('invalid saved or submitted values cannot become attributes', () => {
  const p = page({ theme: '<bad>', accent: 'unknown' });
  p.appearance.set('theme', 'unknown');
  p.appearance.set('accent', '<bad>');
  p.appearance.set('__proto__', 'light');
  assert.deepEqual(p.dataset, { theme: 'dark', accent: 'blue' });
});

test('appearance works when browser storage is blocked', () => {
  const p = page({}, { blocked: true });
  p.appearance.set('theme', 'light');
  p.appearance.set('accent', 'rose');
  assert.deepEqual(p.dataset, { theme: 'light', accent: 'rose' });
});

test('the browser bar takes the chosen theme, not only the device one', () => {
  const p = page({ theme: 'light' }, { light: false });
  assert.equal(p.metas[0].content, '#f4f4f9');
  p.appearance.set('theme', 'dark');
  assert.equal(p.metas[0].content, '#0b0c19');
});
