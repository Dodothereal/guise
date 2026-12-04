//! Loading and saving profiles, settings, proxies and groups.
//!
//! Every profile lives in its own folder with its own `profile.json`, so a damaged file can only
//! ever affect one profile, and thousands of profiles load in parallel. All writes are atomic.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::model::*;
use crate::paths::DataDir;
use crate::util::{self, write_atomic};
use crate::{log_error, log_warn};

/// A new random id: 12 characters of `[0-9a-z]`.
pub fn new_id() -> String {
    const ALPHABET: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    (0..12).map(|_| ALPHABET[fastrand::usize(..ALPHABET.len())] as char).collect()
}

/// Ids are used as folder and socket names; accept only what `new_id` produces (plus `-`/`_`).
pub fn is_valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[derive(Clone, Debug)]
pub struct Store {
    pub dir: DataDir,
}

impl Store {
    pub fn open(dir: DataDir) -> io::Result<Self> {
        fs::create_dir_all(dir.profiles_dir())?;
        fs::create_dir_all(dir.logs_dir())?;
        Ok(Self { dir })
    }

    // -- profiles ------------------------------------------------------------------------------

    /// Read every profile. Unreadable profiles are logged and skipped, never fatal.
    pub fn load_profiles(&self) -> Vec<Profile> {
        self.load_profiles_report().0
    }

    /// Read every profile, and the ids of profiles that could not be read even from their backup.
    pub fn load_profiles_report(&self) -> (Vec<Profile>, Vec<String>) {
        let Ok(rd) = fs::read_dir(self.dir.profiles_dir()) else { return (Vec::new(), Vec::new()) };
        let dirs: Vec<PathBuf> = rd.flatten().filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false)).map(|e| e.path()).collect();
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 8);
        let chunk = dirs.len().div_ceil(threads).max(1);
        let results: Vec<Result<Profile, String>> = std::thread::scope(|s| {
            let handles: Vec<_> = dirs
                .chunks(chunk)
                .map(|part| {
                    s.spawn(move || {
                        part.iter()
                            .filter_map(|d| {
                                let file = d.join("profile.json");
                                if !file.exists() {
                                    return None;
                                }
                                let name = d.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
                                Some(
                                    read_profile_file(&file)
                                        .map(|mut p| {
                                            // The folder name is the source of truth for the id.
                                            p.id = name.clone();
                                            p
                                        })
                                        .map_err(|_| name),
                                )
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            handles.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
        });
        let mut out = Vec::with_capacity(results.len());
        let mut damaged = Vec::new();
        for r in results {
            match r {
                Ok(p) => out.push(p),
                Err(id) => damaged.push(id),
            }
        }
        out.sort_by(|a, b| a.created_at.cmp(&b.created_at).then_with(|| a.id.cmp(&b.id)));
        damaged.sort();
        (out, damaged)
    }

    pub fn load_profile(&self, id: &str) -> io::Result<Profile> {
        if !is_valid_id(id) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid profile id"));
        }
        let mut p: Profile = read_profile_file(&self.dir.profile_file(id))?;
        p.id = id.to_string();
        Ok(p)
    }

    pub fn save_profile(&self, p: &Profile) -> io::Result<()> {
        if !is_valid_id(&p.id) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid profile id"));
        }
        fs::create_dir_all(self.dir.browser_dir(&p.id))?;
        let file = self.dir.profile_file(&p.id);
        // Keep the previous good version: a damaged file can then be recovered.
        if read_json::<Profile>(&file).is_ok() {
            let _ = fs::copy(&file, file.with_extension("json.bak"));
        }
        write_json(&file, p)
    }

    /// Delete a profile and all of its browser data. Refuses while it is running.
    pub fn delete_profile(&self, id: &str) -> io::Result<()> {
        if !is_valid_id(id) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid profile id"));
        }
        if self.is_running(id) {
            return Err(io::Error::other("the profile is running; stop it first"));
        }
        util::remove_dir_all_retry(&self.dir.profile_dir(id))
    }

    /// True while a supervisor holds the profile's lock.
    pub fn is_running(&self, id: &str) -> bool {
        is_locked(&self.dir.lock_file(id))
    }

    /// Copy `src`'s browser data into the new profile `dst`.
    pub fn clone_browser_data(&self, src: &str, dst: &str, mode: CloneMode) -> io::Result<()> {
        let from = self.dir.browser_dir(src);
        let to = self.dir.browser_dir(dst);
        if !from.exists() {
            return fs::create_dir_all(&to);
        }
        fs::create_dir_all(&to)?;
        match mode {
            CloneMode::Exact => {
                util::copy_dir_filtered(&from, &to, &|rel| is_volatile(rel))?;
                // Even an exact copy must not share the device-id salts, or sites could link the two.
                scrub_identity_prefs(&to.join("Default").join("Preferences"), false)?;
            }
            CloneMode::ExtensionsOnly => {
                util::copy_dir_filtered(&from, &to, &|rel| !is_portable_setup(rel))?;
                scrub_identity_prefs(&to.join("Default").join("Preferences"), true)?;
            }
        }
        Ok(())
    }

    /// Remove parts of a profile's browsing data. The profile must not be running.
    pub fn clear_browser_data(&self, id: &str, what: ClearKind) -> io::Result<()> {
        if self.is_running(id) {
            return Err(io::Error::other("the profile is running; stop it first"));
        }
        let root = self.dir.browser_dir(id);
        let default = root.join("Default");
        let targets: &[&str] = match what {
            ClearKind::Cookies => &[
                "Cookies",
                "Cookies-journal",
                "Network/Cookies",
                "Network/Cookies-journal",
                "Local Storage",
                "Session Storage",
                "IndexedDB",
                "Service Worker",
                "File System",
                "databases",
                "Shared Dictionary",
                "SharedStorage",
                "SharedStorage-wal",
                "Storage",
                "WebStorage",
                "blob_storage",
                "Network/Trust Tokens",
                "Network/Trust Tokens-journal",
                "Network/Reporting and NEL",
                "Network/Reporting and NEL-journal",
                "Network/TransportSecurity",
                "Network/Network Persistent State",
                "Network/Device Bound Sessions",
                "Network/Device Bound Sessions-journal",
            ],
            ClearKind::History => &[
                "History",
                "History-journal",
                "Visited Links",
                "Top Sites",
                "Top Sites-journal",
                "Shortcuts",
                "Shortcuts-journal",
                "Network Action Predictor",
                "Network Action Predictor-journal",
                "Sessions",
                "Current Session",
                "Current Tabs",
                "Last Session",
                "Last Tabs",
                "Favicons",
                "Favicons-journal",
            ],
            ClearKind::Cache => &["Cache", "Code Cache", "GPUCache", "DawnCache", "DawnGraphiteCache", "DawnWebGPUCache"],
        };
        for t in targets {
            let p = default.join(t);
            if p.is_dir() {
                util::remove_dir_all_retry(&p)?;
            } else if p.exists() {
                fs::remove_file(&p)?;
            }
        }
        if what == ClearKind::Cache {
            for t in ["GrShaderCache", "ShaderCache", "GraphiteDawnCache", "component_crx_cache"] {
                let p = root.join(t);
                if p.exists() {
                    let _ = util::remove_dir_all_retry(&p);
                }
            }
        }
        Ok(())
    }

    /// Bytes used by a profile's browser data.
    pub fn profile_size(&self, id: &str) -> u64 {
        util::dir_size(&self.dir.profile_dir(id))
    }

    // -- the small files -------------------------------------------------------------------------

    pub fn load_settings(&self) -> Settings {
        read_json_or_default(&self.dir.settings_file())
    }
    pub fn save_settings(&self, s: &Settings) -> io::Result<()> {
        write_json(&self.dir.settings_file(), s)
    }
    pub fn load_proxies(&self) -> Vec<SavedProxy> {
        read_json_or_default(&self.dir.proxies_file())
    }
    pub fn save_proxies(&self, p: &[SavedProxy]) -> io::Result<()> {
        write_json(&self.dir.proxies_file(), &p)
    }
    pub fn load_groups(&self) -> Vec<Group> {
        read_json_or_default(&self.dir.groups_file())
    }
    pub fn save_groups(&self, g: &[Group]) -> io::Result<()> {
        write_json(&self.dir.groups_file(), &g)
    }
    pub fn load_host(&self) -> Option<HostInfo> {
        read_json(&self.dir.host_file()).ok()
    }
    pub fn save_host(&self, h: &HostInfo) -> io::Result<()> {
        write_json(&self.dir.host_file(), h)
    }

    /// The proxy a profile actually uses, resolving references to saved proxies.
    pub fn resolve_proxy(&self, p: &Profile, saved: &[SavedProxy]) -> Option<ProxyConfig> {
        match &p.proxy {
            ProxySetting::Direct => None,
            ProxySetting::Custom(c) if c.is_valid() => Some(c.clone()),
            ProxySetting::Custom(_) => None,
            ProxySetting::Saved { id } => saved.iter().find(|s| &s.id == id).map(|s| s.config.clone()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloneMode {
    /// Everything: logins, cookies, history, extensions. The copies can be linked by sites that
    /// see both, because they share cookies.
    Exact,
    /// Extensions, their settings and bookmarks only. The copy starts signed out with an empty history.
    ExtensionsOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClearKind {
    Cookies,
    History,
    Cache,
}

/// Files that belong to one running browser or can be rebuilt: never copied.
fn is_volatile(rel: &Path) -> bool {
    let s = rel.to_string_lossy().replace('\\', "/");
    let name = rel.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    const NAMES: &[&str] = &[
        "SingletonLock",
        "SingletonSocket",
        "SingletonCookie",
        "lockfile",
        "LOCK",
        "DevToolsActivePort",
        "Cache",
        "Code Cache",
        "GPUCache",
        "DawnCache",
        "DawnGraphiteCache",
        "DawnWebGPUCache",
        "GrShaderCache",
        "GraphiteDawnCache",
        "ShaderCache",
        "Crashpad",
        "BrowserMetrics",
        "component_crx_cache",
        "optimization_guide_model_store",
        "OnDeviceHeadSuggestModel",
        "Safe Browsing",
        "screen_ai",
        "WasmTtsEngine",
        "segmentation_platform",
    ];
    NAMES.contains(&name.as_str()) || name.ends_with(".pma") || s.ends_with("Service Worker/CacheStorage")
}

/// What an "extensions only" clone keeps.
fn is_portable_setup(rel: &Path) -> bool {
    let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect();
    match parts.as_slice() {
        [first] if first == "Default" => true,
        [first, second, ..] if first == "Default" => matches!(
            second.as_str(),
            "Extensions"
                | "Local Extension Settings"
                | "Extension State"
                | "Extension Rules"
                | "Extension Scripts"
                | "Managed Extension Settings"
                | "Sync Extension Settings"
                | "Preferences"
                | "Secure Preferences"
                | "Bookmarks"
        ),
        _ => false,
    }
}

/// Remove values that identify the original profile from a copied `Preferences` file.
fn scrub_identity_prefs(path: &Path, deep: bool) -> io::Result<()> {
    let Ok(text) = fs::read_to_string(path) else { return Ok(()) };
    let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&text) else { return Ok(()) };
    let Some(obj) = v.as_object_mut() else { return Ok(()) };
    if let Some(media) = obj.get_mut("media").and_then(|m| m.as_object_mut()) {
        media.remove("device_id_salt");
        media.remove("storage_id_salt");
    }
    if deep {
        for key in [
            "account_info",
            "account_tracker_service_last_update",
            "gaia_cookie",
            "google",
            "signin",
            "sync",
            "invalidation",
            "zerosuggest",
            "privacy_sandbox",
            "sessions",
            "devtools",
            "web_apps",
            "ntp",
            "safety_hub",
            "optimization_guide",
            "segmentation_platform",
        ] {
            obj.remove(key);
        }
        if let Some(profile) = obj.get_mut("profile").and_then(|m| m.as_object_mut()) {
            profile.remove("content_settings");
            profile.remove("last_engagement_time");
            profile.remove("exit_type");
        }
    }
    write_atomic(path, serde_json::to_string(&v).unwrap_or(text).as_bytes())
}

/// True if another process holds an exclusive lock on `path`.
pub fn is_locked(path: &Path) -> bool {
    let Ok(f) = OpenOptions::new().read(true).write(true).open(path) else { return false };
    match f.try_lock() {
        Ok(()) => {
            let _ = f.unlock();
            false
        }
        Err(fs::TryLockError::WouldBlock) => true,
        Err(fs::TryLockError::Error(_)) => false,
    }
}

/// Take the exclusive lock on `path`, creating it. Returns `None` if someone else holds it.
pub fn try_lock_file(path: &Path) -> io::Result<Option<File>> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let f = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path)?;
    match f.try_lock() {
        Ok(()) => Ok(Some(f)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(e)) => Err(e),
    }
}

/// Read a `profile.json`, falling back to its backup (and restoring it) if it is damaged.
fn read_profile_file(file: &Path) -> io::Result<Profile> {
    match read_json::<Profile>(file) {
        Ok(p) => Ok(p),
        Err(e) => {
            let backup = file.with_extension("json.bak");
            match read_json::<Profile>(&backup) {
                Ok(p) => {
                    log_warn!("{} was damaged ({e}); restored the previous version", file.display());
                    let _ = fs::copy(file, file.with_extension("json.damaged"));
                    let _ = fs::copy(&backup, file);
                    Ok(p)
                }
                Err(_) => {
                    log_error!("could not read {}: {e}", file.display());
                    Err(e)
                }
            }
        }
    }
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> io::Result<T> {
    let bytes = fs::read(path)?;
    serde_json::from_slice(&bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

fn read_json_or_default<T: DeserializeOwned + Default>(path: &Path) -> T {
    match fs::read(path) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(v) => v,
            Err(e) => {
                log_warn!("{} is damaged ({e}); keeping a copy and starting fresh", path.display());
                let _ = fs::copy(path, path.with_extension("damaged.json"));
                T::default()
            }
        },
        Err(_) => T::default(),
    }
}

pub fn write_json<T: Serialize + ?Sized>(path: &Path, value: &T) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
    write_atomic(path, &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store() -> (Store, PathBuf) {
        let root = std::env::temp_dir().join(format!("guise-store-{}", new_id()));
        (Store::open(DataDir::new(&root)).unwrap(), root)
    }

    #[test]
    fn ids() {
        let a = new_id();
        assert_eq!(a.len(), 12);
        assert!(is_valid_id(&a));
        assert!(!is_valid_id("../etc"));
        assert!(!is_valid_id(""));
    }

    #[test]
    fn save_load_delete() {
        let (store, root) = temp_store();
        for i in 0..25 {
            let p = Profile { id: new_id(), name: format!("P{i}"), created_at: i, ..Default::default() };
            store.save_profile(&p).unwrap();
        }
        // A damaged file is skipped, not fatal.
        fs::create_dir_all(root.join("profiles/broken")).unwrap();
        fs::write(root.join("profiles/broken/profile.json"), b"{nope").unwrap();
        let (all, damaged) = store.load_profiles_report();
        assert_eq!(all.len(), 25);
        assert_eq!(damaged, vec!["broken".to_string()]);
        assert_eq!(all[0].name, "P0");
        let id = all[3].id.clone();
        assert_eq!(store.load_profile(&id).unwrap().name, "P3");
        store.delete_profile(&id).unwrap();
        assert_eq!(store.load_profiles().len(), 24);
        util::remove_dir_all_retry(&root).unwrap();
    }

    #[test]
    fn damaged_profile_is_recovered_from_backup() {
        let (store, root) = temp_store();
        let mut p = Profile { id: new_id(), name: "First".into(), ..Default::default() };
        store.save_profile(&p).unwrap();
        p.name = "Second".into();
        store.save_profile(&p).unwrap();
        fs::write(store.dir.profile_file(&p.id), b"{ damaged").unwrap();
        let (all, damaged) = store.load_profiles_report();
        assert!(damaged.is_empty());
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].name, "First", "the last good version comes back");
        assert!(store.load_profile(&p.id).is_ok(), "and the file itself is repaired");
        util::remove_dir_all_retry(&root).unwrap();
    }

    #[test]
    fn locks_report_running() {
        let (store, root) = temp_store();
        let p = Profile { id: new_id(), name: "L".into(), ..Default::default() };
        store.save_profile(&p).unwrap();
        assert!(!store.is_running(&p.id));
        let guard = try_lock_file(&store.dir.lock_file(&p.id)).unwrap().expect("lock");
        assert!(try_lock_file(&store.dir.lock_file(&p.id)).unwrap().is_none());
        assert!(store.delete_profile(&p.id).is_err());
        drop(guard);
        assert!(!store.is_running(&p.id));
        util::remove_dir_all_retry(&root).unwrap();
    }

    #[test]
    fn clone_scrubs_salts_and_skips_volatile_files() {
        let (store, root) = temp_store();
        let src = store.dir.browser_dir("src");
        fs::create_dir_all(src.join("Default/Extensions/abc")).unwrap();
        fs::create_dir_all(src.join("Default/Cache")).unwrap();
        fs::write(src.join("Default/Extensions/abc/manifest.json"), b"{}").unwrap();
        fs::write(src.join("Default/Cache/data"), b"x").unwrap();
        fs::write(src.join("Default/History"), b"h").unwrap();
        fs::write(src.join("SingletonLock"), b"l").unwrap();
        fs::write(src.join("Default/Preferences"), br#"{"media":{"device_id_salt":"S1","other":1},"account_info":[1],"extensions":{"settings":{}}}"#)
            .unwrap();

        store.clone_browser_data("src", "full", CloneMode::Exact).unwrap();
        let full = store.dir.browser_dir("full");
        assert!(full.join("Default/History").exists());
        assert!(!full.join("Default/Cache").exists());
        assert!(!full.join("SingletonLock").exists());
        let prefs = fs::read_to_string(full.join("Default/Preferences")).unwrap();
        assert!(!prefs.contains("S1") && prefs.contains("account_info"));

        store.clone_browser_data("src", "ext", CloneMode::ExtensionsOnly).unwrap();
        let ext = store.dir.browser_dir("ext");
        assert!(ext.join("Default/Extensions/abc/manifest.json").exists());
        assert!(!ext.join("Default/History").exists());
        let prefs = fs::read_to_string(ext.join("Default/Preferences")).unwrap();
        assert!(!prefs.contains("S1") && !prefs.contains("account_info") && prefs.contains("extensions"));
        util::remove_dir_all_retry(&root).unwrap();
    }
}
