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
const _ceil = Math.ceil;
const _min = Math.min;
const _max = Math.max;
const _isFinite = Number.isFinite;
const _indexOf = String.prototype.indexOf;
const _split = String.prototype.split;
const _WeakMap = WeakMap;
const _wmGet = WeakMap.prototype.get;
const _wmHas = WeakMap.prototype.has;
const _wmSet = WeakMap.prototype.set;
const _wmDelete = WeakMap.prototype.delete;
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
const _construct = Reflect.construct;
const ELEMENT_SIZE = _create(null);
ELEMENT_SIZE.Int8Array = 1; ELEMENT_SIZE.Uint8Array = 1; ELEMENT_SIZE.Uint8ClampedArray = 1;
ELEMENT_SIZE.Int16Array = 2; ELEMENT_SIZE.Uint16Array = 2; ELEMENT_SIZE.Float16Array = 2;
ELEMENT_SIZE.Int32Array = 4; ELEMENT_SIZE.Uint32Array = 4; ELEMENT_SIZE.Float32Array = 4;
ELEMENT_SIZE.Float64Array = 8; ELEMENT_SIZE.BigInt64Array = 8; ELEMENT_SIZE.BigUint64Array = 8;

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
    // The size is also set natively, so CSS media queries agree. Frames from other sites (which the
    // browser doesn't let it reach) and pages that load before it applies get it from here too.
    patchGetter(sp, 'width', () => S.w);
    patchGetter(sp, 'height', () => S.h);
    patchGetter(sp, 'availWidth', () => S.aw);
    patchGetter(sp, 'availHeight', () => S.ah);
    patchGetter(sp, 'availLeft', () => 0);
    patchGetter(sp, 'availTop', () => top);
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
      const a = v >>> 24;
      const m = v & MASK;
      let l, r, u, d;
      if (a === 255) {
        l = x > 0 ? nm(src[i - 1]) : m;
        r = x + 1 < cw ? nm(src[i + 1]) : m;
        u = y > 0 ? nm(src[i - sw]) : m;
        d = y + 1 < ch ? nm(src[i + sw]) : m;
      } else if (flip && a !== 0) {
        // A WebGL read gives the drawing's own values, translucent ones included (no encoding
        // shifts them): those pixels get the noise as well, compared with their whole neighbours.
        l = x > 0 ? src[i - 1] & MASK : m;
        r = x + 1 < cw ? src[i + 1] & MASK : m;
        u = y > 0 ? src[i - sw] & MASK : m;
        d = y + 1 < ch ? src[i + sw] & MASK : m;
      } else {
        continue;
      }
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
            // Any canvas size: only the requested area (and its border) is looked at.
            if (cw && ch && tw * th <= MAX_PIXELS && tw === r.w && th === r.h) {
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
      // The browser's first read-back of a canvas moves it off the GPU, and an image encoded
      // before that move rounds translucent pixels differently from one encoded after it. Make
      // that move first, so the first encode equals every later one.
      try { _apply(get, ctx, [0, 0, 1, 1]); } catch (_) { /* ignore */ }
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
          if ((info.kind !== 'webgl' || cfg.webgl_noise) && G.document && createElement && drawImage) {
            // WebGL, WebGPU and bitmap canvases can't be written to: encode a 2D copy instead.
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
      const offGetContext2 = OCP.getContext;
      const drawOff = O2D && O2D.drawImage;
      patchMethod(OCP, 'convertToBlob', (orig, canvas, args) => {
        const info = wmGet(kinds, canvas);
        if (info === undefined) return _apply(orig, canvas, args);
        if (info.kind === '2d') return withNoise2d(canvas, info.ctx, () => _apply(orig, canvas, args));
        if ((info.kind !== 'webgl' || cfg.webgl_noise) && G.OffscreenCanvas && drawOff) {
          const size = sizeOf(canvas);
          if (!size.w || !size.h || size.w * size.h > MAX_PIXELS) return _apply(orig, canvas, args);
          const tmp = new G.OffscreenCanvas(size.w, size.h);
          const tctx = _apply(offGetContext2, tmp, ['2d']);
          if (!tctx) return _apply(orig, canvas, args);
          _apply(drawOff, tctx, [canvas, 0, 0]);
          return withNoise2d(tmp, tctx, () => _apply(orig, tmp, args));
        }
        return _apply(orig, canvas, args);
      });
    }

    // A VideoFrame made from a canvas or a bitmap is made from a noised copy, so its pixels are
    // the same as reading the canvas.
    const VF = G.VideoFrame;
    const _Offscreen = G.OffscreenCanvas;
    if (typeof VF === 'function' && typeof _Offscreen === 'function' && O2D) {
      const IBP = G.ImageBitmap && G.ImageBitmap.prototype;
      const bitmapW = getterOf(IBP, 'width'), bitmapH = getterOf(IBP, 'height');
      const offGetContext = OCP.getContext;
      const drawO = O2D.drawImage;
      const noisedCopy = (src) => {
        let w = 0, h = 0, skip = null;
        if (brand(canvasW.h, src)) { w = read(canvasW.h, src) | 0; h = read(canvasH.h, src) | 0; skip = skipFor(src, w, h); }
        else if (brand(canvasW.o, src)) { w = read(canvasW.o, src) | 0; h = read(canvasH.o, src) | 0; skip = skipFor(src, w, h); }
        else if (brand(bitmapW, src)) { w = read(bitmapW, src) | 0; h = read(bitmapH, src) | 0; }
        else return null;
        if (!w || !h || w * h > MAX_PIXELS || !getImage.o || !putImage.o) return null;
        const tmp = new _Offscreen(w, h);
        const tctx = _apply(offGetContext, tmp, ['2d']);
        if (!tctx) return null;
        _apply(drawO, tctx, [src, 0, 0]);
        const img = _apply(getImage.o, tctx, [0, 0, w, h]);
        const data = read(imgData, img);
        if (!isBytes(data)) return null;
        if (noisePixels(new _Uint32Array(data.buffer, data.byteOffset, w * h), 0, 0, w, data, 0, 0, w, h, w, h, skip, false)) {
          _apply(putImage.o, tctx, [img, 0, 0]);
        }
        return tmp;
      };
      const Wrapped = function VideoFrame(...args) {
        if (new.target === undefined) {
          try { return _apply(VF, this, args); } catch (e) { throw cleanStack(e); }
        }
        try {
          if (args.length > 0) {
            const copy = noisedCopy(args[0]);
            if (copy !== null) args[0] = copy;
          }
        } catch (_) { /* ignore */ }
        try { return _construct(VF, args, new.target); } catch (e) { throw cleanStack(e); }
      };
      const own = _getOwnPropertyDescriptor(G, 'VideoFrame');
      const ctor = _getOwnPropertyDescriptor(VF.prototype, 'constructor');
      if (own && ctor) {
        _defineProperty(Wrapped, 'length', { value: VF.length });
        _defineProperty(Wrapped, 'prototype', { value: VF.prototype, writable: false, enumerable: false, configurable: false });
        _defineProperty(VF.prototype, 'constructor', { value: Wrapped, writable: ctor.writable, enumerable: ctor.enumerable, configurable: ctor.configurable });
        remember(Wrapped, 'function VideoFrame() { [native code] }');
        _defineProperty(G, 'VideoFrame', { value: Wrapped, writable: own.writable, enumerable: own.enumerable, configurable: own.configurable });
      }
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
      const bindBuffer = proto.bindBuffer;
      const pixelStorei = proto.pixelStorei;
      const packed = new _WeakMap(); // pixel buffer -> newest read into it (a short linked list)
      const BINDINGS = _create(null); // buffer target -> its binding query
      BINDINGS[0x88eb] = 0x88ed; BINDINGS[0x88ec] = 0x88ef; BINDINGS[0x8f36] = 0x8f36; BINDINGS[0x8f37] = 0x8f37;
      BINDINGS[0x8892] = 0x8894; BINDINGS[0x8893] = 0x8895; BINDINGS[0x8a11] = 0x8a28; BINDINGS[0x8c8e] = 0x8c8f;
      patchMethod(proto, 'readPixels', (orig, gl, args) => {
        const result = _apply(orig, gl, args);
        try {
          const dst = args[6];
          // Into a pixel buffer (WebGL 2): remember what the read put there, and its noised form,
          // for when the page reads the buffer back.
          if (isGl2 && typeof dst === 'number' && args[4] === 0x1908 && args[5] === 0x1401 && args[2] > 0 && args[3] > 0 &&
              !(_apply(getParameter, gl, [0x0d02]) || _apply(getParameter, gl, [0x0d03]) || _apply(getParameter, gl, [0x0d04]))) {
            const buf = _apply(getParameter, gl, [0x88ed]);
            const cw = read(bufW, gl) | 0, ch = read(bufH, gl) | 0;
            const r = rectOf(args);
            if (buf && cw && ch && r.w * r.h <= MAX_PIXELS) {
              const sx = _max(r.x - 1, 0), sy = _max(r.y - 1, 0);
              const sw = _min(r.x + r.w + 1, cw) - sx, sh = _min(r.y + r.h + 1, ch) - sy;
              if (sw > 0 && sh > 0) {
                const around = new _Uint8Array(sw * sh * 4);
                const real = new _Uint8Array(r.w * r.h * 4);
                _apply(bindBuffer, gl, [0x88eb, null]);
                _apply(orig, gl, [sx, sy, sw, sh, 0x1908, 0x1401, around]);
                _apply(orig, gl, [r.x, r.y, r.w, r.h, 0x1908, 0x1401, real]);
                _apply(bindBuffer, gl, [0x88eb, buf]);
                const noised = new _Uint8Array(real);
                noisePixels(new _Uint32Array(around.buffer), sx, sy, sw, noised, r.x, r.y, r.w, r.h, cw, ch, null, true);
                const rec = { offset: dst, real, noised, next: null };
                let tail = rec, kept = 1;
                for (let q = wmGet(packed, buf) || null; q !== null && kept < 4; q = q.next) {
                  const copy = { offset: q.offset, real: q.real, noised: q.noised, next: null };
                  tail.next = copy;
                  tail = copy;
                  kept++;
                }
                wmSet(packed, buf, rec);
              }
            }
          }
          // RGBA bytes into an array (not into a pixel buffer), in whatever row layout is set.
          if (args[4] === 0x1908 && args[5] === 0x1401 && args[2] > 0 && args[3] > 0 && dst && _isView(dst)) {
            const cw = read(bufW, gl) | 0, ch = read(bufH, gl) | 0;
            const r = rectOf(args);
            const rowLength = isGl2 ? _apply(getParameter, gl, [0x0d02]) | 0 : 0;
            const skipRows = isGl2 ? _apply(getParameter, gl, [0x0d03]) | 0 : 0;
            const skipPixels = isGl2 ? _apply(getParameter, gl, [0x0d04]) | 0 : 0;
            const align = _apply(getParameter, gl, [0x0d05]) | 0 || 4;
            const rowPixels = rowLength > 0 ? rowLength : r.w;
            const stride = _ceil(rowPixels * 4 / align) * align;
            const first = skipRows * stride + skipPixels * 4;
            const span = first + (r.h - 1) * stride + r.w * 4;
            const offset = args.length > 7 ? (args[7] | 0) : 0;
            if (cw && ch && r.w * r.h <= MAX_PIXELS && r.w > 0 && r.h > 0 && rowPixels >= r.w && read(taBytes, dst) - offset >= span) {
              const out = new _Uint8Array(read(taBuffer, dst), read(taOffset, dst) + offset, span);
              const sx = _max(r.x - 1, 0), sy = _max(r.y - 1, 0);
              const sw = _min(r.x + r.w + 1, cw) - sx, sh = _min(r.y + r.h + 1, ch) - sy;
              if (sw > 0 && sh > 0) {
                const custom = rowLength || skipRows || skipPixels || align > 4;
                // Read the surroundings in the plain layout.
                if (custom) { _apply(pixelStorei, gl, [0x0d02, 0]); _apply(pixelStorei, gl, [0x0d03, 0]); _apply(pixelStorei, gl, [0x0d04, 0]); _apply(pixelStorei, gl, [0x0d05, 4]); }
                const around = new _Uint8Array(sw * sh * 4);
                try {
                  _apply(orig, gl, [sx, sy, sw, sh, 0x1908, 0x1401, around]);
                } finally {
                  if (custom) { if (isGl2) { _apply(pixelStorei, gl, [0x0d02, rowLength]); _apply(pixelStorei, gl, [0x0d03, skipRows]); _apply(pixelStorei, gl, [0x0d04, skipPixels]); } _apply(pixelStorei, gl, [0x0d05, align]); }
                }
                if (first === 0 && stride === r.w * 4) {
                  noisePixels(new _Uint32Array(around.buffer), sx, sy, sw, out, r.x, r.y, r.w, r.h, cw, ch, null, true);
                } else {
                  const rows = new _Uint8Array(r.w * r.h * 4);
                  for (let y = 0; y < r.h; y++) for (let k = 0; k < r.w * 4; k++) rows[y * r.w * 4 + k] = out[first + y * stride + k];
                  if (noisePixels(new _Uint32Array(around.buffer), sx, sy, sw, rows, r.x, r.y, r.w, r.h, cw, ch, null, true)) {
                    for (let y = 0; y < r.h; y++) for (let k = 0; k < r.w * 4; k++) out[first + y * stride + k] = rows[y * r.w * 4 + k];
                  }
                }
              }
            }
          }
        } catch (_) { /* ignore */ }
        return result;
      });
      if (isGl2) {
        // A copy of a read's buffer into another buffer carries the read along.
        patchMethod(proto, 'copyBufferSubData', (orig, gl, args) => {
          const result = _apply(orig, gl, args);
          try {
            const from = _apply(getParameter, gl, [BINDINGS[args[0]] | 0]);
            const to = _apply(getParameter, gl, [BINDINGS[args[1]] | 0]);
            const head = from ? wmGet(packed, from) : undefined;
            if (head !== undefined && head !== null && to && to !== from) {
              const ro = args[2] | 0, wo = args[3] | 0, size = args[4] | 0;
              let first = null, tail = null;
              for (let q = head; q !== null; q = q.next) {
                const a = _max(ro, q.offset), b = _min(ro + size, q.offset + lengthOf(q.real));
                if (a >= b) continue;
                const at = a - q.offset;
                const rec = {
                  offset: wo + (a - ro),
                  real: new _Uint8Array(read(taBuffer, q.real), read(taOffset, q.real) + at, b - a),
                  noised: new _Uint8Array(read(taBuffer, q.noised), read(taOffset, q.noised) + at, b - a),
                  next: null,
                };
                if (first === null) first = rec; else tail.next = rec;
                tail = rec;
              }
              if (first !== null) wmSet(packed, to, first);
            }
          } catch (_) { /* ignore */ }
          return result;
        });
        patchMethod(proto, 'getBufferSubData', (orig, gl, args) => {
          const result = _apply(orig, gl, args);
          try {
            // Whichever binding point the page reads the buffer through.
            const binding = BINDINGS[args[0]] | 0;
            const buf = binding ? _apply(getParameter, gl, [binding]) : null;
            const head = buf ? wmGet(packed, buf) : undefined;
            const dst = args[2];
            const size = dst ? ELEMENT_SIZE[read(taTag, dst)] : undefined;
            if (head !== undefined && head !== null && size !== undefined) {
              const start = (args.length > 3 ? args[3] | 0 : 0) * size;
              const room = read(taBytes, dst) - start;
              const length = _min(args.length > 4 && args[4] ? (args[4] | 0) * size : room, room);
              const bytes = new _Uint8Array(read(taBuffer, dst), read(taOffset, dst) + start, length);
              const from0 = args[1] | 0;
              for (let q = head; q !== null; q = q.next) {
                const from = _max(from0, q.offset), to = _min(from0 + length, q.offset + lengthOf(q.real));
                // Only where the buffer still holds what the read put there.
                for (let i = from; i < to; i++) {
                  if (bytes[i - from0] === q.real[i - q.offset]) bytes[i - from0] = q.noised[i - q.offset];
                }
              }
            }
          } catch (_) { /* ignore */ }
          return result;
        });
      }
    }
  }
} catch (_) { /* ignore */ }

// ---------------------------------------------------------------------------------------------
// WebGPU: a texture copied into a buffer and read back (including a canvas copied into a
// texture) gets the same noise, in texture coordinates and the canvas's channel order, so it agrees
// with reading the same picture from a canvas.
// ---------------------------------------------------------------------------------------------

if (cfg.webgl_noise && G.GPUCommandEncoder && G.GPUBuffer && G.GPUTexture) {
  try {
    const CE = G.GPUCommandEncoder.prototype;
    const BP = G.GPUBuffer.prototype;
    const TP = G.GPUTexture.prototype;
    const texFormat = getterOf(TP, 'format');
    const _isArray = Array.isArray;
    const copies = new _WeakMap(); // buffer -> the last texture copy into it
    const FORMATS = _create(null);
    FORMATS['rgba8unorm'] = false; FORMATS['rgba8unorm-srgb'] = false;
    FORMATS['bgra8unorm'] = true; FORMATS['bgra8unorm-srgb'] = true;
    patchMethod(CE, 'copyTextureToBuffer', (orig, enc, args) => {
      const result = _apply(orig, enc, args);
      try {
        const src = args[0], dst = args[1], size = args[2];
        const bgra = FORMATS[read(texFormat, src.texture)];
        if (bgra !== undefined && dst && dst.buffer) {
          let w, h;
          if (_isArray(size)) { w = size[0] | 0; h = size.length > 1 ? size[1] | 0 : 1; } else { w = size.width | 0; h = size.height === undefined ? 1 : size.height | 0; }
          const stride = dst.bytesPerRow | 0;
          if (w > 0 && h > 0 && w * h <= MAX_PIXELS && stride >= w * 4) wmSet(copies, dst.buffer, { offset: dst.offset | 0, stride, w, h, bgra });
        }
      } catch (_) { /* ignore */ }
      return result;
    });
    // A copy of such a buffer into another one carries the copy along.
    patchMethod(CE, 'copyBufferToBuffer', (orig, enc, args) => {
      const result = _apply(orig, enc, args);
      try {
        const short = typeof args[1] !== 'number';
        const src = args[0], dst = short ? args[1] : args[2];
        const so = short ? 0 : args[1] | 0, dOff = short ? 0 : args[3] | 0;
        const c = wmGet(copies, src);
        if (c !== undefined && dst) wmSet(copies, dst, { offset: c.offset - so + dOff, stride: c.stride, w: c.w, h: c.h, bgra: c.bgra });
      } catch (_) { /* ignore */ }
      return result;
    });
    patchMethod(BP, 'getMappedRange', (orig, buf, args) => {
      const range = _apply(orig, buf, args);
      try {
        const c = wmGet(copies, buf);
        if (c !== undefined) {
          const start = args.length > 0 ? args[0] | 0 : 0;
          const bytes = new _Uint8Array(range);
          const n = lengthOf(bytes);
          // Gather the copied rows that lie in this range into RGBA, add the noise, put them back.
          const rgba = new _Uint8Array(c.w * c.h * 4);
          const r0 = c.bgra ? 2 : 0, b0 = c.bgra ? 0 : 2;
          for (let y = 0; y < c.h; y++) {
            const row = c.offset + y * c.stride - start;
            if (row < 0 || row + c.w * 4 > n) return range;
            for (let x = 0; x < c.w; x++) {
              const i = row + x * 4, k = (y * c.w + x) * 4;
              rgba[k] = bytes[i + r0]; rgba[k + 1] = bytes[i + 1]; rgba[k + 2] = bytes[i + b0]; rgba[k + 3] = bytes[i + 3];
            }
          }
          if (noisePixels(new _Uint32Array(rgba.buffer), 0, 0, c.w, rgba, 0, 0, c.w, c.h, c.w, c.h, null, false)) {
            for (let y = 0; y < c.h; y++) {
              const row = c.offset + y * c.stride - start;
              for (let x = 0; x < c.w; x++) {
                const i = row + x * 4, k = (y * c.w + x) * 4;
                bytes[i + r0] = rgba[k]; bytes[i + 1] = rgba[k + 1]; bytes[i + b0] = rgba[k + 2];
              }
            }
          }
        }
      } catch (_) { /* ignore */ }
      return range;
    });
  } catch (_) { /* ignore */ }
}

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
        // Runs before the page's own promise handlers.
        return _apply(_then, p, [mark]);
      });
      // The "complete" event fires before the promise settles: its buffer is marked when read.
      const OACE = G.OfflineAudioCompletionEvent && G.OfflineAudioCompletionEvent.prototype;
      if (OACE) patchGetter(OACE, 'renderedBuffer', (buf) => mark(buf));
    }
    // A ScriptProcessorNode hands each callback rendered audio in a buffer it reuses: every new
    // event's buffer gets the noise afresh (once per event, however often the page reads it).
    const APE = G.AudioProcessingEvent && G.AudioProcessingEvent.prototype;
    if (APE) {
      const seen = new _WeakSet();
      patchGetter(APE, 'inputBuffer', (buf, ev) => {
        try {
          if (buf && !_apply(_wsHas, seen, [ev])) {
            _apply(_wsAdd, seen, [ev]);
            _apply(_wsAdd, rendered, [buf]);
            _apply(_wmDelete, done, [buf]);
          }
        } catch (_) { /* ignore */ }
        return buf;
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
    // Audio tapped inside an AudioWorklet gets the same kind of noise: the module above is loaded
    // into the worklet first. The blob is made now, before any site script can touch built-ins.
    const AWP = G.AudioWorklet && G.AudioWorklet.prototype;
    const WP = G.Worklet && G.Worklet.prototype;
    if (AWP && WP && G.Blob && G.URL && typeof G.URL.createObjectURL === 'function') {
      const opts = _create(null);
      opts.type = 'text/javascript';
      const shimUrl = G.URL.createObjectURL(new G.Blob(['(' + _apply(_fnToString, workletShim, []) + ')(' + SEED + ');'], opts));
      const shimmed = new _WeakSet();
      patchMethod(WP, 'addModule', (orig, worklet, args) => {
        if (_getPrototypeOf(worklet) !== AWP || _apply(_wsHas, shimmed, [worklet])) return _apply(orig, worklet, args);
        _apply(_wsAdd, shimmed, [worklet]);
        // The page's module loads either way, even if a site's policy refuses the noise module.
        const load = () => _apply(orig, worklet, args);
        return _apply(_then, _apply(orig, worklet, [shimUrl]), [load, load]);
      });
    }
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

// The module loaded into an AudioWorklet's scope ahead of the page's own. It gives what each
// processor receives the profile's audio noise (by absolute frame), and keeps the functions it
// replaces looking native there too. It runs in a scope of its own: nothing outside it is used.
function workletShim(SEED) {
  'use strict';
  const G = globalThis;
  const _apply = Reflect.apply;
  const _defineProperty = Object.defineProperty;
  const _getOwnPropertyDescriptor = Object.getOwnPropertyDescriptor;
  const _fnToString = Function.prototype.toString;
  const _imul = Math.imul;
  const _wmGet = WeakMap.prototype.get, _wmHas = WeakMap.prototype.has, _wmSet = WeakMap.prototype.set;
  const shown = new WeakMap(); // replacement -> name (native) or the function it stands for
  const taLength = _getOwnPropertyDescriptor(Object.getPrototypeOf(Float32Array.prototype), 'length').get;
  const frameGetter = (_getOwnPropertyDescriptor(G, 'currentFrame') || {}).get;
  const rateGetter = (_getOwnPropertyDescriptor(G, 'sampleRate') || {}).get;
  const h32 = (a, b) => {
    let x = (SEED ^ _imul(a | 0, 0x9e3779b1) ^ _imul(b | 0, 0x85ebca77)) >>> 0;
    x ^= x >>> 16; x = _imul(x, 0x7feb352d);
    x ^= x >>> 15; x = _imul(x, 0x846ca68b);
    x ^= x >>> 16;
    return x >>> 0;
  };
  const STEP = 89;
  const perturb = (arr, channel, rate, start) => {
    const n = _apply(taLength, arr, []);
    const key = (rate | 0) ^ _imul(channel + 1, 0x27d4eb2d) ^ 0x5aa5;
    const first = h32(key, 0) % STEP;
    for (let i = start + ((first - (start % STEP) + STEP) % STEP); i < start + n; i += STEP) {
      const j = i - start;
      const v = arr[j];
      if (v === 0) continue;
      const r = h32(key, i);
      const mag = 2.2e-7 + 3.8e-7 * ((r >>> 8) / 16777216);
      arr[j] = v + v * ((r & 1) ? mag : -mag);
    }
  };
  try {
    const ts = _getOwnPropertyDescriptor(Function.prototype, 'toString');
    const toString = {
      toString() {
        if (_apply(_wmHas, shown, [this])) {
          const v = _apply(_wmGet, shown, [this]);
          return typeof v === 'string' ? 'function ' + v + '() { [native code] }' : _apply(_fnToString, v, []);
        }
        return _apply(_fnToString, this, []);
      },
    }.toString;
    _apply(_wmSet, shown, [toString, 'toString']);
    _defineProperty(Function.prototype, 'toString', { value: toString, writable: ts.writable, enumerable: ts.enumerable, configurable: ts.configurable });
    const reg = _getOwnPropertyDescriptor(G, 'registerProcessor');
    if (!reg || typeof reg.value !== 'function') return;
    const register = reg.value;
    const registerProcessor = {
      registerProcessor(name, ctor) {
        try {
          const proto = ctor && ctor.prototype;
          const d = proto && _getOwnPropertyDescriptor(proto, 'process');
          if (d && typeof d.value === 'function' && !_apply(_wmHas, shown, [d.value])) {
            const process = d.value;
            const replacement = {
              process(inputs, outputs, parameters) {
                try {
                  const frame = frameGetter ? _apply(frameGetter, G, []) : 0;
                  const rate = rateGetter ? _apply(rateGetter, G, []) : 0;
                  for (let i = 0; i < inputs.length; i++) {
                    const input = inputs[i];
                    for (let c = 0; c < input.length; c++) perturb(input[c], c, rate, frame);
                  }
                } catch (_) { /* ignore */ }
                return _apply(process, this, [inputs, outputs, parameters]);
              },
            }.process;
            _defineProperty(replacement, 'length', { value: process.length });
            _defineProperty(replacement, 'name', { value: process.name });
            _apply(_wmSet, shown, [replacement, process]);
            _defineProperty(proto, 'process', { value: replacement, writable: d.writable, enumerable: d.enumerable, configurable: d.configurable });
          }
        } catch (_) { /* ignore */ }
        return _apply(register, G, [name, ctor]);
      },
    }.registerProcessor;
    _defineProperty(registerProcessor, 'length', { value: register.length });
    _apply(_wmSet, shown, [registerProcessor, 'registerProcessor']);
    _defineProperty(G, 'registerProcessor', { value: registerProcessor, writable: reg.writable, enumerable: reg.enumerable, configurable: reg.configurable });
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
