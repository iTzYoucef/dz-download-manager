// A small "download" button over each video, like IDM's.
(() => {
  // After the extension is updated, the copy left in an open page has no `chrome.runtime` to call:
  // that throws at once instead of rejecting, so both ways of failing end here.
  const alive = () => { try { return !!chrome.runtime?.id; } catch { return false; } };
  const ask = async (msg, limit = 20000) => {
    if (!alive()) return { ok: false, error: t('reloaded') };
    let timer;
    const late = new Promise(done => { timer = setTimeout(done, limit, { ok: false, error: t('slow') }); });
    const sent = (async () => (await chrome.runtime.sendMessage(msg)) || { ok: false, error: t('slow') })()
      .catch(() => ({ ok: false, error: t(alive() ? 'slow' : 'reloaded') }));
    const r = await Promise.race([sent, late]);
    clearTimeout(timer);
    return r;
  };
  const el = (tag, props = {}, ...kids) => { const e = Object.assign(document.createElement(tag), props); e.append(...kids); return e; };
  const size = n => !n ? '' : n > 1e9 ? `${(n / 2 ** 30).toFixed(2)} GB` : `${(n / 2 ** 20).toFixed(1)} MB`;

  // Inline, so sites cannot detect the extension by asking for its files.
  const LOGO = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAADAAAAAwCAYAAABXAvmHAAASqUlEQVR4nLVaCZCeRZl+uvu7/nOuZCYHTEhggpIDWDArJEAs3KVKLCkXCQgruhyiAoqCirpCRaVQF9iV4hCz7FqlghsEUcIqESUa0SARSCaHSWAmCZlM5p75r+/s7q23v/+fTCaDtbulnXTNN193v+/T/d79DcO0prXmjDFVf7Y3jb++cm/p0DlDfqWrGgd5JSVjnOOv0bRS4ELonO1VZmfy+xYXT/j96uZTXmSMxdOxNRqb+st6vV6sYWuk1jrzxOE/3tBdOnTtwcrQ0hILUU0iJPqYtX+1ZjGOnOWgqF105mfvWFY84dHL5p31CGPMb2A8bgPrtRZrGJO/PrhjxZbgzUdfCw4vPTjSj7IfIAGTWS7gcQbagtZ/HeCMASTbQGnUlIQFLQoZD51tc3GGN2/HO70Tr72gc+kfGlgnN9DY1Yb9r178YqXnid8O783UyuVEM4sv5IwvFBy7YokDWiNvCTiMYfII/kJNAIi0RiWRWMAYTrMFeqVCr9KK6URlCwVr1azF/sr8osvee9KZzzYws/Xr14s1a9bI3w3u+5ufHHntxV8e7vZsqWWkmFgGjX9rzaHAOYalwgY/wverEUY4ULTEX2wTAkApkWhTwD/mHLw342CW4CgrhVtGq+gGg8O1jAUTF85bFlwy54yV57Z3vULY+c7LdmrS+V/2dT/24tAeT8RKCs1EFMb4YMZGk2AYVwp5znBN3sV/tmaxmjGMBTGYVGBKA//PzqhLZWgRTaJNPIgX8STehIGwECbCRhgJK2Em7HwtW6u+u/fX1+9IBk+tTpQTC1xIqeAmErMZQ6Q0uEoQJwHGEokOi+Pe1ixuytioBDEUbYKMQqn/A/h0jZLK0CBaRJNoEw/iRTxDpdHBmMFCmAgbYSSshJmwc621u2P0zRv3D/VrT9hcKgVFoBMFGxpKJeBOM9zWpRCMIYgjVDTwsaKHOwougiCGTAiQcXP/q05zaU0QxIYG0SKaRJt4EC/iqVUCgRQLYSJshJGwEmbCbv249+V39vlji6NqoD3L5gBRV9B0UvRfxrCa5sJtOwPCa0cwuBUymsAod3Bp3oWlgTvHfHiuBcaP8cpv2aTSCMIEa1syuCTvYlSSlCMIpwle+9mwcvOMoPToEKCFwUKqlvooxglrnze2mLDzPWOHz5tQAQ0pEqmW5iiRSI2A1IM4KgkdVyGcIjLzVkF4beAywIhUuCRv4/NF16gCMSFmRGPGXgdCc2nNJXnb0CBaRNPQdoqGF7Q0vAlDYnaT0iCMhJUwE3Y+HlRPqUVhXQWUETE5ewpaZgP0qzSBEFpGYMxCds45EN5scBljRAJXFF18OGtj1I8hlJqkc2xXZozm0FxaMyJhaBAtokm0iYc5syQ2vNMNkH01VDTFRJgJO6f0QMpkmoEpxEpjNJHgZGxJkC42m0hIK5Fp/1sIuwCuYoxLjZtbPKyyGMbDBILmGqZpp2d6R2M0h+bSGq5iQ4NoEc2UdgqUeBJvwkBYCNNUR0GYCTvXSumUWSpio/sKIE3qDxMwClpx1RBPFZOUOAHjFryOd4BxG0onJiZ8ri2D5kQijFP32qBHz/SOxmgOzaU1jNvw2omGZWga2kYFE8OTeBMGwmIkMIkvPSDCzsk9Mc2OmWA8BYD9QZzSjMrQRgpH1UzJCNwqwG07HVxJ1KTCyY7Ax5vq9jBtA/SOxmgOzaU1Lq21C4ZWQz0MjyRIeRKGMDZYzPiUAybMhJ2P+GUMV0tIpAQHS3VeadgM2BckqEmASd94HkakSJSGS8rIzs6DXVgIIUNMSI33N7k42+KoRtJ4KOr0TO9ojObQXFpjZ+cZGnW9MbSJhwwnDE/ivc9PDBbCRNgIY6KkwUzYuZQS434FfaVhDFcnECWxIehxgYOhRF+QwNYJ4tpg6gPNBuq9bthO86ngdh4yicGVwocKFmp+hIkwNp2e6R2NmTl23qzRdYOdTjP2hwxP4k0YCAthImwj1RL6JkYMZsJu0QDXQCwVxmsVlPwaMraDonCNB9hZi3GK56BcHYDbtLjuyenIjGBNsNHMBryFCCdeRshtnGkzXFH0MMDSuqHDtcy7kVoIqBh2cQmUFmAqBiNwdVrpgcSIakdQ4BZ21iKMSQUvCVAKQvhxBGmkBNjaNkssRT6eggQVE8RQK1QDHwF8lH2JZ/t9vK84B1KNQvrDsLId0IqkRNFRIYpjyHAMTIfIN7XBsi0IIXBX+7FFj0+nLyWSmIw1hD8xCOHk4Dg2OBVIjBmjTmoDkP4oNGf47/5B9FV85GWaOHLGjAoZW5HEn9TUqF7dOOrFTuM8HK6xcWgcvR022m3AH9yG3PzV0Coy0TQMA/B4EA4bg2AJWDZTN3SNqomcRxsxtywbtm1Dq0FIOYq41oJa3A7X9SA4bUAbHpY/gt4YeG5oDHbWNTQbhmyk3jBoI4FG9DQbOMqQprqc4YgCnhvx8bH5BQxP9MLJnwTYbfDLQ7DVQbiiBs0sKFZXBapK6DSPLfaIbQqgDoJpCVcPI/T7UOOdyBRmA/Fh+BO9mOU4eO5I2fCezcloj62gGhsg7JYh2Ag6xPyYiYBrCXx/oIorOrIQWqEy8Bp4cTk8uRcWD6ASAk4Cnl6mTc+Ljh/XJGU2Dp4EqJUAVdpueFBGSjyJt8FO2KYDo3dagwLZUf8/rZOa5C2OrbUEm45UURAWSuP9EP42WDyC0nzyZGluI87VBT3t32ScMnPTyK4NDaJFNIl2Xlj4bX/V8CTeZu5bdoontBsKdaSz5ueUTnrOgPkR0P3KGAbCAHnPg+dyKDOepglUKRdzLlxbQEmZusMpqUR6WqnhWVTN5T0IwVLnQc5AamRcbmgTj1deG8NJgUbAGzue3lOshJ1r4lfPFKd3ysPLTOPigRgvlEKs669iTnPRZKrkCRQlaBzm92d+tR179+2H51hGN6cnc/TOsRnGyz6e+vlWDA0Ow7bpINLkL5Yac1qK+I/DVWyshHjvkQSVei0w4+mbDBcUW6Rxh3qGTgWEG0qcezhCb4aDewVwx6l7A9IJBsE5bvn6T/DQxnG87qzCm31DsC2eJnP14GSSOc5QqkT44Gd/iJ/1tmOH34WJsXHjchuGyW3b8CBeK46EyPuJyYpnwkaYCTsp8cxln9QIobFgIkbTcICFrQy3nuihXBkDojKSoAyXhfhTzxE8/4f9mN/RhB1vDOKFl3uRcS3j8xunTweRdQV+88oBbHtjGCd0FPGrrQfQvbcPHo+Q+GVDs1wZx62dHha1MuRGIywaTxCQx6qr83HdpCq0o3rBYZKNht/WQCg0OkcizPElvvGuVWg9aQFqLAOHC6jYB4/HkRvfh6a8g+ee3YDRJzfgv772fqgkOeop6l6DbKOQtZDPZ/HItx4wrK773s1QzYvhzmqCsDOQSqKgfXwTJ8D58QYsGA7R3WohKwE11cXXixvCbpEBHY0DU1wd8RdAS/8E3vHp6yDedz10VEWGc6RXi5SzJzjldInPDc7F/d96GFed3oLzz5iHci0CZ2mgMYcBjYofY+Wyubj670/Bc69N4BM3Xoe3feAmKG3BtqzUrdbV413LclD756L1qXXQXbkUH5spDmiKxFM8xVTXTYfHNNqYg9Gfbca2pXNw4arzwASF+7LRfZN6cIGrb/40Lv/INXBHt6O842nIOAC3PVOKpjsQ0HEAadm46757cUfzMrjFZiCi24cQOgrSW4dsDlrH+PmmZ3Dmz3+DNtiUpKVhZmq9XcdM2C1KU2eSgPk90YAQsH/zKr5S245/vvAs3P+B67Hi7WcBYSU1IpKUX4brOcAJq5DJzkXttccQjx0EszMprbgEu6UT2TOuhG49Ga4KzBrOeeoKuYCVa8JLu/+IW360DvGmV7DxpQQ4pxUgW1KpqR4nAfKUaS40s6siQylxBZ7N4j1JES/17MYFd9+GLz/+IGJi7GWQJImRhE6kMUSrZQEK596M5qUXI19sMZ2e6R2NMVMcSbMmobVuBlRxf/nxh7D67tuwpXc33pMU4GQzmDCn89ZBzORCRswzqJBJzbXCoMswwRVW9odof3sRE1mGr/30B3h+xx/xyDWfwfKTT0NSm4Bl0mIOxDWwTB4DubMwaHmGVntuCeZl8kBYA5gwbBKVmFPv7tmNjz56H7b07IbX2oKWBDi/fwIlpjHoTvGQU2UwqfbSVHaTQWHqFQiJVkiNAxmGIQc4qSJx8f4Aoc3Q0jYLWw71YNVXb8FjmzbAyjaZPF2S9/GK2PyLjbjgzDNw2aVXm07PmzduNGM0h+bSmsc2bcDKr3wKWw69YWgGNsNFB310lSRGHKA3y8EJy3FXNSlWws5Nbv0WYnKkxsEsN5uIGfBPr4eYXYpRhUSxUEBoC1z10N34xo8ehcjkTQ6vKMt0HJRKNViCm14q1+C6jhmjOTSX1lz10N2GBtGqQaK5kuC6vaGx2Tc9hp4cg5OkhzkjRk13RPWrlOndRE8Fc+Kb26ik0yYefGFbzVyDU6CybQvZlmbc/vi/4xMPfx3cssFlhLPPOx+fv+N2lMpl0z//5dvNOxqjOTSX1mRbmg0NRTcZ0Pjs9hoWVCgAAr9r5ajZDFZd32fCSNgtymcaudD0DJhekR39dK7A1fspc2C45GCEvfkqvr0si1yc6mVuVhsefv4Z7Os/hO/ccBsWzl+Ez9yxFuevPt9s/OwL3m10uLevBx995B48v/NVs0bXrzErNvDhXT4u3x9iwuZwlMbT8yxwXf+gMlM9YNTcBDK6M5p5AyRKT2q80STwTIfAVYcSjDgMt+4KzNi60zJwFGBLjVxbK57/03as+OKNuPXiS/Gh8y7E2ecTcKCv/w18b/Mvce+zT2LYL5u5BFxyivbAh3b5+GJ3gDGHoSVSeHquwM4WgYzUkKKeo8/kRiWY5Tl2xdSZUtYj7NRdpDm+pRm+vcjCuwcT5KTGhAV8bqePEysS/7I0g3KGw401CoUiJsIQX/jBd3DPs09i+YkLDZXtb/ZiZHwEVqFg5kRSIbSBbKDwpV0+PtwToUzqIjXGLOCBk236HlAvINRxmEwdAAbCbhUyudcdyzaXTem9zzRx0Q2AAg7nBb7aZeH+7hhjDjBmAx/cH+KskQQPL3bxi7k2yg4HPBuu04axMMILu7cZCsLLwG1rQ8g1ykzBjhUuOhTj43tDLClJjNtUnWk0x8BnT7OxvyiQoZTf3MM3UNQb3RFRam7ZIOzWgvbOzd09ezCSSG4xKuGO/4KXMMBLGH52goV/rSjc1pNg2GEYsRk6qxL3bK1hZzPHc3NtvDTLwoEcR2ILoClf10UNL4ixuKqwYiTBRf0Jlo9LQ5do0Pm2hxoPLBB4qtOCJxkSSo+m6X7jckAmkhftDAg7o48E77zrxu0v7+3uEtrcUdMdx3ELTf1JolcSn9wT4aYDEhULCCkd0jAZoys1aoJh0GMmAJJaEIRCotEeaAMyl2iEnKFmpRmmo4BiDKzr5Pjm2xw4gr5NptcsM4AgESjJNHvH4mX7tnzpweX04Tg8ef7CB+e0z2FxGChK+2YqIExVRR/bNMf9XTZuP1WYdKI5Sm8aykIbA4+4xuxA4fQxiQsGE6weTHDmqER7oBCzdE6Z7hu1RlOU1gt3LBb45qkO7Hp5khrp8RgIG2EkrISZsFt33nknv+jCy9f1DfV/Ymhg4FQVxZJxKpOOF58xJ3NqHE+daGFbgeGTPQlWj2o4WqNGmQQHfLofm/Yxn86TJEUukrwLqc8LLRz3LxTY02rBIZfJU4mZD4fHNQalYmm7ntXVfuKemy68fF3XnRXOdy3Zxc7t7PRXvO3MK5d3LQmklEIliTSXtzMkd+Z2naebeKMo8KllNq5ZJvBUO8OopZFNNFoijdYo/Tn1mdRnXGj8dDbD9Uss3Ljcxp5my9CSdfAzJW+mNkkSSdgII2ElzITdKNpl69eLJ9askR997P6Lt+7d+UT3nh2ZuOYnwnbJW5mzrN9cHj1Pson6px/zWUIrNPsKby9rdFU15oUaxSSdXRZAv8uwL8ewu8AwmiHD4bDqF2F08qnOH6U/aQHk7uNQ2dmMtezUpf7Zi5dc9p0rP/lsA/PkvMaLm55at2Lbvl2P7j3Qs3Rg4AgQxcRMmtu2mQzLXG2kJ2fE1qgp6lfwk/rTWEsXAfSC8iY25f0xJOs3eEoJODY6OuZg8YJFO07vOu3aB/7h+j80sDZIT7bGwO8OHszc94vHbujZ33PtwNDA0pJfRRiFxv/+uUbY6ftvg2jDI09iN/jZMeUhZmhccLiOi2Imh47ZHTsWnbTo0c/83ZWPkNpMBX/cBqiRUa9du3byz20+8sMHVh4+0nfO+Ph4VxiGefrThRnd7F+kaSp0tOu6lebm5n3z5sz//XevuGnyz22mYmu0/wHJs4Dms3azywAAAABJRU5ErkJggg==';
  const CSS = `
    :host { all: initial; }
    * { box-sizing: border-box; font: 13px/1.4 "Segoe UI Variable Text", "Segoe UI", Tahoma, sans-serif; }
    .box { position: fixed; z-index: 2147483647; color: #06222e; animation: in .45s linear(0, .3 8%, .95 18%, 1.12 27%, 1.13 33%, 1 46%, .98 56%, 1); }
    @keyframes in { from { opacity: 0; transform: scale(.6); } }
    button { cursor: pointer; border: 0; background: none; color: inherit; }
    /* One piece of glass: closed it is the button, open it grows into the list. */
    .glass { position: relative; width: var(--w); height: var(--h); border-radius: 19px; overflow: hidden; background: linear-gradient(rgb(255 255 255 / .82), rgb(214 241 249 / .66)); backdrop-filter: blur(14px) saturate(1.7);
      box-shadow: inset 0 0 0 1px rgb(255 255 255 / .8), inset 0 -8px 14px -8px rgb(60 180 220 / .5), 0 0 0 .5px rgb(0 40 60 / .4), 0 8px 26px -6px rgb(0 20 35 / .6); transition: width .5s var(--s), height .5s var(--s); --s: linear(0, .009, .035 2.1%, .141, .281 6.7%, .723 12.9%, .938 16.7%, 1.017, 1.077, 1.121 24.3%, 1.13, 1.12 29.9%, 1.05 39.6%, 1.01 43.1%, .985 51%, .98 57%, 1); }
    .main { display: flex; align-items: center; width: max-content; min-width: 100%; height: 38px; padding: 0 5px; }
    .main .go { display: flex; align-items: center; gap: 8px; height: 30px; padding: 0 9px; font-weight: 600; border-radius: 15px; flex: 1; }
    .main img { width: 20px; height: 20px; display: block; }
    .main button:hover { background: rgb(255 255 255 / .6); }
    .main .x { width: 28px; height: 28px; border-radius: 50%; }
    .menu { width: 290px; max-height: 300px; overflow: auto; padding: 0 6px 7px; }
    .menu button { display: flex; justify-content: space-between; gap: 10px; width: 100%; padding: 7px 10px; border-radius: 11px; text-align: start; }
    .menu button:hover, .menu button:focus-visible { background: linear-gradient(rgb(126 211 238 / .55), rgb(58 170 210 / .45)); outline: 0; }
    .menu span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
    .menu small { color: #345a6b; direction: ltr; white-space: nowrap; }
    .menu p { margin: 0; padding: 7px 10px; color: #345a6b; overflow-wrap: anywhere; }
    [hidden] { display: none !important; }
    @media (prefers-reduced-motion: reduce) { .glass { transition: none; } .box { animation: none; } }`;

  // A newer copy of this script takes over from an older one in the same page.
  let enabledHere = true;
  const TAKEOVER = 'dzdm-takeover';
  document.dispatchEvent(new Event(TAKEOVER));
  document.addEventListener(TAKEOVER, () => { hide(); enabled = enabledHere = false; }, { once: true });

  let ui = null, target = null, dismissed = new WeakSet(), hideTimer, enabled = true, address = location.href;

  chrome.storage.local.get({ videoButton: true }).then(s => { enabled = s.videoButton; });
  chrome.storage.onChanged.addListener(c => { if (c.videoButton) { enabled = c.videoButton.newValue; if (!enabled) hide(); } });

  function make() {
    const host = el('div');
    const root = host.attachShadow({ mode: 'closed' });
    const menu = el('div', { className: 'menu', hidden: true });
    const go = el('button', { className: 'go' }, el('img', { src: LOGO, alt: '' }), t('download'));
    const x = el('button', { className: 'x', textContent: '✕', title: t('hide') });
    const main = el('div', { className: 'main' }, go, x), glass = el('div', { className: 'glass' }, main, menu);
    const box = el('div', { className: 'box', dir: lang === 'ar' ? 'rtl' : 'ltr' }, glass);
    // The glass follows its content, whatever is put in the list.
    const fit = () => {
      if (menu.hidden) { main.style.minWidth = '0'; glass.style.setProperty('--w', `${main.offsetWidth}px`); glass.style.setProperty('--h', '38px'); main.style.minWidth = ''; }
      else { glass.style.setProperty('--w', '290px'); glass.style.setProperty('--h', `${38 + menu.offsetHeight}px`); }
    };
    new ResizeObserver(fit).observe(menu);
    new ResizeObserver(fit).observe(go.firstChild);
    root.append(el('style', { textContent: CSS }), box);
    // The page must not see these clicks, or it would pause the video; and it must not fake them.
    for (const t of ['pointerdown', 'mousedown', 'mouseup', 'pointerup', 'click', 'dblclick', 'keydown']) box.addEventListener(t, e => e.stopPropagation());
    go.onclick = e => { if (e.isTrusted) menu.hidden ? openMenu() : (menu.hidden = true); };
    x.onclick = e => { if (e.isTrusted) { dismissed.add(target); hide(); } };
    box.onmouseenter = () => clearTimeout(hideTimer);
    box.onmouseleave = later;
    return { host, box, menu, lang };
  }

  function place() {
    if (!ui || !target) return;
    const r = target.getBoundingClientRect();
    if (!target.isConnected || r.width < 200 || r.height < 110 || r.bottom < 40 || r.top > innerHeight) return hide();
    ui.box.style.top = `${Math.max(6, r.top + 10)}px`;
    ui.box.style.left = `${Math.max(6, r.left + 10)}px`;
  }
  function show(video) {
    if (!enabled || dismissed.has(video)) return;
    clearTimeout(hideTimer);
    if (ui && ui.lang !== lang) { ui.host.remove(); ui = null; }
    ui ||= make();
    if (target !== video) ui.menu.hidden = true;
    target = video;
    // Full screen only draws what is inside the full-screen element.
    const full = document.fullscreenElement;
    const parent = full && full.tagName !== 'VIDEO' ? full : document.documentElement;
    if (ui.host.parentNode !== parent) parent.append(ui.host);
    place();
  }
  function hide() { ui?.host.remove(); if (ui) ui.menu.hidden = true; target = null; }
  function later() { clearTimeout(hideTimer); hideTimer = setTimeout(() => { if (ui?.menu.hidden) hide(); }, 2500); }

  // Players cover the video with their own layers, so look by position instead of by event target.
  let lastMove = 0;
  document.addEventListener('mousemove', e => {
    if (!enabled || e.timeStamp - lastMove < 120) return;
    lastMove = e.timeStamp;
    const v = [...document.querySelectorAll('video')].find(v => {
      const r = v.getBoundingClientRect();
      return r.width >= 200 && r.height >= 110 && e.clientX >= r.left && e.clientX <= r.right && e.clientY >= r.top && e.clientY <= r.bottom;
    });
    if (v) { show(v); later(); }
  }, { passive: true, capture: true });
  addEventListener('scroll', place, { passive: true, capture: true });
  addEventListener('resize', place, { passive: true });
  document.addEventListener('click', () => { if (ui && !ui.menu.hidden) { ui.menu.hidden = true; later(); } }, true);

  // Magnet links go straight to the app. Without it they open as they always did.
  let magnets = false;
  const mayTake = s => { magnets = s.capture && !s.skipHosts.includes(location.hostname); };
  const readTake = () => chrome.storage.local.get({ capture: true, skipHosts: [] }).then(mayTake, () => {});
  readTake();
  chrome.storage.onChanged.addListener(c => { if (c.capture || c.skipHosts) readTake(); });
  document.addEventListener('click', async e => {
    if (!enabledHere || !magnets || !e.isTrusted || e.defaultPrevented || e.button !== 0 || !alive()) return;
    const url = e.composedPath().find(n => n.tagName === 'A' && n.href)?.href;
    if (typeof url !== 'string' || !/^magnet:/i.test(url)) return;
    e.preventDefault();
    const r = await ask({ do: 'magnet', url });
    if (!r.ok && r.missing) location.href = url;
  });

  async function openMenu() {
    const { menu } = ui;
    const id = menu.dataset.id = String(Math.random());
    const current = () => menu.dataset.id === id && !menu.hidden;
    let offer;
    const note = t => el('p', { textContent: t });
    const row = (label, detail, msg) => el('button', {
      title: label,
      onclick: async e => {
        if (!e.isTrusted) return;
        menu.replaceChildren(note(t('sending')));
        clearTimeout(offer);
        menu.dataset.id = 'sent';
        const r = await ask(msg);
        menu.replaceChildren(note(r.ok ? t('started') : r.error));
        if (r.ok) setTimeout(() => { if (menu.dataset.id === 'sent') { menu.hidden = true; later(); } }, 1600);
      },
    }, el('span', { textContent: label, dir: 'auto' }), el('small', { textContent: detail }));

    const again = () => el('button', { textContent: t('again'), onclick: e => { if (e.isTrusted) openMenu(); } });

    menu.hidden = false;
    menu.replaceChildren(note(t('finding')));
    const page = location.href;
    const quick = await ask({ do: 'found' });
    if (!current()) return;
    if (!quick.ok) return menu.replaceChildren(note(quick.error));
    const files = (quick.files || []).map(f => row(f.name, size(f.size), { do: 'file', ...f }));
    menu.replaceChildren(...files, note(t('finding')));
    // Some sites answer slowly. These two need no list, so nobody has to wait for it.
    const direct = { do: 'video', source: { url: page, referer: '' }, title: document.title.replace(/^\(\d+\) | - YouTube$/g, '') };
    const now = quick.streams ? [] : [row(t('best'), '', direct), row(t('mp3'), '', { ...direct, audio: true })];
    offer = setTimeout(() => { if (current()) menu.replaceChildren(...now, ...files, note(t('finding'))); }, 2500);
    const q = await ask({ do: 'qualities', page }, 100000);
    clearTimeout(offer);
    if (!current()) return;
    if (!q.ok) return menu.replaceChildren(...files, ...(files.length ? [] : [note(q.error), again()]));
    const base = { do: 'video', source: q.source, title: q.title };
    const list = q.options.map(o => row(`${o.height}p`, size(o.size), { ...base, height: o.height, size: o.size }));
    if (!list.length) list.push(row(t('best'), '', base));
    if (q.has_audio) list.push(row(t('mp3'), size(q.audio_size), { ...base, audio: true }));
    menu.replaceChildren(...list, ...files);
  }

  // Sites like YouTube change video without loading a new page.
  setInterval(() => { if (location.href !== address) { address = location.href; dismissed = new WeakSet(); hide(); } }, 1000);
})();
