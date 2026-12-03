//! Finding Chromium-based browsers installed on this computer.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::ua::Brand;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Engine {
    pub name: String,
    pub brand: Brand,
    pub path: PathBuf,
    pub version: Option<String>,
}

impl Engine {
    pub fn major(&self) -> Option<u32> {
        self.version.as_deref()?.split('.').next()?.parse().ok()
    }
    pub fn label(&self) -> String {
        match &self.version {
            Some(v) => format!("{} {}", self.name, v.split('.').next().unwrap_or(v)),
            None => self.name.clone(),
        }
    }
}

struct Candidate {
    name: &'static str,
    brand: Brand,
    rel: &'static str,
}

/// Every supported browser found on this computer, best first.
pub fn discover(extra_dirs: &[PathBuf]) -> Vec<Engine> {
    let mut found: Vec<Engine> = Vec::new();
    let mut push = |name: &str, brand: Brand, path: PathBuf| {
        if !path.is_file() {
            return;
        }
        let canonical = std::fs::canonicalize(&path).unwrap_or(path.clone());
        if found.iter().any(|e| std::fs::canonicalize(&e.path).unwrap_or(e.path.clone()) == canonical) {
            return;
        }
        let version = version_of(&path);
        found.push(Engine { name: name.to_string(), brand, path, version });
    };

    #[cfg(target_os = "macos")]
    {
        const LIST: &[Candidate] = &[
            Candidate { name: "Google Chrome", brand: Brand::Chrome, rel: "Google Chrome.app/Contents/MacOS/Google Chrome" },
            Candidate { name: "Chromium", brand: Brand::Chromium, rel: "Chromium.app/Contents/MacOS/Chromium" },
            Candidate { name: "Microsoft Edge", brand: Brand::Edge, rel: "Microsoft Edge.app/Contents/MacOS/Microsoft Edge" },
            Candidate { name: "Brave", brand: Brand::Brave, rel: "Brave Browser.app/Contents/MacOS/Brave Browser" },
            Candidate { name: "Google Chrome Beta", brand: Brand::Chrome, rel: "Google Chrome Beta.app/Contents/MacOS/Google Chrome Beta" },
            Candidate { name: "Google Chrome Dev", brand: Brand::Chrome, rel: "Google Chrome Dev.app/Contents/MacOS/Google Chrome Dev" },
            Candidate { name: "Google Chrome Canary", brand: Brand::Chrome, rel: "Google Chrome Canary.app/Contents/MacOS/Google Chrome Canary" },
            Candidate {
                name: "Chrome for Testing",
                brand: Brand::Chrome,
                rel: "Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing",
            },
            Candidate { name: "Vivaldi", brand: Brand::Vivaldi, rel: "Vivaldi.app/Contents/MacOS/Vivaldi" },
        ];
        let mut roots = vec![PathBuf::from("/Applications"), crate::paths::home_dir().join("Applications")];
        roots.extend(extra_dirs.iter().cloned());
        for c in LIST {
            for root in &roots {
                push(c.name, c.brand, root.join(c.rel));
            }
        }
    }

    #[cfg(windows)]
    {
        const LIST: &[Candidate] = &[
            Candidate { name: "Google Chrome", brand: Brand::Chrome, rel: r"Google\Chrome\Application\chrome.exe" },
            Candidate { name: "Chromium", brand: Brand::Chromium, rel: r"Chromium\Application\chrome.exe" },
            Candidate { name: "Microsoft Edge", brand: Brand::Edge, rel: r"Microsoft\Edge\Application\msedge.exe" },
            Candidate { name: "Brave", brand: Brand::Brave, rel: r"BraveSoftware\Brave-Browser\Application\brave.exe" },
            Candidate { name: "Google Chrome Beta", brand: Brand::Chrome, rel: r"Google\Chrome Beta\Application\chrome.exe" },
            Candidate { name: "Google Chrome Canary", brand: Brand::Chrome, rel: r"Google\Chrome SxS\Application\chrome.exe" },
            Candidate { name: "Vivaldi", brand: Brand::Vivaldi, rel: r"Vivaldi\Application\vivaldi.exe" },
        ];
        let mut roots: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA", "ProgramW6432"]
            .iter()
            .filter_map(|v| std::env::var_os(v).map(PathBuf::from))
            .collect();
        roots.extend(extra_dirs.iter().cloned());
        for c in LIST {
            for root in &roots {
                push(c.name, c.brand, root.join(c.rel));
            }
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        const LIST: &[Candidate] = &[
            Candidate { name: "Google Chrome", brand: Brand::Chrome, rel: "google-chrome-stable" },
            Candidate { name: "Google Chrome", brand: Brand::Chrome, rel: "google-chrome" },
            Candidate { name: "Chromium", brand: Brand::Chromium, rel: "chromium" },
            Candidate { name: "Chromium", brand: Brand::Chromium, rel: "chromium-browser" },
            Candidate { name: "Microsoft Edge", brand: Brand::Edge, rel: "microsoft-edge-stable" },
            Candidate { name: "Microsoft Edge", brand: Brand::Edge, rel: "microsoft-edge" },
            Candidate { name: "Brave", brand: Brand::Brave, rel: "brave-browser" },
            Candidate { name: "Brave", brand: Brand::Brave, rel: "brave" },
            Candidate { name: "Google Chrome Beta", brand: Brand::Chrome, rel: "google-chrome-beta" },
            Candidate { name: "Vivaldi", brand: Brand::Vivaldi, rel: "vivaldi-stable" },
        ];
        let path_dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
        let mut dirs = path_dirs;
        for d in ["/usr/bin", "/usr/local/bin", "/snap/bin", "/opt/google/chrome", "/var/lib/flatpak/exports/bin"] {
            dirs.push(PathBuf::from(d));
        }
        dirs.extend(extra_dirs.iter().cloned());
        for c in LIST {
            for d in &dirs {
                push(c.name, c.brand, d.join(c.rel));
            }
        }
        push("Google Chrome", Brand::Chrome, PathBuf::from("/opt/google/chrome/chrome"));
    }

    found
}

/// Describe a browser executable chosen by hand.
pub fn from_path(path: &Path) -> Option<Engine> {
    if !path.is_file() {
        return None;
    }
    let lower = path.to_string_lossy().to_lowercase();
    let (name, brand) = if lower.contains("edge") {
        ("Microsoft Edge", Brand::Edge)
    } else if lower.contains("brave") {
        ("Brave", Brand::Brave)
    } else if lower.contains("vivaldi") {
        ("Vivaldi", Brand::Vivaldi)
    } else if lower.contains("opera") {
        ("Opera", Brand::Opera)
    } else if lower.contains("chromium") {
        ("Chromium", Brand::Chromium)
    } else if lower.contains("testing") {
        ("Chrome for Testing", Brand::Chrome)
    } else {
        ("Google Chrome", Brand::Chrome)
    };
    Some(Engine { name: name.into(), brand, path: path.to_path_buf(), version: version_of(path) })
}

/// The engine to use: the configured one if it still exists, otherwise the best one found.
pub fn choose(preferred: Option<&str>, found: &[Engine]) -> Option<Engine> {
    if let Some(p) = preferred.filter(|p| !p.is_empty()) {
        let path = PathBuf::from(p);
        if let Some(e) = found.iter().find(|e| e.path == path) {
            return Some(e.clone());
        }
        if let Some(e) = from_path(&path) {
            return Some(e);
        }
    }
    found.first().cloned()
}

/// Version without starting the browser where the platform allows it.
pub fn version_of(path: &Path) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        // <App>.app/Contents/MacOS/<exe> -> <App>.app/Contents/Frameworks/*.framework/Versions/<version>
        let contents = path.parent()?.parent()?;
        let frameworks = contents.join("Frameworks");
        for fw in std::fs::read_dir(&frameworks).ok()?.flatten() {
            if !fw.file_name().to_string_lossy().ends_with(".framework") {
                continue;
            }
            if let Some(v) = newest_version_dir(&fw.path().join("Versions")) {
                return Some(v);
            }
        }
        None
    }
    #[cfg(windows)]
    {
        // ...\Application\chrome.exe next to ...\Application\<version>\
        newest_version_dir(path.parent()?)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let out =
            std::process::Command::new(path).arg("--version").stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        text.split_whitespace().find(|w| is_version(w)).map(|s| s.to_string())
    }
}

#[allow(dead_code)]
fn newest_version_dir(dir: &Path) -> Option<String> {
    let mut best: Option<(Vec<u32>, String)> = None;
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !is_version(&name) {
            continue;
        }
        let key: Vec<u32> = name.split('.').filter_map(|p| p.parse().ok()).collect();
        if best.as_ref().is_none_or(|(k, _)| key > *k) {
            best = Some((key, name));
        }
    }
    best.map(|(_, n)| n)
}

fn is_version(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    parts.len() == 4 && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn version_strings() {
        assert!(is_version("158.0.8127.108"));
        assert!(!is_version("158.0"));
        assert!(!is_version("Current"));
    }
    #[test]
    fn discovery_does_not_panic() {
        let found = discover(&[]);
        for e in &found {
            assert!(e.path.is_file());
        }
    }
    #[test]
    fn labels() {
        let e = Engine { name: "Google Chrome".into(), brand: Brand::Chrome, path: "x".into(), version: Some("158.0.1.2".into()) };
        assert_eq!(e.label(), "Google Chrome 158");
        assert_eq!(e.major(), Some(158));
    }
}
