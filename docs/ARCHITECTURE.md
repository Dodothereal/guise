# Architecture

```text
┌──────────────────────┐   local socket / named pipe   ┌──────────────────────────┐
│ guise (manager, GUI) │ ◀───────────────────────────▶ │ guise supervise <id>     │ one per running profile
│ egui + tokio thread  │        state, commands        │ tokio (current thread)   │
└──────────┬───────────┘                               │  ├ DevTools pipe (fd 3/4)│──▶ Chromium (its own
           │ reads/writes                              │  ├ proxy bridge (SOCKS5) │    user-data-dir)
           ▼                                           │  └ IPC listener          │
   <data>/profiles/<id>/profile.json  ◀── reads ───────┴──────────────────────────┘
```

## Crates

| Crate | What it does |
| --- | --- |
| `crates/fluid` | The Fluid design tokens (colours, spacing, radii, type scale, durations) and motion maths (cubic béziers, damped springs, tweens). No UI dependency. |
| `crates/guise-core` | Everything that is not UI: data model and storage, fingerprint generation and the injected identity script, user-agent and client hints, browser discovery, launch planning, proxies (parsing, dialling, the local bridge, location look-ups), the DevTools pipe client, local IPC and the supervisor. |
| `crates/guise` | The `guise` binary: the egui manager, the command line, and the `supervise` mode. |

## Data

```text
<data>/settings.json            app settings
<data>/proxies.json             saved proxies (owner-only permissions)
<data>/groups.json              groups
<data>/host.json                cached facts about this computer (GPU vendor) learned at first launch
<data>/logs/guise.log           manager log
<data>/profiles/<id>/profile.json   profile definition, written by the manager or CLI only
<data>/profiles/<id>/browser/       the browser's user-data-dir
<data>/profiles/<id>/run/           lock, status.json, stats.json, geo.json and supervisor.log
```

Each profile has its own folder and file, so a damaged file affects one profile only, and profiles
load in parallel. Every write is atomic (write to a temporary file, then rename).

`<data>` is `~/Library/Application Support/Guise` on macOS, `%LOCALAPPDATA%\Guise` on Windows and
`$XDG_DATA_HOME/guise` (or `~/.local/share/guise`) on Linux, unless `GUISE_DATA_DIR` or `--data-dir`
says otherwise.

## Starting a profile

1. The manager (or `guise launch`) starts `guise supervise <id>` as a detached process (a new
   session on Unix, a new process group on Windows), so the profile outlives the manager.
2. The supervisor takes an exclusive lock on `run/lock` (a second start just focuses the first),
   opens its IPC endpoint and tells the manager it exists.
3. It resolves the browser, the proxy and, for "automatic" settings, the proxy's location (cached
   per proxy and checked again in the background when older than half an hour, so a start never
   waits on the network twice). A proxy that can't be used at all (unreachable, wrong password, no
   answer, not the kind of proxy chosen) stops the start here with a message saying so, instead of
   opening a browser full of error pages.
4. Authenticated (or SOCKS4) proxies get a bridge: a SOCKS5 server on `127.0.0.1` that forwards
   each connection through the real proxy, adding credentials and letting the proxy resolve names.
   When the proxy starts failing mid-session the supervisor tells the manager, which marks the
   profile's row until the proxy works again. Destination host names never go into the log.
5. It writes the few preferences that carry identity (accept-languages, WebRTC policy, Do Not Track,
   geolocation block, a clean-exit flag) into the profile's `Preferences`, merging with what the
   browser saved. Integrity-protected preferences are never touched.
6. It starts the browser with `--remote-debugging-pipe` and **no URL**, and immediately sends
   `Target.setAutoAttach` with `waitForDebuggerOnStart`. From then on every new page, frame and
   worker is held before its first script runs.
7. For each new target it writes, in one go and in order, the commands that enable the Page
   domain, register the identity script (`runImmediately` for documents that already exist but are
   still held), apply overrides (user agent and client hints when another OS is claimed; time zone
   on Windows; locale; geolocation) and hold the target's own frames and workers. It lets the
   target run only once the renderer has confirmed all of them, since a tab about to load a page in
   a new renderer inherits only what the current one has applied. That takes one round trip. Tabs
   brought back from the last session are the exception: they are held before they have a
   renderer, and a renderer only answers once it runs, so they are resumed right away; a session
   handles its commands in order, and the renderer receives them before its first document. A
   timeout only ever shortens the wait; no command is left unsent. Workers get the script through
   `Runtime.evaluate` while held, and hold their own nested workers the same way.
8. Start-up pages are opened blank and navigated after their identity is in place. Restored
   sessions come back through `--restore-last-session`, whose tabs are created after auto-attach.
9. Time zone is set through the `TZ` environment variable on macOS and Linux, which covers every
   process and worker of the browser; on Windows through the DevTools override.

Stopping sends `Browser.close` (the browser saves its session normally), then SIGTERM after 8 s, then
a kill. If the supervisor itself dies, the pipe closes and the browser shuts down cleanly with it.
When the browser ends without being asked to, the supervisor says how: a crash (with the signal or
error code), a force-quit, or a browser that stopped responding. The manager shows it on the
profile's row and `guise launch` prints it.

IPC endpoints are named after a hash of the data folder's canonical path, so `/tmp/x`,
`/private/tmp/x/` and a symlink to it all reach the same running profiles.

## Why a pipe and not a port

A DevTools port listens on `127.0.0.1`, where any local program can connect and take over the
browser, and websites can sometimes detect it by probing local ports. The pipe exists only between
the supervisor and its browser. On Unix it is two inherited file descriptors (3 and 4); on Windows
it is two inherited handles passed through the C runtime's handle table, which Chromium reads with
`_get_osfhandle`.

## The manager

The manager is an egui app that renders only when something changes (0 % CPU idle). A single
background thread runs a tokio runtime that starts supervisors, follows each one's event stream (no
polling), and does slow work (proxy checks, folder sizes, update checks). Only one manager runs per
data folder; starting a second brings the first to the front.

## Screenshot mode

`GUISE_SCREENSHOT=<file.png>` with `GUISE_SCREEN=<screen>` (profiles, grid, selection, proxies,
settings[:section], editor[:tab], new, palette, bulk, import, welcome, delete, menu), optionally
`GUISE_THEME`, `GUISE_ACCENT`, `GUISE_DENSITY`, `GUISE_RUNNING=<n>`, `GUISE_GROUP=<name>` and
`GUISE_LAUNCH=<name>`, opens
that screen, waits for the animations to settle, saves a PNG and quits. It's used for the README and
for visual review.
