'use strict';
// Guise identity script. Runs before any site script in every document and worker of a profile.
// `cfg` is supplied by the wrapper (see fingerprint.rs). Every change is deterministic for the
// profile's seed, so the same profile always measures the same, and every profile differs.
// Nothing here creates globals, logs, or touches the DOM.
const G = globalThis;
const MARK = 'chrome-native-bindings';
const isWindow = typeof Window === 'function' && G instanceof Window;
const _apply = Reflect.apply;
const _defineProperty = Object.defineProperty;
const _getOwnPropertyDescriptor = Object.getOwnPropertyDescriptor;
const _fnToString = Function.prototype.toString;
const _imul = Math.imul;
const _WeakMap = WeakMap;
const masked = new _WeakMap();
const SEED = cfg.seed >>> 0;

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

function cleanStack(err) {
  try {
    if (err && typeof err.stack === 'string' && err.stack.indexOf(MARK) !== -1) {
      err.stack = err.stack.split('\n').filter((l) => l.indexOf(MARK) === -1).join('\n');
    }
  } catch (_) { /* ignore */ }
  return err;
}

// Function.prototype.toString reports our replacements as native code.
try {
  const desc = _getOwnPropertyDescriptor(Function.prototype, 'toString');
  const replacement = {
    toString() {
      if (masked.has(this)) return 'function ' + masked.get(this) + '() { [native code] }';
      try { return _apply(_fnToString, this, []); } catch (e) { throw cleanStack(e); }
    },
  }.toString;
  masked.set(replacement, 'toString');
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
    masked.set(getter, 'get ' + prop);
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
    masked.set(fn, name);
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
    patchGetter(nav, 'hardwareConcurrency', () => cfg.hw);
    patchGetter(nav, 'deviceMemory', () => cfg.mem);
    if (cfg.platform) patchGetter(nav, 'platform', () => cfg.platform);
    if (cfg.ua) {
      patchGetter(nav, 'userAgent', () => cfg.ua);
      patchGetter(nav, 'appVersion', () => cfg.ua.replace(/^Mozilla\//, ''));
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
    patchGetter(G, 'outerWidth', (v) => Math.min(v, S.aw));
    patchGetter(G, 'outerHeight', (v) => Math.min(v, S.ah));
    const clampX = (v) => Math.max(0, Math.min(v, S.aw - Math.min(G.outerWidth, S.aw)));
    const clampY = (v) => Math.max(top, Math.min(v, top + S.ah - Math.min(G.outerHeight, S.ah)));
    patchGetter(G, 'screenX', clampX);
    patchGetter(G, 'screenLeft', clampX);
    patchGetter(G, 'screenY', clampY);
    patchGetter(G, 'screenTop', clampY);
  } catch (_) { /* ignore */ }
}

// ---------------------------------------------------------------------------------------------
// Pixel noise: shared by canvas 2D, OffscreenCanvas and WebGL read-backs.
// Candidate positions depend only on the canvas size, and only opaque pixels on an edge (that
// differ from a neighbour) are changed by one level in one channel. Flat fills stay exact, the
// same drawing always reads back the same, and different profiles read back differently.
// ---------------------------------------------------------------------------------------------

const MAX_PIXELS = 4096 * 4096;

function pixelNoise(data, w, h, x0, y0, cw, ch, out) {
  const total = cw * ch;
  if (!total || !w || !h || total > MAX_PIXELS) return 0;
  const n = Math.max(64, (total / 48) | 0);
  const key = (_imul(cw, 65599) + ch) | 0;
  const seen = new Set();
  let count = 0;
  for (let k = 0; k < n; k++) {
    const r = h32(key, k);
    const px = r % cw;
    const py = h32(k, key) % ch;
    const lx = px - x0;
    const ly = py - y0;
    if (lx < 0 || ly < 0 || lx >= w || ly >= h) continue;
    const i = (ly * w + lx) * 4;
    if (data[i + 3] !== 255 || seen.has(i)) continue;
    let edge = false;
    if (lx + 1 < w) {
      const j = i + 4;
      edge = data[j] !== data[i] || data[j + 1] !== data[i + 1] || data[j + 2] !== data[i + 2];
    }
    if (!edge && ly + 1 < h) {
      const j = i + w * 4;
      edge = data[j] !== data[i] || data[j + 1] !== data[i + 1] || data[j + 2] !== data[i + 2];
    }
    if (!edge) continue;
    const c = (r >>> 8) % 3;
    const v = data[i + c];
    const nv = v === 0 ? 1 : v === 255 ? 254 : v + ((r & 1) ? 1 : -1);
    seen.add(i);
    out.push(i + c, nv, lx, ly);
    count++;
  }
  return count;
}

function applyNoise(data, w, h, x0, y0, cw, ch) {
  const out = [];
  pixelNoise(data, w, h, x0, y0, cw, ch, out);
  for (let k = 0; k < out.length; k += 4) data[out[k]] = out[k + 1];
}

function normRect(args) {
  let x = args[0] | 0, y = args[1] | 0, w = args[2] | 0, h = args[3] | 0;
  if (w < 0) { x += w; w = -w; }
  if (h < 0) { y += h; h = -h; }
  return [x, y, w, h];
}

if (cfg.canvas) {
  try {
    const kinds = new _WeakMap(); // canvas -> context kind
    const C2D = G.CanvasRenderingContext2D && G.CanvasRenderingContext2D.prototype;
    const O2D = G.OffscreenCanvasRenderingContext2D && G.OffscreenCanvasRenderingContext2D.prototype;
    const getImageData2d = C2D && C2D.getImageData;
    const putImageData2d = C2D && C2D.putImageData;
    const getImageDataOff = O2D && O2D.getImageData;
    const putImageDataOff = O2D && O2D.putImageData;
    const _ImageData = G.ImageData;

    for (const Canvas of [G.HTMLCanvasElement, G.OffscreenCanvas]) {
      if (!Canvas) continue;
      patchMethod(Canvas.prototype, 'getContext', (orig, canvas, args) => {
        const ctx = _apply(orig, canvas, args);
        if (ctx && !kinds.has(canvas)) {
          const t = String(args[0]);
          kinds.set(canvas, { kind: t === '2d' ? '2d' : (t.indexOf('webgl') === 0 || t === 'experimental-webgl') ? 'webgl' : 'other', ctx });
        }
        return ctx;
      });
    }

    for (const [proto, getter] of [[C2D, getImageData2d], [O2D, getImageDataOff]]) {
      if (!proto || !getter) continue;
      patchMethod(proto, 'getImageData', (orig, ctx, args) => {
        const img = _apply(orig, ctx, args);
        try {
          const cv = ctx.canvas;
          const [x, y] = normRect(args);
          if (cv) applyNoise(img.data, img.width, img.height, x, y, cv.width, cv.height);
        } catch (_) { /* ignore */ }
        return img;
      });
    }

    // Briefly write the noise into a 2D canvas (only the changed opaque pixels), run `fn`, then
    // restore those pixels exactly. Work is proportional to the number of changed pixels.
    function withNoise2d(canvas, info, fn) {
      const w = canvas.width, h = canvas.height;
      if (!w || !h || w * h > MAX_PIXELS) return fn();
      const offscreen = !!(G.OffscreenCanvas && canvas instanceof G.OffscreenCanvas);
      const get = offscreen ? getImageDataOff : getImageData2d;
      const put = offscreen ? putImageDataOff : putImageData2d;
      if (!get || !put) return fn();
      let img;
      try { img = _apply(get, info.ctx, [0, 0, w, h]); } catch (_) { return fn(); }
      const out = [];
      if (!pixelNoise(img.data, w, h, 0, 0, w, h, out)) return fn();
      const saved = [];
      for (let k = 0; k < out.length; k += 4) {
        const idx = out[k] - (out[k] % 4);
        const px = new _ImageData(1, 1);
        px.data[0] = img.data[idx]; px.data[1] = img.data[idx + 1]; px.data[2] = img.data[idx + 2]; px.data[3] = 255;
        saved.push(px, out[k + 2], out[k + 3]);
        const np = new _ImageData(1, 1);
        np.data.set(px.data);
        np.data[out[k] % 4] = out[k + 1];
        _apply(put, info.ctx, [np, out[k + 2], out[k + 3]]);
      }
      try {
        return fn();
      } finally {
        for (let k = saved.length - 3; k >= 0; k -= 3) _apply(put, info.ctx, [saved[k], saved[k + 1], saved[k + 2]]);
      }
    }

    const HCE = G.HTMLCanvasElement && G.HTMLCanvasElement.prototype;
    if (HCE) {
      const toDataURLOrig = HCE.toDataURL;
      for (const name of ['toDataURL', 'toBlob']) {
        patchMethod(HCE, name, (orig, canvas, args) => {
          const info = kinds.get(canvas);
          if (!info) return _apply(orig, canvas, args);
          if (info.kind === '2d') return withNoise2d(canvas, info, () => _apply(orig, canvas, args));
          if (info.kind === 'webgl' && cfg.webgl_noise && G.document) {
            // WebGL canvases cannot be written to: read them through a throwaway 2D copy.
            const w = canvas.width, h = canvas.height;
            if (!w || !h || w * h > MAX_PIXELS) return _apply(orig, canvas, args);
            const tmp = G.document.createElement('canvas');
            tmp.width = w; tmp.height = h;
            const tctx = tmp.getContext('2d');
            if (!tctx) return _apply(orig, canvas, args);
            tctx.drawImage(canvas, 0, 0);
            const target = name === 'toDataURL' ? toDataURLOrig : orig;
            return withNoise2d(tmp, kinds.get(tmp) || { kind: '2d', ctx: tctx }, () => _apply(target, tmp, args));
          }
          return _apply(orig, canvas, args);
        });
      }
    }

    const OCP = G.OffscreenCanvas && G.OffscreenCanvas.prototype;
    if (OCP) {
      patchMethod(OCP, 'convertToBlob', (orig, canvas, args) => {
        const info = kinds.get(canvas);
        if (info && info.kind === '2d') return withNoise2d(canvas, info, () => _apply(orig, canvas, args));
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
      patchMethod(proto, 'readPixels', (orig, gl, args) => {
        const r = _apply(orig, gl, args);
        try {
          let dst = args[6];
          if (dst && ArrayBuffer.isView(dst) && args[4] === 0x1908 /* RGBA */ && args[5] === 0x1401 /* UNSIGNED_BYTE */) {
            const offset = (args[7] | 0);
            const [x, y, w, h] = normRect(args);
            const view = new Uint8Array(dst.buffer, dst.byteOffset + offset, Math.min(w * h * 4, dst.byteLength - offset));
            applyNoise(view, w, h, x, y, gl.drawingBufferWidth, gl.drawingBufferHeight);
          }
        } catch (_) { /* ignore */ }
        return r;
      });
    }
  }
} catch (_) { /* ignore */ }

// ---------------------------------------------------------------------------------------------
// Audio: changes of about two units in the last place of a float sample, on one sample in 89.
// Inaudible (below -130 dB) but enough to change any audio fingerprint.
// ---------------------------------------------------------------------------------------------

if (cfg.audio && G.AudioBuffer) {
  try {
    const AB = G.AudioBuffer.prototype;
    const done = new _WeakMap(); // buffer -> bitmask of channels already noised in place
    const STEP = 89;
    const perturb = (arr, channel, length, rate, start) => {
      const key = (rate | 0) ^ _imul(channel + 1, 0x27d4eb2d) ^ length;
      const first = h32(key, 0) % STEP;
      // First index at or after `start` that falls on this channel's grid.
      for (let i = start + ((first - (start % STEP) + STEP) % STEP); i < start + arr.length; i += STEP) {
        const j = i - start;
        const v = arr[j];
        if (v === 0) continue;
        const r = h32(key, i);
        const mag = 2.2e-7 + 3.8e-7 * ((r >>> 8) / 16777216);
        arr[j] = v + v * ((r & 1) ? mag : -mag);
      }
    };
    patchMethod(AB, 'getChannelData', (orig, buf, args) => {
      const arr = _apply(orig, buf, args);
      try {
        const ch = args[0] | 0;
        const mask = done.get(buf) | 0;
        if (!(mask & (1 << ch))) {
          done.set(buf, mask | (1 << ch));
          perturb(arr, ch, buf.length, buf.sampleRate, 0);
        }
      } catch (_) { /* ignore */ }
      return arr;
    });
    patchMethod(AB, 'copyFromChannel', (orig, buf, args) => {
      const r = _apply(orig, buf, args);
      try {
        const ch = args[1] | 0;
        if (!((done.get(buf) | 0) & (1 << ch))) perturb(args[0], ch, buf.length, buf.sampleRate, args[2] | 0);
      } catch (_) { /* ignore */ }
      return r;
    });
    const AN = G.AnalyserNode && G.AnalyserNode.prototype;
    if (AN) {
      for (const name of ['getFloatFrequencyData', 'getFloatTimeDomainData']) {
        patchMethod(AN, name, (orig, node, args) => {
          const r = _apply(orig, node, args);
          try {
            const a = args[0];
            const salt = name.length;
            for (let i = 0; i < a.length; i++) {
              const v = a[i];
              if (v === 0 || !isFinite(v)) continue;
              const n = h32(i, salt);
              a[i] = name === 'getFloatFrequencyData' ? v + ((n >>> 8) / 16777216 - 0.5) * 1e-4 : v + v * ((n & 1) ? 3e-7 : -3e-7);
            }
          } catch (_) { /* ignore */ }
          return r;
        });
      }
    }
  } catch (_) { /* ignore */ }
}

// ---------------------------------------------------------------------------------------------
// Measurement noise: sub-pixel changes to element, range and text measurements. The change is a
// function of the measured value, so equal values stay equal and layouts are unaffected.
// ---------------------------------------------------------------------------------------------

if (cfg.rects) {
  try {
    const nudge = (v, salt) => {
      if (!v || !isFinite(v)) return v;
      const r = h32(Math.round(v * 4096) | 0, salt);
      return v + ((r >>> 8) / 16777216 - 0.5) * 2e-4;
    };
    const fixRect = (rect) => {
      if (!rect) return rect;
      const x = rect.x, y = rect.y, w = rect.width, h = rect.height;
      rect.x = nudge(x, 11); rect.y = nudge(y, 13); rect.width = nudge(w, 17); rect.height = nudge(h, 19);
      return rect;
    };
    if (isWindow) {
      for (const proto of [G.Element && G.Element.prototype, G.Range && G.Range.prototype]) {
        if (!proto) continue;
        patchMethod(proto, 'getBoundingClientRect', (orig, el, args) => fixRect(_apply(orig, el, args)));
        patchMethod(proto, 'getClientRects', (orig, el, args) => {
          const list = _apply(orig, el, args);
          try { for (let i = 0; i < list.length; i++) fixRect(list[i]); } catch (_) { /* ignore */ }
          return list;
        });
      }
    }
    const TM = G.TextMetrics && G.TextMetrics.prototype;
    if (TM) {
      const props = ['width', 'actualBoundingBoxLeft', 'actualBoundingBoxRight', 'actualBoundingBoxAscent', 'actualBoundingBoxDescent', 'fontBoundingBoxAscent', 'fontBoundingBoxDescent'];
      props.forEach((p, i) => patchGetter(TM, p, (v) => nudge(v, 31 + i)));
    }
  } catch (_) { /* ignore */ }
}
