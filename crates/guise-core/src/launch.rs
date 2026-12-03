//! Turning a profile into a browser command line, environment and preference files.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::model::*;
use crate::store::write_json;

/// Everything needed to start the browser process.
#[derive(Clone, Debug, PartialEq)]
pub struct LaunchSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

/// Values resolved by the supervisor before launch.
#[derive(Clone, Debug, Default)]
pub struct Resolved {
    /// `--proxy-server` value (a direct proxy or the local bridge).
    pub proxy_arg: Option<String>,
    pub timezone: Option<String>,
    pub languages: Option<Vec<String>>,
    pub webrtc_policy: &'static str,
    pub restore_session: bool,
}

/// Chromium's names for the WebRTC IP handling policies.
pub fn webrtc_policy(p: WebRtcPolicy, has_proxy: bool) -> &'static str {
    match p {
        WebRtcPolicy::Auto if has_proxy => "disable_non_proxied_udp",
        WebRtcPolicy::Auto => "default_public_interface_only",
        WebRtcPolicy::Default => "default",
        WebRtcPolicy::PublicOnly => "default_public_interface_only",
        WebRtcPolicy::ProxyOnly => "disable_non_proxied_udp",
    }
}

/// True if the user data dir holds a session the browser can restore.
pub fn has_session(user_data_dir: &Path) -> bool {
    let sessions = user_data_dir.join("Default").join("Sessions");
    fs::read_dir(&sessions).map(|mut rd| rd.any(|e| e.is_ok())).unwrap_or(false)
}

/// Build the command line. No URLs are passed: pages are opened over the DevTools pipe after the
/// identity script is in place, so that not even the first page can see the real values.
pub fn build(profile: &Profile, settings: &Settings, program: &Path, user_data_dir: &Path, r: &Resolved) -> LaunchSpec {
    let mut args: Vec<String> = vec![
        format!("--user-data-dir={}", user_data_dir.display()),
        "--remote-debugging-pipe".into(),
        // The pipe would otherwise set navigator.webdriver.
        "--disable-blink-features=AutomationControlled".into(),
        "--no-first-run".into(),
        "--no-default-browser-check".into(),
        "--disable-search-engine-choice-screen".into(),
        format!("--force-webrtc-ip-handling-policy={}", r.webrtc_policy),
    ];
    if r.restore_session {
        args.push("--restore-last-session".into());
    }
    if let Some(p) = &r.proxy_arg {
        // Chromium keeps loopback traffic off the proxy by default and resolves proxied host names remotely.
        args.push(format!("--proxy-server={p}"));
    }
    let fp = &profile.fingerprint;
    if fp.ui_language
        && let Some(lang) = r.languages.as_ref().and_then(|l| l.first())
    {
        args.push(format!("--lang={lang}"));
        if cfg!(target_os = "macos") {
            // macOS ignores --lang; Cocoa reads these from the argument domain instead.
            args.push("-AppleLanguages".into());
            args.push(format!("({lang})"));
            args.push("-AppleLocale".into());
            args.push(lang.replace('-', "_"));
        }
    }
    if let Some((w, h)) = profile.window.size {
        args.push(format!("--window-size={w},{h}"));
    } else if let ScreenSetting::Custom { width, height } = fp.screen {
        // Keep the first window inside the screen the profile claims to have.
        let w = (width as f32 * 0.82) as u32;
        let h = (height as f32 * 0.84) as u32;
        if !has_window_placement(user_data_dir) {
            args.push(format!("--window-size={w},{h}"));
        }
    }
    if let Some((x, y)) = profile.window.position {
        args.push(format!("--window-position={x},{y}"));
    }
    if profile.mark_windows && !profile.name.trim().is_empty() {
        args.push(format!("--window-name={}", profile.name.trim()));
    }
    for a in settings.global_args.iter().chain(profile.extra_args.iter()) {
        let a = a.trim();
        if a.is_empty() || is_reserved_arg(a) {
            continue;
        }
        args.push(a.to_string());
    }
    let mut env = Vec::new();
    if let Some(tz) = &r.timezone {
        env.push(("TZ".to_string(), tz.clone()));
    }
    LaunchSpec { program: program.to_path_buf(), args, env }
}

/// Switches Guise manages itself; user-supplied copies would break isolation or the pipe.
fn is_reserved_arg(a: &str) -> bool {
    const RESERVED: &[&str] = &[
        "--user-data-dir",
        "--remote-debugging-pipe",
        "--remote-debugging-port",
        "--remote-debugging-address",
        "--profile-directory",
        "--proxy-server",
        "--enable-automation",
        "--headless",
        "--single-process",
    ];
    RESERVED.iter().any(|r| a == *r || a.starts_with(&format!("{r}=")))
}

fn has_window_placement(user_data_dir: &Path) -> bool {
    fs::read_to_string(user_data_dir.join("Default").join("Preferences")).map(|t| t.contains("window_placement")).unwrap_or(false)
}

/// Write the preferences that carry part of the identity, merging into what the browser saved.
/// Only preferences the browser does not protect with integrity hashes are touched.
pub fn prepare_user_data(user_data_dir: &Path, profile: &Profile, r: &Resolved) -> io::Result<()> {
    let default = user_data_dir.join("Default");
    fs::create_dir_all(&default)?;
    let prefs_path = default.join("Preferences");
    let mut prefs = read_object(&prefs_path);

    if let Some(langs) = &r.languages {
        let joined = langs.join(",");
        set_path(&mut prefs, &["intl", "accept_languages"], json!(joined));
        set_path(&mut prefs, &["intl", "selected_languages"], json!(joined));
    }
    set_path(&mut prefs, &["webrtc", "ip_handling_policy"], json!(r.webrtc_policy));
    let proxied_udp = r.webrtc_policy != "disable_non_proxied_udp";
    set_path(&mut prefs, &["webrtc", "multiple_routes_enabled"], json!(r.webrtc_policy == "default"));
    set_path(&mut prefs, &["webrtc", "nonproxied_udp_enabled"], json!(proxied_udp));
    set_path(&mut prefs, &["enable_do_not_track"], json!(profile.fingerprint.do_not_track));
    match profile.fingerprint.geolocation {
        GeoSetting::Block => set_path(&mut prefs, &["profile", "default_content_setting_values", "geolocation"], json!(2)),
        _ => remove_path(&mut prefs, &["profile", "default_content_setting_values", "geolocation"]),
    }
    // A stop that had to kill the browser must not trigger the "restore pages?" bubble: Guise
    // restores the session itself.
    set_path(&mut prefs, &["profile", "exit_type"], json!("Normal"));
    set_path(&mut prefs, &["profile", "exited_cleanly"], json!(true));
    set_path(&mut prefs, &["browser", "has_seen_welcome_page"], json!(true));
    if profile.mark_windows && !profile.name.trim().is_empty() {
        set_path(&mut prefs, &["profile", "name"], json!(profile.name.trim()));
    }
    write_json(&prefs_path, &prefs)?;

    // Local State: the profile's display name in the browser's own profile menu.
    let local_state_path = user_data_dir.join("Local State");
    let mut local = read_object(&local_state_path);
    if profile.mark_windows && !profile.name.trim().is_empty() {
        set_path(&mut local, &["profile", "info_cache", "Default", "name"], json!(profile.name.trim()));
        set_path(&mut local, &["profile", "info_cache", "Default", "is_using_default_name"], json!(false));
    }
    write_json(&local_state_path, &local)?;
    Ok(())
}

fn read_object(path: &Path) -> Value {
    fs::read(path).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).filter(|v| v.is_object()).unwrap_or_else(|| Value::Object(Map::new()))
}

fn set_path(root: &mut Value, path: &[&str], value: Value) {
    let mut cur = root;
    for (i, key) in path.iter().enumerate() {
        if !cur.is_object() {
            *cur = Value::Object(Map::new());
        }
        let obj = cur.as_object_mut().expect("object");
        if i == path.len() - 1 {
            obj.insert((*key).to_string(), value);
            return;
        }
        cur = obj.entry((*key).to_string()).or_insert_with(|| Value::Object(Map::new()));
    }
}

fn remove_path(root: &mut Value, path: &[&str]) {
    let mut cur = root;
    for (i, key) in path.iter().enumerate() {
        let Some(obj) = cur.as_object_mut() else { return };
        if i == path.len() - 1 {
            obj.remove(*key);
            return;
        }
        match obj.get_mut(*key) {
            Some(next) => cur = next,
            None => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_line() {
        let mut p = Profile { id: "x".into(), name: "Shop".into(), ..Default::default() };
        p.extra_args = vec!["--disable-gpu".into(), "--user-data-dir=/evil".into(), "--remote-debugging-port=9222".into()];
        p.fingerprint.ui_language = true;
        let r = Resolved {
            proxy_arg: Some("socks5://127.0.0.1:5000".into()),
            timezone: Some("Europe/Paris".into()),
            languages: Some(vec!["fr-FR".into(), "fr".into()]),
            webrtc_policy: webrtc_policy(WebRtcPolicy::Auto, true),
            restore_session: true,
        };
        let s = build(&p, &Settings::default(), Path::new("/chrome"), Path::new("/data/x/browser"), &r);
        assert!(s.args.contains(&"--remote-debugging-pipe".to_string()));
        assert!(s.args.contains(&"--restore-last-session".to_string()));
        assert!(s.args.contains(&"--proxy-server=socks5://127.0.0.1:5000".to_string()));
        assert!(s.args.contains(&"--force-webrtc-ip-handling-policy=disable_non_proxied_udp".to_string()));
        assert!(s.args.contains(&"--lang=fr-FR".to_string()));
        assert!(s.args.contains(&"--disable-gpu".to_string()));
        assert!(!s.args.iter().any(|a| a.contains("/evil") || a.contains("9222")));
        assert_eq!(s.args.iter().filter(|a| a.starts_with("--user-data-dir")).count(), 1);
        assert_eq!(s.env, vec![("TZ".to_string(), "Europe/Paris".to_string())]);
        assert!(!s.args.iter().any(|a| a.starts_with("http")));
    }

    #[test]
    fn preferences_merge_without_losing_browser_state() {
        let dir = std::env::temp_dir().join(format!("guise-launch-{}", crate::store::new_id()));
        fs::create_dir_all(dir.join("Default")).unwrap();
        fs::write(dir.join("Default/Preferences"), br#"{"extensions":{"settings":{"abc":{}}},"profile":{"exit_type":"Crashed"}}"#).unwrap();
        let p = Profile { name: "Work".into(), ..Default::default() };
        let r = Resolved { languages: Some(vec!["de-DE".into(), "de".into()]), webrtc_policy: "default_public_interface_only", ..Default::default() };
        prepare_user_data(&dir, &p, &r).unwrap();
        let v: Value = serde_json::from_slice(&fs::read(dir.join("Default/Preferences")).unwrap()).unwrap();
        assert_eq!(v["intl"]["accept_languages"], "de-DE,de");
        assert_eq!(v["profile"]["exit_type"], "Normal");
        assert!(v["extensions"]["settings"]["abc"].is_object());
        assert_eq!(v["webrtc"]["ip_handling_policy"], "default_public_interface_only");
        let ls: Value = serde_json::from_slice(&fs::read(dir.join("Local State")).unwrap()).unwrap();
        assert_eq!(ls["profile"]["info_cache"]["Default"]["name"], "Work");
        crate::util::remove_dir_all_retry(&dir).unwrap();
    }
}
