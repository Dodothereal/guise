'use strict';
// Guise identity script. Runs before any site script in every document and worker of a profile.
// `cfg` is supplied by the wrapper (see fingerprint.rs). Every change is deterministic for the
// profile's seed, so the same profile always measures the same, and every profile differs.
// Nothing here creates globals, logs, or touches the DOM. Every built-in it uses is captured
// before any site script runs, so a page that replaces built-ins can't see or steer this code.
const G = globalThis;
const MARK = cfg.mark;
const isWindow = typeof Window === 'function' && G instanceof Window;
const _apply = Reflect.apply;
const _defineProperty = Object.defineProperty;
const _getOwnPropertyDescriptor = Object.getOwnPropertyDescriptor;
const _getPrototypeOf = Object.getPrototypeOf;
const _create = Object.create;
const _fnToString = Function.prototype.toString;
const _imul = Math.imul;
const _round = Math.round;
const _min = Math.min;
const _max = Math.max;
const _isFinite = Number.isFinite;
const _indexOf = String.prototype.indexOf;
const _split = String.prototype.split;
const _WeakMap = WeakMap;
const _wmGet = WeakMap.prototype.get;
const _wmHas = WeakMap.prototype.has;
const _wmSet = WeakMap.prototype.set;
const _WeakSet = WeakSet;
const _wsHas = WeakSet.prototype.has;
const _wsAdd = WeakSet.prototype.add;
const _then = Promise.prototype.then;
const _Uint8Array = Uint8Array;
const _Uint8ClampedArray = Uint8ClampedArray;
const _Uint32Array = Uint32Array;
const _isView = ArrayBuffer.isView;
const SEED = cfg.seed >>> 0;

const wmGet = (m, k) => _apply(_wmGet, m, [k]);
const wmHas = (m, k) => _apply(_wmHas, m, [k]);
const wmSet = (m, k, v) => _apply(_wmSet, m, [k, v]);
const has = (s, k) => _apply(_indexOf, s, [k]) !== -1;

function getterOf(proto, name) {
  try {
    const d = proto && _getOwnPropertyDescriptor(proto, name);
    return d && typeof d.get === 'function' ? d.get : null;
  } catch (_) {
    return null;
  }
}
const read = (g, self) => (g === null ? undefined : _apply(g, self, []));
function setterOf(proto, name) {
  try {
    const d = proto && _getOwnPropertyDescriptor(proto, name);
    return d && typeof d.set === 'function' ? d.set : null;
  } catch (_) {
    return null;
  }
}
const write = (s, self, v) => { if (s !== null) _apply(s, self, [v]); };
// True if `o` is a real object of the interface that owns getter `g` (a brand check that a page
// can't fake or observe, unlike instanceof).
function brand(g, o) {
  if (g === null || o === null || typeof o !== 'object') return false;
  try { _apply(g, o, []); return true; } catch (_) { return false; }
}
const taLength = getterOf(_getPrototypeOf(_Uint8Array.prototype), 'length');
const taTag = getterOf(_getPrototypeOf(_Uint8Array.prototype), Symbol.toStringTag);
const lengthOf = (ta) => read(taLength, ta) | 0;
const isBytes = (ta) => read(taTag, ta) === 'Uint8ClampedArray';

// ---------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------

function h32(a, b) {
  let x = (SEED ^ _imul(a | 0, 0x9e3779b1) ^ _imul(b | 0, 0x85ebca77)) >>> 0;
  x ^= x >>> 16; x = _imul(x, 0x7feb352d);
  x ^= x >>> 15; x = _imul(x, 0x846ca68b);
  x ^= x >>> 16;
  return x >>> 0;
}

// Drop this script's own frames from an error's stack before the page sees it.
function cleanStack(err) {
  try {
    const st = err && err.stack;
    if (typeof st === 'string' && has(st, MARK)) {
      const lines = _apply(_split, st, ['\n']);
      let out = '';
      for (let i = 0; i < lines.length; i++) {
        if (!has(lines[i], MARK)) out = out === '' ? lines[i] : out + '\n' + lines[i];
      }
      err.stack = out;
    }
  } catch (_) { /* ignore */ }
  return err;
}

// Function.prototype.toString reports our replacements as native code. Other frames of the page
// run their own copy of this script; their replacements are recognised by their source text.
const nativeText = new _WeakMap();
const wrapperSources = _create(null);

function remember(fn, text) {
  wmSet(nativeText, fn, text);
  try { wrapperSources[_apply(_fnToString, fn, [])] = true; } catch (_) { /* ignore */ }
}

try {
  const desc = _getOwnPropertyDescriptor(Function.prototype, 'toString');
  const replacement = {
    toString() {
      if (wmHas(nativeText, this)) return wmGet(nativeText, this);
      let src;
      try { src = _apply(_fnToString, this, []); } catch (e) { throw cleanStack(e); }
      if (wrapperSources[src] === true) {
        const d = _getOwnPropertyDescriptor(this, 'name');
        return 'function ' + (d && typeof d.value === 'string' ? d.value : '') + '() { [native code] }';
      }
      return src;
    },
  }.toString;
  remember(replacement, 'function toString() { [native code] }');
  _defineProperty(Function.prototype, 'toString', {
    value: replacement, writable: desc.writable, enumerable: desc.enumerable, configurable: desc.configurable,
  });
} catch (_) { /* ignore */ }

function patchGetter(target, prop, compute) {
  try {
    const d = target && _getOwnPropertyDescriptor(target, prop);
    if (!d || typeof d.get !== 'function') return false;
    const original = d.get;
    const holder = {
      get [prop]() {
        let real;
        try { real = _apply(original, this, []); } catch (e) { throw cleanStack(e); }
        return compute(real, this);
      },
    };
    const getter = _getOwnPropertyDescriptor(holder, prop).get;
    remember(getter, 'function get ' + prop + '() { [native code] }');
    _defineProperty(target, prop, { get: getter, set: d.set, enumerable: d.enumerable, configurable: d.configurable });
    return true;
  } catch (_) {
    return false;
  }
}

function patchMethod(target, name, wrap) {
  try {
    const d = target && _getOwnPropertyDescriptor(target, name);
    if (!d || typeof d.value !== 'function') return false;
    const original = d.value;
    const holder = {
      [name](...args) {
        try { return wrap(original, this, args); } catch (e) { throw cleanStack(e); }
      },
    };
    const fn = holder[name];
    try { _defineProperty(fn, 'length', { value: original.length }); } catch (_) { /* ignore */ }
    remember(fn, 'function ' + name + '() { [native code] }');
    _defineProperty(target, name, { value: fn, writable: d.writable, enumerable: d.enumerable, configurable: d.configurable });
    return true;
  } catch (_) {
    return false;
  }
}

// ---------------------------------------------------------------------------------------------
// Navigator
// ---------------------------------------------------------------------------------------------

try {
  const nav = isWindow ? (G.Navigator && G.Navigator.prototype) : (G.WorkerNavigator && G.WorkerNavigator.prototype);
  if (nav) {
    if (cfg.hw) patchGetter(nav, 'hardwareConcurrency', () => cfg.hw);
    if (cfg.mem) patchGetter(nav, 'deviceMemory', () => cfg.mem);
    if (cfg.platform) patchGetter(nav, 'platform', () => cfg.platform);
    if (cfg.ua) {
      const ua = cfg.ua;
      const appVersion = _apply(String.prototype.replace, ua, [/^Mozilla\//, '']);
      patchGetter(nav, 'userAgent', () => ua);
      patchGetter(nav, 'appVersion', () => appVersion);
    }
    if (isWindow && cfg.dnt) patchGetter(nav, 'doNotTrack', () => '1');
  }
} catch (_) { /* ignore */ }

// ---------------------------------------------------------------------------------------------
// Screen
// ---------------------------------------------------------------------------------------------

if (isWindow && cfg.screen) {
  try {
    const S = cfg.screen;
    const sp = G.Screen && G.Screen.prototype;
    const top = S.h - S.ah > 60 ? 25 : 0;
    patchGetter(sp, 'width', () => S.w);
    patchGetter(sp, 'height', () => S.h);
    patchGetter(sp, 'availWidth', () => S.aw);
    patchGetter(sp, 'availHeight', () => S.ah);
    patchGetter(sp, 'availLeft', () => 0);
    patchGetter(sp, 'availTop', () => top);
    patchGetter(sp, 'colorDepth', () => S.depth);
    patchGetter(sp, 'pixelDepth', () => S.depth);
    // A window never extends past the screen it is on.
    const outerW = getterOf(G, 'outerWidth');
    const outerH = getterOf(G, 'outerHeight');
    patchGetter(G, 'outerWidth', (v) => _min(v, S.aw));
    patchGetter(G, 'outerHeight', (v) => _min(v, S.ah));
    const clampX = (v) => _max(0, _min(v, S.aw - _min(read(outerW, G), S.aw)));
    const clampY = (v) => _max(top, _min(v, top + S.ah - _min(read(outerH, G), S.ah)));
    patchGetter(G, 'screenX', clampX);
    patchGetter(G, 'screenLeft', clampX);
    patchGetter(G, 'screenY', clampY);
    patchGetter(G, 'screenTop', clampY);
  } catch (_) { /* ignore */ }
}

// ---------------------------------------------------------------------------------------------
// Pixel noise, shared by canvas 2D, OffscreenCanvas and WebGL read-backs.
//
// Which pixels change, and how, depends only on the picture and where it is on the canvas: an
// opaque pixel on an edge (one that differs from a neighbour) may get the lowest bit of one colour
// channel set or cleared. The choice comes from the pixel's position and from it and its four
// neighbours with those bits masked off, so:
//  - the same drawing reads back the same through every route (the whole canvas, a part, single
//    pixels, a copy on another canvas, an image made from it, a WebGL read);
//  - noise is never applied twice, and flat fills and transparent areas stay exact;
//  - pixels a page wrote itself with putImageData read back exactly as written;
//  - every profile reads back differently.
// Pixels are handled as 32-bit words (little-endian RGBA, as on every platform Chrome runs on).
// ---------------------------------------------------------------------------------------------

const MAX_PIXELS = 4096 * 4096;
const MASK = 0xfffefefe | 0;
// A neighbour as the choice sees it: opaque ones without their lowest colour bits, others by
// their alpha alone (their colour shifts when an image is encoded and decoded; alpha doesn't).
const nm = (w) => ((w >>> 24) === 255 ? w & MASK : w & 0xff000000) | 0;

// `src`: pixels of the canvas region (sx, sy, sw, sh), which includes a one-pixel border around
// the target rect wherever the canvas has one. Writes noise into `dst`, the RGBA bytes of the
// target rect (tx, ty, tw, th). `cw` x `ch` is the canvas size. `skip(x, y, pixel)` returns true
// for pixels to leave alone. `flip` is set for WebGL reads, whose rows run bottom-up: positions
// are then taken as on the canvas. Returns the number of bytes changed.
function noisePixels(src, sx, sy, sw, dst, tx, ty, tw, th, cw, ch, skip, flip) {
  const x0 = _max(tx, 0), y0 = _max(ty, 0), x1 = _min(tx + tw, cw), y1 = _min(ty + th, ch);
  let changed = 0;
  for (let y = y0; y < y1; y++) {
    const row = (y - sy) * sw - sx;
    for (let x = x0; x < x1; x++) {
      const i = row + x;
      const v = src[i];
      if ((v >>> 24) !== 255) continue;
      const m = v & MASK;
      const l = x > 0 ? nm(src[i - 1]) : m;
      const r = x + 1 < cw ? nm(src[i + 1]) : m;
      const u = y > 0 ? nm(src[i - sw]) : m;
      const d = y + 1 < ch ? nm(src[i + sw]) : m;
      if (l === m && r === m && u === m && d === m) continue;
      const py = flip ? ch - 1 - y : y;
      const hsh = h32(m ^ _imul(x + 1, 0x27d4eb2d) ^ _imul(py + 1, 0x165667b1), l ^ r ^ u ^ d);
      if ((hsh & 7) !== 0) continue;
      if (skip !== null && skip(x, y, v)) continue;
      const k = ((y - ty) * tw + (x - tx)) * 4 + ((hsh >>> 3) % 3);
      const nv = (dst[k] & 0xfe) | ((hsh >>> 5) & 1);
      if (nv !== dst[k]) {
        dst[k] = nv;
        changed++;
      }
    }
  }
  return changed;
}

// Read-rect arguments as integers, with negative sizes flipped the way the browser does.
function rectOf(args) {
  let x = args[0] | 0, y = args[1] | 0, w = args[2] | 0, h = args[3] | 0;
  if (w < 0) { x += w; w = -w; }
  if (h < 0) { y += h; h = -h; }
  return { x, y, w, h };
}

if (cfg.canvas) {
  try {
    const C2D = G.CanvasRenderingContext2D && G.CanvasRenderingContext2D.prototype;
    const O2D = G.OffscreenCanvasRenderingContext2D && G.OffscreenCanvasRenderingContext2D.prototype;
    const HCE = G.HTMLCanvasElement && G.HTMLCanvasElement.prototype;
    const OCP = G.OffscreenCanvas && G.OffscreenCanvas.prototype;
    const IDP = G.ImageData && G.ImageData.prototype;
    const _ImageData = G.ImageData;
    const canvasW = { h: getterOf(HCE, 'width'), o: getterOf(OCP, 'width') };
    const canvasH = { h: getterOf(HCE, 'height'), o: getterOf(OCP, 'height') };
    const setCanvasW = setterOf(HCE, 'width');
    const setCanvasH = setterOf(HCE, 'height');
    const gl1W = getterOf(G.WebGLRenderingContext && G.WebGLRenderingContext.prototype, 'drawingBufferWidth');
    const gl2W = getterOf(G.WebGL2RenderingContext && G.WebGL2RenderingContext.prototype, 'drawingBufferWidth');
    const ctxCanvas = { h: getterOf(C2D, 'canvas'), o: getterOf(O2D, 'canvas') };
    const getImage = { h: C2D && C2D.getImageData, o: O2D && O2D.getImageData };
    const putImage = { h: C2D && C2D.putImageData, o: O2D && O2D.putImageData };
    const imgData = getterOf(IDP, 'data');
    const imgW = getterOf(IDP, 'width');
    const imgH = getterOf(IDP, 'height');
    const imgSpace = getterOf(IDP, 'colorSpace');
    const kinds = new _WeakMap(); // canvas -> { kind, ctx }
    const puts = new _WeakMap(); // canvas -> recent putImageData regions
    const sizeOf = (c) => {
      const t = brand(canvasW.h, c) ? 'h' : 'o';
      try {
        return { w: read(canvasW[t], c) | 0, h: read(canvasH[t], c) | 0, t };
      } catch (_) {
        return { w: 0, h: 0, t };
      }
    };

    for (const Canvas of [G.HTMLCanvasElement, G.OffscreenCanvas]) {
      if (!Canvas) continue;
      patchMethod(Canvas.prototype, 'getContext', (orig, canvas, args) => {
        const ctx = _apply(orig, canvas, args);
        if (ctx && !wmHas(kinds, canvas)) {
          // Judge the kind by the context we got back: reading the argument again could run
          // page code a second time.
          const kind = brand(ctxCanvas.h, ctx) || brand(ctxCanvas.o, ctx) ? '2d' : brand(gl1W, ctx) || brand(gl2W, ctx) ? 'webgl' : 'other';
          wmSet(kinds, canvas, { kind, ctx });
        }
        return ctx;
      });
    }

    // Is (x, y) a pixel the page put there itself, and still unchanged?
    // Regions are kept as a short linked list, newest first (no arrays: a page can put setters
    // on Array.prototype).
    const skipFor = (canvas, cw, ch) => {
      const head = wmGet(puts, canvas);
      if (head === undefined || head === null) return null;
      return (x, y, v) => {
        for (let p = head; p !== null; p = p.next) {
          if (p.cw === cw && p.ch === ch && x >= p.x && y >= p.y && x < p.x + p.w && y < p.y + p.h && p.px[(y - p.y) * p.w + (x - p.x)] === v) return true;
        }
        return false;
      };
    };

    for (const t of ['h', 'o']) {
      const proto = t === 'h' ? C2D : O2D;
      if (!proto || !getImage[t]) continue;
      patchMethod(proto, 'getImageData', (orig, ctx, args) => {
        const img = _apply(orig, ctx, args);
        try {
          const data = read(imgData, img);
          const canvas = read(ctxCanvas[t], ctx);
          if (isBytes(data) && canvas) {
            const size = sizeOf(canvas);
            const cw = size.w, ch = size.h;
            const r = rectOf(args);
            const tw = read(imgW, img), th = read(imgH, img);
            if (cw && ch && cw * ch <= MAX_PIXELS && tw === r.w && th === r.h) {
              const skip = skipFor(canvas, cw, ch);
              if (r.x === 0 && r.y === 0 && r.w === cw && r.h === ch) {
                // The whole canvas: neighbours are all here. Masked bits are never changed, so
                // noising in place reads the same neighbours as a copy would.
                noisePixels(new _Uint32Array(data.buffer, data.byteOffset, cw * ch), 0, 0, cw, data, 0, 0, cw, ch, cw, ch, skip, false);
              } else {
                const sx = _max(r.x - 1, 0), sy = _max(r.y - 1, 0);
                const sw = _min(r.x + r.w + 1, cw) - sx, sh = _min(r.y + r.h + 1, ch) - sy;
                if (sw > 0 && sh > 0) {
                  const around = read(imgData, args.length > 4 ? _apply(orig, ctx, [sx, sy, sw, sh, args[4]]) : _apply(orig, ctx, [sx, sy, sw, sh]));
                  noisePixels(new _Uint32Array(around.buffer, around.byteOffset, sw * sh), sx, sy, sw, data, r.x, r.y, r.w, r.h, cw, ch, skip, false);
                }
              }
            }
          }
        } catch (_) { /* ignore */ }
        return img;
      });

      // Remember what the page writes, so that it reads back exactly as written.
      patchMethod(proto, 'putImageData', (orig, ctx, args) => {
        const result = _apply(orig, ctx, args);
        try {
          const img = args[0];
          const canvas = read(ctxCanvas[t], ctx);
          const data = read(imgData, img);
          if (canvas && isBytes(data)) {
            const size = sizeOf(canvas);
            const iw = read(imgW, img), ih = read(imgH, img);
            const dx = args[1] | 0, dy = args[2] | 0;
            let rx = 0, ry = 0, rw = iw, rh = ih;
            if (args.length >= 7) {
              const d = rectOf([args[3], args[4], args[5], args[6]]);
              rx = _max(d.x, 0); ry = _max(d.y, 0);
              rw = _min(d.x + d.w, iw) - rx; rh = _min(d.y + d.h, ih) - ry;
            }
            // Clip to the canvas.
            const cx0 = _max(dx + rx, 0), cy0 = _max(dy + ry, 0);
            const cx1 = _min(dx + rx + rw, size.w), cy1 = _min(dy + ry + rh, size.h);
            const w = cx1 - cx0, h = cy1 - cy0;
            if (w > 0 && h > 0 && w * h <= 1 << 20) {
              const src = new _Uint32Array(data.buffer, data.byteOffset, iw * ih);
              const px = new _Uint32Array(w * h);
              for (let y = 0; y < h; y++) {
                const from = (cy0 - dy + y) * iw + (cx0 - dx);
                for (let x = 0; x < w; x++) px[y * w + x] = src[from + x];
              }
              const rec = { x: cx0, y: cy0, w, h, cw: size.w, ch: size.h, px, next: null };
              // Newest first; drop regions it covers entirely, and keep a handful.
              let tail = rec, kept = 1;
              for (let p = wmGet(puts, canvas) || null; p !== null && kept < 8; p = p.next) {
                if (!(p.x >= rec.x && p.y >= rec.y && p.x + p.w <= rec.x + rec.w && p.y + p.h <= rec.y + rec.h)) {
                  const copy = { x: p.x, y: p.y, w: p.w, h: p.h, cw: p.cw, ch: p.ch, px: p.px, next: null };
                  tail.next = copy;
                  tail = copy;
                  kept++;
                }
              }
              wmSet(puts, canvas, rec);
            }
          }
        } catch (_) { /* ignore */ }
        return result;
      });
    }

    // Briefly write the noise into a 2D canvas (only the changed opaque pixels), run `fn`, then
    // put those pixels back exactly. Nothing else in the canvas is touched.
    function withNoise2d(canvas, ctx, fn) {
      const size = sizeOf(canvas);
      const w = size.w, h = size.h;
      const get = getImage[size.t], put = putImage[size.t];
      if (!w || !h || w * h > MAX_PIXELS || !get || !put) return fn();
      let img;
      try { img = _apply(get, ctx, [0, 0, w, h]); } catch (_) { return fn(); }
      const data = read(imgData, img);
      if (!isBytes(data)) return fn();
      const before = new _Uint8ClampedArray(data);
      const b32 = new _Uint32Array(before.buffer, 0, w * h);
      if (!noisePixels(b32, 0, 0, w, data, 0, 0, w, h, w, h, skipFor(canvas, w, h), false)) return fn();
      const n32 = new _Uint32Array(data.buffer, data.byteOffset, w * h);
      const opts = _create(null);
      opts.colorSpace = read(imgSpace, img);
      const original = new _ImageData(before, w, h, opts);
      const changed = new _Uint32Array(w * h);
      let n = 0;
      for (let i = 0; i < w * h; i++) {
        if (n32[i] !== b32[i]) changed[n++] = i;
      }
      for (let k = 0; k < n; k++) _apply(put, ctx, [img, 0, 0, changed[k] % w, (changed[k] / w) | 0, 1, 1]);
      try {
        return fn();
      } finally {
        for (let k = n - 1; k >= 0; k--) _apply(put, ctx, [original, 0, 0, changed[k] % w, (changed[k] / w) | 0, 1, 1]);
      }
    }

    if (HCE) {
      const toDataURLOrig = HCE.toDataURL;
      const createElement = G.Document && G.Document.prototype.createElement;
      const drawImage = C2D && C2D.drawImage;
      const getContextOrig = HCE.getContext;
      for (const name of ['toDataURL', 'toBlob']) {
        patchMethod(HCE, name, (orig, canvas, args) => {
          const info = wmGet(kinds, canvas);
          if (info === undefined) return _apply(orig, canvas, args);
          if (info.kind === '2d') return withNoise2d(canvas, info.ctx, () => _apply(orig, canvas, args));
          if (info.kind === 'webgl' && cfg.webgl_noise && G.document && createElement && drawImage) {
            // WebGL canvases can't be written to: encode a 2D copy instead.
            const size = sizeOf(canvas);
            if (!size.w || !size.h || size.w * size.h > MAX_PIXELS) return _apply(orig, canvas, args);
            const tmp = _apply(createElement, G.document, ['canvas']);
            write(setCanvasW, tmp, size.w);
            write(setCanvasH, tmp, size.h);
            const tctx = _apply(getContextOrig, tmp, ['2d']);
            if (!tctx) return _apply(orig, canvas, args);
            _apply(drawImage, tctx, [canvas, 0, 0]);
            const target = name === 'toDataURL' ? toDataURLOrig : orig;
            return withNoise2d(tmp, tctx, () => _apply(target, tmp, args));
          }
          return _apply(orig, canvas, args);
        });
      }
    }

    if (OCP) {
      patchMethod(OCP, 'convertToBlob', (orig, canvas, args) => {
        const info = wmGet(kinds, canvas);
        if (info !== undefined && info.kind === '2d') return withNoise2d(canvas, info.ctx, () => _apply(orig, canvas, args));
        return _apply(orig, canvas, args);
      });
    }
  } catch (_) { /* ignore */ }
}

// ---------------------------------------------------------------------------------------------
// WebGL
// ---------------------------------------------------------------------------------------------

try {
  for (const Ctx of [G.WebGLRenderingContext, G.WebGL2RenderingContext]) {
    if (!Ctx) continue;
    const proto = Ctx.prototype;
    const getParameter = proto.getParameter;
    if (cfg.webgl) {
      const vendor = cfg.webgl[0], renderer = cfg.webgl[1];
      patchMethod(proto, 'getParameter', (orig, gl, args) => {
        const real = _apply(orig, gl, args);
        if (typeof real === 'string') {
          if (args[0] === 0x9245) return vendor;
          if (args[0] === 0x9246) return renderer;
        }
        return real;
      });
    }
    if (cfg.webgl_noise) {
      const bufW = getterOf(proto, 'drawingBufferWidth');
      const bufH = getterOf(proto, 'drawingBufferHeight');
      const isGl2 = Ctx === G.WebGL2RenderingContext;
      const taProto = _getPrototypeOf(_Uint8Array.prototype);
      const taBuffer = getterOf(taProto, 'buffer');
      const taOffset = getterOf(taProto, 'byteOffset');
      const taBytes = getterOf(taProto, 'byteLength');
      patchMethod(proto, 'readPixels', (orig, gl, args) => {
        const result = _apply(orig, gl, args);
        try {
          const dst = args[6];
          // RGBA bytes into an array (not into a pixel buffer), with the default row layout.
          if (args[4] === 0x1908 && args[5] === 0x1401 && args[2] > 0 && args[3] > 0 && dst && _isView(dst) &&
              !(isGl2 && (_apply(getParameter, gl, [0x0d02]) || _apply(getParameter, gl, [0x0d03]) || _apply(getParameter, gl, [0x0d04])))) {
            const cw = read(bufW, gl) | 0, ch = read(bufH, gl) | 0;
            const r = rectOf(args);
            if (cw && ch && cw * ch <= MAX_PIXELS && r.w > 0 && r.h > 0) {
              const offset = args.length > 7 ? (args[7] | 0) : 0;
              const bytes = read(taBytes, dst) - offset;
              if (bytes >= r.w * r.h * 4) {
                const view = new _Uint8Array(read(taBuffer, dst), read(taOffset, dst) + offset, r.w * r.h * 4);
                const sx = _max(r.x - 1, 0), sy = _max(r.y - 1, 0);
                const sw = _min(r.x + r.w + 1, cw) - sx, sh = _min(r.y + r.h + 1, ch) - sy;
                if (sw > 0 && sh > 0) {
                  const around = new _Uint8Array(sw * sh * 4);
                  _apply(orig, gl, [sx, sy, sw, sh, 0x1908, 0x1401, around]);
                  noisePixels(new _Uint32Array(around.buffer), sx, sy, sw, view, r.x, r.y, r.w, r.h, cw, ch, null, true);
                }
              }
            }
          }
        } catch (_) { /* ignore */ }
        return result;
      });
    }
  }
} catch (_) { /* ignore */ }

// ---------------------------------------------------------------------------------------------
// Audio: changes of about two units in the last place of a float sample, on one sample in 89, in
// audio the browser rendered (OfflineAudioContext). Inaudible (below -130 dB) but enough to change
// any audio fingerprint. Buffers a page fills itself read back exactly as written.
// ---------------------------------------------------------------------------------------------

if (cfg.audio && G.AudioBuffer) {
  try {
    const AB = G.AudioBuffer.prototype;
    const abLength = getterOf(AB, 'length');
    const abRate = getterOf(AB, 'sampleRate');
    const rendered = new _WeakSet(); // buffers produced by rendering
    const done = new _WeakMap(); // buffer -> bitmask of channels already noised, or written by the page
    const STEP = 89;
    const perturb = (arr, channel, length, rate, start) => {
      const key = (rate | 0) ^ _imul(channel + 1, 0x27d4eb2d) ^ length;
      const first = h32(key, 0) % STEP;
      // First index at or after `start` that falls on this channel's grid.
      const n = lengthOf(arr);
      for (let i = start + ((first - (start % STEP) + STEP) % STEP); i < start + n; i += STEP) {
        const j = i - start;
        const v = arr[j];
        if (v === 0) continue;
        const r = h32(key, i);
        const mag = 2.2e-7 + 3.8e-7 * ((r >>> 8) / 16777216);
        arr[j] = v + v * ((r & 1) ? mag : -mag);
      }
    };
    const OAC = G.OfflineAudioContext && G.OfflineAudioContext.prototype;
    if (OAC) {
      const mark = (buf) => {
        try { if (buf) _apply(_wsAdd, rendered, [buf]); } catch (_) { /* ignore */ }
        return buf;
      };
      patchMethod(OAC, 'startRendering', (orig, ctx, args) => {
        const p = _apply(orig, ctx, args);
        // Runs before the page's own handlers and before the "complete" event.
        return _apply(_then, p, [mark]);
      });
    }
    const isRendered = (buf) => _apply(_wsHas, rendered, [buf]);
    patchMethod(AB, 'getChannelData', (orig, buf, args) => {
      const arr = _apply(orig, buf, args);
      try {
        const ch = args[0] | 0;
        const mask = wmGet(done, buf) | 0;
        if (isRendered(buf) && !(mask & (1 << ch))) {
          wmSet(done, buf, mask | (1 << ch));
          perturb(arr, ch, read(abLength, buf), read(abRate, buf), 0);
        }
      } catch (_) { /* ignore */ }
      return arr;
    });
    patchMethod(AB, 'copyFromChannel', (orig, buf, args) => {
      const r = _apply(orig, buf, args);
      try {
        const ch = args[1] | 0;
        if (isRendered(buf) && !((wmGet(done, buf) | 0) & (1 << ch))) perturb(args[0], ch, read(abLength, buf), read(abRate, buf), args[2] | 0);
      } catch (_) { /* ignore */ }
      return r;
    });
    patchMethod(AB, 'copyToChannel', (orig, buf, args) => {
      const r = _apply(orig, buf, args);
      try {
        const ch = args[1] | 0;
        wmSet(done, buf, (wmGet(done, buf) | 0) | (1 << ch));
      } catch (_) { /* ignore */ }
      return r;
    });
    const AN = G.AnalyserNode && G.AnalyserNode.prototype;
    if (AN) {
      for (const name of ['getFloatFrequencyData', 'getFloatTimeDomainData']) {
        const freq = name === 'getFloatFrequencyData';
        const salt = name.length;
        patchMethod(AN, name, (orig, node, args) => {
          const r = _apply(orig, node, args);
          try {
            const a = args[0];
            const len = lengthOf(a);
            for (let i = 0; i < len; i++) {
              const v = a[i];
              if (v === 0 || !_isFinite(v)) continue;
              const n = h32(i, salt);
              a[i] = freq ? v + ((n >>> 8) / 16777216 - 0.5) * 1e-4 : v + v * ((n & 1) ? 3e-7 : -3e-7);
            }
          } catch (_) { /* ignore */ }
          return r;
        });
      }
    }
  } catch (_) { /* ignore */ }
}

// ---------------------------------------------------------------------------------------------
// Measurement noise (off by default): sub-pixel changes to element, range and text measurements.
// The change is a function of the measured value, so equal values stay equal and layouts are
// unaffected. Sites that compare measurement methods can notice it.
// ---------------------------------------------------------------------------------------------

if (cfg.rects) {
  try {
    const nudge = (v, salt) => {
      if (!v || !_isFinite(v)) return v;
      const r = h32(_round(v * 4096) | 0, salt);
      return v + ((r >>> 8) / 16777216 - 0.5) * 2e-4;
    };
    const DR = G.DOMRect && G.DOMRect.prototype;
    const rx = getterOf(DR, 'x'), ry = getterOf(DR, 'y'), rw = getterOf(DR, 'width'), rh = getterOf(DR, 'height');
    const sx = setterOf(DR, 'x'), sy = setterOf(DR, 'y'), sw = setterOf(DR, 'width'), sh = setterOf(DR, 'height');
    const listLength = getterOf(G.DOMRectList && G.DOMRectList.prototype, 'length');
    const fixRect = (rect) => {
      if (!brand(rx, rect)) return rect;
      const x = read(rx, rect), y = read(ry, rect), w = read(rw, rect), h = read(rh, rect);
      write(sx, rect, nudge(x, 11)); write(sy, rect, nudge(y, 13)); write(sw, rect, nudge(w, 17)); write(sh, rect, nudge(h, 19));
      return rect;
    };
    if (isWindow) {
      for (const proto of [G.Element && G.Element.prototype, G.Range && G.Range.prototype]) {
        if (!proto) continue;
        patchMethod(proto, 'getBoundingClientRect', (orig, el, args) => fixRect(_apply(orig, el, args)));
        patchMethod(proto, 'getClientRects', (orig, el, args) => {
          const list = _apply(orig, el, args);
          try { const n = read(listLength, list) | 0; for (let i = 0; i < n; i++) fixRect(list[i]); } catch (_) { /* ignore */ }
          return list;
        });
      }
    }
    const TM = G.TextMetrics && G.TextMetrics.prototype;
    if (TM) {
      const props = ['width', 'actualBoundingBoxLeft', 'actualBoundingBoxRight', 'actualBoundingBoxAscent', 'actualBoundingBoxDescent', 'fontBoundingBoxAscent', 'fontBoundingBoxDescent'];
      for (let i = 0; i < props.length; i++) patchGetter(TM, props[i], (v) => nudge(v, 31 + i));
    }
  } catch (_) { /* ignore */ }
}
