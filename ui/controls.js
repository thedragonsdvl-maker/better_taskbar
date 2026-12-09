// Controls bound to a preference: they send every change and follow changes made elsewhere.
const syncs = [];
const sync = () => syncs.forEach(f => f());
const bound = (e, f) => { syncs.push(f); if (prefs.accent) f(); return e; };
let patch = null;
const put = p => {
  Object.assign(prefs, p);
  applyPrefs();
  sync();
  // a dragged slider sends at most one message per frame
  if (!patch) requestAnimationFrame(() => { send('set', '', { p: patch }); patch = null; });
  patch = { ...patch, ...p };
};
const row = (title, sub, ctl) => {
  const r = el('div', 'row'), d = el('div');
  d.append(tr(title));
  if (sub) d.append(el('small', '', tr(sub)));
  if (ctl) { ctl.ariaLabel ??= tr(title); r.append(d, ctl); } else r.append(d);
  return r;
};
const box = (...k) => { const b = el('div', 'box'); b.append(...k); return b; };
const btn = (text, f, cls = '') => { const b = el('button', 'btn ' + cls, tr(text)); b.onclick = f; return b; };
const toggle = k => {
  const b = el('button', 'tg');
  b.role = 'switch';
  b.onclick = () => put({ [k]: !prefs[k] });
  return bound(b, () => { b.classList.toggle('on', !!prefs[k]); b.ariaChecked = !!prefs[k]; });
};
const seg = (k, opts) => {
  const s = el('div', 'seg'), all = opts.map(([v, t]) => { const b = el('button', '', tr(t)); b.onclick = () => put({ [k]: v }); s.append(b); return [v, b]; });
  return bound(s, () => all.forEach(([v, b]) => { b.classList.toggle('on', prefs[k] === v); b.ariaPressed = prefs[k] === v; }));
};
const range = (k, min, max, step, unit = '') => {
  const d = el('div', 'rng'), i = el('input'), o = el('output');
  Object.assign(i, { type: 'range', min, max, step });
  let drag = false;
  i.onpointerdown = () => drag = true;
  i.onpointerup = i.onpointercancel = () => drag = false;
  i.oninput = () => put({ [k]: +i.value });
  d.append(i, o);
  return bound(d, () => {
    if (!drag) i.value = prefs[k];
    o.textContent = i.value + unit;
    i.style.setProperty('--f', (i.value - min) / (max - min) * 100 + '%');
  });
};
const colors = (k, list) => {
  const d = el('div', 'sw'), t = el('input');
  const all = list.map(c => { const b = el('button'); b.style.background = c; b.title = c; b.onclick = () => put({ [k]: c }); d.append(b); return [c, b]; });
  t.maxLength = 7;
  t.spellcheck = false;
  t.oninput = () => {
    const v = '#' + t.value.trim().replace(/^#/, '').toLowerCase(), ok = /^#[0-9a-f]{6}$/.test(v);
    t.classList.toggle('bad', !ok);
    if (ok) put({ [k]: v });
  };
  t.onblur = () => { t.classList.remove('bad'); sync(); };
  d.append(t);
  return bound(d, () => { all.forEach(([c, b]) => b.classList.toggle('on', c === prefs[k])); if (document.activeElement !== t) t.value = prefs[k]; });
};
const THEMES = [
  ['Miez de noapte', '#161823', '#3e7bfa', 100], ['Grafit', '#1d1d20', '#8d94a3', 115], ['Ocean', '#0b2b40', '#1ea7e8', 110], ['Pădure', '#11291f', '#2bb673', 110],
  ['Violet', '#25173d', '#9b6bff', 110], ['Apus', '#3d1c18', '#ff7a45', 105], ['Roz', '#38162b', '#f2559c', 105], ['Clar', '#2a2e3b', '#3e7bfa', 55],
];
const themes = () => {
  const g = el('div', 'themes'), all = THEMES.map(([n, tint, accent, dim]) => {
    const b = el('button', 'th'), i = el('i');
    i.style.background = `linear-gradient(150deg, color-mix(in srgb, ${tint} 45%, ${accent}), ${tint} 75%)`;
    i.style.setProperty('--a', accent);
    b.append(i, tr(n));
    b.onclick = () => put({ tint, accent, dim });
    g.append(b);
    return [b, () => prefs.tint === tint && prefs.accent === accent && prefs.dim === dim];
  });
  return bound(g, () => all.forEach(([b, on]) => { b.classList.toggle('on', on()); b.ariaPressed = on(); }));
};
const SHAPES = [[34, 'Rotunjită'], [50, 'Cerc'], [20, 'Moale'], [6, 'Pătrată']];
const LANG = [['ro', 'Română'], ['en', 'English']];
const PEEK = [['hover', 'La hover'], ['hold', 'Apăsare lungă'], ['off', 'Oprită']];

// any empty spot moves the window
const draggable = () => addEventListener('pointerdown', e => {
  if (e.button === 0 && !e.target.closest('button,input,.app')) send('drag');
});
