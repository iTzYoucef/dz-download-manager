const $ = id => document.getElementById(id);
const el = (tag, props = {}, ...kids) => { const e = Object.assign(document.createElement(tag), props); e.append(...kids); return e; };
const size = n => !n ? '' : n > 1e9 ? `${(n / 2 ** 30).toFixed(2)} GB` : `${(n / 2 ** 20).toFixed(1)} MB`;
const note = t => el('p', { textContent: t, dir: 'auto' });

(async () => {
  await ready;
  const speak = () => { document.dir = lang === 'ar' ? 'rtl' : 'ltr'; for (const e of document.querySelectorAll('[data-t]')) e.textContent = t(e.dataset.t); };
  speak();
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  const ask = msg => chrome.runtime.sendMessage({ ...msg, tab: tab?.id });
  const web = /^https?:/.test(tab?.url || '');

  const row = (label, detail, msg) => {
    const b = el('button', { title: label }, el('span', { textContent: label, dir: 'auto' }), el('small', { textContent: detail }));
    b.onclick = async () => {
      b.disabled = true;
      const r = await ask(msg);
      b.lastChild.textContent = r.ok ? '✓' : '';
      if (!r.ok) { problem(r.error); b.disabled = false; }
    };
    return b;
  };
  const problem = t => { $('problem').textContent = t; $('problem').hidden = !t; };

  const DEFAULTS = { capture: true, videoButton: true, minKB: 0, skipHosts: [] };
  const s = await chrome.storage.local.get(DEFAULTS);
  for (const k of ['capture', 'videoButton']) {
    $(k).checked = s[k];
    $(k).onchange = () => chrome.storage.local.set({ [k]: $(k).checked });
  }
  $('minKB').value = s.minKB;
  $('minKB').onchange = () => chrome.storage.local.set({ minKB: Math.max(0, +$('minKB').value || 0) });

  $('siteRow').hidden = $('look').hidden = !web;
  if (web) {
    const host = new URL(tab.url).hostname;
    $('host').textContent = host;
    $('site').checked = s.skipHosts.includes(host);
    $('site').onchange = async () => {
      const { skipHosts } = await chrome.storage.local.get({ skipHosts: [] });
      const rest = skipHosts.filter(h => h !== host);
      chrome.storage.local.set({ skipHosts: $('site').checked ? [...rest, host] : rest });
    };
    const files = (await ask({ do: 'found' })).files || [];
    $('media').replaceChildren(...files.map(f => row(f.name, size(f.size), { do: 'file', ...f })));
    $('look').onclick = async () => {
      $('look').disabled = true;
      problem('');
      $('media').prepend(note(t('finding')));
      const q = await ask({ do: 'qualities' });
      $('look').disabled = false;
      $('media').firstChild.remove();
      if (!q.ok) return problem(q.error);
      const base = { do: 'video', source: q.source, title: q.title };
      const list = q.options.map(o => row(`${o.height}p`, size(o.size), { ...base, height: o.height, size: o.size }));
      if (!list.length) list.push(row(t('best'), '', base));
      if (q.has_audio) list.push(row(t('mp3'), size(q.audio_size), { ...base, audio: true }));
      $('media').prepend(note(q.title), ...list);
      $('look').hidden = true;
    };
  }

  $('open').onclick = async () => { const r = await ask({ do: 'show' }); r.ok ? close() : problem(r.error); };
  const p = await ask({ do: 'ping' });
  if (p.lang) lang = p.lang;
  speak();
  $('state').textContent = t(p.missing ? 'off' : p.running === false ? 'closed' : 'on');
  if (p.missing) problem(p.error);
})();
