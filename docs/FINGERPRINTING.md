# Fingerprinting: what Guise changes, and what it can't

A *browser fingerprint* is everything a site can measure about a browser without storing anything:
hardware, graphics, audio processing, fonts, screen, time zone, language and network. Commercial
fingerprinting combines these into a visitor ID. Guise's goal is that **two profiles produce two
different, stable IDs**, and that each looks like an ordinary browser rather than a tampered one.

## Principles

- **Stable per profile.** Every change derives from the profile's seed. The same profile measures
  the same today and next month, like a real device; different profiles measure differently.
  Random-per-call noise is detectable (read twice, compare) and is never used.
- **Plausible.** Values are chosen from real-world distributions and stay consistent with each other
  (a profile on an Apple-silicon Mac presents an Apple GPU, not an NVIDIA one).
- **Invisible.** Replaced functions report themselves as native code, keep their names, lengths and
  property attributes, and throw the same errors with clean stacks. No globals are created, the DOM
  is never touched, and the DevTools `Runtime` domain is never enabled on pages (a known leak).
- **First.** The identity is in place before any site script runs: every page, iframe and worker is
  held at creation until it is applied.

## Surfaces

| Surface | What Guise does |
| --- | --- |
| Storage (cookies, localStorage, IndexedDB, cache, service workers, HSTS, …) | Separate per profile: each profile is its own browser data folder. |
| IP address | Per-profile proxy. Without one, profiles share this computer's address. |
| WebRTC | Proxy-only UDP when proxied (no real IP leaks), public interface only otherwise. |
| DNS | Resolved by the proxy (SOCKS5 and HTTP CONNECT carry host names; SOCKS4 is upgraded to 4a through the bridge). |
| Time zone | From the proxy's location (or custom). Process-wide through `TZ` on macOS and Linux, so workers agree. |
| Languages, `Accept-Language` | From the proxy's country (or custom), through the browser's own language preference. Optionally the browser interface too, for full consistency. |
| Geolocation | Ask (real), a position near the proxy, a custom position, or blocked. |
| `navigator.hardwareConcurrency`, `deviceMemory` | Per profile, in pages and workers alike. |
| WebGL vendor and renderer | A plausible model of the same make as this computer's GPU (or real, or custom). |
| Canvas 2D, OffscreenCanvas | Per-profile change of one level in one channel on a sparse set of opaque edge pixels. Flat fills stay exact; the same drawing always reads back the same; drawing is never altered. |
| WebGL pixels | The same noise on `readPixels` and on reading WebGL canvases. |
| Audio | A change of about two units in the last place on one sample in 89 of rendered buffers (below −130 dB), consistent between `getChannelData` and `copyFromChannel`; tiny offsets on analyser output. |
| Element and text sizes | Sub-pixel offsets on `getBoundingClientRect`, `getClientRects` and `TextMetrics`, as a function of the measured value (equal values stay equal). |
| Screen | Real by default; custom sizes clamp window metrics consistently. |
| `navigator.webdriver` | `false`, like a normal browser. |
| User agent and client hints | Real by default. When another OS is claimed: consistent string, `navigator.platform` and full client hints, built with Chromium's own GREASE algorithm (verified against Chrome 158). |
| Media device IDs | Already salted per profile by the browser; duplicates of a profile get new salts. |

## Limits (the honest part)

- **Fonts** come from this computer. Font lists are common to everyone with the same OS setup, but
  they are a stable signal that two profiles on one machine share. Combined with the same IP address
  it narrows things down; give important profiles their own proxy.
- **GPU capabilities** (limits, extensions, shader precision) are the real GPU's; only the name and
  the pixel output change.
- **Claiming another OS** can't be perfect in a standard browser: system fonts, some rendering
  details and the very first request of a tab opened directly from a link still come from the real
  system. Keep "This computer" unless you need otherwise.
- **CSS media queries** about the screen (`device-width`) report the real screen when a custom
  screen size is set.
- **Behaviour** (typing rhythm, browsing habits, accounts you sign into) is yours to keep separate.

## Checking it yourself

`crates/guise-core/tests/e2e.rs` drives a real Chrome through Guise against a local test page
(`tests/fixtures/fp.html`) and checks that two profiles differ, that a profile is stable across
restarts, that workers and iframes agree with their pages, that patched functions look native, and
that reading a canvas doesn't change it. Run it with
`GUISE_E2E=1 cargo test -p guise-core --test e2e -- --nocapture`.

Public test pages such as CreepJS, BrowserLeaks or the FingerprintJS demo are useful to compare
profiles side by side.
