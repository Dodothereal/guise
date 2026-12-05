//! Everything Guise stores. All types deserialize with defaults for missing fields so that
//! files written by older or newer versions keep loading.

use serde::{Deserialize, Serialize};

pub type ProfileId = String;

/// Current on-disk schema of `profile.json`.
pub const PROFILE_SCHEMA: u32 = 2;

/// Bring a profile written by an older version up to date.
pub fn migrate(p: &mut Profile) {
    if p.schema < 2 {
        // 0.1.0 picked cores and memory on their own, which could add up to a machine that
        // doesn't exist. They now follow the device model; measurement noise is now opt-in.
        p.fingerprint.hardware_concurrency = 0;
        p.fingerprint.device_memory = 0;
        p.fingerprint.rects_noise = false;
        p.schema = 2;
    }
}

// ---------------------------------------------------------------------------------------------
// Profiles
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Profile {
    pub schema: u32,
    pub id: ProfileId,
    pub name: String,
    /// Id of a [`Group`], if any.
    pub group: Option<String>,
    pub tags: Vec<String>,
    /// Index into the profile colour palette (see `palette` in the app).
    pub color: u8,
    pub notes: String,
    pub pinned: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub last_opened_at: Option<i64>,
    pub open_count: u32,
    pub proxy: ProxySetting,
    pub fingerprint: Fingerprint,
    pub startup: Startup,
    /// Path of the browser executable for this profile; `None` uses the default engine.
    pub engine: Option<String>,
    /// Extra command-line switches for this profile only.
    pub extra_args: Vec<String>,
    pub window: WindowSetting,
    /// Shown in the browser frame and window title so windows of different profiles are easy to tell apart.
    pub mark_windows: bool,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            schema: PROFILE_SCHEMA,
            id: String::new(),
            name: String::new(),
            group: None,
            tags: Vec::new(),
            color: 0,
            notes: String::new(),
            pinned: false,
            created_at: 0,
            updated_at: 0,
            last_opened_at: None,
            open_count: 0,
            proxy: ProxySetting::Direct,
            fingerprint: Fingerprint::default(),
            startup: Startup::Restore,
            engine: None,
            extra_args: Vec::new(),
            window: WindowSetting::default(),
            mark_windows: true,
        }
    }
}

impl Profile {
    /// Lower-case text used by search: name, tags, notes and group id.
    pub fn search_haystack(&self) -> String {
        let mut s = self.name.to_lowercase();
        for t in &self.tags {
            s.push(' ');
            s.push_str(&t.to_lowercase());
        }
        s.push(' ');
        s.push_str(&self.notes.to_lowercase());
        s
    }
}

/// What the browser opens when the profile starts.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(tag = "mode", content = "urls", rename_all = "snake_case")]
pub enum Startup {
    /// Reopen the windows and tabs from last time.
    #[default]
    Restore,
    /// Open a new tab page.
    NewTab,
    /// Open these pages.
    Urls(Vec<String>),
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct WindowSetting {
    /// Fixed window size for every start; `None` lets the browser remember it.
    pub size: Option<(u32, u32)>,
    pub position: Option<(i32, i32)>,
}

// ---------------------------------------------------------------------------------------------
// Proxies
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum ProxySetting {
    /// No proxy: the profile uses this machine's connection.
    #[default]
    Direct,
    /// A proxy from the saved list.
    Saved { id: String },
    /// A proxy defined on this profile only.
    Custom(ProxyConfig),
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash, Default)]
#[serde(rename_all = "lowercase")]
pub enum ProxyKind {
    #[default]
    Http,
    Https,
    Socks4,
    Socks5,
}

impl ProxyKind {
    pub const ALL: [ProxyKind; 4] = [ProxyKind::Http, ProxyKind::Https, ProxyKind::Socks5, ProxyKind::Socks4];
    pub fn label(self) -> &'static str {
        match self {
            ProxyKind::Http => "HTTP",
            ProxyKind::Https => "HTTPS",
            ProxyKind::Socks4 => "SOCKS4",
            ProxyKind::Socks5 => "SOCKS5",
        }
    }
    pub fn scheme(self) -> &'static str {
        match self {
            ProxyKind::Http => "http",
            ProxyKind::Https => "https",
            ProxyKind::Socks4 => "socks4",
            ProxyKind::Socks5 => "socks5",
        }
    }
    pub fn default_port(self) -> u16 {
        match self {
            ProxyKind::Http => 8080,
            ProxyKind::Https => 443,
            ProxyKind::Socks4 | ProxyKind::Socks5 => 1080,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash, Default)]
#[serde(default)]
pub struct ProxyConfig {
    pub kind: ProxyKind,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
}

impl ProxyConfig {
    pub fn has_auth(&self) -> bool {
        !self.username.is_empty() || !self.password.is_empty()
    }
    pub fn is_valid(&self) -> bool {
        !self.host.trim().is_empty() && self.port != 0
    }
    /// `socks5://host:1080` without credentials, safe to show and log.
    pub fn display(&self) -> String {
        let host = if self.host.contains(':') && !self.host.starts_with('[') { format!("[{}]", self.host) } else { self.host.clone() };
        format!("{}://{}:{}", self.kind.scheme(), host, self.port)
    }
    /// A stable key for caches that changes whenever the endpoint or identity changes.
    pub fn cache_key(&self) -> String {
        format!("{:016x}", crate::util::hash64(format!("{}|{}|{}|{}", self.display(), self.username, self.password, "v1").as_bytes()))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct SavedProxy {
    pub id: String,
    pub label: String,
    pub config: ProxyConfig,
    pub created_at: i64,
    pub last_check: Option<ProxyCheck>,
}

/// Result of testing a proxy: where traffic leaves the internet and how fast the hop is.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct ProxyCheck {
    pub ok: bool,
    pub at: i64,
    pub error: Option<String>,
    pub latency_ms: u32,
    pub geo: Option<GeoInfo>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct GeoInfo {
    pub ip: String,
    pub country_code: String,
    pub country: String,
    pub region: String,
    pub city: String,
    pub timezone: String,
    pub latitude: f64,
    pub longitude: f64,
    pub org: String,
}

// ---------------------------------------------------------------------------------------------
// Fingerprints
// ---------------------------------------------------------------------------------------------

/// The identity a profile presents to websites. Generated once per profile and stable across
/// restarts, so sites see a consistent device, while every profile looks like a different one.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Fingerprint {
    /// Seeds every per-profile random choice and the canvas, WebGL, audio and text noise.
    pub seed: u64,
    /// Operating system the profile claims. `Host` keeps the real one (recommended).
    pub os: OsChoice,
    /// Platform version reported in client hints when `os` is not `Host`.
    pub platform_version: String,
    /// CPU cores to report; 0 follows the device model (see `fingerprint::resolve_hardware`).
    pub hardware_concurrency: u8,
    /// Memory to report in GB; 0 reports this computer's, as the browser itself would.
    pub device_memory: u8,
    pub screen: ScreenSetting,
    pub webgl: WebGlSetting,
    pub canvas_noise: bool,
    pub webgl_noise: bool,
    pub audio_noise: bool,
    /// Sub-pixel noise on element and text measurements. Off by default: sites that compare
    /// measurement methods can notice it.
    pub rects_noise: bool,
    pub webrtc: WebRtcPolicy,
    pub timezone: TimezoneSetting,
    pub locale: LocaleSetting,
    /// Switch the browser's interface language to the profile language as well. Most consistent,
    /// but the browser menus then appear in that language.
    pub ui_language: bool,
    pub geolocation: GeoSetting,
    pub do_not_track: bool,
}

impl Default for Fingerprint {
    fn default() -> Self {
        Self {
            seed: 0,
            os: OsChoice::Host,
            platform_version: String::new(),
            hardware_concurrency: 0,
            device_memory: 0,
            screen: ScreenSetting::Real,
            webgl: WebGlSetting::Auto,
            canvas_noise: true,
            webgl_noise: true,
            audio_noise: true,
            rects_noise: false,
            webrtc: WebRtcPolicy::Auto,
            timezone: TimezoneSetting::Auto,
            locale: LocaleSetting::Auto,
            ui_language: false,
            geolocation: GeoSetting::Prompt,
            do_not_track: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash, Default)]
#[serde(rename_all = "snake_case")]
pub enum OsChoice {
    #[default]
    Host,
    Windows,
    Mac,
    Linux,
}

impl OsChoice {
    pub const ALL: [OsChoice; 4] = [OsChoice::Host, OsChoice::Windows, OsChoice::Mac, OsChoice::Linux];
    pub fn label(self) -> &'static str {
        match self {
            OsChoice::Host => "This computer",
            OsChoice::Windows => "Windows",
            OsChoice::Mac => "macOS",
            OsChoice::Linux => "Linux",
        }
    }
    /// The concrete OS, resolving `Host` to the machine Guise runs on.
    pub fn resolve(self) -> OsChoice {
        match self {
            OsChoice::Host => host_os(),
            other => other,
        }
    }
}

pub fn host_os() -> OsChoice {
    if cfg!(target_os = "macos") {
        OsChoice::Mac
    } else if cfg!(windows) {
        OsChoice::Windows
    } else {
        OsChoice::Linux
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum ScreenSetting {
    /// The real screen of this computer.
    #[default]
    Real,
    /// A screen of the profile's own: a common size at least as large as this computer's, so that
    /// windows always fit. Applied natively, so CSS media queries agree with it.
    Auto,
    Custom {
        width: u32,
        height: u32,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum WebGlSetting {
    /// A plausible GPU of the same vendor as this computer's, chosen from the seed.
    #[default]
    Auto,
    /// The real GPU strings.
    Real,
    Custom {
        vendor: String,
        renderer: String,
    },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum WebRtcPolicy {
    /// Proxy-only UDP when a proxy is set, public interface only otherwise.
    #[default]
    Auto,
    /// Browser default (may reveal local addresses through mDNS-obfuscated candidates).
    Default,
    /// Only the default public interface; never local network addresses.
    PublicOnly,
    /// WebRTC only through the proxy; never reveals the real IP.
    ProxyOnly,
}

impl WebRtcPolicy {
    pub fn label(self) -> &'static str {
        match self {
            WebRtcPolicy::Auto => "Automatic",
            WebRtcPolicy::Default => "Browser default",
            WebRtcPolicy::PublicOnly => "Public interface only",
            WebRtcPolicy::ProxyOnly => "Through proxy only",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(tag = "mode", content = "value", rename_all = "snake_case")]
pub enum TimezoneSetting {
    /// From the proxy's location; this computer's when there is no proxy.
    #[default]
    Auto,
    Real,
    Custom(String),
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(tag = "mode", content = "value", rename_all = "snake_case")]
pub enum LocaleSetting {
    /// From the proxy's country; this computer's when there is no proxy.
    #[default]
    Auto,
    Real,
    /// Ordered language tags, e.g. `["de-DE", "de", "en-US", "en"]`.
    Custom(Vec<String>),
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum GeoSetting {
    /// Sites ask, the browser answers with the real position (default browser behaviour).
    #[default]
    Prompt,
    /// Report the proxy's location when a site asks and you allow it.
    Auto,
    Custom {
        latitude: f64,
        longitude: f64,
        accuracy: f64,
    },
    /// Never share a position.
    Block,
}

// ---------------------------------------------------------------------------------------------
// Groups
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub color: u8,
    pub created_at: i64,
}

// ---------------------------------------------------------------------------------------------
// App settings
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemePref {
    #[default]
    System,
    Dark,
    Light,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
/// Accent colour presets. The stored names are kept from earlier versions; the labels are
/// what the interface shows (Azure is shown as Cobalt, Jade as Teal, Rose as Orchid, Gold as Lime).
pub enum AccentPref {
    #[default]
    Ember,
    Iris,
    Azure,
    Jade,
    Rose,
    Gold,
    Graphite,
}

impl AccentPref {
    pub const ALL: [AccentPref; 7] =
        [AccentPref::Ember, AccentPref::Iris, AccentPref::Azure, AccentPref::Jade, AccentPref::Rose, AccentPref::Gold, AccentPref::Graphite];
    pub fn label(self) -> &'static str {
        match self {
            AccentPref::Ember => "Ember",
            AccentPref::Iris => "Iris",
            AccentPref::Azure => "Cobalt",
            AccentPref::Jade => "Teal",
            AccentPref::Rose => "Orchid",
            AccentPref::Gold => "Lime",
            AccentPref::Graphite => "Graphite",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Density {
    #[default]
    Comfortable,
    Compact,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum MotionPref {
    #[default]
    System,
    Full,
    Reduced,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProfilesLayout {
    #[default]
    Table,
    Grid,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum SortKey {
    #[default]
    LastOpened,
    Name,
    Created,
    Status,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Columns {
    pub status: bool,
    pub group: bool,
    pub proxy: bool,
    pub identity: bool,
    pub tags: bool,
    pub last_opened: bool,
    pub created: bool,
}

impl Default for Columns {
    fn default() -> Self {
        Self { status: true, group: true, proxy: true, identity: true, tags: false, last_opened: true, created: false }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum GeoProvider {
    #[default]
    Auto,
    IpWhoIs,
    IpInfo,
    IpApiCo,
    Off,
}

impl GeoProvider {
    pub fn label(self) -> &'static str {
        match self {
            GeoProvider::Auto => "Automatic (first that answers)",
            GeoProvider::IpWhoIs => "ipwho.is",
            GeoProvider::IpInfo => "ipinfo.io",
            GeoProvider::IpApiCo => "ipapi.co",
            GeoProvider::Off => "Off",
        }
    }
}

/// Current on-disk schema of `settings.json`.
pub const SETTINGS_SCHEMA: u32 = 2;

/// Bring settings written by an older version up to date. Returns true if anything changed.
pub fn migrate_settings(s: &mut Settings) -> bool {
    if s.schema >= SETTINGS_SCHEMA {
        return false;
    }
    if s.schema < 2 {
        // Before 0.2.2 new profiles shared this computer's screen by default; they now get one
        // of their own.
        s.new_profile.randomize_screen = true;
    }
    s.schema = SETTINGS_SCHEMA;
    true
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// Missing in files written before 0.2.3, which reads as 0.
    #[serde(default)]
    pub schema: u32,
    pub theme: ThemePref,
    pub accent: AccentPref,
    pub density: Density,
    /// UI zoom, 0.8 to 1.6.
    pub ui_scale: f32,
    pub motion: MotionPref,
    pub layout: ProfilesLayout,
    pub columns: Columns,
    pub sort: SortKey,
    pub sort_desc: bool,
    pub sidebar_collapsed: bool,
    /// Path of the default browser executable; `None` picks the best installed one.
    pub default_engine: Option<String>,
    /// Extra command-line switches added to every profile.
    pub global_args: Vec<String>,
    /// Settings new profiles start from.
    pub new_profile: NewProfileDefaults,
    pub minimize_on_launch: bool,
    pub confirm_stop: bool,
    pub launch_on_double_click: bool,
    /// How many profiles a bulk start opens at once.
    pub bulk_concurrency: u8,
    pub geo_provider: GeoProvider,
    pub check_updates: bool,
    pub last_update_check: i64,
    pub show_onboarding: bool,
    pub window_size: Option<(f32, f32)>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemePref::System,
            accent: AccentPref::Ember,
            density: Density::Comfortable,
            ui_scale: 1.0,
            motion: MotionPref::System,
            layout: ProfilesLayout::Table,
            columns: Columns::default(),
            sort: SortKey::LastOpened,
            sort_desc: true,
            sidebar_collapsed: false,
            default_engine: None,
            global_args: Vec::new(),
            new_profile: NewProfileDefaults::default(),
            minimize_on_launch: false,
            confirm_stop: false,
            launch_on_double_click: true,
            bulk_concurrency: 3,
            geo_provider: GeoProvider::Auto,
            check_updates: true,
            last_update_check: 0,
            show_onboarding: true,
            window_size: None,
            schema: SETTINGS_SCHEMA,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct NewProfileDefaults {
    pub startup: Startup,
    pub os: OsChoice,
    pub canvas_noise: bool,
    pub webgl_noise: bool,
    pub audio_noise: bool,
    pub rects_noise: bool,
    pub randomize_screen: bool,
    pub webrtc: WebRtcPolicy,
    pub ui_language: bool,
    pub do_not_track: bool,
    pub mark_windows: bool,
}

impl Default for NewProfileDefaults {
    fn default() -> Self {
        Self {
            startup: Startup::Restore,
            os: OsChoice::Host,
            canvas_noise: true,
            webgl_noise: true,
            audio_noise: true,
            rects_noise: false,
            randomize_screen: true,
            webrtc: WebRtcPolicy::Auto,
            ui_language: false,
            do_not_track: false,
            mark_windows: true,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Host facts (cached probe of this machine and its browser)
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct HostInfo {
    pub probed_at: i64,
    pub engine_path: String,
    pub engine_version: String,
    pub gpu_vendor: String,
    pub gpu_renderer: String,
    pub screen_width: u32,
    pub screen_height: u32,
    pub device_pixel_ratio: f32,
    pub hardware_concurrency: u32,
    pub timezone: String,
    pub languages: Vec<String>,
    pub platform_version: String,
    pub architecture: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_roundtrip_and_defaults() {
        let mut p = Profile { id: "abc".into(), name: "Work".into(), ..Default::default() };
        p.proxy = ProxySetting::Custom(ProxyConfig {
            kind: ProxyKind::Socks5,
            host: "1.2.3.4".into(),
            port: 1080,
            username: "u".into(),
            password: "p".into(),
        });
        p.startup = Startup::Urls(vec!["https://example.com".into()]);
        p.fingerprint.timezone = TimezoneSetting::Custom("Europe/Paris".into());
        let json = serde_json::to_string(&p).unwrap();
        let back: Profile = serde_json::from_str(&json).unwrap();
        assert_eq!(back, p);
        // Old or partial files still load.
        let partial: Profile = serde_json::from_str(r#"{"id":"x","name":"Old"}"#).unwrap();
        assert_eq!(partial.name, "Old");
        assert_eq!(partial.startup, Startup::Restore);
        assert!(partial.fingerprint.canvas_noise);
        // Unknown fields are ignored.
        let future: Profile = serde_json::from_str(r#"{"id":"x","name":"New","future_field":42}"#).unwrap();
        assert_eq!(future.id, "x");
    }
    #[test]
    fn proxy_display_hides_credentials() {
        let c = ProxyConfig { kind: ProxyKind::Http, host: "::1".into(), port: 8080, username: "me".into(), password: "secret".into() };
        assert_eq!(c.display(), "http://[::1]:8080");
        assert!(!c.display().contains("secret"));
        assert_ne!(c.cache_key(), ProxyConfig { password: "other".into(), ..c.clone() }.cache_key());
    }
}
