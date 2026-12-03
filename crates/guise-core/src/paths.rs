//! Where Guise keeps its data.
//!
//! ```text
//! <data>/settings.json        app settings
//! <data>/proxies.json         saved proxies
//! <data>/groups.json          profile groups
//! <data>/host.json            cached facts about this machine and its browsers
//! <data>/logs/guise.log       manager log
//! <data>/profiles/<id>/profile.json   profile definition (written by the manager only)
//! <data>/profiles/<id>/browser/       the Chromium user-data-dir
//! <data>/profiles/<id>/run/           lock, status and logs of the running supervisor
//! ```

use std::path::{Path, PathBuf};

pub const APP_NAME: &str = "Guise";
pub const ENV_DATA_DIR: &str = "GUISE_DATA_DIR";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataDir {
    root: PathBuf,
}

impl DataDir {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// `GUISE_DATA_DIR` if set, otherwise the platform default.
    pub fn from_env() -> Self {
        match std::env::var_os(ENV_DATA_DIR) {
            Some(p) if !p.is_empty() => Self::new(PathBuf::from(p)),
            _ => Self::new(default_data_dir()),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn settings_file(&self) -> PathBuf {
        self.root.join("settings.json")
    }
    pub fn proxies_file(&self) -> PathBuf {
        self.root.join("proxies.json")
    }
    pub fn groups_file(&self) -> PathBuf {
        self.root.join("groups.json")
    }
    pub fn host_file(&self) -> PathBuf {
        self.root.join("host.json")
    }
    pub fn logs_dir(&self) -> PathBuf {
        self.root.join("logs")
    }
    pub fn gui_lock_file(&self) -> PathBuf {
        self.root.join("manager.lock")
    }
    pub fn profiles_dir(&self) -> PathBuf {
        self.root.join("profiles")
    }
    pub fn profile_dir(&self, id: &str) -> PathBuf {
        self.profiles_dir().join(id)
    }
    pub fn profile_file(&self, id: &str) -> PathBuf {
        self.profile_dir(id).join("profile.json")
    }
    pub fn browser_dir(&self, id: &str) -> PathBuf {
        self.profile_dir(id).join("browser")
    }
    pub fn run_dir(&self, id: &str) -> PathBuf {
        self.profile_dir(id).join("run")
    }
    pub fn lock_file(&self, id: &str) -> PathBuf {
        self.run_dir(id).join("lock")
    }
    pub fn status_file(&self, id: &str) -> PathBuf {
        self.run_dir(id).join("status.json")
    }
    pub fn supervisor_log(&self, id: &str) -> PathBuf {
        self.run_dir(id).join("supervisor.log")
    }
    pub fn geo_cache_file(&self, id: &str) -> PathBuf {
        self.run_dir(id).join("geo.json")
    }
    pub fn engines_dir(&self) -> PathBuf {
        self.root.join("engines")
    }
}

/// The platform's conventional place for per-user application data.
///
/// macOS: `~/Library/Application Support/Guise`; Windows: `%LOCALAPPDATA%\Guise` (browser data
/// is large and must not roam); Linux: `$XDG_DATA_HOME/guise` or `~/.local/share/guise`.
pub fn default_data_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        home_dir().join("Library").join("Application Support").join(APP_NAME)
    }
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| home_dir().join("AppData").join("Local")).join(APP_NAME)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join(".local").join("share"))
            .join("guise")
    }
}

pub fn home_dir() -> PathBuf {
    #[cfg(windows)]
    let var = "USERPROFILE";
    #[cfg(not(windows))]
    let var = "HOME";
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
}

/// A short, private directory for local sockets (Unix socket paths are limited to ~104 bytes).
#[cfg(unix)]
pub fn runtime_dir() -> PathBuf {
    let uid = unsafe { libc::getuid() };
    let base = std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()).map(PathBuf::from).map(|p| p.join("guise")).unwrap_or_else(|| {
        // macOS gives every user a private $TMPDIR; elsewhere fall back to /tmp/guise-<uid>.
        match std::env::var_os("TMPDIR") {
            Some(t) if cfg!(target_os = "macos") && !t.is_empty() => PathBuf::from(t).join("guise"),
            _ => PathBuf::from(format!("/tmp/guise-{uid}")),
        }
    });
    let _ = crate::util::create_private_dir(&base);
    base
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layout() {
        let d = DataDir::new("/data");
        assert_eq!(d.browser_dir("abc"), PathBuf::from("/data/profiles/abc/browser"));
        assert_eq!(d.lock_file("abc"), PathBuf::from("/data/profiles/abc/run/lock"));
        assert!(default_data_dir().to_string_lossy().to_lowercase().contains("guise"));
    }
}
