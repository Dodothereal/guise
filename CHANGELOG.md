# Changelog

## 0.2.3

From a third round of reviews.

### Privacy

- Audio read in the `complete` event of an `OfflineAudioContext` (as FingerprintJS reads it) now
  carries the profile's noise; before, only the promise route did. So does audio passed through a
  `ScriptProcessorNode`.
- Encoding a fresh canvas twice gives the same image, as in a plain Chrome. Before, the first
  encode differed from later ones, which FingerprintJS reports as an "unstable" canvas.
- The screen is also set from the identity script, so frames from other sites (which the browser
  doesn't let Guise reach directly) and tabs brought back from the last session report the
  profile's screen too, never one smaller than its usable area.
- Profiles that claim another operating system send well-formed languages: a plain list in
  `navigator.languages`, and one weight per language in `Accept-Language`.
- More pixel routes carry the noise: a part of a canvas of any size, translucent WebGL drawings,
  WebGL 2 reads with their own row layout, pixel buffers read through any binding point or copied
  into another buffer, and WebGPU buffers copied into another buffer.
- Each profile's first window opens at a position of its own.
- A Mac screen at pixel ratio 1 is given only sizes such screens have.
- A data folder used only from the command line learns this computer's screen size itself (macOS and
  Windows), so its profiles get screens of their own too. Settings saved by 0.2.1 or earlier are
  updated so new profiles get one by default.

### Fixed

- Service workers start at once. Each start used to wait 10 seconds, because the browser attaches
  a service worker several times and only answers its setup once it runs.
- Deleting a proxy asks first, and names the profiles that would be left without one.
- Dialog buttons are no longer faded out by the scroll edge; selecting a profile no longer moves
  the table in narrower windows; names in right-to-left scripts stay intact when shortened.
- The Columns menu says which chosen columns the window is too narrow for; group colours never
  match the status colours exactly; the editor explains every screen choice and notes that Google
  Chrome ignores `--load-extension`.
- `guise launch` starts several profiles at once; `guise status` lists runs that ended in an
  error; `guise list` keeps a stable order and reports files restored from their backups. A
  migrated profile keeps its original file next to it. While a proxy is down the log notes it every
  30 seconds instead of once per connection.

## 0.2.2

- Each new profile reports a screen of its own: a common size at least as large as this computer's
  (so windows always fit), set in the browser itself so CSS media queries agree. Before, every
  profile reported this computer's screen. "This computer's" and custom sizes stay available per
  profile.

## 0.2.1

### Privacy

- More routes to a profile's pixels and audio now carry its noise, so they no longer return
  this computer's real output (which every profile on it shares):
  - a `VideoFrame` made from a canvas or an image bitmap, which now matches reading the canvas;
  - WebGL 2 reads into pixel buffers (`readPixels` into a buffer, then `getBufferSubData`), which
    now match reading the pixels directly;
  - audio tapped inside an `AudioWorklet`, through a small module loaded into the worklet before
    the page's own;
  - WebGPU textures copied into a buffer and read back (including a canvas copied into a texture),
    which now match reading the canvas;
  - canvases drawn with WebGPU or as bitmaps, encoded with `toDataURL`, `toBlob` or
    `convertToBlob`.

### Fixed

From a second round of reviews:

- Long group or profile names no longer push the page header, or a confirmation dialog, out of the
  window: page titles are shortened and dialog titles wrap.
- Settings rows no longer overlap the control below them.
- At 720 × 520 a dialog's buttons stay in view while its body scrolls, the empty Profiles page
  scrolls, and selecting the first profile no longer makes the table jump. A large interface size
  waits for a window big enough for it (Settings says so).
- A proxy that stops working while a profile runs stays marked on its row, also in a manager opened
  later, and in `guise status`. `guise status` and `guise list` show crashed and failed profiles.
- `guise launch <profile> --url <page>` opens the page in the first tab instead of next to an empty
  one, and says so when the profile was already running. `guise stop --all` stops every profile at
  once. `guise doctor` checks every data file and exits with an error when one is damaged.
- A profile file restored from its backup is reported; damaged data stays on the Profiles page as a
  notice until dismissed. Profiles from 0.1.0 are brought up to date on disk and get a backup.
- The manager's idle CPU no longer grows with the number of running profiles.
- The Delete dialog counts only the profiles it will delete (running ones are skipped); proxy
  checks name the failure ("Login refused", "No answer"); the table and the cards show groups,
  proxies, pins and progress the same way; empty screens keep one primary button; the Lime accent
  no longer looks like the "running" green.

### Performance

- Measured and published in the README: about 0.13 s from launch to first frame (0.22 s with
  3,000 profiles), about 50 MB of memory, no CPU while idle, ~3 MB per running profile's
  supervisor, and a browser ready about half a second after Launch. `GUISE_TIMING=1` prints the
  time to first frame, which is also logged on every start.

### Verified

- Extensions: a Chrome Web Store extension installed in a profile stays installed across restarts,
  and Chrome never reset the profile's protected settings after Guise prepared it.

### Release

- `SHA256SUMS.txt` lists plain file names, so `shasum -c` works next to the downloads.

## 0.2.0

The first round of fixes from three independent reviews (design, functional QA, privacy). Profiles
made with 0.1.0 keep their data, cookies and extensions; their hardware switches to the new
device-model rules and their canvas, WebGL and audio output changes once, so sites see them as a
device that was updated.

### Fixed

- Tabs brought back from the last session (the default start mode) stayed blank from the second
  launch on. They now load, with the profile's identity in place, and an end-to-end test covers it.
- A browser crash or force-quit was shown as a normal stop. It is now reported as such (with the
  signal or error code) on the profile's row and by `guise launch`.
- A dead proxy or a wrong proxy password went almost unnoticed. The launch now stops with a clear
  message; a proxy that fails while the profile runs marks its row until it works again.
- `guise launch <running profile> --url <page>` opened the page in a hidden background tab. It now
  comes to the front.
- The same data folder spelled two ways (`/tmp/x`, `/private/tmp/x/`) couldn't control running
  profiles.
- `guise list | head` no longer panics.
- Duplicating a profile no longer freezes the window while its data is copied.

### Privacy

- Nested workers and sandboxed iframes now get the profile's identity like every other context.
- Canvas, WebGL and audio noise is the same through every route to the same pixels or samples (a
  part of the canvas, single pixels, another canvas size, an image made from it, `readPixels`), and
  pixels or samples a page writes itself read back exactly.
- Replaced functions look native from other frames too; stack traces carry a per-profile,
  extension-style source name instead of a fixed one; the script captures every built-in it uses,
  so a page that replaces built-ins can't watch or steer it.
- Hardware follows real devices: the core count is one the profile's graphics model ships with, and
  memory is reported as this computer's browser reports it (matching the request header).
  Measurement noise is now off by default, since sites can notice it.
- Extra command-line switches are matched the way Chromium reads them, so `-remote-debugging-port`
  and friends can no longer open a debugging port or bypass the proxy; the editor says which
  switches will be left out.
- Each profile opens its first window at a size of its own.
- Location look-ups send an ordinary browser user agent and run less often.
- Logs are readable by your user only and no longer record visited host names; the local proxy
  bridge times out idle connections; `guise create --proxy -` reads the proxy from standard input.
- A duplicate with a new identity no longer shares the original's proxy unless you choose to.

### Interface

- Dialogs and menus fit the window down to the 720 × 520 minimum and scroll when they must.
- Dialogs, the editor and the command palette keep keyboard focus while open and give it back when
  they close; Escape closes an open list before its dialog; the palette can't replace the editor.
- Every control has a role and a name for assistive technology (rows, checkboxes, sort headers,
  settings sections, palette results), checked by a UI test on every screen. Buttons name their
  profile ("Launch Amazon seller").
- The selection bar keeps its labels at the default window size and folds rarer actions into More.
- Settings rows line up, headings stand apart, and the section highlight slides.
- Accent presets no longer look like status colours (Azure, Jade, Rose and Gold became Cobalt,
  Teal, Orchid and Lime); every accent meets 4.5:1 contrast.
- Table and cards show status, groups and proxies the same way; pinned profiles are marked on cards.
- Editor: validation messages no longer shift the layout, the new-profile panel has Cancel, the
  seed's copy button confirms, and "Edit group" sits next to the group's name.
- Damaged data files are restored from their backups, and the app says so. Every data file now
  keeps a backup from its first save.

### Known issue

- Very occasionally a browser didn't react to the stop request and was ended after a few seconds
  instead (its session is still saved). Seen three times while testing a build from before the
  target-setup fix below; not reproduced in 28 runs since. The fallback stays in place.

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
