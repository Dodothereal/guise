# Changelog

## 0.1.0

First release.

- Isolated, persistent browser profiles on any installed Chromium-based browser (Chrome, Chromium,
  Edge, Brave), with session restore, extensions and logins kept per profile.
- Per-profile identity: hardware, graphics name, screen, canvas/WebGL/audio/measurement noise,
  time zone, languages, geolocation, optional OS claim with consistent client hints; applied to every
  page, frame and worker before any site script runs, over a DevTools pipe (no open port).
- Proxies: HTTP, HTTPS, SOCKS4, SOCKS5 with credentials through a private local bridge; paste in any
  format; checks with exit IP, location and latency; WebRTC kept inside the proxy; time zone and
  language follow the proxy automatically.
- Manager: groups, tags, search, filters, sorting, table and card layouts, bulk create, start, stop,
  move and proxy assignment, duplicate (extensions only or exact), clear data, command palette,
  keyboard shortcuts, dark and light themes, accents, density, interface scale, reduced motion.
- Command line for everything, plus `guise demo` and a screenshot mode for reviews.
- Responsive layout down to 720 × 520; accessible names on every control (checked by UI tests);
  automatic backup and recovery of profile files.
