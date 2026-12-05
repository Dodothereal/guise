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
    /// Damaged files found while loading, in words for the user. See [`Store::take_problems`].
    problems: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

impl Store {
    pub fn open(dir: DataDir) -> io::Result<Self> {
        fs::create_dir_all(dir.profiles_dir())?;
        fs::create_dir_all(dir.logs_dir())?;
        Ok(Self { dir, problems: Default::default() })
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
        let results: Vec<Result<(Profile, bool), String>> = std::thread::scope(|s| {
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
                                        .map(|(mut p, restored)| {
                                            // The folder name is the source of truth for the id.
                                            p.id = name.clone();
                                            (p, restored)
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
                Ok((p, restored)) => {
                    if restored {
                        self.note_restored(&p.name);
                    }
                    out.push(p);
                }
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
        let (mut p, restored) = read_profile_file(&self.dir.profile_file(id))?;
        if restored {
            self.note_restored(&p.name);
        }
        p.id = id.to_string();
        Ok(p)
    }

    fn note_restored(&self, name: &str) {
        self.note(format!("The file of profile \u{201c}{name}\u{201d} was damaged and has been restored from its backup."));
    }

    pub fn save_profile(&self, p: &Profile) -> io::Result<()> {
        if !is_valid_id(&p.id) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid profile id"));
        }
        fs::create_dir_all(self.dir.browser_dir(&p.id))?;
        write_with_backup(&self.dir.profile_file(&p.id), p)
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
        let path = self.dir.settings_file();
        let mut s: Settings = self.read_small(&path, "Settings");
        if migrate_settings(&mut s) && path.exists() {
            let _ = write_with_backup(&path, &s);
        }
        s
    }
    pub fn save_settings(&self, s: &Settings) -> io::Result<()> {
        write_with_backup(&self.dir.settings_file(), s)
    }
    pub fn load_proxies(&self) -> Vec<SavedProxy> {
        self.read_small(&self.dir.proxies_file(), "The saved proxies")
    }
    pub fn save_proxies(&self, p: &[SavedProxy]) -> io::Result<()> {
        write_with_backup(&self.dir.proxies_file(), &p)
    }
    pub fn load_groups(&self) -> Vec<Group> {
        self.read_small(&self.dir.groups_file(), "The groups")
    }
    pub fn save_groups(&self, g: &[Group]) -> io::Result<()> {
        write_with_backup(&self.dir.groups_file(), &g)
    }

    /// Damaged files found so far, described for the user; each is reported once.
    pub fn take_problems(&self) -> Vec<String> {
        self.problems.lock().map(|mut p| std::mem::take(&mut *p)).unwrap_or_default()
    }

    /// Read one of the small shared files. A damaged file is restored from its backup when there
    /// is one; otherwise a copy is kept and the defaults are used. Either way the user is told.
    fn read_small<T: DeserializeOwned + Default + Serialize>(&self, path: &Path, what: &str) -> T {
        let bytes = match fs::read(path) {
            Ok(b) => b,
            Err(_) => return T::default(),
        };
        let e = match serde_json::from_slice::<T>(&bytes) {
            Ok(v) => return v,
            Err(e) => e,
        };
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let damaged = path.with_extension("damaged.json");
        let _ = fs::copy(path, &damaged);
        let message = match read_json::<T>(&backup_path(path)) {
            Ok(v) => {
                log_warn!("{} was damaged ({e}); restored it from the backup", path.display());
                let _ = write_json(path, &v);
                self.note(format!("{what} file ({name}) was damaged and has been restored from its backup."));
                return v;
            }
            Err(_) => {
                log_warn!("{} is damaged ({e}); kept a copy and started fresh", path.display());
                format!(
                    "{what} file ({name}) was damaged and could not be restored, so it starts empty. A copy was kept as {}.",
                    damaged.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
                )
            }
        };
        self.note(message);
        T::default()
    }

    fn note(&self, message: String) {
        if let Ok(mut p) = self.problems.lock()
            && !p.contains(&message)
        {
            p.push(message);
        }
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

fn backup_path(file: &Path) -> PathBuf {
    let mut name = file.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".bak");
    file.with_file_name(name)
}

/// Write `value` atomically, then the same bytes to `<file>.bak`. The backup always holds the
/// latest good version, from the very first save on.
fn write_with_backup<T: Serialize + ?Sized>(file: &Path, value: &T) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
    write_atomic(file, &bytes)?;
    let _ = write_atomic(&backup_path(file), &bytes);
    Ok(())
}

/// Read a `profile.json`, falling back to its backup (and restoring it) if it is damaged.
/// Read a `profile.json` (and whether it had to be restored from its backup). A profile from an
/// older version is brought up to date and written back; one without a backup gets one.
fn read_profile_file(file: &Path) -> io::Result<(Profile, bool)> {
    let (mut p, restored) = read_profile_raw(file)?;
    let before = p.schema;
    migrate(&mut p);
    if p.schema != before {
        // Keep the file as the older version wrote it, once, next to the updated one.
        let original = file.with_file_name(format!("profile.schema{before}.json"));
        if !original.exists() {
            let _ = fs::copy(file, &original);
        }
        let _ = write_with_backup(file, &p);
    } else if !backup_path(file).exists()
        && let Ok(bytes) = fs::read(file)
    {
        let _ = write_atomic(&backup_path(file), &bytes);
    }
    Ok((p, restored))
}

fn read_profile_raw(file: &Path) -> io::Result<(Profile, bool)> {
    match read_json::<Profile>(file) {
        Ok(p) => Ok((p, false)),
        Err(e) => {
            let backup = backup_path(file);
            match read_json::<Profile>(&backup) {
                Ok(p) => {
                    log_warn!("{} was damaged ({e}); restored the previous version", file.display());
                    let _ = fs::copy(file, file.with_extension("json.damaged"));
                    let _ = fs::copy(&backup, file);
                    Ok((p, true))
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
        assert_eq!(all[0].name, "Second", "the last good version comes back");
        assert!(store.load_profile(&p.id).is_ok(), "and the file itself is repaired");
        // A profile saved only once (never edited) can be recovered too.
        let q = Profile { id: new_id(), name: "Once".into(), ..Default::default() };
        store.save_profile(&q).unwrap();
        fs::write(store.dir.profile_file(&q.id), b"").unwrap();
        assert_eq!(store.load_profile(&q.id).unwrap().name, "Once");
        util::remove_dir_all_retry(&root).unwrap();
    }

    #[test]
    fn damaged_shared_files_are_restored_and_reported() {
        let (store, root) = temp_store();
        let s = Settings { bulk_concurrency: 7, ..Default::default() };
        store.save_settings(&s).unwrap();
        fs::write(store.dir.settings_file(), b"{ nope").unwrap();
        assert_eq!(store.load_settings().bulk_concurrency, 7);
        let problems = store.take_problems();
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("restored"), "{problems:?}");
        assert!(store.take_problems().is_empty(), "reported once");
        // Without a backup the defaults are used, and the user is told where the copy went.
        fs::write(store.dir.groups_file(), b"[{").unwrap();
        assert!(store.load_groups().is_empty());
        assert!(store.take_problems()[0].contains("damaged.json"));
        util::remove_dir_all_retry(&root).unwrap();
    }

    #[test]
    fn old_profiles_are_migrated() {
        let (store, root) = temp_store();
        let id = new_id();
        fs::create_dir_all(store.dir.profile_dir(&id)).unwrap();
        let mut p = Profile { id: id.clone(), name: "Old".into(), schema: 1, ..Default::default() };
        p.fingerprint.hardware_concurrency = 16;
        p.fingerprint.device_memory = 4;
        p.fingerprint.rects_noise = true;
        write_json(&store.dir.profile_file(&id), &p).unwrap();
        let got = store.load_profile(&id).unwrap();
        assert_eq!(
            (got.schema, got.fingerprint.hardware_concurrency, got.fingerprint.device_memory, got.fingerprint.rects_noise),
            (PROFILE_SCHEMA, 0, 0, false)
        );
        // Written back, with a backup, so it survives damage like a profile saved today.
        let on_disk: Profile = read_json(&store.dir.profile_file(&id)).unwrap();
        assert_eq!(on_disk.schema, PROFILE_SCHEMA);
        assert!(backup_path(&store.dir.profile_file(&id)).exists());
        // The file as the old version wrote it is kept.
        let original: Profile = read_json(&store.dir.profile_dir(&id).join("profile.schema1.json")).unwrap();
        assert_eq!((original.schema, original.fingerprint.hardware_concurrency), (1, 16));
        // A profile restored from its backup is reported once.
        fs::write(store.dir.profile_file(&id), b"{").unwrap();
        assert_eq!(store.load_profiles().len(), 1);
        let problems = store.take_problems();
        assert!(problems.len() == 1 && problems[0].contains("Old") && problems[0].contains("restored"), "{problems:?}");
        util::remove_dir_all_retry(&root).unwrap();
    }

    #[test]
    fn old_settings_are_migrated() {
        let (store, root) = temp_store();
        // Written by 0.2.1: no schema, and new profiles shared this computer's screen.
        fs::write(store.dir.settings_file(), br#"{"theme":"dark","new_profile":{"randomize_screen":false}}"#).unwrap();
        let s = store.load_settings();
        assert_eq!((s.schema, s.new_profile.randomize_screen, s.theme), (SETTINGS_SCHEMA, true, ThemePref::Dark));
        let on_disk: Settings = read_json(&store.dir.settings_file()).unwrap();
        assert_eq!(on_disk.schema, SETTINGS_SCHEMA);
        // Today's settings are left as they are.
        let mut now = Settings::default();
        now.new_profile.randomize_screen = false;
        store.save_settings(&now).unwrap();
        assert!(!store.load_settings().new_profile.randomize_screen);
        // A fresh folder writes nothing.
        let (fresh, root2) = temp_store();
        assert_eq!(fresh.load_settings().schema, SETTINGS_SCHEMA);
        assert!(!fresh.dir.settings_file().exists());
        util::remove_dir_all_retry(&root).unwrap();
        util::remove_dir_all_retry(&root2).unwrap();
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
