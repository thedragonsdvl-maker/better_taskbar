const $ = (s, r = document) => r.querySelector(s);
const send = (t, id = '', x = {}) => chrome.webview.postMessage(JSON.stringify({ t, id, ...x }));
const el = (tag, cls, text) => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text != null) e.textContent = text;
  return e;
};
const icon = a => {
  const i = el('i', 'ic' + (a.full ? ' full' : ''));
  if (a.icon) { const m = new Image(); m.src = 'icons/' + a.icon; m.draggable = false; i.append(m); }
  return i;
};
const tile = (a, onclick) => {
  const d = el('div', 'app');
  d.title = a.name;
  d.append(icon(a), el('span', '', a.name));
  d.onclick = () => onclick(a);
  d.oncontextmenu = e => { e.preventDefault(); send('menu', a.id); };
  return d;
};
// search ignores diacritics: start of the name first, then start of a word, then anywhere
const norm = s => s.toLowerCase().normalize('NFD').replace(/[̀-ͯ]/g, '');
const match = (apps, q) => {
  q = norm(q.trim());
  if (!q) return apps;
  const rank = a => {
    const n = norm(a.name);
    return n.startsWith(q) ? 0 : n.split(/[\s\-_.]+/).some(w => w.startsWith(q)) ? 1 : n.includes(q) ? 2 : 9;
  };
  return apps.map(a => [rank(a), a]).filter(x => x[0] < 9).sort((a, b) => a[0] - b[0]).map(x => x[1]);
};
const load = (k, d) => { try { return JSON.parse(localStorage[k]) ?? d; } catch { return d; } };
const store = (k, v) => localStorage[k] = JSON.stringify(v);
const launch = a => {
  const u = load('uses', {});
  u[a.id] = (u[a.id] || 0) + 1;
  store('uses', u);
  send('launch', a.id);
};

// preferences arrive before any other data
let prefs = {}, version = '', spoken = null;
const tr = s => LANGS[prefs.lang]?.[s] ?? s;
const dur = ms => prefs.anim === false ? 1 : ms * 100 / (prefs.speed || 100);
const translate = () => {
  const w = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  while (w.nextNode()) {
    const n = w.currentNode, t = n.data.trim();
    if (t && !n.parentNode.closest('script,style')) n.data = n.data.replace(t, tr(t));
  }
  for (const a of ['title', 'placeholder', 'aria-label']) document.querySelectorAll(`[${a}]`).forEach(e => e.setAttribute(a, tr(e.getAttribute(a))));
};
const applyPrefs = () => {
  const r = document.documentElement, v = (k, x) => r.style.setProperty(k, x);
  v('--accent', prefs.accent);
  v('--round', prefs.round / 100);
  v('--ir', prefs.shape + '%');
  v('--cols', prefs.columns);
  v('--bi', prefs.icons + 'vh');
  r.classList.toggle('still', !prefs.anim);
};
const on = h => {
  chrome.webview.addEventListener('message', e => {
    const d = e.data;
    if (d.t === 'prefs') {
      // rebuilding from scratch is the simplest way to change text already on screen
      if (spoken && spoken !== d.p.lang) return location.reload();
      prefs = d.p;
      version = d.version;
      applyPrefs();
      if (!spoken) { spoken = prefs.lang; document.documentElement.lang = spoken; translate(); }
    }
    h[d.t]?.(d);
  });
  send('ready');
};
addEventListener('contextmenu', e => e.preventDefault());
addEventListener('error', e => send('log', location.pathname + ': ' + e.message));

// speaker and battery, shared by the bar and the quick settings
const speaker = (mute, vol) => '<svg viewBox="0 0 24 24"><path d="M4 9.5v5h3.5l4.500 4v-13l-4.500 4z"/>' + (mute ? '<path d="m16 9.500 5 5M21 9.500l-5 5"/>'
  : (vol > 0 ? '<path d="M15.500 9a4.200 4.200 0 0 1 0 6"/>' : '') + (vol > 50 ? '<path d="M18 6.500a8 8 0 0 1 0 11"/>' : '')) + '</svg>';
const battery = s => `<span class="bat${s.charging ? ' ch' : s.battery <= 20 ? ' low' : ''}"><i style="width:${s.battery}%"></i>`
  + (s.charging ? '<svg viewBox="0 0 10 14"><path d="M6.300.600 1 8h3.300l-.700 5.400L9 5.800H5.600z"/></svg>' : '') + `<b>${s.battery}</b></span>`;
