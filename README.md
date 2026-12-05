<p align="center">
  <img src="assets/icon/icon-256.png" width="112" alt="Guise">
</p>

<h1 align="center">Guise</h1>

<p align="center">
  Run as many browsers as you need. Each one is isolated, keeps everything between sessions,<br>
  has its own fingerprint and proxy, and can't be linked to the others.
</p>

<p align="center">
  <a href="https://github.com/Dodothereal/guise/releases/latest"><img alt="Download" src="https://img.shields.io/github/v/release/Dodothereal/guise?label=download&color=ff9137"></a>
  <a href="https://github.com/Dodothereal/guise/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/Dodothereal/guise/actions/workflows/ci.yml/badge.svg"></a>
  <img alt="Platforms" src="https://img.shields.io/badge/macOS%20·%20Windows%20·%20Linux-informational">
  <img alt="License" src="https://img.shields.io/badge/license-MIT-blue">
</p>

![Guise profiles, dark theme](docs/screenshots/profiles-dark.png)

Guise is a fast, native profile manager for Chromium-based browsers, written in Rust. Click
**Launch** and a real browser window opens: its own cookies, logins, history, extensions and
storage, with its own device fingerprint, time zone, language and proxy. Close it and open it
again tomorrow: the tabs, logins and extensions are all still there, like a normal browser.

## Features

- **Isolated profiles.** Every profile is a separate browser instance with its own data folder.
  Nothing is shared: not cookies, storage, cache, HSTS state, service workers or extensions. Tabs
  can't be dragged between profiles because they are separate processes.
- **Persistent.** Profiles keep logins, cookies, history, bookmarks and extensions. Windows and
  tabs come back where you left them (or open a new tab or chosen pages: your choice per profile).
- **Extensions.** Install anything from the Chrome Web Store inside a profile; it stays with that
  profile. Duplicate a profile to reuse a set of extensions with a fresh identity.
- **A different device every time.** Each profile presents its own hardware (CPU cores, memory),
  graphics card name, screen, and stable per-profile noise on canvas, WebGL, audio and text/element
  measurements, so fingerprinting scripts compute a different, consistent ID per profile.
- **Proxies done right.** HTTP, HTTPS, SOCKS4 and SOCKS5, with or without credentials, pasted in
  any common format. Authenticated proxies run through a private local bridge, so the browser never
  asks for a password and host names are resolved by the proxy (no DNS leaks). WebRTC is kept inside
  the proxy. Time zone, languages and geolocation follow the proxy's location automatically.
- **Built for many profiles.** Groups, tags, search, sorting, bulk create (with proxy lists spread
  across profiles), bulk start with a concurrency limit, bulk proxy assignment, a command palette
  (`⌘K`/`Ctrl+K`) and a virtualised table that stays smooth with thousands of profiles.
- **Fast and light.** A native Rust app: about 0.13 s from launch to first frame (0.22 s with
  3,000 profiles), about 50 MB of memory, and no CPU at all while idle. Each running profile adds a
  ~3 MB supervisor process next to its browser, and a profile is ready about half a second after
  you click Launch. Close the manager any time; your profiles keep running.
- **Yours to shape.** Dark and light themes (or follow the system), seven accent colours, two
  densities, interface scale from 80 % to 160 %, reduced motion, choice of columns, table or cards,
  defaults for new profiles, per-profile browser, window size and command-line switches.
- **Scriptable.** Everything the window does, the `guise` command does too.
- **Safe with your data.** Every profile lives in its own folder and every write is atomic; every
  data file keeps a backup from its first save, and a damaged one is restored from it (you're told
  when that happens). Deleting asks first, and profiles that are running can't be deleted or
  cleared. Crashes are reported as crashes, and a proxy that doesn't work stops the launch with a
  clear message instead of a window full of error pages.

| | |
| --- | --- |
| ![Identity](docs/screenshots/editor-identity.png) | ![Light theme](docs/screenshots/profiles-light.png) |
| ![Proxies](docs/screenshots/proxies-dark.png) | ![Settings](docs/screenshots/settings-light.png) |

## Install

Download the latest release for your system from the
[Releases page](https://github.com/Dodothereal/guise/releases/latest):

| System | File |
| --- | --- |
| macOS 11+ (Apple silicon and Intel) | `Guise-<version>-macos-universal.dmg` |
| Windows 10/11 (x64) | `Guise-<version>-windows-x64-setup.exe` or the portable `.zip` |
| Linux (x64) | `Guise-<version>-linux-x86_64.AppImage`, `.deb` or `.tar.gz` |

Guise opens profiles in a Chromium-based browser that is already installed: **Google Chrome**,
Chromium, Microsoft Edge or Brave. It finds them automatically; you can pick another one in
Settings or per profile.

> **macOS:** the app is signed ad hoc but not notarised. The first time, right-click Guise in
> Applications and choose **Open**, or run `xattr -dr com.apple.quarantine /Applications/Guise.app`.
>
> **Windows:** SmartScreen may warn about an unrecognised app. Choose **More info → Run anyway**.

## Using it

1. Click **New profile**, give it a name, and optionally paste a proxy on the **Proxy** tab.
2. Click **Launch**. A browser window opens with that profile's identity.
3. Use it like any browser: sign in, install extensions, open tabs. Close the window when done.
4. Launch it again later and everything is where you left it.

Handy: double-click a row to start it, select rows to start, stop, group or delete many at once,
right-click for more, and press `⌘K` / `Ctrl+K` to do anything from the keyboard.

### Command line

```text
guise list [--json]                  list profiles
guise create <name> [--proxy <url>|-] [--os windows|mac|linux] [--url <url>] [--group <name>]
guise launch <name|id> [--url <url>]  start a profile, or open a page in it
guise stop <name|id> | --all          stop profiles
guise status [<name|id>]              show what is running
guise tabs <name|id>                  list open tabs
guise delete <name|id> --yes          delete a profile and its data
guise doctor                          check browsers and settings
guise demo --data-dir /tmp/demo       sample data to look around
```

Every command accepts `--data-dir <path>` (or the `GUISE_DATA_DIR` environment variable).
`--proxy -` reads the proxy from standard input, which keeps a password out of the process list.

## What sites can and can't see

Guise changes what a site can measure so that two profiles look like two different people on two
different devices. In plain terms:

- **Separate:** cookies, local storage, IndexedDB, cache, service workers, HSTS, logins, extensions,
  media device IDs, canvas, WebGL, WebGPU and audio output, CPU core count, graphics card name, screen
  and window size,
  and (with proxies) IP address, time zone, language and location. The hardware a profile presents
  is a real machine: its core count is one its graphics model ships with.
- **Shared with this computer** (as for any normal browser): installed fonts, the memory size, the
  GPU's capabilities, the keyboard layout, speech voices, system settings such as dark mode, and the
  browser's version. These are common to everyone with the same kind of machine and setup, so they
  don't single you out, but a site that sees two profiles **from the same IP address** has more to
  go on. Use a proxy per profile for accounts that must never be linked.
- **Noise changes hashes, not resemblance:** the canvas, WebGL and audio changes are tiny, so a site
  that compares the images themselves loosely (or drops their lowest bit) still sees that two
  profiles render like the same kind of machine. That is true of every noise-based protection.
- **Detectable, not readable:** Guise works inside a standard Chrome, so a site that specifically
  looks for script-level changes can tell that something changed these values (as with privacy
  extensions). It still sees a different device per profile, not the real values.
- **Claiming another operating system** is possible but imperfect in any standard browser (fonts and
  the very first request of some new tabs still come from the real system). The default, "This
  computer", is the strongest disguise.

The details are in [docs/FINGERPRINTING.md](docs/FINGERPRINTING.md).

## Performance

Measured on an Apple M2 Mac (16 GB) with Chrome 158 and the release build:

| | 14 profiles | 3,000 profiles |
| --- | --- | --- |
| Launch to first frame | 128–203 ms (up to ~0.6 s on the first open after a restart) | 207–244 ms |
| Manager memory (physical footprint) | 49 MB | 53 MB |
| Manager CPU while idle (8 s) | 0.00–0.01 s | 0.00 s |

| Starting profiles | |
| --- | --- |
| Click to browser ready | 0.3–0.5 s (~1.2–1.7 s the first time on a new data folder) |
| Eight profiles at once | all running after 1.9 s |
| Supervisor per running profile | ~3 MB physical footprint (8 MB resident) |

First frame: `GUISE_TIMING=1 guise` prints it (it is also in the log). Memory: `footprint -p <pid>`.
Idle CPU: the change in `ps -o time=` over eight seconds with the window open.

## How it works

Guise is a manager plus one tiny supervisor process per running profile. The supervisor starts the
browser with its own data folder and talks to it over the DevTools *pipe* (no network port is ever
opened, so neither websites nor other programs can find or use it). Every page, frame and worker is
paused at creation until the profile's identity script and settings are in place, so not even the
first line of a site's code sees the real values. See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Building from source

Requires Rust 1.89 or newer.

```bash
git clone https://github.com/Dodothereal/guise && cd guise
cargo run --release            # the manager
cargo test --workspace         # unit tests, plus UI tests that click through the real manager
GUISE_E2E=1 cargo test -p guise-core --test e2e -- --nocapture   # drives a real Chrome
```

The UI tests (`crates/guise/src/ui_tests.rs`) use egui's test harness to press buttons and fill
fields by their accessible names. They also walk every screen, editor tab and dialog and fail if any
control a keyboard can reach lacks a role or a name, check that Tab and Escape stay inside open
dialogs, and that dialogs and menus fit the smallest window.

On Linux install the windowing libraries first:
`sudo apt install libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev libgl1-mesa-dev`.

`GUISE_SCREENSHOT=out.png GUISE_SCREEN=editor:identity GUISE_THEME=light cargo run` renders any
screen to a PNG and exits; it's how the screenshots above were made.

## Credits

The interface follows the **Fluid** design system: its tokens, motion curves and springs, icons
and type (Instrument Sans, Bricolage Grotesque, Geist Mono and Instrument Serif, all under the SIL
Open Font License). Built with [egui](https://github.com/emilk/egui), [tokio](https://tokio.rs) and
[rustls](https://github.com/rustls/rustls).

## License

MIT. See [LICENSE](LICENSE).
