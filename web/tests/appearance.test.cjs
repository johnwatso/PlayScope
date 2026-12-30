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
  assert.deepEqual(p.dataset, { ui: 'glass', theme: 'light', accent: 'purple' });
  assert.deepEqual(page(p.saved).dataset, p.dataset);
  p.appearance.set('theme', 'system');
  assert.equal(p.dataset.theme, 'dark');
});

test('dashboard style persists separately from theme and accent', () => {
  const p = page({ ui: 'other', theme: 'light', accent: 'purple' });
  assert.equal(p.appearance.ui, 'glass');
  p.appearance.set('ui', 'classic');
  p.appearance.set('ui', 'other');
  assert.deepEqual(page(p.saved).dataset, { ui: 'classic', theme: 'light', accent: 'purple' });
  p.appearance.set('ui', 'glass');
  assert.equal(page(p.saved).appearance.ui, 'glass');
  const privatePage = page({}, { blocked: true });
  privatePage.appearance.set('ui', 'classic');
  assert.equal(privatePage.dataset.ui, 'classic');
});

test('invalid saved or submitted values cannot become attributes', () => {
  const p = page({ theme: '<bad>', accent: 'unknown' });
  p.appearance.set('theme', 'unknown');
  p.appearance.set('accent', '<bad>');
  p.appearance.set('__proto__', 'light');
  assert.deepEqual(p.dataset, { ui: 'glass', theme: 'dark', accent: 'blue' });
});

test('appearance works when browser storage is blocked', () => {
  const p = page({}, { blocked: true });
  p.appearance.set('theme', 'light');
  p.appearance.set('accent', 'rose');
  assert.deepEqual(p.dataset, { ui: 'glass', theme: 'light', accent: 'rose' });
});

test('the browser bar takes the chosen theme, not only the device one', () => {
  const p = page({ theme: 'light' }, { light: false });
  assert.equal(p.metas[0].content, '#f4f4f9');
  p.appearance.set('theme', 'dark');
  assert.equal(p.metas[0].content, '#0b0c19');
});

test('primary button gradients and shared secondary text meet AA in every theme and accent', () => {
  const css = fs.readFileSync(path.join(__dirname, '../static/app.css'), 'utf8').replace(/\/\*[\s\S]*?\*\//g,'');
  const rules = [...css.matchAll(/([^{}]+)\{([^{}]+)\}/g)];
  const rgb = hex => hex.match(/[0-9a-f]{2}/gi).map(n=>parseInt(n,16));
  const luminance = color => color.map(n=>n/255).map(n=>n<=.04045?n/12.92:((n+.055)/1.055)**2.4).reduce((a,n,i)=>a+n*[.2126,.7152,.0722][i],0);
  const ratio = (a,b) => (Math.max(luminance(a),luminance(b))+.05)/(Math.min(luminance(a),luminance(b))+.05);
  const mix = (a,b,p) => a.map((n,i)=>n*p+b[i]*(1-p));
  for(const theme of ['dark','light']) for(const accent of ['blue','purple','rose']) {
    const tokens = {};
    for(const [,selector,body] of rules) {
      const sel=selector.trim();
      if(!/^:root(?:\[data-(?:theme|accent)="[a-z]+"\])*$/.test(sel)) continue;
      if([...sel.matchAll(/\[data-(theme|accent)="([a-z]+)"\]/g)].some(([,key,value])=>({theme,accent})[key]!==value)) continue;
      for(const [,key,value] of body.matchAll(/(--[a-z0-9-]+):\s*(#[0-9a-f]{6})/gi)) tokens[key]=rgb(value);
    }
    const filled = tokens['--accent-fill'], other=tokens['--accent-fill-2'];
    for(let step=0;step<=20;step++) {
      const end = mix(filled,other,.6);
      assert.ok(ratio([255,255,255],mix(filled,end,step/20))>=4.5,`${theme}/${accent} primary gradient`);
    }
    for(const fg of ['--text','--muted','--inactive','--link']) for(const bg of ['--panel','--raised']) {
      assert.ok(ratio(tokens[fg],tokens[bg])>=4.5,`${theme}/${accent} ${fg} on ${bg}`);
    }
  }
  const finalsCss=fs.readFileSync(path.join(__dirname,'../static/finals.css'),'utf8');
  const deep=rgb(finalsCss.match(/--f-red-deep:\s*(#[0-9a-f]{6})/i)[1]);
  assert.ok(ratio([255,255,255],deep)>=4.5,'Finals filled labels');
});
