//! The command line: scripting access to everything the manager does.

use std::path::PathBuf;
use std::time::Duration;

use guise_core::ipc::{self, RunState, SupCommand, SupEvent};
use guise_core::model::*;
use guise_core::{DataDir, Store, engine, fingerprint, proxy, store, supervisor};

/// `println!` that ends quietly when the reader goes away (`guise list | head -1`).
macro_rules! out {
    ($($t:tt)*) => {{
        use std::io::Write as _;
        if writeln!(std::io::stdout().lock(), $($t)*).is_err() {
            std::process::exit(0);
        }
    }};
}

pub const HELP: &str = "\
Guise: isolated, persistent browser profiles, each with its own fingerprint and proxy.

Usage:
  guise                               open the manager
  guise list [--json]                 list profiles
  guise create <name> [options]       create a profile
      --proxy <url>                   e.g. socks5://user:pass@host:1080 or host:port:user:pass
                                      (--proxy - reads it from standard input, out of sight of ps)
      --os <host|windows|mac|linux>   operating system to present (default: this computer's)
      --url <url>                     open this page on start (repeatable)
      --group <name>                  put the profile in a group (created if needed)
  guise launch <name|id>... [--url <url>]
                                      start profiles (or bring them forward)
  guise stop <name|id> | --all        stop running profiles
  guise status [<name|id>]            show what is running, and runs that ended in an error
  guise tabs <name|id>                list the open tabs of a running profile
  guise delete <name|id> --yes        delete a profile and its browser data
  guise doctor                        check browsers, data folder and settings
  guise demo                          fill the data folder with sample profiles (try it with --data-dir)
  guise --version

Options for every command:
  --data-dir <path>                   use another data folder (or set GUISE_DATA_DIR)
";

pub struct Args {
    pub data: DataDir,
    pub rest: Vec<String>,
}

pub fn parse_global(argv: Vec<String>) -> Args {
    let mut data = None;
    let mut rest = Vec::new();
    let mut it = argv.into_iter();
    while let Some(a) = it.next() {
        if a == "--data-dir" {
            data = it.next().map(PathBuf::from);
        } else if let Some(v) = a.strip_prefix("--data-dir=") {
            data = Some(PathBuf::from(v));
        } else {
            rest.push(a);
        }
    }
    Args { data: data.map(DataDir::new).unwrap_or_else(DataDir::from_env), rest }
}

fn flag(rest: &[String], name: &str) -> bool {
    rest.iter().any(|a| a == name)
}

fn values(rest: &[String], name: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < rest.len() {
        if rest[i] == name {
            if let Some(v) = rest.get(i + 1) {
                out.push(v.clone());
            }
            i += 2;
        } else if let Some(v) = rest[i].strip_prefix(&format!("{name}=")) {
            out.push(v.to_string());
            i += 1;
        } else {
            i += 1;
        }
    }
    out
}

fn positional(rest: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < rest.len() {
        let a = &rest[i];
        if a.starts_with("--") {
            if !a.contains('=') && !matches!(a.as_str(), "--json" | "--all" | "--yes") {
                i += 1; // skip the value
            }
        } else {
            out.push(a.clone());
        }
        i += 1;
    }
    out
}

fn find(store: &Store, key: &str) -> Result<Profile, String> {
    let all = store.load_profiles();
    if let Some(p) = all.iter().find(|p| p.id == key) {
        return Ok(p.clone());
    }
    let matches: Vec<&Profile> = all.iter().filter(|p| p.name.eq_ignore_ascii_case(key)).collect();
    match matches.len() {
        1 => Ok(matches[0].clone()),
        0 => Err(format!("No profile named \"{key}\". Run `guise list` to see them.")),
        _ => Err(format!("Several profiles are named \"{key}\"; use the id instead.")),
    }
}

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime")
}

pub fn run(cmd: &str, args: Args) -> i32 {
    let store = match Store::open(args.data.clone()) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Could not open the data folder {}: {e}", args.data.root().display());
            return 1;
        }
    };
    let rest = &args.rest[1..];
    let result: Result<(), String> = match cmd {
        "list" | "ls" => list(&store, flag(rest, "--json")),
        "create" | "new" => create(&store, rest),
        "launch" | "start" | "open" => launch(&store, rest),
        "stop" => stop(&store, rest),
        "status" | "ps" => status(&store, rest),
        "delete" | "rm" => delete(&store, rest),
        "tabs" => tabs(&store, rest),
        "doctor" => doctor(&store),
        "demo" => demo(&store),
        other => Err(format!("Unknown command \"{other}\".\n\n{HELP}")),
    };
    // Files that had to be restored from their backups along the way.
    if cmd != "doctor" {
        for problem in store.take_problems() {
            eprintln!("Warning: {problem}");
        }
    }
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

fn host_facts(store: &Store) -> fingerprint::HostFacts {
    let host = store.load_host().unwrap_or_default();
    let found = engine::discover(&[store.dir.engines_dir()]);
    let version = engine::choose(store.load_settings().default_engine.as_deref(), &found).and_then(|e| e.version);
    fingerprint::HostFacts::from_host(&host, version.as_deref())
}

fn list(store: &Store, json: bool) -> Result<(), String> {
    let (mut profiles, damaged) = store.load_profiles_report();
    // Oldest first; profiles made in the same second by name, then id, so the order never changes.
    profiles.sort_by(|a, b| a.created_at.cmp(&b.created_at).then_with(|| a.name.cmp(&b.name)).then_with(|| a.id.cmp(&b.id)));
    let facts = if json { host_facts(store) } else { Default::default() };
    for id in &damaged {
        eprintln!(
            "Warning: profile {id} can't be read (its profile.json is damaged). Its browser data is still in {}.",
            store.dir.browser_dir(id).display()
        );
    }
    if json {
        let rows: Vec<serde_json::Value> = profiles
            .iter()
            .map(|p| {
                let running = store.is_running(&p.id);
                serde_json::json!({
                    "id": p.id, "name": p.name, "running": running,
                    "last_error": if running { None } else { supervisor::read_stats(&store.dir, &p.id).last_error },
                    "proxy": match &p.proxy { ProxySetting::Direct => None, ProxySetting::Saved { id } => Some(format!("saved:{id}")), ProxySetting::Custom(c) => Some(c.display()) },
                    "fingerprint": fingerprint::summary(&p.fingerprint, &facts),
                })
            })
            .collect();
        out!("{}", serde_json::to_string_pretty(&rows).unwrap_or_default());
        return Ok(());
    }
    if profiles.is_empty() {
        out!("No profiles yet. Create one with `guise create <name>`.");
        return Ok(());
    }
    out!("{:<14} {:<28} {:<9} PROXY", "ID", "NAME", "STATE");
    for p in &profiles {
        let proxy = match &p.proxy {
            ProxySetting::Direct => "-".to_string(),
            ProxySetting::Saved { id } => format!("saved:{id}"),
            ProxySetting::Custom(c) => c.display(),
        };
        let state = if store.is_running(&p.id) {
            "running"
        } else {
            match supervisor::read_stats(&store.dir, &p.id).last_error {
                Some(e) if e.contains("crashed") => "crashed",
                Some(_) => "failed",
                None => "stopped",
            }
        };
        out!("{:<14} {:<28} {:<9} {}", p.id, truncate(&p.name, 28), state, proxy);
    }
    Ok(())
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_string() } else { format!("{}…", s.chars().take(n - 1).collect::<String>()) }
}

fn create(store: &Store, rest: &[String]) -> Result<(), String> {
    let pos = positional(rest);
    let name = pos.first().cloned().ok_or("Give the profile a name: guise create <name>")?;
    let settings = store.load_settings();
    let mut defaults = settings.new_profile.clone();
    if let Some(os) = values(rest, "--os").first() {
        defaults.os = match os.to_ascii_lowercase().as_str() {
            "host" => OsChoice::Host,
            "windows" | "win" => OsChoice::Windows,
            "mac" | "macos" | "osx" => OsChoice::Mac,
            "linux" => OsChoice::Linux,
            other => return Err(format!("Unknown OS \"{other}\"; use host, windows, mac or linux.")),
        };
    }
    let now = guise_core::util::now();
    let mut p = Profile {
        id: store::new_id(),
        name: name.trim().to_string(),
        created_at: now,
        updated_at: now,
        color: fastrand::u8(0..10),
        fingerprint: fingerprint::generate(fingerprint::random_seed(), &defaults),
        startup: defaults.startup.clone(),
        mark_windows: defaults.mark_windows,
        ..Default::default()
    };
    if let Some(px) = values(rest, "--proxy").first() {
        let text = if px == "-" {
            let mut line = String::new();
            std::io::stdin().read_line(&mut line).map_err(|e| format!("Could not read the proxy: {e}"))?;
            line.trim().to_string()
        } else {
            px.clone()
        };
        p.proxy = ProxySetting::Custom(proxy::parse(&text, ProxyKind::Http)?);
    }
    let urls = values(rest, "--url");
    if !urls.is_empty() {
        p.startup = Startup::Urls(urls);
    }
    if let Some(g) = values(rest, "--group").first() {
        let mut groups = store.load_groups();
        let gid = match groups.iter().find(|x| x.name.eq_ignore_ascii_case(g)) {
            Some(x) => x.id.clone(),
            None => {
                let ng = Group { id: store::new_id(), name: g.clone(), color: fastrand::u8(0..10), created_at: now };
                let id = ng.id.clone();
                groups.push(ng);
                store.save_groups(&groups).map_err(|e| e.to_string())?;
                id
            }
        };
        p.group = Some(gid);
    }
    store.save_profile(&p).map_err(|e| format!("Could not save the profile: {e}"))?;
    out!("{}", p.id);
    Ok(())
}

fn launch(store: &Store, rest: &[String]) -> Result<(), String> {
    let pos = positional(rest);
    if pos.is_empty() {
        return Err("Which profile? guise launch <name|id> [<name|id> ...]".into());
    }
    let urls = values(rest, "--url");
    if pos.len() == 1 {
        return launch_one(store, &pos[0], &urls);
    }
    // Several at once: each starts on its own; every failure is reported.
    let failed: Vec<String> = std::thread::scope(|s| {
        let jobs: Vec<_> = pos.iter().map(|key| (key, s.spawn(|| launch_one(store, key, &urls)))).collect();
        jobs.into_iter()
            .filter_map(|(key, job)| match job.join() {
                Ok(Ok(())) => None,
                Ok(Err(e)) => Some(format!("{key}: {e}")),
                Err(_) => Some(format!("{key}: could not start")),
            })
            .collect()
    });
    if failed.is_empty() { Ok(()) } else { Err(failed.join("\n")) }
}

fn launch_one(store: &Store, key: &str, urls: &[String]) -> Result<(), String> {
    let p = find(store, key)?;
    let urls = urls.to_vec();
    if store.is_running(&p.id) {
        let rt = rt();
        rt.block_on(async {
            // A page opened in a running profile comes to the front by itself.
            for u in &urls {
                let _ = ipc::request(&store.dir, &p.id, &SupCommand::OpenUrl { url: u.clone() }).await;
            }
            if urls.is_empty() {
                let _ = ipc::request(&store.dir, &p.id, &SupCommand::Focus).await;
            }
        });
        match urls.len() {
            0 => out!("{} is already running.", p.name),
            1 => out!("Opened the page in {}.", p.name),
            n => out!("Opened {n} pages in {}.", p.name),
        }
        return Ok(());
    }
    let exe = guise_core::launcher::self_exe();
    // The pages go along with the start, so they open in the first tab instead of next to it.
    let mut child = guise_core::launcher::spawn_supervisor(&exe, &store.dir, &p.id, &urls).map_err(|e| format!("Could not start: {e}"))?;
    // Wait until the browser is up (or the supervisor gives up) so errors reach the terminal.
    let rt = rt();
    let outcome = rt.block_on(async {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(40);
        loop {
            if let Ok(Some(status)) = child.try_wait() {
                let stats = supervisor::read_stats(&store.dir, &p.id);
                return Err(stats.last_error.unwrap_or_else(|| format!("The profile stopped while starting ({status}).")));
            }
            if let Ok(conn) = ipc::connect(&ipc::supervisor_endpoint(&store.dir, &p.id)).await {
                let (mut r, _w) = ipc::Channel::new(conn).split();
                while let Some(ev) = tokio::time::timeout_at(deadline, r.recv::<SupEvent>()).await.ok().flatten() {
                    match ev {
                        SupEvent::State { state: RunState::Running, version, .. } => return Ok(version.unwrap_or_default()),
                        SupEvent::State { state: RunState::Exited, error, .. } => {
                            return Err(error.unwrap_or_else(|| "The profile stopped while starting.".into()));
                        }
                        SupEvent::Notice { warning: true, message } | SupEvent::Warning { message: Some(message) } => {
                            eprintln!("Warning: {message}");
                        }
                        _ => {}
                    }
                }
                return Err("The profile did not finish starting in time.".into());
            }
            if tokio::time::Instant::now() > deadline {
                return Err("The profile did not start in time.".into());
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
    });
    match outcome {
        Ok(version) => {
            out!("Started {} ({version}).", p.name);
            Ok(())
        }
        Err(e) => Err(e),
    }
}

fn stop(store: &Store, rest: &[String]) -> Result<(), String> {
    let targets: Vec<Profile> = if flag(rest, "--all") {
        store.load_profiles().into_iter().filter(|p| store.is_running(&p.id)).collect()
    } else {
        let pos = positional(rest);
        let key = pos.first().ok_or("Which profile? guise stop <name|id> or --all")?;
        vec![find(store, key)?]
    };
    let (running, idle): (Vec<Profile>, Vec<Profile>) = targets.into_iter().partition(|p| store.is_running(&p.id));
    for p in &idle {
        out!("{} is not running.", p.name);
    }
    // Ask them all at once, then wait for all: one slow browser doesn't hold up the others.
    let rt = rt();
    rt.block_on(async {
        for p in &running {
            let _ = ipc::request(&store.dir, &p.id, &SupCommand::Stop).await;
        }
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        while running.iter().any(|p| store.is_running(&p.id)) && tokio::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    });
    for p in &running {
        out!("{} {}.", p.name, if store.is_running(&p.id) { "is still stopping" } else { "stopped" });
    }
    Ok(())
}

fn status(store: &Store, rest: &[String]) -> Result<(), String> {
    let pos = positional(rest);
    let profiles: Vec<Profile> = match pos.first() {
        Some(k) => vec![find(store, k)?],
        // Running profiles, and stopped ones whose last run ended in an error (a crash, say).
        None => store
            .load_profiles()
            .into_iter()
            .filter(|p| store.is_running(&p.id) || supervisor::read_stats(&store.dir, &p.id).last_error.is_some())
            .collect(),
    };
    if profiles.is_empty() {
        out!("Nothing is running.");
        return Ok(());
    }
    let rt = rt();
    for p in profiles {
        let ev = rt.block_on(ipc::request(&store.dir, &p.id, &SupCommand::Status)).ok().flatten();
        match ev {
            Some(SupEvent::State { state, browser_pid, version, started_at, warning, .. }) => {
                out!(
                    "{} ({}): {:?}, browser pid {}, {}, up {}s",
                    p.name,
                    p.id,
                    state,
                    browser_pid.map(|x| x.to_string()).unwrap_or("-".into()),
                    version.unwrap_or_default(),
                    guise_core::util::now() - started_at
                );
                if let Some(w) = warning {
                    out!("  warning: {w}");
                }
            }
            _ => match supervisor::read_stats(&store.dir, &p.id).last_error {
                Some(e) => out!("{} ({}): stopped. Last run: {e}", p.name, p.id),
                None => out!("{} ({}): stopped", p.name, p.id),
            },
        }
    }
    Ok(())
}

fn delete(store: &Store, rest: &[String]) -> Result<(), String> {
    let pos = positional(rest);
    let key = pos.first().ok_or("Which profile? guise delete <name|id> --yes")?;
    let p = find(store, key)?;
    if !flag(rest, "--yes") {
        return Err(format!("This deletes {} and all of its browser data. Add --yes to confirm.", p.name));
    }
    store.delete_profile(&p.id).map_err(|e| format!("Could not delete: {e}"))?;
    out!("Deleted {}.", p.name);
    Ok(())
}

fn doctor(store: &Store) -> Result<(), String> {
    out!("Guise {}", guise_core::VERSION);
    out!("Data folder: {}", store.dir.root().display());
    let settings = store.load_settings();
    let found = engine::discover(&[store.dir.engines_dir()]);
    if found.is_empty() {
        out!("Browsers: none found. Install Google Chrome, Chromium, Edge or Brave.");
    } else {
        out!("Browsers:");
        for e in &found {
            out!("  {:<24} {:<16} {}", e.name, e.version.clone().unwrap_or_else(|| "?".into()), e.path.display());
        }
    }
    match engine::choose(settings.default_engine.as_deref(), &found) {
        Some(e) => out!("Default browser: {}", e.label()),
        None => out!("Default browser: none"),
    }
    if let Some(h) = store.load_host() {
        out!("GPU: {}", if h.gpu_renderer.is_empty() { "not detected yet (detected at first launch)" } else { &h.gpu_renderer });
    }
    let profiles = store.load_profiles();
    let running = profiles.iter().filter(|p| store.is_running(&p.id)).count();
    out!("Profiles: {} ({} running)", profiles.len(), running);
    out!("Saved proxies: {}", store.load_proxies().len());
    out!("Groups: {}", store.load_groups().len());
    let problems = store.take_problems();
    for p in &problems {
        out!("Problem: {p}");
    }
    let (_, damaged) = store.load_profiles_report();
    for id in &damaged {
        out!("Problem: profile {id} can't be read (its profile.json is damaged and has no usable backup).");
    }
    if problems.is_empty() && damaged.is_empty() {
        out!("Data: no damaged files");
        Ok(())
    } else {
        Err("Some data files were damaged; see the problems above.".into())
    }
}

/// Sample data for trying Guise out and for screenshots. Refuses to touch a folder with profiles.
#[allow(clippy::type_complexity)]
fn demo(store: &Store) -> Result<(), String> {
    if !store.load_profiles().is_empty() {
        return Err("This data folder already has profiles. Use an empty one: guise demo --data-dir /tmp/guise-demo".into());
    }
    let now = guise_core::util::now();
    let groups = vec![
        Group { id: store::new_id(), name: "Shopping".into(), color: 0, created_at: now },
        Group { id: store::new_id(), name: "Social".into(), color: 2, created_at: now },
        Group { id: store::new_id(), name: "Research".into(), color: 1, created_at: now },
        Group { id: store::new_id(), name: "Clients".into(), color: 3, created_at: now },
    ];
    store.save_groups(&groups).map_err(|e| e.to_string())?;
    let geo = |ip: &str, cc: &str, country: &str, city: &str, tz: &str, lat: f64, lon: f64, org: &str| GeoInfo {
        ip: ip.into(),
        country_code: cc.into(),
        country: country.into(),
        region: city.into(),
        city: city.into(),
        timezone: tz.into(),
        latitude: lat,
        longitude: lon,
        org: org.into(),
    };
    let checks = [
        (
            "Berlin residential",
            "de.gate.example.net",
            7000,
            Some(geo("185.220.101.4", "DE", "Germany", "Berlin", "Europe/Berlin", 52.52, 13.40, "Deutsche Telekom AG")),
            184,
        ),
        (
            "New York mobile",
            "us-ny.example.net",
            8000,
            Some(geo("172.58.112.9", "US", "United States", "New York", "America/New_York", 40.71, -74.0, "T-Mobile USA")),
            412,
        ),
        (
            "London",
            "uk.example.net",
            1080,
            Some(geo("81.2.69.160", "GB", "United Kingdom", "London", "Europe/London", 51.5, -0.12, "British Telecommunications")),
            238,
        ),
        (
            "Amsterdam DC",
            "nl.example.net",
            3128,
            Some(geo("145.53.8.20", "NL", "Netherlands", "Amsterdam", "Europe/Amsterdam", 52.37, 4.9, "KPN B.V.")),
            96,
        ),
        ("Tokyo", "jp.example.net", 1080, Some(geo("126.77.10.3", "JP", "Japan", "Tokyo", "Asia/Tokyo", 35.68, 139.69, "SoftBank Corp.")), 1180),
        ("Spare São Paulo", "br.example.net", 8080, None, 0),
    ];
    let mut proxies = Vec::new();
    for (i, (label, host, port, g, ms)) in checks.iter().enumerate() {
        let kind = if i % 3 == 2 { ProxyKind::Socks5 } else { ProxyKind::Http };
        let config = ProxyConfig {
            kind,
            host: host.to_string(),
            port: *port,
            username: if i % 2 == 0 { format!("user{i}") } else { String::new() },
            password: if i % 2 == 0 { "secret".into() } else { String::new() },
        };
        let last_check = Some(match g {
            Some(geo) => ProxyCheck { ok: true, at: now - 3600 * (i as i64 + 1), error: None, latency_ms: *ms, geo: Some(geo.clone()) },
            None => ProxyCheck {
                ok: false,
                at: now - 7200,
                error: Some("Could not reach the proxy at br.example.net:8080: connection refused".into()),
                latency_ms: 0,
                geo: None,
            },
        });
        proxies.push(SavedProxy { id: store::new_id(), label: label.to_string(), config, created_at: now, last_check });
    }
    store.save_proxies(&proxies).map_err(|e| e.to_string())?;
    let samples: [(&str, Option<usize>, Option<usize>, &[&str], &str, i64); 14] = [
        ("Amazon seller", Some(0), Some(0), &["main"], "Seller Central, two-factor on the phone", 120),
        ("eBay store", Some(0), Some(3), &["store"], "", 3600 * 5),
        ("Etsy", Some(0), Some(0), &[], "", 86_400 * 2),
        ("Instagram brand", Some(1), Some(1), &["brand", "daily"], "Posts at 9:00 and 18:00", 600),
        ("TikTok", Some(1), Some(1), &["brand"], "", 3600 * 26),
        ("X research", Some(1), Some(2), &[], "", 86_400 * 4),
        ("Reddit", Some(1), None, &[], "", 86_400 * 9),
        ("Price tracking", Some(2), Some(4), &["scraping"], "Compare JP and US prices", 1800),
        ("Ads preview US", Some(2), Some(1), &["ads"], "", 3600 * 3),
        ("Ads preview UK", Some(2), Some(2), &["ads"], "", 3600 * 7),
        ("Client A", Some(3), Some(3), &["agency"], "Logins in the shared vault", 86_400 * 15),
        ("Client B", Some(3), Some(0), &["agency"], "", 86_400 * 30),
        ("Personal", None, None, &[], "", 900),
        ("Testing", None, Some(5), &["qa"], "Proxy currently failing", 0),
    ];
    for (i, (name, g, px, tags, notes, ago)) in samples.iter().enumerate() {
        let mut fp = fingerprint::generate(fingerprint::random_seed(), &NewProfileDefaults::default());
        if i == 8 {
            fp.os = OsChoice::Windows;
            fp.platform_version = "19.0.0".into();
        }
        let p = Profile {
            id: store::new_id(),
            name: name.to_string(),
            group: g.map(|g| groups[g].id.clone()),
            tags: tags.iter().map(|t| t.to_string()).collect(),
            notes: notes.to_string(),
            color: (i % 10) as u8,
            created_at: now - 86_400 * (40 - i as i64),
            updated_at: now,
            pinned: i == 12,
            proxy: px.map(|x| ProxySetting::Saved { id: proxies[x].id.clone() }).unwrap_or_default(),
            fingerprint: fp,
            ..Default::default()
        };
        store.save_profile(&p).map_err(|e| e.to_string())?;
        if *ago > 0 {
            let stats = supervisor::RunStats {
                last_opened_at: now - ago,
                open_count: 3 + i as u32,
                last_exit_at: now - ago + 60,
                last_error: None,
                last_geo: px.and_then(|x| proxies[x].last_check.as_ref().and_then(|c| c.geo.clone())),
            };
            let _ = store::write_json(&supervisor::stats_file(&store.dir, &p.id), &stats);
        }
    }
    out!("Created {} sample profiles, {} groups and {} proxies in {}.", samples.len(), groups.len(), proxies.len(), store.dir.root().display());
    Ok(())
}

fn tabs(store: &Store, rest: &[String]) -> Result<(), String> {
    let pos = positional(rest);
    let key = pos.first().ok_or("Which profile? guise tabs <name|id>")?;
    let p = find(store, key)?;
    if !store.is_running(&p.id) {
        return Err(format!("{} is not running.", p.name));
    }
    let rt = rt();
    let tabs = rt.block_on(async {
        let conn = ipc::connect(&ipc::supervisor_endpoint(&store.dir, &p.id)).await.ok()?;
        let (mut r, mut w) = ipc::Channel::new(conn).split();
        w.send(&SupCommand::Tabs).await.ok()?;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while let Ok(Some(ev)) = tokio::time::timeout_at(deadline, r.recv::<SupEvent>()).await {
            if let SupEvent::Tabs { tabs } = ev {
                return Some(tabs);
            }
        }
        None
    });
    match tabs {
        Some(list) => {
            for t in list {
                out!("{}\t{}", t.url, t.title);
            }
            Ok(())
        }
        None => Err("The profile did not answer.".into()),
    }
}
