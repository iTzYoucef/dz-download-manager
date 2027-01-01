// Liquid glass: springs, edge refraction, shapes that morph into each other, and the water behind.
const calm = matchMedia('(prefers-reduced-motion: reduce)');
let effects = true;
const still = () => calm.matches || !effects;

/** Moves a set of numbers towards a target like masses on springs. */
class Spring {
  constructor(values, draw, { k = 340, c = 27 } = {}) {
    this.v = { ...values }; this.t = { ...values }; this.s = Object.fromEntries(Object.keys(values).map(n => [n, 0]));
    Object.assign(this, { draw, k, c, running: false });
  }
  set(values) { Object.assign(this.v, values); Object.assign(this.t, values); for (const n in values) this.s[n] = 0; this.draw(this.v, this.s); }
  to(values, done) {
    Object.assign(this.t, values);
    this.done?.(false);
    this.done = done;
    if (still()) { this.set(this.t); const d = this.done; this.done = null; d?.(true); return; }
    if (this.running) return;
    this.running = true;
    let last = performance.now();
    const frame = now => {
      let dt = Math.min(0.04, (now - last) / 1000), moving = false;
      last = now;
      for (; dt > 0; dt -= 0.004) {
        const h = Math.min(dt, 0.004);
        for (const n in this.v) {
          this.s[n] += (this.k * (this.t[n] - this.v[n]) - this.c * this.s[n]) * h;
          this.v[n] += this.s[n] * h;
        }
      }
      for (const n in this.v) if (Math.abs(this.t[n] - this.v[n]) > 0.15 || Math.abs(this.s[n]) > 2) moving = true;
      if (!moving) { Object.assign(this.v, this.t); for (const n in this.s) this.s[n] = 0; }
      this.draw(this.v, this.s);
      if (moving) return requestAnimationFrame(frame);
      this.running = false;
      const d = this.done; this.done = null; d?.(true);
    };
    requestAnimationFrame(frame);
  }
}

/* ---- Refraction ---- */

const NS = 'http://www.w3.org/2000/svg';
const lensHost = document.body.appendChild(document.createElementNS(NS, 'svg'));
lensHost.setAttribute('class', 'lenses');
let lensCount = 0;

/** Red and green say how far each pixel looks sideways: only near the rim, always inwards. */
function lensMap(w, h, r, edge) {
  const q = 0.5, cw = Math.max(2, Math.round(w * q)), ch = Math.max(2, Math.round(h * q));
  const cv = Object.assign(document.createElement('canvas'), { width: cw, height: ch });
  const g = cv.getContext('2d'), img = g.createImageData(cw, ch), d = img.data;
  r = Math.min(r, w / 2, h / 2);
  for (let y = 0, i = 0; y < ch; y++) for (let x = 0; x < cw; x++, i += 4) {
    const px = (x + 0.5) / q - w / 2, py = (y + 0.5) / q - h / 2;
    const ax = Math.abs(px) - (w / 2 - r), ay = Math.abs(py) - (h / 2 - r);
    let nx, ny, depth;
    if (ax > 0 && ay > 0) { const l = Math.hypot(ax, ay) || 1; nx = ax / l; ny = ay / l; depth = r - l; }
    else if (ax > ay) { nx = 1; ny = 0; depth = r - ax; } else { nx = 0; ny = 1; depth = r - ay; }
    const k = Math.max(0, Math.min(1, 1 - depth / edge)), bend = 1 - Math.sqrt(1 - k * k);
    d[i] = 128 - nx * Math.sign(px) * bend * 127; d[i + 1] = 128 - ny * Math.sign(py) * bend * 127; d[i + 2] = 128; d[i + 3] = 255;
  }
  g.putImageData(img, 0, 0);
  return cv.toDataURL();
}

class Lens {
  constructor(el, { edge = 18, power = 46, blur = 6, saturate = 1.5 } = {}) {
    Object.assign(this, { el, edge, blur, saturate, id: `lens${++lensCount}`, size: '' });
    this.f = lensHost.appendChild(document.createElementNS(NS, 'filter'));
    this.set(this.f, { id: this.id, filterUnits: 'userSpaceOnUse', x: 0, y: 0, 'color-interpolation-filters': 'sRGB' });
    this.img = this.f.appendChild(document.createElementNS(NS, 'feImage'));
    this.set(this.img, { x: 0, y: 0, result: 'm', preserveAspectRatio: 'none' });
    this.set(this.f.appendChild(document.createElementNS(NS, 'feDisplacementMap')), { in: 'SourceGraphic', in2: 'm', scale: power, xChannelSelector: 'R', yChannelSelector: 'G' });
  }
  set(e, a) { for (const k in a) e.setAttribute(k, a[k]); }
  /** While the shape moves: plain blur, since refracting a new size every frame is too slow. */
  loose() { if (this.size !== '') { this.size = ''; this.el.style.backdropFilter = effects ? `blur(${this.blur}px) saturate(${this.saturate})` : ''; } }
  /** Exact, once the shape rests. */
  fit(w, h, r) {
    w = Math.round(w); h = Math.round(h);
    if (!w || !h) return;
    if (!effects) { this.el.style.backdropFilter = ''; this.size = ''; return; }
    const size = `${w},${h},${Math.round(r)}`;
    if (this.size !== size) { this.size = size; for (const e of [this.f, this.img]) this.set(e, { width: w, height: h }); this.img.setAttribute('href', lensMap(w, h, r, this.edge)); }
    this.el.style.backdropFilter = `blur(${this.blur}px) url(#${this.id}) saturate(${this.saturate})`;
  }
}

/* ---- Shapes ---- */

const rectOf = from => {
  if (!from) return null;
  const r = from.getBoundingClientRect ? from.getBoundingClientRect() : from;
  return r.width ? { x: r.left ?? r.x, y: r.top ?? r.y, w: r.width, h: r.height } : null;
};

/** A dialog that grows out of whatever opened it, follows its content, and flows back when closed. */
class Sheet {
  constructor(el, { modal = true } = {}) {
    Object.assign(this, { el, modal, inner: el.querySelector('.inner'), source: null, place: null });
    this.lens = new Lens(el, { edge: 26, power: 70, blur: 16, saturate: 1.7 });
    this.spring = new Spring({ x: 0, y: 0, w: 10, h: 10, r: 26 }, v => this.draw(v));
    new ResizeObserver(() => this.isOpen && !this.closing && this.settle()).observe(this.inner);
    addEventListener('resize', () => this.isOpen && !this.closing && this.settle());
    el.addEventListener('cancel', e => { e.preventDefault(); this.dismiss(); });
    el.addEventListener('click', e => { if (e.target.closest('[data-close]')) this.dismiss(); });
    const head = el.querySelector('.head');
    head?.addEventListener('pointerdown', e => {
      if (e.button || e.target.closest('button')) return;
      const { x, y } = this.spring.t, sx = e.clientX, sy = e.clientY;
      head.setPointerCapture(e.pointerId);
      const move = m => { this.place = this.clamp(x + m.clientX - sx, y + m.clientY - sy); this.spring.to(this.place, ok => ok && this.rest()); };
      head.addEventListener('pointermove', move);
      head.addEventListener('lostpointercapture', () => head.removeEventListener('pointermove', move), { once: true });
    });
  }
  get isOpen() { return this.el.open; }
  dismiss() { this.onDismiss ? this.onDismiss() : this.close(); }
  size() { return { w: this.inner.offsetWidth, h: this.inner.offsetHeight }; }
  clamp(x, y) {
    const { w, h } = this.size();
    return { x: Math.max(8, Math.min(innerWidth - w - 8, x)), y: Math.max(40, Math.min(Math.max(40, innerHeight - h - 8), y)) };
  }
  target() {
    const { w, h } = this.size();
    return { ...(this.place ? this.clamp(this.place.x, this.place.y) : { x: (innerWidth - w) / 2, y: Math.max(40, (innerHeight - h) / 2) }), w, h, r: 26 };
  }
  draw({ x, y, w, h, r }) {
    const s = this.el.style, tw = this.tw || w;
    w = Math.max(8, w); h = Math.max(8, h);
    s.left = `${x}px`; s.top = `${y}px`; s.width = `${w}px`; s.height = `${h}px`; s.borderRadius = `${Math.max(4, Math.min(r, h / 2))}px`;
    this.inner.style.transform = this.morphing ? `scale(${Math.max(0.35, Math.min(1.04, w / tw))})` : '';
  }
  settle() { const t = this.target(), v = this.spring.v; this.tw = t.w; if (Math.abs(t.w - v.w) + Math.abs(t.h - v.h) > 1) this.lens.loose(); this.spring.to(t, ok => ok && this.rest()); }
  rest() { this.morphing = false; if (!this.modal) this.source?.classList.remove('lent'); const v = this.spring.v; for (const n of 'xywh') v[n] = this.spring.t[n] = Math.round(v[n]); this.draw(v); this.lens.fit(v.w, v.h, v.r); }
  open(from) {
    if (this.isOpen && !this.closing) return;
    this.closing = false;
    this.el.classList.remove('out');
    if (!this.isOpen) this.modal ? this.el.showModal() : this.el.show();
    const t = this.target(), a = rectOf(from);
    this.source?.classList?.remove('lent');
    this.source = from?.classList ? from : null;
    this.tw = t.w;
    this.morphing = true;
    this.spring.set(a ? { ...a, r: Math.min(26, a.h / 2) } : { x: t.x + t.w * 0.2, y: t.y + t.h * 0.2, w: t.w * 0.6, h: t.h * 0.6, r: 40 });
    this.lens.loose();
    this.source?.classList.add('lent');
    this.el.classList.add('in');
    this.spring.to(t, ok => ok && this.rest());
  }
  close(instant) {
    if (!this.isOpen || (this.closing && !instant)) return;
    const end = () => { this.el.close(); this.el.classList.remove('in', 'out'); this.closing = false; this.source?.classList.remove('lent'); this.source = null; this.onClosed?.(); };
    if (instant || still()) return end();
    this.closing = true;
    this.morphing = true;
    this.lens.loose();
    this.el.classList.add('out');
    const v = this.spring.v, back = this.source?.isConnected && rectOf(this.source);
    const to = back ? { ...back, r: Math.min(18, back.h / 2) } : { x: v.x + v.w * 0.15, y: v.y + v.h * 0.15, w: v.w * 0.7, h: v.h * 0.7, r: 40 };
    this.spring.to(to);
    setTimeout(() => this.closing && end(), back ? 230 : 170);
  }
}

/** One sheet of glass serves every menu, so going from menu to menu reshapes it. */
class Menus {
  constructor(el) {
    this.el = el; this.owner = null;
    this.lens = new Lens(el, { edge: 18, power: 50, blur: 14, saturate: 1.7 });
    this.spring = new Spring({ x: 0, y: 0, w: 40, h: 20 }, v => {
      const s = el.style;
      s.left = `${v.x}px`; s.top = `${v.y}px`; s.width = `${Math.max(8, v.w)}px`; s.height = `${Math.max(8, v.h)}px`;
    }, { k: 460, c: 32 });
    addEventListener('pointerdown', e => { if (this.owner && !el.contains(e.target) && !this.owner.contains?.(e.target)) this.close(); }, true);
    addEventListener('blur', () => this.close());
    el.addEventListener('keydown', e => {
      const all = [...this.list.querySelectorAll('button:not(:disabled)')], i = all.indexOf(document.activeElement);
      const go = n => { all[(n + all.length) % all.length]?.focus(); e.preventDefault(); };
      if (e.key === 'ArrowDown') go(i + 1); else if (e.key === 'ArrowUp') go(i < 0 ? -1 : i - 1); else if (e.key === 'Escape') { this.owner.focus?.(); this.close(); }
      else if (e.key === 'ArrowRight' || e.key === 'ArrowLeft') this.onSide?.((e.key === 'ArrowRight') === (document.dir !== 'rtl') ? 1 : -1);
    });
  }
  /** `owner` is a button to hang from, or a point for a right click. */
  open(owner, entries) {
    const was = this.owner, old = this.list;
    was?.setAttribute?.('aria-expanded', 'false');
    this.owner = owner;
    owner.setAttribute?.('aria-expanded', 'true');
    const list = this.list = document.createElement('div');
    list.className = 'entries';
    for (const e of entries) {
      if (!e) { list.append(document.createElement('hr')); continue; }
      const b = document.createElement('button');
      b.role = 'menuitem'; b.disabled = !!e.off;
      const label = document.createElement('span'), key = document.createElement('kbd');
      label.textContent = e.text; key.textContent = e.on ? '✓' : e.key || '';
      b.append(label, key);
      b.onclick = () => { this.close(); e.run(b); };
      b.onpointerenter = () => b.focus({ preventScroll: true });
      list.append(b);
    }
    this.el.hidden = false;
    this.el.append(list);
    const w = list.offsetWidth, h = list.offsetHeight, a = rectOf(owner) || { x: owner.x, y: owner.y, w: 8, h: 8 };
    let x = document.dir === 'rtl' ? a.x + a.w - w : a.x, y = owner.getBoundingClientRect ? a.y + a.h + 6 : a.y;
    x = Math.max(8, Math.min(innerWidth - w - 8, x)); y = Math.max(8, Math.min(innerHeight - h - 8, y));
    if (!was) this.spring.set(a);
    old?.classList.add('gone');
    setTimeout(() => old?.remove(), 140);
    this.lens.loose();
    this.spring.to({ x, y, w, h }, ok => ok && this.lens.fit(w, h, 16));
    requestAnimationFrame(() => list.classList.add('here'));
  }
  close() {
    if (!this.owner) return;
    const a = rectOf(this.owner) || { x: this.owner.x, y: this.owner.y, w: 8, h: 8 }, list = this.list;
    this.owner.setAttribute?.('aria-expanded', 'false');
    this.owner = null; this.list = null;
    list.classList.add('gone');
    const end = () => { list.remove(); if (!this.owner) this.el.hidden = true; };
    if (still()) return end();
    this.lens.loose();
    this.spring.to(a);
    setTimeout(end, 130);
  }
}

/** A drop of glass that slides to the active or hovered child and stretches with its speed. */
class Drop {
  constructor(box, { lens = false, vertical = false } = {}) {
    this.box = box;
    this.el = document.createElement('div');
    this.el.className = 'drop';
    this.el.setAttribute('aria-hidden', 'true');
    box.append(this.el);
    if (lens) this.lens = new Lens(this.el, { edge: 9, power: 16, blur: 0, saturate: 1.3 });
    this.spring = new Spring({ x: 0, y: 0, w: 0, h: 0 }, (v, s) => {
      const pull = Math.min(0.22, Math.abs(vertical ? s.y : s.x) / 6000);
      const [sx, sy] = vertical ? [1 - pull * 0.35, 1 + pull] : [1 + pull, 1 - pull * 0.7];
      Object.assign(this.el.style, { width: `${v.w}px`, height: `${v.h}px`, transform: `translate(${v.x}px,${v.y}px) scale(${sx},${sy})` });
    }, { k: 420, c: 30 });
  }
  to(target) {
    if (!target) { this.el.classList.remove('on'); this.at = null; return; }
    const t = { x: 0, y: 0, w: target.offsetWidth, h: target.offsetHeight };
    for (let e = target; e && e !== this.box; e = e.offsetParent) { t.x += e.offsetLeft; t.y += e.offsetTop; }
    if (!t.w) return this.to(null);
    const fresh = !this.at;
    this.at = target;
    if (fresh) this.spring.set(t); else this.spring.to(t);
    this.el.classList.add('on');
    this.lens?.fit(t.w, t.h, 18);
  }
}

/** Runs `change` and slides every child of `box` that survived it to its new place. */
function flow(box, change) {
  if (still() || document.hidden) return change();
  const was = new Map([...box.children].map(e => [e, e.offsetTop]));
  change();
  for (const e of box.children) {
    const y = was.get(e);
    if (y === undefined) e.animate([{ opacity: 0, transform: 'translateY(-14px) scale(.98)' }, { opacity: 1, transform: 'none' }], { duration: 420, easing: 'cubic-bezier(.2,1.3,.4,1)' });
    else if (y !== e.offsetTop) e.animate([{ transform: `translateY(${y - e.offsetTop}px)` }, { transform: 'none' }], { duration: 460, easing: 'cubic-bezier(.2,1.15,.35,1)' });
  }
}

/** Changes theme or language behind a ring of water spreading from the click. */
function wash(point, change) {
  if (still() || !document.startViewTransition || document.hidden) return change();
  const x = point?.x ?? innerWidth / 2, y = point?.y ?? innerHeight / 2, r = Math.hypot(Math.max(x, innerWidth - x), Math.max(y, innerHeight - y));
  document.startViewTransition(change).ready.then(() => document.documentElement.animate(
    { clipPath: [`circle(0 at ${x}px ${y}px)`, `circle(${r}px at ${x}px ${y}px)`] },
    { duration: 620, easing: 'cubic-bezier(.4,0,.15,1)', pseudoElement: '::view-transition-new(root)' }), () => {});
}

/* ---- Water ---- */

const water = (() => {
  const cv = document.getElementById('water');
  const gl = cv.getContext('webgl', { alpha: true, premultipliedAlpha: true, antialias: false, powerPreference: 'low-power' });
  const state = { dark: 0, solid: 1 };
  const api = { ripple() {}, set() {}, wake() {} };
  if (!gl) return api;
  const shader = (type, src) => { const s = gl.createShader(type); gl.shaderSource(s, src); gl.compileShader(s); return s; };
  const prog = gl.createProgram();
  gl.attachShader(prog, shader(gl.VERTEX_SHADER, 'attribute vec2 p;void main(){gl_Position=vec4(p,0.,1.);}'));
  gl.attachShader(prog, shader(gl.FRAGMENT_SHADER, `precision mediump float;
uniform vec2 size; uniform float time, dark, solid; uniform vec3 drops[4];
float web(vec2 p, float t){
  // Layers of bent sines: where they pinch together light gathers, as on the floor of a pool.
  float s = 0.;
  for (int i = 0; i < 4; i++) {
    float k = float(i);
    p += .55 * vec2(sin(p.y * 1.7 + t * .9 + k * 2.1), cos(p.x * 1.5 - t * .7 + k * 1.3));
    s += abs(sin(p.x + p.y * .6 + k) * cos(p.y - p.x * .4 - t * .3));
    p *= mat2(.8, .6, -.6, .8) * 1.12;
  }
  return pow(clamp(1. - s * .42, 0., 1.), 3.);
}
void main(){
  vec2 uv = gl_FragCoord.xy / size, p = uv * vec2(size.x / size.y, 1.) * 6.4;
  float glow = 0.;
  for (int i = 0; i < 4; i++) {
    vec2 d = (uv - drops[i].xy) * vec2(size.x / size.y, 1.); float age = drops[i].z, r = length(d);
    if (age < 2.2) { float w = exp(-pow((r - age * .75) * 13., 2.)) * (1. - age / 2.2); p += normalize(d + .0001) * w * .5; glow += w * .35; }
  }
  float c = web(p, time * .55) + .5 * web(p * 1.9 + 7., time * .4);
  vec3 day = mix(vec3(.47, .77, .86), vec3(.86, .96, .98), uv.y * .85 + .1 * sin(uv.x * 3. + time * .1));
  vec3 night = mix(vec3(.010, .075, .105), vec3(.035, .215, .265), uv.y * .9 + .08 * sin(uv.x * 3. + time * .1));
  day += vec3(1.) * (c * .34 + glow); night += vec3(.16, .52, .56) * (c * .42 + glow);
  float a = mix(.5 + c * .3 + dark * .12, 1., solid);
  gl_FragColor = vec4(clamp(mix(day, night, dark), 0., 1.) * a, a);
}`));
  gl.linkProgram(prog);
  if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) { console.error(gl.getProgramInfoLog(prog)); return api; }
  gl.useProgram(prog);
  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
  gl.enableVertexAttribArray(0);
  gl.vertexAttribPointer(gl.getAttribLocation(prog, 'p'), 2, gl.FLOAT, false, 0, 0);
  const u = n => gl.getUniformLocation(prog, n), U = { size: u('size'), time: u('time'), dark: u('dark'), solid: u('solid'), drops: u('drops') };
  const drops = [0, 1, 2, 3].map(() => ({ x: 0, y: 0, at: -9 }));
  let clock = 20, last = 0, looping = false;
  function draw() {
    // A third of the resolution is enough for something this soft.
    const w = Math.max(2, Math.round(innerWidth / 3)), h = Math.max(2, Math.round(innerHeight / 3));
    if (cv.width !== w || cv.height !== h) { cv.width = w; cv.height = h; gl.viewport(0, 0, w, h); }
    gl.uniform2f(U.size, w, h); gl.uniform1f(U.time, clock); gl.uniform1f(U.dark, state.dark); gl.uniform1f(U.solid, state.solid);
    gl.uniform3fv(U.drops, drops.flatMap(d => [d.x, d.y, clock - d.at]));
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }
  // Still water costs nothing: it only moves while the window is in use.
  const awake = () => !still() && !document.hidden && document.hasFocus();
  function loop(now) {
    if (!awake()) { looping = false; draw(); return; }
    if (now - last > 31) { clock += Math.min(0.1, (now - last) / 1000); last = now; draw(); }
    requestAnimationFrame(loop);
  }
  api.wake = () => { if (looping) return; if (!awake()) return draw(); looping = true; last = performance.now(); requestAnimationFrame(loop); };
  api.set = s => { Object.assign(state, s); draw(); api.wake(); };
  api.ripple = (x, y) => { drops.push({ x: x / innerWidth, y: 1 - y / innerHeight, at: clock }); drops.shift(); };
  addEventListener('focus', api.wake); addEventListener('resize', draw); document.addEventListener('visibilitychange', api.wake);
  addEventListener('pointerdown', e => api.ripple(e.clientX, e.clientY), { passive: true, capture: true });
  return api;
})();

// The light on every glass rim follows the pointer.
addEventListener('pointermove', e => {
  if (still()) return;
  document.documentElement.style.setProperty('--light', `${Math.round(Math.atan2(e.clientY - innerHeight / 2, e.clientX - innerWidth / 2) * 57.3 + 90)}deg`);
}, { passive: true });

/** Draws every kind of glass once, almost invisibly, so the first real morph does not wait for the GPU. */
function warmUp() {
  if (still()) return;
  const e = document.createElement('div'), i = document.createElement('div');
  e.className = 'sheet warm in'; i.className = 'inner'; i.textContent = 'Dz';
  e.append(i);
  document.body.append(e);
  const lens = new Lens(e, { edge: 26, power: 70, blur: 16, saturate: 1.7 });
  lens.size = 'x'; lens.loose();
  i.style.filter = 'blur(4px)';
  setTimeout(() => lens.fit(400, 300, 26), 120);
  setTimeout(() => { e.remove(); lens.f.remove(); }, 420);
}
