# Fingerprinting: what Guise changes, and what it can't

A *browser fingerprint* is everything a site can measure about a browser without storing anything:
hardware, graphics, audio processing, fonts, screen, time zone, language and network. Commercial
fingerprinting combines these into a visitor ID. Guise's goal is that **two profiles produce two
different, stable IDs**, and that each looks like an ordinary browser on a real machine.

## Principles

- **Stable per profile.** Every change derives from the profile's seed. The same profile measures
  the same today and next month, like a real device; different profiles measure differently.
  Random-per-call noise is detectable (read twice, compare) and is never used.
- **One real machine.** Values come from real devices and agree with each other. A profile picks a
  graphics model first, and its CPU core count is one that model ships with ("Apple M3 Pro" has 11
  or 12 cores). Memory is reported exactly as this computer's browser reports it, which also keeps
  it equal to the `Sec-CH-Device-Memory` request header (Chrome computes that header outside
  JavaScript).
- **Consistent everywhere.** Pages, iframes (sandboxed ones included), dedicated, nested, shared and
  service workers all see the same values. Every route to the same pixels or samples gives the same
  answer, and data a page wrote itself reads back exactly as written.
- **Quiet.** Replaced functions report themselves as native code (also when asked from another
  frame), keep their names, lengths and property attributes, and throw the same errors with clean
  stacks. Every built-in the script uses is captured before any site script runs, so a page that
  replaces built-ins can't watch or steer it. No globals are created, the DOM is never touched,
  and the DevTools `Runtime` domain is never enabled on pages.
- **First.** The identity is in place before any site script runs: every page, frame and worker is
  held at creation until it is applied.

## Surfaces

| Surface | What Guise does |
| --- | --- |
| Storage (cookies, localStorage, IndexedDB, cache, service workers, HSTS, …) | Separate per profile: each profile is its own browser data folder. |
| IP address | Per-profile proxy. Without one, profiles share this computer's address. A proxy that can't be used (unreachable, wrong password, no answer) stops the launch with a clear message. |
| WebRTC | Proxy-only UDP when proxied (no real IP leaks), public interface only otherwise. |
| DNS | Resolved by the proxy (SOCKS5 and HTTP CONNECT carry host names; SOCKS4 is upgraded to 4a through the bridge). |
| Time zone | From the proxy's location (or custom). Process-wide through `TZ` on macOS and Linux, so workers agree. |
| Languages, `Accept-Language` | From the proxy's country (or custom), through the browser's own language preference. Optionally the browser interface too, for full consistency. |
| Geolocation | Ask (real), a position near the proxy, a custom position, or blocked. |
| `navigator.hardwareConcurrency` | Follows the profile's graphics model (or a fixed number you choose), in pages and workers alike. |
| `navigator.deviceMemory` | This computer's value, as its browser reports it, unless you fix one (a fixed value can differ from the request header, see below). |
| WebGL vendor and renderer | A plausible model of the same make as this computer's GPU (or real, or custom). |
| Canvas 2D, OffscreenCanvas | The lowest bit of one colour channel on a sparse set of opaque edge pixels, chosen from the pixel, its neighbours and its position. The whole canvas, a part (of a canvas of any size), single pixels, another canvas size and an image made from the canvas all read back the same, and encoding a canvas twice gives the same image; flat fills and pixels written with `putImageData` stay exact; the drawing itself is never altered. |
| WebGL pixels | The same noise on `readPixels` (into arrays in any row layout, or into WebGL 2 pixel buffers read back with `getBufferSubData` through any binding point, also after copying them into another buffer) and on WebGL canvases read as images, in canvas coordinates, so every route agrees. Translucent pixels of a WebGL read get it too. |
| `VideoFrame` | A frame made from a canvas or an image bitmap is made from a noised copy, so its pixels equal reading the canvas. |
| WebGPU pixels | A texture copied into a buffer and read back (including a canvas copied into a texture, and that buffer copied into another one) gets the same noise, in texture coordinates and the canvas's channel order; a WebGPU canvas encoded as an image is noised like any other. |
| Audio | A change of about two units in the last place on one sample in 89 of audio the browser rendered (`OfflineAudioContext`, read from the promise or in the `complete` event, and audio passed through a `ScriptProcessorNode`), below −130 dB; samples a page writes itself stay exact. Audio tapped inside an `AudioWorklet` gets the same kind of noise from a small module loaded into the worklet before the page's own. Tiny offsets on analyser output. |
| Element and text sizes | Off by default. When switched on: sub-pixel offsets on `getBoundingClientRect`, `getClientRects` and `TextMetrics`. |
| Screen | Each new profile reports a screen of its own: a common size at least as large as this computer's (and one such screens have at its pixel ratio), so a window never measures larger than its screen. It is set in the browser itself, so CSS media queries agree, and from the identity script, so frames from other sites and restored tabs report it too; the usable area leaves room for the dock or task bar. "This computer's" or a custom size can be chosen per profile. Each profile also opens its first window at a size and position of its own. |
| `navigator.webdriver` | `false`, like a normal browser. |
| User agent and client hints | Real by default. When another OS is claimed: consistent string, `navigator.platform` and full client hints, built with Chromium's own GREASE algorithm (verified against Chrome 158). |
| Media device IDs | Already salted per profile by the browser; duplicates of a profile get new salts. |

## Limits (the honest part)

- **Changes made by a script can be detected.** Guise uses a standard browser and changes values
  from a script that runs first. A site that looks specifically for that can tell that *something*
  changed these values, as it can for privacy extensions: V8 prints a replaced function's source in
  some error messages (`class X extends CanvasRenderingContext2D.prototype.getImageData {}`), and
  replaced functions add a stack frame that `Error.stackTraceLimit` and `Error.prepareStackTrace`
  can notice. It can't read the real values through these, and the frames carry a per-profile
  extension-style name rather than anything that names Guise. Only a modified browser build can
  remove this entirely.
- **Noise changes hashes, not resemblance.** The changes are deliberately tiny (the lowest bit of
  a few pixels, a few units in the last place of a few samples). Commercial fingerprinting hashes
  the exact output, and those hashes differ per profile. A site that instead compares the images
  or samples themselves loosely, or drops their lowest bit before hashing, finds that two profiles
  render like the same kind of machine (the same GPU, system and fonts). That is true of any
  noise-based protection; what it can't tell is which profile is which person.
- **A few rare routes are not covered:** the video stream of a canvas (`captureStream`) processed
  frame by frame; `getImageData` with `pixelFormat: 'rgba-float16'`; WebGL reads of float
  framebuffers and WebGPU textures in float formats; encoding a canvas larger than 16 megapixels;
  and WebGPU work read back without a texture copy (compute results). These return this computer's
  real output, which every profile on it shares. WebGPU's adapter description (for example
  `apple | metal-3`) is shared too. A site whose security policy refuses blob scripts in audio
  worklets sees real worklet audio.
- **Shared system settings:** the keyboard layout (`navigator.keyboard.getLayoutMap()`), the list
  of speech voices, the battery state on laptops, dark mode, colour depth and pixel ratio, the
  audio output's sample rate and channels, and the JavaScript memory limit come from this computer,
  like fonts. They are common to everyone with the same setup, but stable across its profiles.
- **Fonts** come from this computer. Font lists are common to everyone with the same OS setup, but
  they are a stable signal that two profiles on one machine share. Combined with the same IP address
  it narrows things down; give important profiles their own proxy.
- **Screen:** on Linux the manager learns this computer's screen size the first time it opens
  (macOS and Windows tell Guise directly); until then a profile set to its own screen reports the
  real one. In frames from other sites, CSS media queries about the screen size see this computer's
  screen (scripts see the profile's). A pop-up window a site opens can be moved and resized only
  within this computer's real screen, which a site allowed to open pop-ups can measure.
- **GPU capabilities** (limits, extensions, shader precision) are the real GPU's; only the name and
  the pixel output change.
- **A fixed memory value** shows in `navigator.deviceMemory` but not in the `Sec-CH-Device-Memory`
  header, which the browser computes itself; the default ("This computer's") keeps the two equal.
- **Claiming another OS** can't be perfect in a standard browser: system fonts, some rendering
  details and the very first request of a tab opened directly from a link still come from the real
  system. Keep "This computer" unless you need otherwise.
- **The very first new-tab page** of a session can open just before the hold takes effect. It is a
  browser page with no site scripts; pages that loaded early are reloaded with the identity in place.
- **On this computer:** while a profile with a signed-in proxy runs, its proxy bridge listens on
  `127.0.0.1`, where other programs on the same computer could also connect to it. Proxy passwords
  are stored in the profile and proxy files, which only your user can read; `guise create --proxy -`
  keeps them out of the process list. Logs record errors but never the sites you visit.
- **Behaviour** (typing rhythm, browsing habits, accounts you sign into) is yours to keep separate.

## Checking it yourself

`crates/guise-core/tests/e2e.rs` drives a real Chrome through Guise against a local test page
(`tests/fixtures/fp.html`) and checks that:

- two profiles differ, and a profile is stable across restarts;
- tabs brought back from the last session load with the identity in place;
- workers, nested workers, iframes and sandboxed iframes agree with their page;
- replaced functions look native, also from another frame, and errors carry no trace of the script;
- every route to a canvas agrees (including `VideoFrame`, WebGL 2 pixel buffers and row layouts,
  and WebGPU texture read-backs), encoding a canvas twice gives the same image, audio read in the
  `complete` event or tapped inside an `AudioWorklet` differs per profile, pixels and samples a page
  wrote read back exactly, and reading a canvas never changes it;
- a frame from another site reports the profile's screen, and profiles claiming another operating
  system send well-formed languages.

Run it with `GUISE_E2E=1 cargo test -p guise-core --test e2e -- --nocapture`.

Public test pages such as CreepJS, BrowserLeaks or the FingerprintJS demo are useful to compare
profiles side by side.
