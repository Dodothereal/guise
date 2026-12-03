//! User-agent strings and User-Agent Client Hints, built the way Chromium builds them.
//!
//! Only used when a profile claims a different operating system than the one it runs on; a
//! profile that keeps the host OS sends the browser's own, untouched values.

use serde_json::{Value, json};

use crate::model::OsChoice;

/// Which Chromium-based browser brand an engine reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Brand {
    #[default]
    Chrome,
    Chromium,
    Edge,
    Brave,
    Opera,
    Vivaldi,
}

impl Brand {
    /// The brand name in `Sec-CH-UA`, or `None` for plain Chromium (which lists only "Chromium").
    pub fn ch_name(self) -> Option<&'static str> {
        match self {
            Brand::Chrome => Some("Google Chrome"),
            Brand::Edge => Some("Microsoft Edge"),
            Brand::Brave => Some("Brave"),
            Brand::Opera => Some("Opera"),
            Brand::Chromium | Brand::Vivaldi => None,
        }
    }
}

/// Chromium's GREASE brand list (`components/embedder_support/user_agent_utils.cc`), seeded by
/// the major version. Verified against Chrome 158: `Chromium/158, Not.A/Brand/24, Google Chrome/158`.
pub fn brand_list(major: u32, brand: Brand, version: &str, full: bool) -> Vec<(String, String)> {
    const GREASEY_CHARS: [&str; 11] = [" ", "(", ":", "-", ".", "/", ")", ";", "=", "?", "_"];
    const GREASED_VERSIONS: [&str; 3] = ["8", "99", "24"];
    const ORDERS: [[usize; 3]; 6] = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];
    let seed = major as usize;
    let grease_brand = format!("Not{}A{}Brand", GREASEY_CHARS[seed % GREASEY_CHARS.len()], GREASEY_CHARS[(seed + 1) % GREASEY_CHARS.len()]);
    let mut grease_version = GREASED_VERSIONS[seed % GREASED_VERSIONS.len()].to_string();
    if full {
        grease_version.push_str(".0.0.0");
    }
    let grease = (grease_brand, grease_version);
    let chromium = ("Chromium".to_string(), version.to_string());
    match brand.ch_name() {
        Some(name) => {
            let order = ORDERS[seed % 6];
            let mut list = vec![(String::new(), String::new()); 3];
            list[order[0]] = grease;
            list[order[1]] = chromium;
            list[order[2]] = (name.to_string(), version.to_string());
            list
        }
        None => {
            let chromium_index = seed % 2;
            let mut list = vec![(String::new(), String::new()); 2];
            list[chromium_index] = chromium;
            list[(chromium_index + 1) % 2] = grease;
            list
        }
    }
}

/// The reduced User-Agent string Chromium sends for `os`.
pub fn user_agent(os: OsChoice, major: u32, brand: Brand) -> String {
    let platform = match os.resolve() {
        OsChoice::Windows => "Windows NT 10.0; Win64; x64",
        OsChoice::Linux => "X11; Linux x86_64",
        _ => "Macintosh; Intel Mac OS X 10_15_7",
    };
    let mut ua = format!("Mozilla/5.0 ({platform}) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{major}.0.0.0 Safari/537.36");
    match brand {
        Brand::Edge => ua.push_str(&format!(" Edg/{major}.0.0.0")),
        Brand::Opera => ua.push_str(&format!(" OPR/{major}.0.0.0")),
        _ => {}
    }
    ua
}

/// `navigator.platform`
pub fn navigator_platform(os: OsChoice) -> &'static str {
    match os.resolve() {
        OsChoice::Windows => "Win32",
        OsChoice::Linux => "Linux x86_64",
        _ => "MacIntel",
    }
}

/// `Sec-CH-UA-Platform`
pub fn ch_platform(os: OsChoice) -> &'static str {
    match os.resolve() {
        OsChoice::Windows => "Windows",
        OsChoice::Linux => "Linux",
        _ => "macOS",
    }
}

/// Plausible `Sec-CH-UA-Platform-Version` values per OS, most common first.
pub fn platform_versions(os: OsChoice) -> &'static [&'static str] {
    match os.resolve() {
        // Windows reports the UniversalApiContract version: 10.0.0 is Windows 10, 15+ is Windows 11.
        OsChoice::Windows => &["19.0.0", "15.0.0", "10.0.0", "14.0.0"],
        OsChoice::Linux => &["6.8.0", "6.11.0", "6.14.0", "6.17.0", "6.5.0"],
        _ => &["15.7.2", "26.1.0", "26.3.0", "15.6.1", "14.7.6", "27.0.1"],
    }
}

/// The `userAgentMetadata` object for `Emulation.setUserAgentOverride`.
pub fn metadata(os: OsChoice, platform_version: &str, architecture: &str, full_version: &str, brand: Brand) -> Value {
    let major: u32 = full_version.split('.').next().and_then(|m| m.parse().ok()).unwrap_or(0);
    let to_json =
        |list: Vec<(String, String)>| -> Value { Value::Array(list.into_iter().map(|(b, v)| json!({ "brand": b, "version": v })).collect()) };
    json!({
        "brands": to_json(brand_list(major, brand, &major.to_string(), false)),
        "fullVersionList": to_json(brand_list(major, brand, full_version, true)),
        "fullVersion": full_version,
        "platform": ch_platform(os),
        "platformVersion": platform_version,
        "architecture": architecture,
        "model": "",
        "mobile": false,
        "bitness": "64",
        "wow64": false,
        "formFactors": ["Desktop"],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[(String, String)]) -> Vec<String> {
        list.iter().map(|(b, v)| format!("{b}/{v}")).collect()
    }

    #[test]
    fn grease_matches_chrome_158() {
        // Observed in Chrome 158.0.8127.108 on macOS.
        assert_eq!(names(&brand_list(158, Brand::Chrome, "158", false)), ["Chromium/158", "Not.A/Brand/24", "Google Chrome/158"]);
        assert_eq!(
            names(&brand_list(158, Brand::Chrome, "158.0.8127.108", true)),
            ["Chromium/158.0.8127.108", "Not.A/Brand/24.0.0.0", "Google Chrome/158.0.8127.108"]
        );
    }

    #[test]
    fn grease_matches_known_versions() {
        // Widely published values for older releases.
        assert_eq!(names(&brand_list(120, Brand::Chrome, "120", false)), ["Not_A Brand/8", "Chromium/120", "Google Chrome/120"]);
        assert_eq!(names(&brand_list(131, Brand::Chrome, "131", false)), ["Google Chrome/131", "Chromium/131", "Not_A Brand/24"]);
        assert_eq!(brand_list(131, Brand::Chromium, "131", false).len(), 2);
    }

    #[test]
    fn strings() {
        assert!(user_agent(OsChoice::Windows, 158, Brand::Chrome).contains("Windows NT 10.0; Win64; x64"));
        assert!(user_agent(OsChoice::Windows, 158, Brand::Edge).ends_with("Edg/158.0.0.0"));
        assert_eq!(navigator_platform(OsChoice::Linux), "Linux x86_64");
        let m = metadata(OsChoice::Windows, "19.0.0", "x86", "158.0.8127.108", Brand::Chrome);
        assert_eq!(m["platform"], "Windows");
        assert_eq!(m["brands"].as_array().unwrap().len(), 3);
    }
}
