//! The supervisor: one small process per running profile.
//!
//! It owns the browser's DevTools pipe and applies the profile's identity to every page, frame
//! and worker before their first line of script runs. It also runs the proxy bridge when needed
//! and reports state to the manager. The manager can be closed at any time; the supervisor (and
//! the browser) keep running until the browser is closed.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc, watch};

use crate::cdp::{self, Cdp, Event};
use crate::fingerprint::{self, PayloadConfig};
use crate::ipc::{self, Channel, RunState, StatusFile, SupCommand, SupEvent};
use crate::launch::{self, Resolved};
use crate::model::*;
use crate::paths::DataDir;
use crate::store::{self, Store};
use crate::{engine, geo, net, proxy, ua, util};
use crate::{log_error, log_info, log_warn};

pub const EXIT_OK: i32 = 0;
pub const EXIT_FAILED: i32 = 1;
pub const EXIT_ALREADY_RUNNING: i32 = 2;
pub const EXIT_NO_ENGINE: i32 = 3;
pub const EXIT_PROXY: i32 = 4;

/// How long a looked-up proxy location is trusted before it is checked again in the background.
const GEO_REFRESH_SECS: i64 = 30 * 60;

/// Run a supervisor for `id` until its browser exits. `urls` are pages to open once it is up (in
/// the first tab when nothing is restored). Returns the process exit code.
pub fn run(data: DataDir, id: String, urls: Vec<String>) -> i32 {
    let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("could not start runtime: {e}");
            return EXIT_FAILED;
        }
    };
    rt.block_on(main_async(data, id, urls))
}

#[derive(serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
struct GeoCache {
    key: String,
    at: i64,
    geo: GeoInfo,
}

/// Run-time numbers the manager shows next to a profile. Written by the supervisor only.
#[derive(serde::Serialize, serde::Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct RunStats {
    pub last_opened_at: i64,
    pub open_count: u32,
    pub last_exit_at: i64,
    pub last_error: Option<String>,
    pub last_geo: Option<GeoInfo>,
}

pub fn stats_file(data: &DataDir, id: &str) -> PathBuf {
    data.run_dir(id).join("stats.json")
}

pub fn read_stats(data: &DataDir, id: &str) -> RunStats {
    store::read_json(&stats_file(data, id)).unwrap_or_default()
}

fn update_stats(data: &DataDir, id: &str, f: impl FnOnce(&mut RunStats)) {
    let mut s = read_stats(data, id);
    f(&mut s);
    let _ = store::write_json(&stats_file(data, id), &s);
}

struct Shared {
    events: broadcast::Sender<SupEvent>,
    state: watch::Sender<SupEvent>,
    data: DataDir,
    id: String,
    pid: u32,
    started_at: i64,
    /// The latest state, so that a warning can be added to it.
    current: std::sync::Mutex<StatusFile>,
}

impl Shared {
    fn set_state(&self, state: RunState, browser_pid: Option<u32>, version: Option<String>, error: Option<String>) {
        let snapshot = {
            let mut c = self.current.lock().expect("state");
            c.state = Some(state);
            c.browser_pid = browser_pid;
            c.version = version;
            c.error = error;
            if state == RunState::Exited {
                c.warning = None;
            }
            c.clone()
        };
        self.publish(snapshot);
    }

    /// Send the state to everyone listening, keep it for new listeners, and write it to disk.
    fn publish(&self, s: StatusFile) {
        let ev = SupEvent::State {
            state: s.state.unwrap_or(RunState::Starting),
            pid: self.pid,
            browser_pid: s.browser_pid,
            version: s.version.clone(),
            started_at: self.started_at,
            error: s.error.clone(),
            warning: s.warning.clone(),
        };
        let _ = self.state.send(ev.clone());
        let _ = self.events.send(ev);
        let status = StatusFile { pid: self.pid, started_at: self.started_at, ..s };
        let _ = store::write_json(&self.data.status_file(&self.id), &status);
    }
    fn notice(&self, warning: bool, message: impl Into<String>) {
        let message = message.into();
        if warning {
            log_warn!("{message}");
        } else {
            log_info!("{message}");
        }
        let _ = self.events.send(SupEvent::Notice { warning, message });
    }
    /// A problem that lasts while the profile runs (or `None` once it is over). It is part of
    /// the state from then on, so a manager opened later or `guise status` sees it too.
    fn warning(&self, message: Option<String>) {
        if let Some(m) = &message {
            log_warn!("{m}");
        }
        let snapshot = {
            let mut c = self.current.lock().expect("state");
            c.warning.clone_from(&message);
            c.clone()
        };
        let _ = self.events.send(SupEvent::Warning { message });
        self.publish(snapshot);
    }
}

async fn main_async(data: DataDir, id: String, urls: Vec<String>) -> i32 {
    if !store::is_valid_id(&id) {
        eprintln!("invalid profile id");
        return EXIT_FAILED;
    }
    let _ = std::fs::create_dir_all(data.run_dir(&id));
    util::init_log(&data.supervisor_log(&id));
    let lock = match store::try_lock_file(&data.lock_file(&id)) {
        Ok(Some(f)) => f,
        Ok(None) => {
            // Already running: bring it forward instead.
            let _ = ipc::request(&data, &id, &SupCommand::Focus).await;
            return EXIT_ALREADY_RUNNING;
        }
        Err(e) => {
            log_error!("could not lock profile: {e}");
            return EXIT_FAILED;
        }
    };
    log_info!("supervisor {} starting for profile {id}", env!("CARGO_PKG_VERSION"));

    let (events, _) = broadcast::channel::<SupEvent>(128);
    let pid = std::process::id();
    let started_at = util::now();
    let initial = SupEvent::State { state: RunState::Starting, pid, browser_pid: None, version: None, started_at, error: None, warning: None };
    let (state_tx, state_rx) = watch::channel(initial);
    let shared = Shared { events: events.clone(), state: state_tx, data: data.clone(), id: id.clone(), pid, started_at, current: Default::default() };
    shared.set_state(RunState::Starting, None, None, None);

    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel::<SupCommand>();
    let endpoint = ipc::supervisor_endpoint(&data, &id);
    let listener = match ipc::Listener::bind(&endpoint) {
        Ok(l) => Some(l),
        Err(e) => {
            log_error!("could not listen on {endpoint}: {e}");
            None
        }
    };
    if let Some(mut listener) = listener {
        let events = events.clone();
        tokio::spawn(async move {
            loop {
                match listener.accept().await {
                    Ok(conn) => {
                        tokio::spawn(serve_client(conn, events.subscribe(), state_rx.clone(), cmd_tx.clone()));
                    }
                    Err(e) => {
                        log_warn!("accept: {e}");
                        tokio::time::sleep(Duration::from_millis(200)).await;
                    }
                }
            }
        });
    }
    // Let the manager know, in case this profile was started from the command line.
    {
        let manager = ipc::manager_endpoint(&data);
        let id = id.clone();
        tokio::spawn(async move {
            if let Ok(conn) = ipc::connect(&manager).await {
                let (_, mut w) = Channel::new(conn).split();
                let _ = w.send(&ipc::ManagerCommand::Started { id }).await;
            }
        });
    }

    let code = match supervise(&shared, cmd_rx, urls).await {
        Ok((code, error)) => {
            update_stats(&data, &id, |s| {
                s.last_exit_at = util::now();
                s.last_error = error;
            });
            code
        }
        Err((code, message)) => {
            log_error!("{message}");
            shared.set_state(RunState::Exited, None, None, Some(message.clone()));
            update_stats(&data, &id, |s| {
                s.last_exit_at = util::now();
                s.last_error = Some(message);
            });
            // Give connected clients a moment to read the final state.
            tokio::time::sleep(Duration::from_millis(250)).await;
            code
        }
    };
    log_info!("supervisor exiting with {code}");
    drop(lock);
    code
}

async fn serve_client(
    conn: Box<dyn ipc::Conn>,
    mut events: broadcast::Receiver<SupEvent>,
    state: watch::Receiver<SupEvent>,
    cmds: mpsc::UnboundedSender<SupCommand>,
) {
    let (mut r, mut w) = Channel::new(conn).split();
    let snapshot = state.borrow().clone();
    if w.send(&snapshot).await.is_err() {
        return;
    }
    loop {
        tokio::select! {
            ev = events.recv() => match ev {
                Ok(e) => { if w.send(&e).await.is_err() { return; } }
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    let snapshot = state.borrow().clone();
                    if w.send(&snapshot).await.is_err() { return; }
                }
                Err(broadcast::error::RecvError::Closed) => return,
            },
            cmd = r.recv::<SupCommand>() => match cmd {
                Some(SupCommand::Status) => {
                    let snapshot = state.borrow().clone();
                    if w.send(&snapshot).await.is_err() { return; }
                }
                Some(c) => { let _ = cmds.send(c); }
                None => return,
            },
        }
    }
}

/// Header-ready overrides for a profile that claims another operating system.
struct UaOverride {
    user_agent: String,
    accept_language: Option<String>,
    platform: String,
    metadata: Value,
}

impl UaOverride {
    fn params(&self) -> Value {
        let mut v = json!({ "userAgent": self.user_agent, "platform": self.platform, "userAgentMetadata": self.metadata });
        if let Some(al) = &self.accept_language {
            v["acceptLanguage"] = json!(al);
        }
        v
    }
}

/// The remembered location of `proxy`, if it was looked up before.
fn cached_geo(data: &DataDir, id: &str, proxy: &ProxyConfig) -> Option<GeoCache> {
    store::read_json::<GeoCache>(&data.geo_cache_file(id)).ok().filter(|c| c.key == proxy.cache_key() && !c.geo.ip.is_empty())
}

fn save_geo(data: &DataDir, id: &str, proxy: &ProxyConfig, geo: &GeoInfo) {
    let _ = store::write_json(&data.geo_cache_file(id), &GeoCache { key: proxy.cache_key(), at: util::now(), geo: geo.clone() });
}

/// What to tell the user when the proxy can't be used at all.
fn proxy_failure(kind: proxy::ProxyErrorKind, message: &str) -> String {
    let message = message.trim_end_matches('.');
    let why = match kind {
        proxy::ProxyErrorKind::Timeout => "The proxy did not answer in time".to_string(),
        _ => message.to_string(),
    };
    format!("{why}. Pages would not load, so the browser was not started. Check the proxy on the profile's Proxy tab.")
}

/// Open one tunnel through the proxy, to catch a dead proxy or a wrong password before the
/// browser starts. A proxy that answers but can't reach this one site is not treated as broken.
async fn check_proxy(p: &ProxyConfig, provider: GeoProvider) -> Result<(), (i32, String)> {
    let host = match provider {
        GeoProvider::IpInfo => "ipinfo.io",
        GeoProvider::IpApiCo => "ipapi.co",
        GeoProvider::Off => "www.gstatic.com",
        _ => "ipwho.is",
    };
    match proxy::connect(Some(p), host, 443, Duration::from_secs(8)).await {
        Ok(_) => Ok(()),
        Err(e) if e.kind == proxy::ProxyErrorKind::Refused => {
            log_warn!("proxy check: {e}");
            Ok(())
        }
        Err(e) => Err((EXIT_PROXY, proxy_failure(e.kind, &e.message))),
    }
}

/// What to tell the user about how the browser ended, if anything. `stopping` is true when the
/// stop was asked for (from Guise or by the system).
fn describe_exit(exit: Option<cdp::Exit>, stopping: bool, hung: bool) -> Option<String> {
    if stopping {
        return None;
    }
    if hung {
        return Some("The browser stopped responding and was closed.".into());
    }
    let exit = exit?;
    #[cfg(unix)]
    if let Some(sig) = exit.signal {
        return match sig {
            // Asked to quit, by the system or from a terminal.
            libc::SIGTERM | libc::SIGINT | libc::SIGHUP => None,
            libc::SIGKILL => Some("The browser was force-quit.".into()),
            s => Some(format!("The browser crashed ({}).", signal_name(s))),
        };
    }
    match exit.code {
        // Chromium exits with 15 or 143 after SIGTERM, and with 0 from the menu.
        None | Some(0) | Some(15) | Some(143) => None,
        Some(c) if (c as u32) >= 0xC000_0000 => Some(format!("The browser crashed (error 0x{:08X}).", c as u32)),
        Some(c) => Some(format!("The browser closed unexpectedly (exit code {c}).")),
    }
}

#[cfg(unix)]
fn signal_name(sig: i32) -> String {
    let name = match sig {
        libc::SIGSEGV => "SIGSEGV",
        libc::SIGBUS => "SIGBUS",
        libc::SIGABRT => "SIGABRT",
        libc::SIGILL => "SIGILL",
        libc::SIGFPE => "SIGFPE",
        libc::SIGTRAP => "SIGTRAP",
        _ => return format!("signal {sig}"),
    };
    format!("{name}, signal {sig}")
}

fn exit_text(exit: Option<cdp::Exit>) -> String {
    match exit {
        Some(cdp::Exit { signal: Some(s), .. }) => format!("signal {s}"),
        Some(cdp::Exit { code: Some(c), .. }) => format!("exit code {c}"),
        _ => "no exit code".into(),
    }
}

async fn supervise(
    shared: &Shared,
    mut cmd_rx: mpsc::UnboundedReceiver<SupCommand>,
    urls: Vec<String>,
) -> Result<(i32, Option<String>), (i32, String)> {
    let data = &shared.data;
    let id = &shared.id;
    let store = Store::open(data.clone()).map_err(|e| (EXIT_FAILED, format!("Could not open the data folder: {e}")))?;
    let profile = store.load_profile(id).map_err(|e| (EXIT_FAILED, format!("Could not read the profile: {e}")))?;
    let settings = store.load_settings();
    let saved = store.load_proxies();
    let mut host = store.load_host().unwrap_or_default();
    let fp = profile.fingerprint.clone();
    // A screen of its own needs this computer's; the manager records it, and so does this when the
    // system can tell (a folder used only from the command line).
    if host.screen_width == 0
        && let Some((w, h, scale)) = util::main_screen()
    {
        host.screen_width = w;
        host.screen_height = h;
        if host.device_pixel_ratio <= 0.0 {
            host.device_pixel_ratio = scale;
        }
        let _ = store.save_host(&host);
    }

    update_stats(data, id, |s| {
        s.last_opened_at = util::now();
        s.open_count = s.open_count.saturating_add(1);
    });

    let found = engine::discover(&[data.engines_dir()]);
    let preferred = profile.engine.as_deref().or(settings.default_engine.as_deref());
    let engine = engine::choose(preferred, &found)
        .ok_or((EXIT_NO_ENGINE, "No Chrome, Chromium, Edge or Brave was found. Install one, or choose a browser in Settings.".to_string()))?;
    log_info!("engine: {} ({})", engine.label(), engine.path.display());
    if let Some(v) = &engine.version {
        net::set_browser_version(v);
    }

    let proxy_cfg = store.resolve_proxy(&profile, &saved);
    if matches!(profile.proxy, ProxySetting::Saved { .. }) && proxy_cfg.is_none() {
        return Err((EXIT_FAILED, "The saved proxy this profile uses no longer exists. Choose another one.".into()));
    }

    // Where the proxy exits, for "automatic" time zone, language and location. A proxy that
    // can't be used at all stops the launch here: every page would only show an error.
    let wants_geo = (fp.timezone == TimezoneSetting::Auto || fp.locale == LocaleSetting::Auto || fp.geolocation == GeoSetting::Auto)
        && settings.geo_provider != GeoProvider::Off;
    let mut geo: Option<GeoInfo> = None;
    let mut refresh_geo = false;
    if let Some(p) = &proxy_cfg {
        match cached_geo(data, id, p).filter(|_| wants_geo) {
            Some(c) => {
                check_proxy(p, settings.geo_provider).await?;
                refresh_geo = util::now() - c.at > GEO_REFRESH_SECS;
                geo = Some(c.geo);
            }
            None if wants_geo => match net::lookup_geo(Some(p), settings.geo_provider, Duration::from_secs(8)).await {
                Ok((g, _)) => {
                    save_geo(data, id, p, &g);
                    geo = Some(g);
                }
                Err(e) => match e.proxy {
                    Some(kind) => return Err((EXIT_PROXY, proxy_failure(kind, &e.message))),
                    None => shared
                        .notice(true, format!("Couldn't find the proxy's location ({e}). Time zone and language follow this computer this time.")),
                },
            },
            None => check_proxy(p, settings.geo_provider).await?,
        }
    }

    let timezone = match &fp.timezone {
        TimezoneSetting::Custom(tz) if !tz.trim().is_empty() => Some(tz.trim().to_string()),
        TimezoneSetting::Auto => geo.as_ref().map(|g| g.timezone.clone()).filter(|t| !t.is_empty()),
        _ => None,
    };
    let languages: Option<Vec<String>> = match &fp.locale {
        LocaleSetting::Custom(list) if !list.is_empty() => Some(geo::expand_languages(list)),
        LocaleSetting::Auto => geo.as_ref().filter(|g| !g.country_code.is_empty()).map(|g| geo::languages_for_country(&g.country_code)),
        _ => None,
    };
    let geolocation: Option<(f64, f64, f64)> = match &fp.geolocation {
        GeoSetting::Custom { latitude, longitude, accuracy } => Some((*latitude, *longitude, accuracy.max(1.0))),
        GeoSetting::Auto => geo.as_ref().map(|g| {
            // Not the exact centre the look-up service reports: shift by up to ~2 km, fixed per profile.
            let mut rng = fingerprint::SeedRng::new(fp.seed, "geo");
            let dlat = (rng.below(2000) as f64 - 1000.0) / 55_000.0;
            let dlon = (rng.below(2000) as f64 - 1000.0) / 55_000.0;
            (g.latitude + dlat, g.longitude + dlon, 30.0 + rng.below(70) as f64)
        }),
        _ => None,
    };

    let bridge = match &proxy_cfg {
        Some(p) if proxy::needs_bridge(p) => {
            Some(proxy::start_bridge(p.clone()).await.map_err(|e| (EXIT_FAILED, format!("Could not start the proxy bridge: {e}")))?)
        }
        _ => None,
    };
    let proxy_arg = bridge.as_ref().map(|b| b.proxy_arg()).or_else(|| proxy_cfg.as_ref().map(proxy::chromium_proxy_arg));

    let user_data_dir = data.browser_dir(id);
    let resolved = Resolved {
        proxy_arg,
        timezone: timezone.clone(),
        languages: languages.clone(),
        webrtc_policy: launch::webrtc_policy(fp.webrtc, proxy_cfg.is_some()),
        restore_session: profile.startup == Startup::Restore && launch::has_session(&user_data_dir),
    };
    launch::prepare_user_data(&user_data_dir, &profile, &resolved).map_err(|e| (EXIT_FAILED, format!("Could not prepare the browser data: {e}")))?;
    let spec = launch::build(&profile, &settings, &engine.path, &user_data_dir, &resolved);

    let (process, cdp, mut events, mut exit_rx) = cdp::spawn(&spec).map_err(|e| (EXIT_FAILED, format!("Could not start {}: {e}", engine.name)))?;
    log_info!("browser started, pid {}", process.pid);

    // Before anything else: every new page, frame and worker waits for us before it runs.
    cdp.send(
        "Target.setAutoAttach",
        json!({
            "autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true,
            "filter": [{"type": "browser", "exclude": true}, {"type": "tab", "exclude": true}, {"type": "browser_ui", "exclude": true}, {}],
        }),
        None,
    );
    let version = tokio::select! {
        v = tokio::time::timeout(Duration::from_secs(30), cdp.call("Browser.getVersion", json!({}), None)) => v,
        exit = &mut exit_rx => {
            return Err((EXIT_FAILED, format!("{} closed while starting ({}). Another copy may be using this profile.", engine.name, exit_text(exit.ok()))));
        }
    };
    let version = match version {
        Ok(Ok(v)) => v,
        _ => {
            process.kill();
            return Err((EXIT_FAILED, format!("{} did not respond while starting.", engine.name)));
        }
    };
    let product = version.get("product").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let full_version = product.rsplit('/').next().unwrap_or("").to_string();
    log_info!("connected: {product}");

    // First launch on this computer: learn the GPU vendor so "automatic" WebGL stays plausible.
    if host.gpu_renderer.is_empty()
        && let Ok(Ok(info)) = tokio::time::timeout(Duration::from_secs(4), cdp.call("SystemInfo.getInfo", json!({}), None)).await
        && let Some(dev) = info.pointer("/gpu/devices/0")
    {
        host.gpu_vendor = dev.get("vendorString").and_then(|v| v.as_str()).unwrap_or("").to_string();
        host.gpu_renderer = dev.get("deviceString").and_then(|v| v.as_str()).unwrap_or("").to_string();
        host.engine_path = engine.path.to_string_lossy().into_owned();
        host.engine_version = full_version.clone();
        host.probed_at = util::now();
        let _ = store.save_host(&host);
        log_info!("host GPU: {}", host.gpu_renderer);
    }

    let ua_override = if fp.os != OsChoice::Host {
        let major: u32 = full_version.split('.').next().and_then(|m| m.parse().ok()).unwrap_or(0);
        let arch = if fp.os == OsChoice::Mac && !host.gpu_renderer.to_lowercase().contains("intel") { "arm" } else { "x86" };
        let platform_version = if fp.platform_version.is_empty() { ua::platform_versions(fp.os)[0].to_string() } else { fp.platform_version.clone() };
        Some(UaOverride {
            user_agent: ua::user_agent(fp.os, major, engine.brand),
            // A plain list: the browser adds the weights itself, in the header only.
            accept_language: languages.as_ref().map(|l| l.join(",")),
            platform: ua::navigator_platform(fp.os).to_string(),
            metadata: ua::metadata(fp.os, &platform_version, arch, &full_version, engine.brand),
        })
    } else {
        None
    };

    let facts = fingerprint::HostFacts::from_host(&host, Some(&full_version));
    let cfg = PayloadConfig::build(&fp, &facts, ua_override.as_ref().map(|u| u.user_agent.clone()));
    let setup = std::sync::Arc::new(Setup {
        page_script: fingerprint::page_script(&cfg),
        worker_script: fingerprint::worker_script(&cfg),
        ua: ua_override,
        timezone_override: if cfg!(windows) { timezone.clone() } else { None },
        locale_override: if fp.ui_language { None } else { languages.as_ref().and_then(|l| l.first().cloned()) },
        geolocation,
        screen: fingerprint::resolve_screen(&fp, &facts),
    });
    let mut ctx = Targets {
        cdp: cdp.clone(),
        setup,
        startup_urls: match &profile.startup {
            Startup::Urls(urls) => urls.iter().map(|u| normalize_url(u)).filter(|u| !u.is_empty()).collect(),
            _ => Vec::new(),
        },
        queued_urls: std::collections::VecDeque::new(),
        pages: HashMap::new(),
        page_order: Vec::new(),
        workers: HashMap::new(),
        launched: Instant::now(),
        restoring: resolved.restore_session,
    };
    // Pages asked for at launch: in the first tab, unless a session comes back (then in new tabs).
    let asked: Vec<String> = urls.iter().map(|u| normalize_url(u)).filter(|u| !u.is_empty()).collect();
    if resolved.restore_session {
        for u in &asked {
            ctx.open(u);
        }
    } else if !asked.is_empty() {
        let mut first = asked;
        first.append(&mut ctx.startup_urls);
        ctx.startup_urls = first;
    }

    shared.set_state(RunState::Running, Some(process.pid), Some(product.clone()), None);
    if let Some(g) = &geo {
        let _ = shared.events.send(SupEvent::Geo { geo: g.clone() });
        update_stats(data, id, |s| s.last_geo = Some(g.clone()));
    }

    // A remembered location is used for a fast start; an old one is checked again in the background.
    let (geo_tx, mut geo_rx) = mpsc::channel::<GeoInfo>(1);
    if refresh_geo && let Some(p) = proxy_cfg.clone() {
        let provider = settings.geo_provider;
        tokio::spawn(async move {
            if let Ok((g, _)) = net::lookup_geo(Some(&p), provider, Duration::from_secs(12)).await {
                let _ = geo_tx.send(g).await;
            }
        });
    }

    let mut stop_deadline: Option<Instant> = None;
    let mut hung = false;
    let mut escalation = 0u8;
    // Proxy failures seen through the bridge, and whether the user has been told.
    let mut seen_failures = 0u64;
    let mut seen_successes = 0u64;
    let mut warned = false;
    let mut last_stats = (u32::MAX, 0u64, 0u64);
    let mut stats_tick = tokio::time::interval(Duration::from_secs(5));
    stats_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut sigterm = shutdown_signal();
    let exit_code = loop {
        let timer = async {
            match stop_deadline {
                Some(d) => tokio::time::sleep_until(tokio::time::Instant::from_std(d)).await,
                None => std::future::pending::<()>().await,
            }
        };
        tokio::select! {
            ev = events.recv() => match ev {
                Some(ev) => ctx.handle(ev),
                None => {
                    // The pipe closed: the browser is exiting. Wait for the process itself.
                    match tokio::time::timeout(Duration::from_secs(10), &mut exit_rx).await {
                        Ok(exit) => break exit.ok(),
                        Err(_) => {
                            log_warn!("browser closed its connection but did not exit; ending it");
                            process.kill();
                            hung = true;
                            break tokio::time::timeout(Duration::from_secs(5), &mut exit_rx).await.ok().and_then(|e| e.ok());
                        }
                    }
                }
            },
            cmd = cmd_rx.recv() => match cmd {
                Some(SupCommand::Stop) => {
                    if stop_deadline.is_none() {
                        shared.set_state(RunState::Stopping, Some(process.pid), Some(product.clone()), None);
                        cdp.send("Browser.close", json!({}), None);
                        stop_deadline = Some(Instant::now() + Duration::from_secs(8));
                    }
                }
                Some(SupCommand::Focus) => ctx.focus(),
                Some(SupCommand::OpenUrl { url }) => { let u = normalize_url(&url); ctx.open(&u) }
                Some(SupCommand::Tabs) => {
                    let cdp = cdp.clone();
                    let events = shared.events.clone();
                    tokio::spawn(async move {
                        if let Ok(v) = cdp.call("Target.getTargets", json!({}), None).await {
                            let tabs = v
                                .get("targetInfos")
                                .and_then(|t| t.as_array())
                                .map(|list| {
                                    list.iter()
                                        .filter(|t| t.get("type").and_then(|x| x.as_str()) == Some("page"))
                                        .map(|t| ipc::TabInfo {
                                            title: t.get("title").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                                            url: t.get("url").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                                        })
                                        .collect()
                                })
                                .unwrap_or_default();
                            let _ = events.send(SupEvent::Tabs { tabs });
                        }
                    });
                }
                Some(SupCommand::Status) | None => {}
            },
            exit = &mut exit_rx => break exit.ok(),
            _ = timer => {
                escalation += 1;
                if escalation == 1 {
                    log_warn!("browser did not close in time; asking the process to quit");
                    process.terminate();
                    stop_deadline = Some(Instant::now() + Duration::from_secs(4));
                } else {
                    log_warn!("browser still running; ending it");
                    process.kill();
                    stop_deadline = Some(Instant::now() + Duration::from_secs(30));
                }
            },
            Some(g) = geo_rx.recv() => {
                if let Some(old) = &geo
                    && (old.country_code != g.country_code || old.timezone != g.timezone) {
                        shared.notice(true, format!(
                            "The proxy now exits in {} ({}). Restart the profile to match its time zone and language.",
                            if g.country.is_empty() { &g.country_code } else { &g.country }, g.timezone));
                    }
                if let Some(p) = &proxy_cfg {
                    save_geo(data, id, p, &g);
                }
                update_stats(data, id, |s| s.last_geo = Some(g.clone()));
                let _ = shared.events.send(SupEvent::Geo { geo: g });
            },
            _ = stats_tick.tick() => {
                use std::sync::atomic::Ordering::Relaxed;
                let (up, down) = bridge.as_ref().map(|b| (b.stats.bytes_up.load(Relaxed), b.stats.bytes_down.load(Relaxed))).unwrap_or((0, 0));
                if let Some(b) = &bridge {
                    // Tell the user once when the proxy starts failing (its latest connections failed),
                    // and again when a connection works again.
                    let failures = b.stats.failures.load(Relaxed);
                    let successes = b.stats.successes.load(Relaxed);
                    let failing = b.stats.streak.load(Relaxed) > 0;
                    if failing && failures > seen_failures && !warned {
                        warned = true;
                        shared.warning(Some(format!("The proxy stopped working: {}. Pages won't load until it's back.", b.stats.last_error().trim_end_matches('.'))));
                    } else if warned && !failing && successes > seen_successes {
                        warned = false;
                        shared.warning(None);
                    }
                    seen_failures = failures;
                    seen_successes = successes;
                }
                // Only when something changed: each event wakes every manager that is open.
                let now = (ctx.pages.len() as u32, up, down);
                if now != last_stats {
                    last_stats = now;
                    let _ = shared.events.send(SupEvent::Stats { pages: now.0, bytes_up: up, bytes_down: down });
                }
            },
            _ = &mut sigterm => {
                if stop_deadline.is_none() {
                    log_info!("asked to stop by the system");
                    cdp.send("Browser.close", json!({}), None);
                    stop_deadline = Some(Instant::now() + Duration::from_secs(8));
                }
            },
        }
    };
    drop(bridge);
    let error = describe_exit(exit_code, stop_deadline.is_some(), hung);
    log_info!("browser exited ({})", exit_text(exit_code));
    shared.set_state(RunState::Exited, None, Some(product), error.clone());
    tokio::time::sleep(Duration::from_millis(150)).await;
    Ok((EXIT_OK, error))
}

fn shutdown_signal() -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        match (signal(SignalKind::terminate()), signal(SignalKind::interrupt())) {
            (Ok(mut term), Ok(mut int)) => Box::pin(async move {
                tokio::select! {
                    _ = term.recv() => {}
                    _ = int.recv() => {}
                }
            }),
            _ => Box::pin(std::future::pending()),
        }
    }
    #[cfg(not(unix))]
    {
        Box::pin(async {
            let _ = tokio::signal::ctrl_c().await;
        })
    }
}

/// Add a scheme to bare host names; leave anything else alone.
pub fn normalize_url(u: &str) -> String {
    let u = u.trim();
    if u.is_empty() {
        return String::new();
    }
    if u.contains("://") || u.starts_with("about:") || u.starts_with("chrome:") || u.starts_with("data:") || u.starts_with("file:") {
        u.to_string()
    } else {
        format!("https://{u}")
    }
}

/// What every new target gets before it may run.
struct Setup {
    page_script: String,
    worker_script: String,
    ua: Option<UaOverride>,
    timezone_override: Option<String>,
    locale_override: Option<String>,
    geolocation: Option<(f64, f64, f64)>,
    /// The profile's own screen size, set natively so CSS media queries agree.
    screen: Option<(u32, u32)>,
}

/// Live targets and how to prepare new ones.
struct Targets {
    cdp: Cdp,
    setup: std::sync::Arc<Setup>,
    /// Pages to open once the first tab is ready (Startup::Urls).
    startup_urls: Vec<String>,
    /// URLs waiting for a blank tab we created; a tab is opened blank and navigated after its
    /// identity is in place, so that even its first request is made by the disguised browser.
    queued_urls: std::collections::VecDeque<String>,
    /// targetId -> sessionId of top-level pages.
    pages: HashMap<String, String>,
    page_order: Vec<String>,
    /// targetId -> sessionId of workers that have their identity. The browser can attach one
    /// worker several times (once for each page it serves); it is set up once.
    workers: HashMap<String, String>,
    launched: Instant,
    /// The browser was asked to bring back its last session.
    restoring: bool,
}

impl Targets {
    fn handle(&mut self, ev: Event) {
        match ev.method.as_str() {
            "Target.attachedToTarget" => self.attached(&ev.params, ev.session_id.as_deref()),
            "Target.detachedFromTarget" => {
                if let Some(sid) = ev.params.get("sessionId").and_then(|s| s.as_str()) {
                    self.workers.retain(|_, s| s.as_str() != sid);
                }
                if let Some(tid) = ev.params.get("targetId").and_then(|t| t.as_str()) {
                    self.pages.remove(tid);
                    self.page_order.retain(|t| t != tid);
                } else if let Some(sid) = ev.params.get("sessionId").and_then(|s| s.as_str()) {
                    let gone: Vec<String> = self.pages.iter().filter(|(_, s)| s.as_str() == sid).map(|(t, _)| t.clone()).collect();
                    for t in gone {
                        self.pages.remove(&t);
                        self.page_order.retain(|x| x != &t);
                    }
                }
            }
            "Target.targetInfoChanged" => {}
            _ => {}
        }
    }

    fn attached(&mut self, params: &Value, parent: Option<&str>) {
        let Some(session) = params.get("sessionId").and_then(|s| s.as_str()).map(|s| s.to_string()) else { return };
        let info = params.get("targetInfo").cloned().unwrap_or(Value::Null);
        let kind = info.get("type").and_then(|t| t.as_str()).unwrap_or("").to_string();
        let url = info.get("url").and_then(|t| t.as_str()).unwrap_or("").to_string();
        let target_id = info.get("targetId").and_then(|t| t.as_str()).unwrap_or("").to_string();
        let waiting = params.get("waitingForDebugger").and_then(|w| w.as_bool()).unwrap_or(false);
        let parent = parent.map(|p| p.to_string());
        let cdp = self.cdp.clone();
        let setup = self.setup.clone();
        match kind.as_str() {
            "page" | "iframe" => {
                let top_level = kind == "page" && parent.is_none();
                // Decide where this tab should go once it is ready.
                let mut navigate_to: Option<String> = None;
                let mut also_open: Vec<String> = Vec::new();
                let mut activate = false;
                if top_level {
                    self.pages.insert(target_id.clone(), session.clone());
                    self.page_order.push(target_id.clone());
                    let blank = url == "about:blank" || url.is_empty();
                    if blank && waiting {
                        navigate_to = self.queued_urls.pop_front();
                        // A page opened on request comes to the front, with its window.
                        activate = navigate_to.is_some();
                    }
                    if navigate_to.is_none() && !self.startup_urls.is_empty() && (url.starts_with("chrome://new") || blank) {
                        let mut urls = std::mem::take(&mut self.startup_urls);
                        navigate_to = Some(urls.remove(0));
                        also_open = urls;
                    }
                }
                let reload = !waiting
                    && kind == "page"
                    && self.launched.elapsed() < Duration::from_secs(10)
                    && url.starts_with("http")
                    && navigate_to.is_none();
                for u in &also_open {
                    self.open(u);
                }
                // Every command is written at once, in order, and a session handles its commands
                // in that order. A target is resumed only once its renderer has applied all of
                // them: a page about to load in a new renderer inherits only what the current one
                // has already applied. The exception is a tab brought back from the last session:
                // it is paused before it has a renderer, and a renderer only answers once it runs,
                // so it isn't waited for; its renderer receives the commands before its first
                // document. A timeout only shortens the wait: nothing is ever left unsent.
                let restored = self.restoring
                    && top_level
                    && waiting
                    && !(url == "about:blank" || url.is_empty())
                    && self.launched.elapsed() < Duration::from_secs(30);
                tokio::spawn(async move {
                    let s = Some(session.as_str());
                    let mut replies = Vec::with_capacity(8);
                    // Page events are needed for new-document scripts to run on later navigations.
                    replies.push(cdp.request("Page.enable", json!({}), s));
                    // A paused target may already have its first document: run the script in it
                    // right away (its own scripts are still on hold) and in every later one.
                    replies.push(cdp.request(
                        "Page.addScriptToEvaluateOnNewDocument",
                        json!({ "source": setup.page_script, "runImmediately": waiting }),
                        s,
                    ));
                    if let Some(ua) = &setup.ua {
                        replies.push(cdp.request("Emulation.setUserAgentOverride", ua.params(), s));
                    }
                    if let Some(tz) = &setup.timezone_override {
                        replies.push(cdp.request("Emulation.setTimezoneOverride", json!({ "timezoneId": tz }), s));
                    }
                    if let Some(locale) = &setup.locale_override {
                        replies.push(cdp.request("Emulation.setLocaleOverride", json!({ "locale": locale }), s));
                    }
                    if let Some((lat, lon, acc)) = setup.geolocation {
                        replies.push(cdp.request(
                            "Emulation.setGeolocationOverride",
                            json!({ "latitude": lat, "longitude": lon, "accuracy": acc }),
                            s,
                        ));
                    }
                    if let Some((w, h)) = setup.screen {
                        replies.push(cdp.request(
                            "Emulation.setDeviceMetricsOverride",
                            json!({ "width": 0, "height": 0, "deviceScaleFactor": 0, "mobile": false, "screenWidth": w, "screenHeight": h }),
                            s,
                        ));
                    }
                    replies.push(cdp.request(
                        "Target.setAutoAttach",
                        json!({ "autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true }),
                        s,
                    ));
                    if restored {
                        drop(replies);
                    } else {
                        let all = async {
                            for r in replies {
                                let _ = r.await;
                            }
                        };
                        if tokio::time::timeout(Duration::from_secs(10), all).await.is_err() {
                            log_warn!("a {kind} did not confirm its setup in time; letting it continue");
                        }
                    }
                    if waiting {
                        cdp.send("Runtime.runIfWaitingForDebugger", json!({}), s);
                    }
                    if let Some(u) = navigate_to {
                        cdp.send("Page.navigate", json!({ "url": u }), s);
                        if activate {
                            cdp.send("Target.activateTarget", json!({ "targetId": target_id }), None);
                        }
                    } else if reload {
                        // Started loading before we attached: load it again with the identity in place.
                        cdp.send("Page.reload", json!({}), s);
                    }
                });
            }
            "worker" | "shared_worker" | "service_worker" => {
                let web = url.starts_with("http") || url.starts_with("blob:") || url.starts_with("data:");
                if web && !target_id.is_empty() && self.workers.get(&target_id).is_some_and(|s| *s != session) {
                    // Already set up through another session: let this one go.
                    cdp.send("Runtime.runIfWaitingForDebugger", json!({}), Some(&session));
                    cdp.send("Target.detachFromTarget", json!({ "sessionId": session }), parent.as_deref());
                    return;
                }
                if web && !target_id.is_empty() {
                    self.workers.insert(target_id.clone(), session.clone());
                }
                tokio::spawn(async move {
                    let s = Some(session.as_str());
                    if web {
                        // Workers can start workers of their own: hold those too.
                        let mut replies = vec![cdp.request(
                            "Target.setAutoAttach",
                            json!({ "autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true }),
                            s,
                        )];
                        // A shared or service worker answers this only once it runs; it runs the
                        // script before its own (commands on a session are handled in order), so
                        // only a dedicated worker is waited for.
                        let script = cdp.request("Runtime.evaluate", json!({ "expression": setup.worker_script, "silent": true }), s);
                        if kind == "worker" {
                            replies.push(script);
                        }
                        if let Some(ua) = &setup.ua
                            && kind != "worker"
                        {
                            replies.push(cdp.request("Network.setUserAgentOverride", ua.params(), s));
                        }
                        let all = async {
                            for r in replies {
                                let _ = r.await;
                            }
                        };
                        if tokio::time::timeout(Duration::from_secs(10), all).await.is_err() {
                            log_warn!("a {kind} did not confirm its setup in time; letting it continue");
                        }
                    }
                    cdp.send("Runtime.runIfWaitingForDebugger", json!({}), s);
                    if !web {
                        cdp.send("Target.detachFromTarget", json!({ "sessionId": session }), parent.as_deref());
                    }
                });
            }
            _ => {
                cdp.send("Runtime.runIfWaitingForDebugger", json!({}), Some(&session));
                cdp.send("Target.detachFromTarget", json!({ "sessionId": session }), parent.as_deref());
            }
        }
    }

    fn focus(&mut self) {
        if !self.queued_urls.is_empty() {
            // A page is about to open; it comes to the front by itself once it is ready.
            return;
        }
        if let Some(t) = self.page_order.last() {
            self.cdp.send("Target.activateTarget", json!({ "targetId": t }), None);
        } else {
            self.cdp.send("Target.createTarget", json!({ "url": "about:blank", "newWindow": true }), None);
        }
    }

    /// Open `url` in a new tab: blank first, navigated once the identity is in place.
    fn open(&mut self, url: &str) {
        if url.is_empty() {
            return;
        }
        self.queued_urls.push_back(url.to_string());
        self.cdp.send("Target.createTarget", json!({ "url": "about:blank" }), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn urls() {
        assert_eq!(normalize_url("example.com"), "https://example.com");
        assert_eq!(normalize_url(" http://a.b "), "http://a.b");
        assert_eq!(normalize_url("about:blank"), "about:blank");
        assert_eq!(normalize_url(""), "");
    }
}
