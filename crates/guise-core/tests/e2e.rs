//! End to end: drive a real Chromium through supervisors and check the identity it presents.
//!
//! Needs an installed Chrome, Chromium, Edge or Brave (and a display on Linux). Skipped unless
//! `GUISE_E2E=1`:
//!
//! ```text
//! GUISE_E2E=1 cargo test -p guise-core --test e2e -- --nocapture
//! ```

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use guise_core::ipc::{self, SupCommand};
use guise_core::model::*;
use guise_core::{DataDir, Store, engine, fingerprint, store, supervisor};
use serde_json::Value;

struct Server {
    port: u16,
    rx: mpsc::Receiver<(String, Value)>,
    seen: HashMap<String, Value>,
}

impl Server {
    fn start() -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let tx = tx.clone();
                std::thread::spawn(move || {
                    let _ = handle(stream, tx);
                });
            }
        });
        Server { port, rx, seen: HashMap::new() }
    }

    fn url(&self, tag: &str) -> String {
        format!("http://127.0.0.1:{}/fp.html?p={tag}", self.port)
    }

    fn wait(&mut self, tag: &str, timeout: Duration) -> Value {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(v) = self.seen.remove(tag) {
                return v;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(left) {
                Ok((t, v)) => {
                    self.seen.insert(t, v);
                }
                Err(_) => panic!("no report from {tag} within {timeout:?}"),
            }
        }
    }
}

fn handle(stream: std::net::TcpStream, tx: mpsc::Sender<(String, Value)>) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;
    let mut length = 0usize;
    let mut accept_language = String::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        if line == "\r\n" || line.is_empty() {
            break;
        }
        if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = v.trim().parse().unwrap_or(0);
        }
        if let Some(v) = line.to_ascii_lowercase().strip_prefix("accept-language:") {
            accept_language = v.trim().to_string();
        }
    }
    let mut stream = stream;
    let path = request_line.split_whitespace().nth(1).unwrap_or("/").to_string();
    if request_line.starts_with("POST") {
        let mut body = vec![0u8; length];
        reader.read_exact(&mut body)?;
        let tag = path.split("p=").nth(1).unwrap_or("").to_string();
        if let Ok(mut v) = serde_json::from_slice::<Value>(&body) {
            v["accept_language_header"] = Value::String(accept_language);
            let _ = tx.send((tag, v));
        }
        stream.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")?;
    } else {
        let page = include_str!("fixtures/fp.html");
        let head =
            format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", page.len());
        stream.write_all(head.as_bytes())?;
        stream.write_all(page.as_bytes())?;
    }
    Ok(())
}

fn profile(name: &str, url: String, seed: u64, hw: u8) -> Profile {
    let mut fp = fingerprint::generate(seed, &NewProfileDefaults::default());
    fp.hardware_concurrency = hw;
    fp.device_memory = 4;
    // Off by default; switched on here so that it stays covered.
    fp.rects_noise = true;
    Profile {
        id: store::new_id(),
        name: name.into(),
        created_at: guise_core::util::now(),
        fingerprint: fp,
        startup: Startup::Urls(vec![url]),
        mark_windows: false,
        ..Default::default()
    }
}

fn start(data: &DataDir, id: &str) -> std::thread::JoinHandle<i32> {
    let (data, id) = (data.clone(), id.to_string());
    std::thread::spawn(move || supervisor::run(data, id, Vec::new()))
}

fn stop(data: &DataDir, id: &str, handle: std::thread::JoinHandle<i32>) {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let _ = rt.block_on(ipc::request(data, id, &SupCommand::Stop));
    let code = handle.join().expect("supervisor thread");
    assert_eq!(code, supervisor::EXIT_OK, "supervisor exit code");
}

fn s(v: &Value, k: &str) -> String {
    match &v[k] {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

#[test]
fn identity_end_to_end() {
    if std::env::var("GUISE_E2E").is_err() {
        eprintln!("skipped (set GUISE_E2E=1 to drive a real browser)");
        return;
    }
    assert!(!engine::discover(&[]).is_empty(), "no Chromium-based browser installed");
    let mut server = Server::start();
    let root = std::env::temp_dir().join(format!("guise-e2e-{}", store::new_id()));
    let data = DataDir::new(&root);
    let st = Store::open(data.clone()).unwrap();
    if std::env::var("GUISE_E2E_NO_SANDBOX").is_ok() {
        let settings = Settings { global_args: vec!["--no-sandbox".into()], ..Default::default() };
        st.save_settings(&settings).unwrap();
    }
    let mut a = profile("Alpha", server.url("alpha"), 0x1234_5678_9abc_def0, 6);
    a.fingerprint.timezone = TimezoneSetting::Custom("America/Sao_Paulo".into());
    a.fingerprint.locale = LocaleSetting::Custom(vec!["fr-FR".into()]);
    // A screen of its own, picked against a recorded 1280x800 display.
    a.fingerprint.screen = ScreenSetting::Auto;
    st.save_host(&HostInfo { screen_width: 1280, screen_height: 800, ..Default::default() }).unwrap();
    let want = fingerprint::pick_screen(a.fingerprint.seed, a.fingerprint.os, (1280, 800));
    let mut b = profile("Beta", server.url("beta"), 0x0fed_cba9_8765_4321, 12);
    // Another OS with its own languages: the user agent override carries the language list.
    b.fingerprint.os = OsChoice::Windows;
    b.fingerprint.locale = LocaleSetting::Custom(vec!["de-DE".into(), "de".into(), "en".into()]);
    st.save_profile(&a).unwrap();
    st.save_profile(&b).unwrap();

    let ha = start(&data, &a.id);
    let hb = start(&data, &b.id);
    let ra = server.wait("alpha", Duration::from_secs(90));
    let rb = server.wait("beta", Duration::from_secs(90));
    stop(&data, &a.id, ha);
    stop(&data, &b.id, hb);
    eprintln!("alpha: {ra:#}");
    eprintln!("beta: {rb:#}");

    // The configured identity is what sites see.
    assert_eq!(ra["hw"], 6);
    assert_eq!(rb["hw"], 12);
    assert_eq!(ra["mem"], 4);
    assert_eq!(ra["webdriver"], false);
    assert!(s(&ra, "screen").starts_with(&format!("{}x{}x", want.0, want.1)), "screen: {} (want {want:?})", s(&ra, "screen"));
    assert_eq!(ra["screen_css"], true, "CSS media queries agree with the screen");
    assert_eq!(rb["screen_css"], true);
    assert_eq!(s(&ra, "tz"), "America/Sao_Paulo");
    assert!(s(&ra, "langs").starts_with("fr-FR"), "languages: {}", s(&ra, "langs"));
    assert!(!s(&ra, "langs").contains(';'), "languages: {}", s(&ra, "langs"));
    assert_eq!(s(&rb, "langs"), "de-DE,de,en", "languages with another OS");
    assert_eq!(s(&rb, "accept_language_header"), "de-de,de;q=0.9,en;q=0.8", "Accept-Language with another OS");
    assert_eq!(s(&ra, "locale"), "fr-FR");
    // A frame from another site reports the same screen as its page.
    let screen4 = |v: &Value| s(v, "screen").split('x').take(4).collect::<Vec<_>>().join("x");
    assert_eq!(s(&ra, "xo_frame_screen"), screen4(&ra), "cross-site frame screen");
    assert_eq!(s(&rb, "xo_frame_screen"), screen4(&rb), "cross-site frame screen");
    // Encoding a fresh canvas twice gives the same image; row layouts don't change a WebGL read.
    assert_eq!(ra["canvas_double_encode"], true);
    assert_eq!(rb["canvas_double_encode"], true);
    if ra["webgl_rowlength"] != "n/a" && !s(&ra, "webgl_rowlength").starts_with("ERR") {
        assert_eq!(ra["webgl_rowlength"], true, "webgl row length: {}", ra["webgl_rowlength"]);
    }
    // Workers and iframes agree with their page.
    assert!(s(&ra, "worker").starts_with("6|4|America/Sao_Paulo|fr-FR"), "worker: {}", s(&ra, "worker"));
    assert_eq!(ra["iframe_hw"], 6);
    // Replaced functions look native.
    assert_eq!(s(&ra, "native_getter"), "function get hardwareConcurrency() { [native code] }");
    assert_eq!(s(&ra, "native_method"), "function getImageData() { [native code] } / function toString() { [native code] }");
    assert!(s(&ra, "illegal_invocation").contains("Illegal invocation") && s(&ra, "illegal_invocation").ends_with("stack-clean=true"));
    assert_eq!(s(&ra, "cross_frame_tostring"), "function get hardwareConcurrency() { [native code] }");
    assert_eq!(ra["stack_clean"], true);
    // Workers started by workers, and sandboxed frames, get the identity as well.
    assert_eq!(s(&ra, "nested_worker"), "6|4");
    assert_eq!(s(&ra, "sandbox_iframe"), "6|function get hardwareConcurrency() { [native code] }");
    // Every route to the pixels agrees; what a page writes itself reads back exactly.
    for key in ["canvas_paths", "canvas_sizes", "put_roundtrip", "redraw_roundtrip", "audio_roundtrip", "videoframe_matches_canvas"] {
        assert_eq!(ra[key], true, "{key}: {}", ra[key]);
    }
    // WebGPU (when the machine has it): a canvas read back through a texture agrees with reading the
    // canvas, and differs per profile; so does a WebGPU canvas encoded as an image.
    if ra["webgpu_readback"].is_object() {
        assert_eq!(ra["webgpu_readback"]["matches"], true, "webgpu: {}", ra["webgpu_readback"]);
        assert_ne!(ra["webgpu_readback"]["hash"], rb["webgpu_readback"]["hash"], "webgpu readback should differ between profiles");
    } else {
        eprintln!("webgpu: not available on this machine ({}), skipped", ra["webgpu_readback"]);
    }
    if ra["webgpu_canvas"].is_string() && !s(&ra, "webgpu_canvas").starts_with("ERR") && ra["webgpu_canvas"] != "n/a" {
        assert_ne!(ra["webgpu_canvas"], rb["webgpu_canvas"], "a WebGPU canvas should encode differently per profile");
    }
    // Reading WebGL through a pixel buffer agrees with reading it directly (needs WebGL 2).
    if ra["pbo_matches_readpixels"] != "n/a" && !s(&ra, "pbo_matches_readpixels").starts_with("ERR") {
        assert_eq!(ra["pbo_matches_readpixels"], true, "pbo: {}", ra["pbo_matches_readpixels"]);
    }
    // Canvas: stable within a profile, exact on flat fills, never altered by reading.
    assert_eq!(ra["canvas"], ra["canvas_again"]);
    assert_eq!(ra["flat_fill_exact"], true);
    assert_eq!(ra["canvas_unchanged"], true);
    // The two profiles measure differently. (Machines without a GPU, like CI runners, have no WebGL.)
    let unavailable = |v: &Value| v.as_str().is_some_and(|s| s.starts_with("ERR"));
    for key in [
        "canvas",
        "canvas_pixels",
        "webgl_pixels",
        "webgl_translucent",
        "audio",
        "audio_oncomplete",
        "rect",
        "measure_text",
        "videoframe",
        "audioworklet",
    ] {
        if unavailable(&ra[key]) && unavailable(&rb[key]) && key.starts_with("webgl") {
            eprintln!("{key}: not available on this machine, skipped");
            continue;
        }
        assert!(!unavailable(&ra[key]), "{key} failed: {}", ra[key]);
        assert_ne!(ra[key], rb[key], "{key} should differ between profiles");
    }

    // Restart Alpha: the same profile measures the same.
    let ha = start(&data, &a.id);
    let ra2 = server.wait("alpha", Duration::from_secs(90));
    stop(&data, &a.id, ha);
    for key in
        ["canvas", "canvas_pixels", "webgl_pixels", "audio", "audio_oncomplete", "gpu", "rect", "measure_text", "hw", "videoframe", "audioworklet"]
    {
        assert_eq!(ra[key], ra2[key], "{key} should be stable across restarts");
    }
    // The screen too (its size, usable area and depth; the window itself may be sized differently).
    let screen5 = |v: &Value| s(v, "screen").split('x').take(5).collect::<Vec<_>>().join("x");
    assert_eq!(screen5(&ra), screen5(&ra2), "the screen should be stable across restarts");
    // Profile B kept this computer's settings.
    assert_ne!(s(&rb, "tz"), "America/Sao_Paulo");
    let _ = guise_core::util::remove_dir_all_retry(&root);
}

/// The default start mode brings back the last session; the restored tabs must load, with the
/// identity in place.
#[test]
fn restored_tabs_load_with_identity() {
    if std::env::var("GUISE_E2E").is_err() {
        eprintln!("skipped (set GUISE_E2E=1 to drive a real browser)");
        return;
    }
    let mut server = Server::start();
    let root = std::env::temp_dir().join(format!("guise-e2e-{}", store::new_id()));
    let data = DataDir::new(&root);
    let st = Store::open(data.clone()).unwrap();
    if std::env::var("GUISE_E2E_NO_SANDBOX").is_ok() {
        let settings = Settings { global_args: vec!["--no-sandbox".into()], ..Default::default() };
        st.save_settings(&settings).unwrap();
    }
    let mut c = profile("Gamma", server.url("restore"), 0x5151_7070_2323_9898, 4);
    st.save_profile(&c).unwrap();
    let h = start(&data, &c.id);
    let first = server.wait("restore", Duration::from_secs(90));
    stop(&data, &c.id, h);
    assert_eq!(first["hw"], 4);

    c.startup = Startup::Restore;
    st.save_profile(&c).unwrap();
    let h = start(&data, &c.id);
    let restored = server.wait("restore", Duration::from_secs(60));
    stop(&data, &c.id, h);
    assert_eq!(restored["hw"], 4, "the restored tab runs with the profile's identity");
    assert_eq!(first["canvas"], restored["canvas"]);
    let _ = guise_core::util::remove_dir_all_retry(&root);
}
