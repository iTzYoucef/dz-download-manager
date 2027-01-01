const $ = (s, root = document) => root.querySelector(s);
const $$ = (s, root = document) => [...root.querySelectorAll(s)];
const el = (tag, props = {}, ...kids) => { const e = Object.assign(document.createElement(tag), props); e.append(...kids); return e; };
const put = (e, text) => { if (e.textContent !== text) e.textContent = text; };
document.body.insertAdjacentHTML('afterbegin', ICON_DEFS);

async function api(cmd, args = {}) {
  const res = await fetch('/api', { method: 'POST', body: JSON.stringify({ cmd, ...args }) });
  const out = await res.json();
  if (!out.ok) throw new Error(out.error);
  return out;
}
let toastTimer;
function toast(text) {
  put($('#toast'), text);
  $('#toast').classList.add('on');
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => $('#toast').classList.remove('on'), 3600);
}
/** Runs a command and shows its error, if any. */
const run = (cmd, args) => api(cmd, args).then(r => (refresh(), r), e => { toast(e.message); });

const size = n => {
  if (n == null) return t('unknown');
  const u = ['B', 'KB', 'MB', 'GB', 'TB'];
  let i = 0;
  while (n >= 1000 && i < 4) { n /= 1024; i++; }
  return `${n.toFixed(i > 1 ? 2 : i ? 1 : 0)} ${u[i]}`;
};
const time = s => {
  if (!isFinite(s)) return '';
  s = Math.ceil(s);
  const two = n => String(n).padStart(2, '0');
  return s >= 3600 ? `${Math.floor(s / 3600)}:${two(Math.floor(s / 60) % 60)}:${two(s % 60)}` : `${Math.floor(s / 60)}:${two(s % 60)}`;
};
const part = i => i.size ? Math.min(1, i.downloaded / i.size) : 0;
const percent = i => `${(part(i) * 100).toFixed(1)}%`;
const left = i => i.status === 'running' && i.speed && i.size ? time((i.size - i.downloaded) / i.speed) : '';
const when = ms => ms ? new Date(ms).toLocaleString(lang === 'ar' ? 'ar-DZ-u-nu-latn' : 'en-GB', { day: '2-digit', month: 'short', hour: '2-digit', minute: '2-digit', hour12: false }) : '';
const label = i => { if (i.name) return i.name; try { return decodeURIComponent(new URL(i.url).pathname.split('/').pop()) || i.url; } catch { return i.url; } };
const host = u => { try { return new URL(u).host || 'BitTorrent'; } catch { return u; } };

let items = [], prefs = {}, info = {};
const chosen = new Set();
let anchor = null, group = 'all', sort = ['added', -1];

/* ---- Menus and toolbar ---- */

const picked = () => items.filter(i => chosen.has(i.id));
const each = (cmd, test, args) => Promise.all(picked().filter(test).map(i => run(cmd, { id: i.id, ...args })));
const can = {
  resume: i => i.status === 'paused' || i.status === 'error',
  stop: i => i.status === 'running' || i.status === 'queued',
  done: i => i.status === 'done',
};
const ACTIONS = {
  add: from => openAdd(from),
  video: from => openAdd(from),
  torrent: async () => { await run('pick_torrent'); },
  resume: from => { const one = picked().filter(can.resume); each('resume', can.resume); if (one.length === 1) showPanel(one[0].id, from); },
  stop: () => each('pause', can.stop),
  pause_all: () => run('pause_all'),
  resume_all: () => run('resume_all'),
  delete: from => askRemove(from),
  sweep: async () => { if (await run('clear_done')) toast(t('cleared')); },
  options: from => openOptions(from),
  scheduler: from => openScheduler(from),
  browser: from => { put($('#extDir'), ''); sheets.browser.open(from); },
  open: () => { const i = picked()[0]; if (i) i.status === 'done' ? run('open_file', { id: i.id }) : showPanel(i.id, rows.get(i.id)?.el); },
  open_folder: () => { const i = picked()[0]; if (i) run('open_folder', { id: i.id }); },
  copy: () => { const i = picked()[0]; if (i) navigator.clipboard.writeText(i.url).then(() => toast(t('copied')), () => {}); },
};
const usable = {
  resume: () => picked().some(can.resume), stop: () => picked().some(can.stop), delete: () => chosen.size > 0,
  pause_all: () => items.some(can.stop), resume_all: () => items.some(can.resume), sweep: () => items.some(can.done),
  open: () => chosen.size === 1, open_folder: () => chosen.size === 1, copy: () => chosen.size === 1,
};
const TOOLBAR = ['add', 'video', 0, 'resume', 'stop', 'pause_all', 0, 'delete', 'sweep', 0, 'options', 'scheduler', 'resume_all', 0, 'browser'];
const toolbar = $('.toolbar'), tools = {};
for (const n of TOOLBAR) {
  if (!n) { toolbar.append(el('hr')); continue; }
  const b = tools[n] = el('button', { innerHTML: toolIcon(n) }, el('span'));
  b.lastChild.dataset.t = n;
  b.onclick = () => ACTIONS[n](b);
  b.onpointerenter = b.onfocus = () => toolDrop.to(b.disabled ? null : b);
  toolbar.append(b);
}
const toolDrop = new Drop(toolbar, { lens: true });
toolbar.onpointerleave = () => toolDrop.to(null);
toolbar.addEventListener('focusout', () => toolDrop.to(null));

const entry = (action, key, text = action) => ({ text: t(text), key, off: usable[action] && !usable[action](), run: b => ACTIONS[action](sourceOf(b)) });
// A menu closes before its window opens, so that window grows from the menu bar instead.
let lastOwner = null;
const sourceOf = () => lastOwner;
const MENUS = {
  tasks: () => [entry('add', 'Ctrl+N', 'add_menu'), entry('video', '', 'video_menu'), entry('torrent', '', 'torrent_menu'), null, { text: t('exit'), run: () => api('window', { do: 'quit' }) }],
  file: () => itemMenu(),
  downloads: () => [entry('resume_all'), entry('pause_all'), null, entry('sweep'), null, entry('scheduler'), entry('options')],
  view: () => [
    { text: t('lang_menu'), run: () => patch({ lang: lang === 'en' ? 'ar' : 'en' }) }, null,
    ...['system', 'light', 'dark'].map(v => ({ text: t(`theme_${v}`), on: prefs.theme === v, run: () => patch({ theme: v }) })), null,
    { text: t('effects'), on: prefs.effects, run: () => patch({ effects: !prefs.effects }) },
  ],
  help: () => [entry('browser', '', 'browser_menu'), null, { text: t('about'), run: () => { put($('#version'), info.version); sheets.about.open(lastOwner); } }],
};
const itemMenu = () => [
  entry('open', 'Enter'), entry('open_folder'), { text: t('progress'), off: chosen.size !== 1, run: () => { const i = picked()[0]; showPanel(i.id, rows.get(i.id)?.el); } }, null,
  entry('resume'), entry('stop'), null, entry('copy'), { text: t('select_all'), key: 'Ctrl+A', run: selectAll }, null, entry('delete', 'Del'),
];
const menus = new Menus($('#menu'));
const menuButtons = Object.keys(MENUS).map(n => {
  const b = el('button', { role: 'menuitem' });
  b.dataset.t = `m_${n}`;
  b.setAttribute('aria-haspopup', 'menu');
  const open = () => { lastOwner = b; menus.open(b, MENUS[n]()); };
  b.onclick = () => menus.owner === b ? menus.close() : open();
  b.onpointerenter = () => { if (menus.owner && menus.owner !== b && menuButtons.includes(menus.owner)) open(); };
  b.onkeydown = e => { if (e.key === 'ArrowDown') { if (menus.owner !== b) open(); $('.entries:last-child button:not(:disabled)')?.focus(); e.preventDefault(); } };
  $('.menubar').append(b);
  return b;
});
menus.onSide = d => {
  const n = menuButtons.indexOf(menus.owner);
  if (n < 0) return;
  menuButtons[(n + d + menuButtons.length) % menuButtons.length].click();
  $('.entries:last-child button:not(:disabled)')?.focus();
};

/* ---- Categories ---- */

const KINDS = ['archive', 'document', 'audio', 'program', 'video', 'image', 'torrent', 'other'];
const ROOTS = { all: () => true, unfinished: i => i.status !== 'done', finished: i => i.status === 'done' };
const nodes = {};
const inGroup = (g, i) => { const [root, kind] = g.split('/'); return ROOTS[root](i) && (!kind || i.category === kind); };
for (const root in ROOTS) {
  const kids = el('div');
  const wrap = el('div', { className: `kids${root === 'all' ? ' open' : ''}` }, kids);
  const add = (key, label, icon, box) => {
    const b = nodes[key] = el('button', { className: 'node', innerHTML: icon });
    b.append(el('b'), el('small'));
    $('b', b).dataset.t = label;
    b.onclick = e => {
      if (e.target.closest('.twist')) return twist(b, wrap);
      group = key;
      treeDrop.to(b);
      render();
    };
    if (box !== kids) { b.prepend(el('i', { className: 'twist' })); b.setAttribute('aria-expanded', root === 'all'); b.ondblclick = () => twist(b, wrap); }
    box.append(b);
  };
  add(root, root, FOLDER, $('#tree'));
  $('#tree').append(wrap);
  for (const k of KINDS) add(`${root}/${k}`, k === 'video' ? 'videos' : k, fileIcon(k), kids);
}
const treeDrop = new Drop($('#tree'), { vertical: true });
function twist(b, wrap) {
  const open = wrap.classList.toggle('open');
  b.setAttribute('aria-expanded', open);
  if (!open && group.startsWith(b === nodes.all ? 'all/' : b === nodes.finished ? 'finished/' : 'unfinished/')) { group = group.split('/')[0]; render(); }
  // Follow the selected node while the branch opens.
  const until = performance.now() + 450;
  (function follow() { treeDrop.to(nodes[group]); if (performance.now() < until) requestAnimationFrame(follow); })();
}

/* ---- List ---- */

const COLUMNS = [['name', i => label(i).toLowerCase()], ['size', i => i.size || 0], ['status', i => i.status], ['left', i => i.speed ? (i.size - i.downloaded) / i.speed : 0], ['rate', i => i.speed], ['date', i => i.tried || i.added], ['from', i => host(i.url)]];
for (const [n] of COLUMNS) {
  const b = el('button', { onclick: () => { sort = [n, sort[0] === n ? -sort[1] : 1]; render(); } });
  b.dataset.t = `c_${n}`;
  b.dataset.n = n;
  $('.thead').append(b);
}
const rows = new Map();
function makeRow(id) {
  const cell = c => el('div', { className: c });
  const r = { el: el('div', { className: 'row', role: 'row' }), id };
  r.icon = el('i'); r.name = el('span', { dir: 'auto' });
  r.fill = el('i'); r.bar = el('div', { className: 'bar' }, r.fill); r.state = el('span');
  r.cells = { size: cell(''), left: cell(''), rate: cell(''), date: cell(''), from: cell('d') };
  r.el.append(el('div', { className: 'n' }, r.icon, r.name), r.cells.size, el('div', { className: 'st' }, r.state, r.bar), r.cells.left, r.cells.rate, r.cells.date, r.cells.from);
  for (const c of ['size', 'left', 'rate']) r.cells[c].dir = 'ltr';
  r.el.onpointerdown = e => { if (e.button === 0) select(id, e); else if (e.button === 2 && !chosen.has(id)) select(id, {}); };
  r.el.ondblclick = () => ACTIONS.open();
  r.el.oncontextmenu = e => { e.preventDefault(); lastOwner = r.el; menus.open({ x: e.clientX, y: e.clientY }, itemMenu()); };
  return r;
}
let shown = [];
function select(id, { ctrlKey, shiftKey }) {
  if (shiftKey && anchor) {
    const ids = shown.map(i => i.id), a = ids.indexOf(anchor), b = ids.indexOf(id);
    chosen.clear();
    if (a >= 0) ids.slice(Math.min(a, b), Math.max(a, b) + 1).forEach(x => chosen.add(x)); else chosen.add(id);
  } else if (ctrlKey) { chosen.has(id) ? chosen.delete(id) : chosen.add(id); anchor = id; }
  else { chosen.clear(); chosen.add(id); anchor = id; }
  render();
}
function selectAll() { shown.forEach(i => chosen.add(i.id)); render(); }
const grid = $('#rows');
grid.onpointerdown = e => { if (e.target === grid) { chosen.clear(); render(); } };
grid.oncontextmenu = e => e.preventDefault();

const STAGES = { merge: 's_merge', peers: 's_peers', check: 's_check' };
const stateText = i => ({
  done: () => t('s_done'), error: () => t('s_error'), queued: () => t('s_queued'),
  paused: () => i.size ? `${t('s_paused')} ${percent(i)}` : t('s_paused'),
  running: () => STAGES[i.stage] ? t(STAGES[i.stage]) : i.size && i.downloaded ? percent(i) : i.speed ? t('s_running') : t('s_connect'),
}[i.status]());

function render() {
  const listed = items.filter(i => i.status !== 'pending');
  for (const k in nodes) {
    nodes[k].setAttribute('aria-current', k === group);
    put($('small', nodes[k]), String(listed.filter(i => inGroup(k, i)).length || ''));
  }
  const by = (COLUMNS.find(c => c[0] === sort[0]) || [, i => i.added])[1];
  shown = listed.filter(i => inGroup(group, i)).sort((a, b) => { const x = by(a), y = by(b); return (x < y ? -1 : x > y ? 1 : a.id - b.id) * sort[1]; });
  for (const b of $$('.thead button')) b.dataset.n === sort[0] ? b.dataset.dir = sort[1] : delete b.dataset.dir;
  const ids = new Set(shown.map(i => i.id));
  for (const id of chosen) if (!ids.has(id)) chosen.delete(id);

  const order = shown.map(i => { if (!rows.has(i.id)) rows.set(i.id, makeRow(i.id)); return rows.get(i.id).el; });
  if (order.length !== grid.children.length || order.some((e, n) => grid.children[n] !== e)) flow(grid, () => grid.replaceChildren(...order));
  for (const id of rows.keys()) if (!items.some(i => i.id === id)) rows.delete(id);

  for (const i of shown) {
    const r = rows.get(i.id);
    if (r.status && r.status !== 'done' && i.status === 'done') { r.el.classList.add('landed'); setTimeout(() => r.el.classList.remove('landed'), 1400); }
    r.status = i.status;
    r.el.dataset.s = i.status;
    r.el.classList.toggle('live', i.status === 'running');
    r.el.classList.toggle('idle', i.status !== 'running');
    r.el.setAttribute('aria-selected', chosen.has(i.id));
    if (r.kind !== i.category) { r.kind = i.category; r.icon.innerHTML = fileIcon(i.category); }
    put(r.name, label(i)); r.el.title = i.error || label(i);
    put(r.state, stateText(i));
    r.bar.hidden = i.status === 'done' || i.status === 'error' || !i.size;
    r.fill.style.width = `${part(i) * 100}%`;
    put(r.cells.size, i.size ? size(i.size) : '');
    put(r.cells.left, left(i)); put(r.cells.rate, i.speed ? `${size(i.speed)}/s` : '');
    put(r.cells.date, when(i.tried || i.added)); put(r.cells.from, i.error || host(i.url));
  }
  grid.hidden = !shown.length;
  $('#empty').hidden = !!shown.length;
  put($('#empty b'), t(listed.length ? 'empty_group' : 'empty')); put($('#empty p'), listed.length ? '' : t('empty_hint'));
  for (const n in tools) tools[n].disabled = usable[n] ? !usable[n]() : false;
  const speed = items.reduce((s, i) => s + i.speed, 0), active = items.filter(i => i.status === 'running').length;
  put($('#total'), speed ? `${size(speed)}/s` : '');
  put($('#count'), t('n_items', listed.length) + (active ? `، ${t('n_active', active)}`.replace('،', lang === 'ar' ? '،' : ',') : ''));
  put($('#cap'), prefs.limit_kb ? t('limited', `${prefs.limit_kb} KB/s`) : t('unlimited'));
}

let before = new Map(), busy = false;
async function refresh() {
  if (busy) return;
  busy = true;
  let out;
  try { out = await api('list'); } catch { return; } finally { busy = false; }
  items = out.items;
  for (const i of items) if (before.has(i.id) && before.get(i.id) !== i.status && i.status === 'done' && panelId !== i.id) toast(t('finished_toast', i.name));
  before = new Map(items.map(i => [i.id, i.status]));
  if (out.notice) toast(out.notice);
  render();
  drawPanel();
  nextPending();
  if (out.powering_off && !sheets.off.isOpen) sheets.off.open();
  if (!out.powering_off && sheets.off.isOpen) sheets.off.close();
}

/* ---- Sheets ---- */

const sheets = Object.fromEntries(['panel', 'add', 'confirm', 'remove', 'options', 'scheduler', 'browser', 'about', 'off'].map(n => [n, new Sheet($(`#${n}`), { modal: n !== 'panel' })]));
const field = (box, name) => $(`[name=${name}]`, box);

const drops = new Map();
/** Marks one button of a row of tabs and lets the drop flow to it. */
function mark(tabs, button) {
  for (const b of $$('button', tabs)) b.setAttribute('aria-selected', b === button);
  if (!drops.has(tabs)) drops.set(tabs, new Drop(tabs));
  drops.get(tabs).to(button);
}
function turn(tabs, name) {
  const box = tabs.closest('.inner');
  for (const p of $$('.page', box)) p.hidden = p.dataset.page !== name;
  mark(tabs, $(`[data-tab=${name}]`, tabs));
  for (const g of $$('.pickone', box)) mark(g, $('[aria-selected=true]', g));
}
document.addEventListener('click', async e => {
  const b = e.target.closest('button');
  if (!b) return;
  if (b.dataset.tab) turn(b.parentElement, b.dataset.tab);
  if (b.dataset.v) mark(b.parentElement, b);
  if (b.dataset.window) api('window', { do: b.dataset.window });
  if (b.dataset.pick) {
    const input = field(b.closest('dialog'), b.dataset.pick), r = await run('pick_folder', { dir: input.value });
    if (r?.dir) input.value = r.dir;
  }
});

/* Details of one download */
let panelId = null, detailsOpen = true, wasDone = null;
function showPanel(id, from) {
  panelId = id; wasDone = null;
  $('#panel').dataset.fresh = 1;
  turn($('#panel .tabs'), 'status');
  drawPanel();
  sheets.panel.open(from);
  turn($('#panel .tabs'), 'status');
}
sheets.panel.onClosed = () => { panelId = null; };
const CONN = { connect: 'k_connect', receive: 'k_receive', wait: 'k_wait', '': 'k_connect' };
function drawPanel() {
  if (panelId == null) return;
  const i = items.find(x => x.id === panelId), p = $('#panel');
  if (!i) { if (before.size || !items.length) sheets.panel.close(); return; }
  const done = i.status === 'done', running = i.status === 'running';
  if (p.dataset.fresh) {
    delete p.dataset.fresh;
    $('.ficon', p).innerHTML = fileIcon(i.category);
    $('#l_on').checked = i.limit_kb > 0;
    if (i.limit_kb) $('#l_kb').value = i.limit_kb;
    for (const c of $$('[data-done]', p)) c.checked = i.on_done[c.dataset.done];
  }
  p.classList.toggle('live', running); p.classList.toggle('idle', !running && !done);
  put($('h2', p), done ? t('finished_1') : `${i.size ? `${Math.floor(part(i) * 100)}% ` : ''}${label(i)}`);
  put($('.url', p), done ? `${i.dir}\\${i.name}` : i.url);
  put($('#p_state'), i.error || (running && !STAGES[i.stage] ? t(i.speed || i.conn.some(c => c[1] === 'receive') ? 's_running' : 's_connect') : stateText(i)));
  put($('#p_size'), size(i.size)); put($('#p_got'), i.size ? `${size(i.downloaded)}  (${percent(i)})` : size(i.downloaded));
  put($('#p_rate'), i.speed ? `${size(i.speed)}/s` : '–'); put($('#p_left'), left(i) || '–');
  put($('#p_resume_t'), t(i.torrent ? 'd_peers' : 'd_resume'));
  if (i.torrent) put($('#p_resume'), running ? `${i.conns}${i.up ? `  ↑ ${size(i.up)}/s` : ''}` : '–');
  else put($('#p_resume'), i.video || i.resumable ? t('yes') : i.resumable === false ? t('no') : t('unknown'));
  for (const d of ['#p_size', '#p_got', '#p_rate', '#p_left']) $(d).dir = 'ltr', $(d).style.textAlign = lang === 'ar' ? 'right' : '';
  $('#p_bar i').style.width = `${(done ? 1 : part(i)) * 100}%`;
  if (done !== wasDone) {
    // When it lands the window keeps what matters and shrinks around it.
    if (done) turn($('.tabs', p), 'status');
    wasDone = done;
  }
  $('.tabs', p).hidden = $('#p_bar').hidden = done;
  for (const n of [5, 6, 7, 8, 9, 10, 11, 12]) $(`dl > :nth-child(${n})`, p).hidden = done;
  const plain = !i.video && !i.torrent;
  $('#l_video').hidden = plain;
  $('#p_folder').hidden = !done;
  $('#p_more').hidden = done || !plain;
  $('#p_details').hidden = done || !plain || !detailsOpen;
  put($('#p_more'), t(detailsOpen ? 'hide' : 'show'));
  put($('#p_go'), t(done ? 'open' : can.stop(i) ? 'pause' : i.status === 'error' ? 'retry' : 'resume'));
  put($('#p_cancel'), t(done ? 'close' : 'cancel'));
  if ($('#p_details').hidden) return;
  const pct = n => `${n * 100}%`, map = $('#p_map');
  // Bars are reused so their growth stays smooth.
  while (map.children.length > i.segs.length * 2) map.lastChild.remove();
  i.segs.forEach(([a, z], n) => {
    let f = map.children[n * 2], m = map.children[n * 2 + 1];
    if (!f) map.append(f = el('i'), m = el('u'));
    if (f.style.left !== pct(a)) f.style.left = pct(a);
    f.style.width = pct(z - a); m.style.left = pct(a); m.hidden = a === 0;
  });
  const list = $('#p_conns'), conns = running ? i.conn : [];
  while (list.children.length > Math.max(1, conns.length)) list.lastChild.remove();
  if (!conns.length) return list.replaceChildren(el('div', {}, el('span'), el('span'), el('span', { textContent: t('no_conns') })));
  conns.forEach(([n, s], k) => {
    const r = list.children[k] || list.appendChild(el('div', {}, el('span'), el('span', { dir: 'ltr' }), el('span')));
    put(r.children[0], String(k + 1)); put(r.children[1], size(n)); put(r.children[2], t(CONN[s] || 'k_receive'));
  });
}
const current = () => items.find(i => i.id === panelId);
$('#p_more').onclick = () => { detailsOpen = !detailsOpen; drawPanel(); };
$('#p_go').onclick = () => { const i = current(); if (!i) return; if (i.status === 'done') { run('open_file', { id: i.id }); sheets.panel.close(); } else run(can.stop(i) ? 'pause' : 'resume', { id: i.id }); };
$('#p_folder').onclick = () => run('open_folder', { id: panelId });
$('#p_cancel').onclick = () => { const i = current(); if (i && can.stop(i)) run('pause', { id: i.id }); sheets.panel.close(); };
const setLimit = () => panelId && run('limit', { id: panelId, kb: $('#l_on').checked ? Math.max(1, Math.round(+$('#l_kb').value || 0)) : 0 });
$('#l_on').onchange = $('#l_kb').onchange = setLimit;
for (const c of $$('[data-done]')) c.onchange = () => run('on_done', { id: panelId, on_done: Object.fromEntries($$('[data-done]').map(c => [c.dataset.done, c.checked])) });

/* New download */
const add = $('#add');
const addNote = (text, bad) => { put($('#addNote'), text); $('#addNote').classList.toggle('no', !!bad); };
let addGo = null;
function addReset() { addGo = null; $('#addFile').hidden = $('#addVideo').hidden = $('#addGo').hidden = true; addNote(''); }
function openAdd(from) { field(add, 'url').value = ''; addReset(); sheets.add.open(from); field(add, 'url').focus(); }
/** Shows the answer only if the link was not edited meanwhile. */
async function lookUp(cmd, waiting, show) {
  addReset();
  const url = field(add, 'url').value.trim(), same = () => field(add, 'url').value.trim() === url;
  if (!url) return addNote(t('need_url'), true);
  addNote(waiting);
  try { const r = await api(cmd, { url }); if (same()) await show(url, r); } catch (e) { if (same()) addNote(e.message, true); }
}
$('#check').onclick = () => lookUp('probe', t('checking'), async (url, r) => {
  if (r.torrent) { await api('add_torrent', { url, ask: true, always: true }); sheets.add.close(); return refresh(); }
  if (r.page) return addNote(t('is_page'));
  field(add, 'name').value = r.name; field(add, 'dir').value = r.dir;
  addNote(t('size_is', size(r.size)) + (r.resumable ? '' : ` (${t('no_resume')})`));
  $('#addFile').hidden = $('#addGo').hidden = false;
  addGo = () => api('add', { url, name: field(add, 'name').value, dir: field(add, 'dir').value, size: r.size });
});
$('#checkVideo').onclick = () => lookUp('formats', t('finding'), (url, r) => {
  addNote(r.title);
  const pick = (label, args) => el('button', { type: 'button', textContent: label, onclick: () => submitAdd(() => api('add_video', { url, title: r.title, ...args })) });
  const list = r.options.map(o => pick(o.size ? `${o.height}p  ${size(o.size)}` : `${o.height}p`, { height: o.height, size: o.size }));
  if (!list.length) list.push(pick(t('best'), {}));
  if (r.has_audio) list.push(pick(t('mp3'), { audio: true }));
  $('#addVideo').replaceChildren(...list);
  $('#addVideo').hidden = false;
});
/** The sheet that asked becomes the sheet that shows progress. */
async function handOver(sheet, id) {
  const box = sheet.el.getBoundingClientRect();
  sheet.close(true);
  await refresh();
  showPanel(id, box);
}
async function submitAdd(fn) { try { const r = await fn(); handOver(sheets.add, r.id); } catch (e) { addNote(e.message, true); } }
$('#addGo').onclick = () => addGo && submitAdd(addGo);
field(add, 'url').oninput = addReset;
add.onkeydown = e => { if (e.key === 'Enter' && e.target.tagName === 'INPUT') { e.preventDefault(); (addGo ? $('#addGo') : $('#check')).click(); } };

/* Sent by the browser */
const ask = $('#confirm');
let pending = null, filled = {}, listed = false;
/** Puts in what is known, without touching what the user changed. */
function fillAsk() {
  for (const k of ['name', 'dir']) { const f = field(ask, k); if (f.value === (filled[k] ?? f.value)) f.value = filled[k] = pending[k]; }
  $('#confirmInfo').replaceChildren(`${t('from')} `, el('bdi', { textContent: host(pending.url) }), ...(pending.size ? [' · ', el('bdi', { dir: 'ltr', textContent: size(pending.size) })] : []));
}
const fileBoxes = () => $$('#fileList [data-n]');
function countFiles() {
  const all = fileBoxes(), on = all.filter(b => b.checked), head = $('#allFiles');
  if (head) { head.checked = on.length === all.length; head.indeterminate = on.length > 0 && on.length < all.length; }
  put($('#filesNote'), t('files_n', on.length, all.length, size(on.reduce((s, b) => s + +b.dataset.len, 0))));
  $('#confirmGo').disabled = !on.length;
}
async function showFiles() {
  const id = pending.id;
  listed = true;
  let r;
  try { r = await api('torrent_files', { id }); } catch { listed = false; return; }
  if (pending?.id !== id) return;
  const line = (props, text, len) => el('label', {}, Object.assign(el('input', { type: 'checkbox', checked: true }), props), el('span', { dir: 'auto', textContent: text }), el('small', { dir: 'ltr', textContent: len }));
  const list = r.files.map(f => { const l = line({ checked: f.pick }, f.path, size(f.len)); Object.assign(l.firstChild.dataset, { n: f.n, len: f.len }); return l; });
  $('#fileList').replaceChildren(...(list.length > 1 ? [line({ id: 'allFiles' }, t('files_all'), '')] : []), ...list);
  countFiles();
}
$('#fileList').onchange = e => { if (e.target.id === 'allFiles') for (const b of fileBoxes()) b.checked = e.target.checked; countFiles(); };
async function nextPending() {
  const fresh = pending && items.find(i => i.id === pending.id && i.status === 'pending');
  if (fresh?.torrent && fresh.files_known && !listed) { pending = fresh; fillAsk(); showFiles(); }
  if (pending && !items.some(i => i.id === pending.id && i.status === 'pending')) { pending = null; sheets.confirm.close(); }
  if (pending || $('dialog[open]:not(#panel)')) return;
  pending = items.find(i => i.status === 'pending') || null;
  if (!pending) return;
  $('.ficon', ask).innerHTML = fileIcon(pending.category);
  put($('h2', ask), t(pending.torrent ? 'confirm_torrent' : 'confirm_title'));
  filled = {}; listed = false;
  fillAsk();
  $('#files').hidden = !pending.torrent; $('#fileList').replaceChildren(); put($('#filesNote'), t('files_wait')); $('#confirmGo').disabled = false;
  if (pending.torrent && pending.files_known) await showFiles();
  sheets.confirm.open();
  $('#confirmGo').focus();
}
const answers = () => ({ ...(fileBoxes().length ? { files: fileBoxes().filter(b => b.checked).map(b => +b.dataset.n) } : {}), id: pending.id, name: field(ask, 'name').value, dir: field(ask, 'dir').value });
const settle = async (cmd, args) => { try { await api(cmd, args); return true; } catch (e) { toast(e.message); } };
$('#confirmGo').onclick = async () => { const a = answers(); if (await settle('confirm', a)) { pending = null; handOver(sheets.confirm, a.id); } };
$('#confirmLater').onclick = async () => { if (await settle('confirm', { ...answers(), later: true })) { pending = null; sheets.confirm.close(); refresh(); } };
$('#confirmNo').onclick = sheets.confirm.onDismiss = async () => { if (pending && await settle('delete', { id: pending.id })) { pending = null; sheets.confirm.close(); refresh(); } };
ask.onkeydown = e => { if (e.key === 'Enter' && e.target.tagName === 'INPUT') { e.preventDefault(); $('#confirmGo').click(); } };

/* Delete */
let removing = [];
function askRemove(from) {
  removing = picked();
  if (!removing.length) return;
  put($('#remove h2'), removing.length > 1 ? t('del_many', removing.length) : t('del_title'));
  put($('#removeName'), removing.slice(0, 4).map(label).join('\n') + (removing.length > 4 ? '\n…' : ''));
  $('#removeName').style.whiteSpace = 'pre-line';
  $('#removeFiles').hidden = !removing.some(can.done);
  field($('#remove'), 'files').checked = false;
  sheets.remove.open(from);
}
$('#removeGo').onclick = () => { const files = field($('#remove'), 'files').checked; sheets.remove.close(); for (const i of removing) run('delete', { id: i.id, files }); };

/* Options */
const options = $('#options'), scheduler = $('#scheduler');
async function loadPrefs() { info = await api('settings'); prefs = info.settings; drawDefault(); }

/* Default app for torrents. Windows may want the user to confirm it in its own settings. */
let confirming = false;
function drawDefault() {
  const is = info.torrent_default, show = !is && !prefs.default_asked;
  if (is && confirming) { confirming = false; toast(t('def_done')); if (!prefs.default_asked) api('settings_set', { settings: { default_asked: true } }); }
  $('#isDefault').hidden = !is; $('#makeDefault').hidden = is;
  put($('#defaultNote'), confirming ? t('def_settings') : '');
  put($('#bannerText'), t(confirming ? 'def_settings' : 'def_hint'));
  const b = $('#banner');
  b.classList.toggle('in', show);
  if (show) b.hidden = false; else if (!b.hidden) setTimeout(() => { b.hidden = !b.classList.contains('in'); }, 400);
}
async function makeDefault() {
  confirming = true;
  await run('make_default');
  await loadPrefs();
}
$('#banner i').innerHTML = toolIcon('torrent');
$('#bannerGo').onclick = $('#makeDefault').onclick = makeDefault;
$('#bannerNo').onclick = () => { confirming = false; patch({ default_asked: true }); };
// Coming back from the settings of Windows.
addEventListener('focus', () => { if (confirming) loadPrefs(); });
async function patch(changes, point) {
  if (!await run('settings_set', { settings: changes })) return false;
  await loadPrefs();
  dress(point);
  return true;
}
function fill(box) { for (const f of $$('input[name]', box)) f.type === 'checkbox' ? f.checked = prefs[f.name] : f.value = prefs[f.name]; }
function read(box) {
  const s = {};
  for (const f of $$('input[name]', box)) s[f.name] = f.type === 'checkbox' ? f.checked : f.type === 'number' ? Math.min(+f.max || 1e9, Math.max(+f.min, Math.round(+f.value || 0))) : f.value;
  return s;
}
async function openOptions(from) {
  await loadPrefs();
  fill(options);
  const missing = [!info.ytdlp && 'yt-dlp', !info.ffmpeg && 'ffmpeg'].filter(Boolean);
  put($('#tools'), missing.length ? t('tools_missing', missing.join(', ')) : '');
  $('#aeroOff').hidden = info.transparency;
  for (const g of $$('.pickone', options)) for (const b of $$('button', g)) b.setAttribute('aria-selected', b.dataset.v === prefs[g.dataset.name]);
  sheets.options.open(from);
  turn($('.tabs', options), 'general');
}
$('#optionsGo').onclick = async e => {
  const s = read(options);
  for (const g of $$('.pickone', options)) s[g.dataset.name] = $('[aria-selected=true]', g).dataset.v;
  if (await patch(s, { x: e.clientX || innerWidth / 2, y: e.clientY || innerHeight / 2 })) sheets.options.close();
};
async function openScheduler(from) { await loadPrefs(); fill(scheduler); sheets.scheduler.open(from); }
$('#schedulerGo').onclick = async () => { if (await patch(read(scheduler))) sheets.scheduler.close(); };
$('#extOpen').onclick = async () => { const r = await run('open_extension'); if (r) put($('#extDir'), r.dir); };
$('#offStop').onclick = () => { run('keep_on'); sheets.off.close(); };
sheets.off.onDismiss = () => $('#offStop').click();

/* ---- Language, theme, window ---- */

const night = matchMedia('(prefers-color-scheme: dark)');
const tide = new Spring({ dark: 0 }, v => water.set({ dark: Math.max(0, Math.min(1, v.dark / 100)) }), { k: 60, c: 16 });
let dressed = '';
let click = null;
addEventListener('pointerdown', e => { click = { x: e.clientX, y: e.clientY }; }, true);
function dress(point = click) {
  const dark = prefs.theme === 'dark' || (prefs.theme !== 'light' && night.matches), look = `${prefs.lang},${dark},${prefs.effects}`;
  if (look === dressed) return;
  const change = () => {
    lang = prefs.lang === 'ar' ? 'ar' : 'en';
    effects = prefs.effects;
    const root = document.documentElement;
    root.lang = lang; root.dir = lang === 'ar' ? 'rtl' : 'ltr';
    root.dataset.theme = dark ? 'dark' : 'light'; root.dataset.effects = effects ? 'on' : 'off';
    for (const e of $$('[data-t]')) e.textContent = t(e.dataset.t);
    for (const e of $$('[data-tip]')) { e.title = t(e.dataset.tip); e.setAttribute('aria-label', e.title); }
    drawDefault();
    water.set({ solid: info.transparency && effects ? 0 : 1 });
    dressed ? tide.to({ dark: dark ? 100 : 0 }) : tide.set({ dark: dark ? 100 : 0 });
    render();
    drawPanel();
    treeDrop.to(nodes[group]);
    for (const [tabs, d] of drops) d.at?.offsetWidth && d.to($('[aria-selected=true]', tabs));
  };
  dressed ? wash(point, change) : change();
  dressed = look;
}
night.onchange = () => dress();

$('.titlebar').onpointerdown = e => { if (e.button === 0 && !e.target.closest('button')) api('window', { do: e.detail > 1 ? 'maximize' : 'drag' }); };
// The window has no system frame; these strips stand in for its edges.
[['0 8px auto', 'n', 'h4'], ['0 0 auto auto', 'ne'], ['8px 0 8px auto', 'e', 'w4'], ['auto 0 0 auto', 'se'], ['auto 8px 0', 's', 'h4'], ['auto auto 0 0', 'sw'], ['8px auto 8px 0', 'w', 'w4'], ['0 auto auto 0', 'nw']].forEach(([inset, dir, thin], edge) => {
  const i = el('i', { onpointerdown: e => { if (e.button === 0) api('window', { do: 'resize', edge }); } });
  Object.assign(i.style, { inset, cursor: `${dir}-resize`, width: thin === 'w4' ? '5px' : thin ? '' : '9px', height: thin === 'h4' ? '4px' : thin ? '' : '9px' });
  $('#edges').append(i);
});
oncontextmenu = e => { if (e.target.tagName !== 'INPUT') e.preventDefault(); };
addEventListener('resize', () => { treeDrop.to(nodes[group]); });

document.addEventListener('keydown', e => {
  if ($('dialog[open]:not(#panel)') || menus.owner || e.target.tagName === 'INPUT') return;
  const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
  if (e.ctrlKey && e.code === 'KeyN') ACTIONS.add(tools.add);
  else if (e.ctrlKey && e.code === 'KeyA') selectAll();
  else if (e.key === 'Delete') ACTIONS.delete(tools.delete);
  else if (e.key === 'Escape' && sheets.panel.isOpen) sheets.panel.close();
  else if (document.activeElement === grid && e.key === 'Enter') ACTIONS.open();
  else if (document.activeElement === grid && step && shown.length) {
    const at = shown.findIndex(i => i.id === anchor), n = Math.max(0, Math.min(shown.length - 1, at + step));
    select(shown[n].id, {});
    rows.get(shown[n].id).el.scrollIntoView({ block: 'nearest' });
  } else return;
  e.preventDefault();
});

(async () => {
  await loadPrefs();
  dress();
  await refresh();
  document.fonts.ready.then(() => treeDrop.to(nodes[group]));
  setTimeout(warmUp, 150);
  setInterval(() => { if (!document.hidden) refresh(); }, 500);
  document.addEventListener('visibilitychange', () => { if (!document.hidden) refresh(); });
})();
