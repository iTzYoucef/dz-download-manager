importScripts('text.js');

const HOST = 'com.dz.downloadmanager';
const DEFAULTS = { capture: true, videoButton: true, minKB: 0, skipHosts: [] };

const settings = async () => ({ ...DEFAULTS, ...(await chrome.storage.local.get(DEFAULTS)) });

/** Sends one command to the app. The host starts the app when it is closed. */
async function app(cmd, args = {}) {
  await ready;
  try {
    const r = await chrome.runtime.sendNativeMessage(HOST, { cmd, ...args });
    // The app decides the language; keep it for the pages and menus here.
    if (r.lang && r.lang !== lang) { await chrome.storage.local.set({ lang: r.lang }); lang = r.lang; menus(); }
    return r;
  } catch (e) {
    return { ok: false, missing: true, error: t('missing') };
  }
}

function warn(message) {
  chrome.notifications.create({ type: 'basic', iconUrl: 'icons/icon128.png', title: 'Dz Download Manager', message });
}

const cookiesFor = url => chrome.cookies.getAll({ url }).catch(() => []);
const cookieHeader = async url => (await cookiesFor(url)).map(c => `${c.name}=${c.value}`).join('; ');
/** Netscape format, which is what yt-dlp reads. */
const cookieJar = async url => {
  const list = await cookiesFor(url);
  if (!list.length) return '';
  const clean = s => String(s).replace(/[\t\r\n]/g, '');
  return '# Netscape HTTP Cookie File\n' + list.map(c => [
    (c.httpOnly ? '#HttpOnly_' : '') + clean(c.domain), c.hostOnly ? 'FALSE' : 'TRUE', clean(c.path), c.secure ? 'TRUE' : 'FALSE',
    Math.floor(c.expirationDate || 0), clean(c.name), clean(c.value),
  ].join('\t')).join('\n') + '\n';
};

async function sendFile(url, extra = {}) {
  return app('add', { url, ask: true, user_agent: navigator.userAgent, cookies: await cookieHeader(url), ...extra });
}

/* ---- Taking over downloads ---- */

// A download that came from a form post cannot be repeated from its address alone.
const posted = new Set();
chrome.webRequest.onBeforeRequest.addListener(d => {
  if (d.method === 'GET') return;
  posted.add(d.url);
  setTimeout(() => posted.delete(d.url), 60000);
}, { urls: ['http://*/*', 'https://*/*'], types: ['main_frame', 'sub_frame'] });

const hostOf = url => { try { return new URL(url).hostname; } catch { return ''; } };

async function wants(item) {
  const url = item.finalUrl || item.url;
  if (!/^https?:/i.test(url) || posted.has(url) || posted.has(item.url)) return false;
  if (item.byExtensionId) return false;
  const s = await settings();
  if (!s.capture) return false;
  const size = item.fileSize > 0 ? item.fileSize : item.totalBytes;
  if (size > 0 && size < s.minKB * 1024) return false;
  return ![hostOf(url), hostOf(item.referrer)].some(h => s.skipHosts.includes(h));
}

chrome.downloads.onDeterminingFilename.addListener((item, suggest) => {
  (async () => {
    let taken = false;
    try {
      if (await wants(item)) {
        const size = item.fileSize > 0 ? item.fileSize : item.totalBytes;
        const r = await sendFile(item.finalUrl || item.url, {
          name: item.filename.split(/[\\/]/).pop(), referer: item.referrer || '', mime: item.mime || '', size: size > 0 ? size : null,
        });
        taken = r.ok;
      }
    } catch (e) { console.error(e); }
    if (taken) {
      await chrome.downloads.cancel(item.id).catch(() => {});
      await chrome.downloads.erase({ id: item.id }).catch(() => {});
    }
    // When the app did not take it, the browser carries on by itself.
    suggest();
  })();
  return true;
});

/* ---- Noticing media ---- */

const isManifest = (url, type) => /\.(m3u8|mpd)$/i.test(url.pathname) || /mpegurl|dash\+xml/i.test(type);
const EXT = { 'video/mp4': 'mp4', 'video/webm': 'webm', 'video/x-matroska': 'mkv', 'video/quicktime': 'mov', 'audio/mpeg': 'mp3', 'audio/mp4': 'm4a', 'audio/ogg': 'ogg', 'audio/wav': 'wav' };

// Storage writes are chained so two requests at once do not overwrite each other.
let chain = Promise.resolve();
const locked = fn => (chain = chain.then(fn).catch(e => console.error(e)));
const keyOf = tab => `media-${tab}`;
const mediaOf = async tab => (await chrome.storage.session.get(keyOf(tab)))[keyOf(tab)] || [];

async function badge(tab, n) {
  await chrome.action.setBadgeBackgroundColor({ color: '#00784a' });
  await chrome.action.setBadgeText({ tabId: tab, text: n ? String(n) : '' });
}

chrome.webRequest.onHeadersReceived.addListener(d => {
  if (d.tabId < 0 || d.statusCode >= 300) return;
  const head = n => d.responseHeaders.find(h => h.name.toLowerCase() === n)?.value || '';
  const type = head('content-type').split(';')[0].trim().toLowerCase();
  const url = new URL(d.url);
  const manifest = isManifest(url, type);
  if (!manifest) {
    if (!/^(video|audio)\//.test(type) || /mp2t|iso\.segment/.test(type)) return;
    // Pieces of a stream, useless alone; the page itself is offered for those.
    if (/\.(ts|m4s|cmfv|cmfa|aac)$/i.test(url.pathname) || /(^|\.)googlevideo\.com$/.test(url.hostname)) return;
    const total = +(head('content-range').split('/')[1] || head('content-length')) || 0;
    if (total && total < 200 * 1024) return;
    // Fragmented players ask for ranges through scripts; whole files are loaded by the media element.
    if (d.type !== 'media' && total < 2 * 1024 * 1024) return;
    remember(d, { kind: 'file', url: d.url, type, size: total || null });
  } else {
    remember(d, { kind: 'stream', url: d.url, type });
  }
}, { urls: ['http://*/*', 'https://*/*'], types: ['media', 'xmlhttprequest', 'other'] }, ['responseHeaders']);

function remember(d, m) {
  locked(async () => {
    const list = await mediaOf(d.tabId);
    if (list.some(x => x.url === m.url)) return;
    const referer = d.documentUrl || d.initiator || '';
    // Newest last; streams keep the first manifests, which is where the master playlist is.
    const next = [...list, { ...m, referer, frame: d.frameId }].slice(-25);
    await chrome.storage.session.set({ [keyOf(d.tabId)]: next });
    await badge(d.tabId, next.length);
  });
}

chrome.webRequest.onBeforeRequest.addListener(d => {
  if (d.tabId >= 0) locked(async () => { await chrome.storage.session.remove(keyOf(d.tabId)); await badge(d.tabId, 0).catch(() => {}); });
}, { urls: ['http://*/*', 'https://*/*'], types: ['main_frame'] });
chrome.tabs.onRemoved.addListener(tab => locked(() => chrome.storage.session.remove(keyOf(tab))));

/* ---- Offering and downloading video ---- */

function fileName(m, title) {
  const path = new URL(m.url).pathname.split('/').pop();
  let name = path;
  try { name = decodeURIComponent(path); } catch {}
  if (/\.(mp4|webm|mkv|mov|flv|mp3|m4a|ogg|wav)$/i.test(name) && name.length > 12) return name;
  const ext = EXT[m.type] || name.match(/\.(\w{2,4})$/)?.[1] || 'mp4';
  return `${title || name || 'video'}.${ext}`;
}

/** Everything that can be downloaded right now, without asking any site. */
async function found(tab, title) {
  return (await mediaOf(tab)).filter(m => m.kind === 'file').reverse().slice(0, 6)
    .map(m => ({ url: m.url, referer: m.referer, type: m.type, size: m.size, name: fileName(m, title) }));
}

/** Qualities, first from the page address, then from the stream playlists the page loaded. */
async function qualities(tab, pages) {
  const streams = (await mediaOf(tab)).filter(m => m.kind === 'stream').slice(0, 3);
  const tries = [...new Set(pages.filter(u => /^https?:/.test(u)))].map(url => ({ url, referer: '' }))
    .concat(streams.map(m => ({ url: m.url, referer: m.referer })));
  let error = '';
  for (const t of tries) {
    const r = await app('formats', { ...t, user_agent: navigator.userAgent, cookies: await cookieJar(t.url) });
    if (r.ok) return { ...r, source: t };
    if (r.missing) return r;
    error ||= r.error;
  }
  return { ok: false, error: error || t('novideo') };
}

const HANDLERS = {
  magnet: async m => {
    if (!/^magnet:/i.test(m.url)) return { ok: false };
    const r = await app('add_torrent', { url: m.url, ask: true });
    if (!r.ok && !r.missing) warn(r.error);
    return r;
  },
  found: async (m, tab) => ({ ok: true, files: await found(tab.id, tab.title), streams: (await mediaOf(tab.id)).some(x => x.kind === 'stream') }),
  qualities: (m, tab) => qualities(tab.id, m.page && m.page !== tab.url ? [tab.url, m.page] : [tab.url]),
  file: (m, tab) => sendFile(m.url, { name: m.name, referer: m.referer || tab.url, mime: m.type, size: m.size, ask: false }),
  video: async m => app('add_video', {
    url: m.source.url, referer: m.source.referer, title: m.title, height: m.height, audio: m.audio, size: m.size,
    user_agent: navigator.userAgent, cookies: await cookieJar(m.source.url),
  }),
  show: () => app('show'),
  ping: () => app('ping'),
};

chrome.runtime.onMessage.addListener((m, sender, reply) => {
  if (sender.id !== chrome.runtime.id || !Object.hasOwn(HANDLERS, m.do)) return;
  (async () => {
    // The popup has no tab of its own and names the one it was opened on.
    const tab = sender.tab || (m.tab && await chrome.tabs.get(m.tab));
    return HANDLERS[m.do](m, tab);
  })().then(reply, e => reply({ ok: false, error: String(e?.message || e) }));
  return true;
});

/* ---- Right click ---- */

async function menus() {
  await ready;
  await chrome.contextMenus.removeAll();
  chrome.contextMenus.create({ id: 'link', title: t('ctx_link'), contexts: ['link'] });
  chrome.contextMenus.create({ id: 'media', title: t('ctx_media'), contexts: ['image', 'video', 'audio'] });
}
chrome.runtime.onInstalled.addListener(async ({ reason }) => {
  app('ping').then(menus);
  if (reason !== 'install' && reason !== 'update') return;
  // Pages already open keep the old script, which can no longer reach us: give them this one.
  for (const tab of await chrome.tabs.query({ url: ['http://*/*', 'https://*/*'] })) {
    chrome.scripting.executeScript({ target: { tabId: tab.id, allFrames: true }, files: ['text.js', 'content.js'] }).catch(() => {});
  }
});
chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  const url = info.menuItemId === 'link' ? info.linkUrl : info.srcUrl;
  if (/^magnet:/i.test(url || '')) { const r = await app('add_torrent', { url, ask: true }); if (!r.ok) warn(r.error); return; }
  if (!/^https?:/i.test(url || '')) return warn(t('nolink'));
  const r = await sendFile(url, { referer: info.frameUrl || info.pageUrl || tab?.url || '' });
  if (!r.ok) warn(r.error);
});
