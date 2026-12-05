//! Generating fingerprints and turning them into what the browser needs at launch.
//!
//! A fingerprint is generated once from a random seed and stored with the profile, so a profile
//! keeps the same identity across restarts. "Auto" choices (WebGL GPU, timezone, language) are
//! resolved at launch from the seed and the facts of the moment (this machine's GPU, the proxy's
//! location), so they stay plausible even when a profile moves to another computer.

use serde::Serialize;

use crate::model::*;
use crate::util::mix64;

/// Deterministic random choices derived from a seed.
#[derive(Clone, Debug)]
pub struct SeedRng(u64);

impl SeedRng {
    pub fn new(seed: u64, stream: &str) -> Self {
        Self(mix64(seed ^ crate::util::hash64(stream.as_bytes())))
    }
    pub fn next_u64(&mut self) -> u64 {
        self.0 = mix64(self.0);
        self.0
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n.max(1) as u64) as usize
    }
    pub fn weighted<'a, T>(&mut self, items: &'a [(T, u32)]) -> &'a T {
        let total: u32 = items.iter().map(|(_, w)| *w).sum();
        let mut pick = (self.next_u64() % total.max(1) as u64) as u32;
        for (item, w) in items {
            if pick < *w {
                return item;
            }
            pick -= w;
        }
        &items[items.len() - 1].0
    }
}

/// A new random seed.
pub fn random_seed() -> u64 {
    // Mix several sources so seeds stay unique even if the clock is coarse.
    mix64(fastrand::u64(..) ^ (crate::util::now_ms() as u64).rotate_left(17))
}

/// Create a fresh fingerprint from the new-profile defaults.
pub fn generate(seed: u64, d: &NewProfileDefaults) -> Fingerprint {
    let os = d.os;
    let resolved = os.resolve();
    let _ = resolved;
    let screen = if d.randomize_screen { ScreenSetting::Auto } else { ScreenSetting::Real };
    let platform_version = if os == OsChoice::Host {
        String::new()
    } else {
        let list = crate::ua::platform_versions(os);
        list[SeedRng::new(seed, "platform").below(list.len())].to_string()
    };
    Fingerprint {
        seed,
        os,
        platform_version,
        // Both follow the device model picked at launch (see `resolve_hardware`).
        hardware_concurrency: 0,
        device_memory: 0,
        screen,
        webgl: WebGlSetting::Auto,
        canvas_noise: d.canvas_noise,
        webgl_noise: d.webgl_noise,
        audio_noise: d.audio_noise,
        rects_noise: d.rects_noise,
        webrtc: d.webrtc,
        timezone: TimezoneSetting::Auto,
        locale: LocaleSetting::Auto,
        ui_language: d.ui_language,
        geolocation: GeoSetting::Prompt,
        do_not_track: d.do_not_track,
    }
}

/// Common logical screen sizes per OS.
pub fn screen_presets(os: OsChoice) -> &'static [(u32, u32)] {
    match os.resolve() {
        OsChoice::Mac => &[
            (1440, 900),
            (1470, 956),
            (1512, 982),
            (1680, 1050),
            (1728, 1117),
            (1800, 1169),
            (1920, 1080),
            (1920, 1200),
            (2048, 1152),
            (2240, 1260),
            (2560, 1440),
            (2560, 1600),
            (3008, 1692),
        ],
        OsChoice::Windows => &[
            (1366, 768),
            (1280, 720),
            (1536, 864),
            (1440, 900),
            (1600, 900),
            (1680, 1050),
            (1920, 1080),
            (1920, 1200),
            (2560, 1080),
            (2560, 1440),
            (3440, 1440),
            (3840, 2160),
        ],
        _ => &[(1366, 768), (1440, 900), (1600, 900), (1920, 1080), (1920, 1200), (2560, 1080), (2560, 1440), (3440, 1440), (3840, 2160)],
    }
}

/// A screen of the profile's own: a common size for its system at least as large as this
/// computer's `host` screen (so that a window never measures larger than its screen).
pub fn pick_screen(seed: u64, os: OsChoice, host: (u32, u32)) -> (u32, u32) {
    pick_screen_at(seed, os, host, 0.0)
}

/// The same, for a screen with device pixel ratio `scale` (0 if unknown). A Mac screen at ratio 1
/// is an ordinary external display, so the sizes macOS offers only on Retina screens are left out.
pub fn pick_screen_at(seed: u64, os: OsChoice, host: (u32, u32), scale: f32) -> (u32, u32) {
    const RETINA_ONLY: &[(u32, u32)] = &[(1470, 956), (1512, 982), (1728, 1117), (1800, 1169), (2048, 1152), (2240, 1260), (3008, 1692)];
    let standard = os.resolve() == OsChoice::Mac && scale > 0.0 && scale < 1.5;
    let fits: Vec<(u32, u32)> =
        screen_presets(os).iter().copied().filter(|(w, h)| *w >= host.0 && *h >= host.1).filter(|s| !(standard && RETINA_ONLY.contains(s))).collect();
    if fits.is_empty() {
        return host;
    }
    fits[SeedRng::new(seed, "screen").below(fits.len())]
}

/// The screen a profile reports, if not this computer's: `None` keeps the real one.
pub fn resolve_screen(fp: &Fingerprint, host: &HostFacts) -> Option<(u32, u32)> {
    match fp.screen {
        ScreenSetting::Real => None,
        ScreenSetting::Custom { width, height } => Some((width, height)),
        ScreenSetting::Auto => host.screen.map(|s| pick_screen_at(fp.seed, fp.os, s, host.scale)),
    }
}

/// What a profile's automatic hardware depends on: this computer's graphics and memory.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HostFacts {
    /// This computer's real unmasked WebGL renderer, once known.
    pub renderer: Option<String>,
    /// `navigator.deviceMemory` as this computer's browser reports it (0 if unknown).
    pub memory_gb: f32,
    /// The browser's major version (0 if unknown).
    pub browser_major: u32,
    /// This computer's screen in logical pixels, once known.
    pub screen: Option<(u32, u32)>,
    /// Its device pixel ratio (0 if unknown).
    pub scale: f32,
}

impl HostFacts {
    pub fn new(renderer: Option<&str>, browser_version: Option<&str>) -> Self {
        let browser_major = browser_version.and_then(|v| v.trim().split('.').next()?.parse().ok()).unwrap_or(0);
        HostFacts {
            renderer: renderer.map(str::trim).filter(|r| !r.is_empty()).map(str::to_string),
            memory_gb: chrome_device_memory(crate::util::physical_memory_mb(), browser_major),
            browser_major,
            screen: None,
            scale: 0.0,
        }
    }

    /// The same, with this computer's screen as recorded in `host.json`.
    pub fn with_screen(mut self, width: u32, height: u32) -> Self {
        self.screen = (width > 0 && height > 0).then_some((width, height));
        self
    }

    /// Facts from what `host.json` recorded, for browser version `version` (or the recorded one).
    pub fn from_host(host: &crate::model::HostInfo, version: Option<&str>) -> Self {
        HostFacts::new(Some(&host.gpu_renderer), version.or(Some(host.engine_version.as_str())))
            .with_screen(host.screen_width, host.screen_height)
            .with_scale(host.device_pixel_ratio)
    }

    /// The same, with the screen's device pixel ratio.
    pub fn with_scale(mut self, scale: f32) -> Self {
        self.scale = if scale.is_finite() && scale > 0.0 { scale } else { 0.0 };
        self
    }
}

/// `navigator.deviceMemory` for a machine with `physical_mb` of memory, as Chromium computes it:
/// the nearest power of two (ties go down), then 2 to 32 GB on desktop since Chrome 147, and
/// 0.25 to 8 GB before. (Chrome 147 to 152 are treated as capped at 8 GB, which both rules allow.)
pub fn chrome_device_memory(physical_mb: u64, browser_major: u32) -> f32 {
    if physical_mb == 0 {
        return 0.0;
    }
    let lower = 1u64 << (63 - physical_mb.leading_zeros());
    let upper = lower << 1;
    let mb = if physical_mb - lower <= upper - physical_mb { lower } else { upper };
    let gb = mb as f32 / 1024.0;
    if browser_major == 0 || browser_major >= 153 {
        gb.clamp(2.0, 32.0)
    } else if browser_major >= 147 {
        gb.clamp(2.0, 8.0)
    } else {
        gb.clamp(0.25, 8.0)
    }
}

/// An Apple silicon chip: the name in its renderer string, its CPU core counts, and the memory
/// sizes it shipped with (GB).
struct Chip {
    name: &'static str,
    cores: &'static [u8],
    memory: &'static [u32],
    weight: u32,
}

const APPLE_CHIPS: &[Chip] = &[
    Chip { name: "Apple M1", cores: &[8], memory: &[8, 16], weight: 14 },
    Chip { name: "Apple M1 Pro", cores: &[8, 10], memory: &[16, 32], weight: 6 },
    Chip { name: "Apple M1 Max", cores: &[10], memory: &[32, 64], weight: 3 },
    Chip { name: "Apple M2", cores: &[8], memory: &[8, 16, 24], weight: 14 },
    Chip { name: "Apple M2 Pro", cores: &[10, 12], memory: &[16, 32], weight: 6 },
    Chip { name: "Apple M2 Max", cores: &[12], memory: &[32, 64, 96], weight: 3 },
    Chip { name: "Apple M3", cores: &[8], memory: &[8, 16, 24], weight: 12 },
    Chip { name: "Apple M3 Pro", cores: &[11, 12], memory: &[18, 36], weight: 6 },
    Chip { name: "Apple M3 Max", cores: &[14, 16], memory: &[36, 48, 64, 96, 128], weight: 3 },
    Chip { name: "Apple M4", cores: &[10], memory: &[16, 24, 32], weight: 12 },
    Chip { name: "Apple M4 Pro", cores: &[12, 14], memory: &[24, 48, 64], weight: 6 },
    Chip { name: "Apple M4 Max", cores: &[14, 16], memory: &[36, 48, 64, 128], weight: 3 },
    Chip { name: "Apple M5", cores: &[10], memory: &[16, 24, 32], weight: 6 },
];

/// GPU models by vendor, as they appear inside ANGLE renderer strings, with the CPU core counts
/// of the machines they usually come in.
struct GpuFamily {
    vendor: &'static str,
    models: &'static [(&'static str, &'static [u8])],
}

/// Windows D3D11 renderer bodies (model plus PCI device id), most common first.
const NVIDIA_WIN: GpuFamily = GpuFamily {
    vendor: "NVIDIA",
    models: &[
        ("NVIDIA GeForce RTX 3060 (0x00002503)", &[6, 8, 12, 16]),
        ("NVIDIA GeForce RTX 3060 Laptop GPU (0x00002560)", &[12, 16]),
        ("NVIDIA GeForce RTX 3070 (0x00002484)", &[8, 12, 16]),
        ("NVIDIA GeForce RTX 4060 (0x00002882)", &[12, 16, 20]),
        ("NVIDIA GeForce RTX 4060 Laptop GPU (0x000028E0)", &[16, 20]),
        ("NVIDIA GeForce RTX 4070 (0x00002786)", &[12, 16, 20, 24]),
        ("NVIDIA GeForce RTX 2060 (0x00001F08)", &[6, 8, 12]),
        ("NVIDIA GeForce GTX 1650 (0x00001F82)", &[4, 6, 8, 12]),
        ("NVIDIA GeForce GTX 1660 SUPER (0x000021C4)", &[6, 8, 12]),
        ("NVIDIA GeForce RTX 3050 Laptop GPU (0x000025A2)", &[8, 12, 16]),
    ],
};
const AMD_WIN: GpuFamily = GpuFamily {
    vendor: "AMD",
    models: &[
        ("AMD Radeon RX 6600 (0x000073FF)", &[6, 8, 12, 16]),
        ("AMD Radeon RX 580 2048SP (0x00006FDF)", &[4, 6, 8, 12]),
        ("AMD Radeon RX 6700 XT (0x000073DF)", &[12, 16]),
        ("AMD Radeon RX 7600 (0x00007480)", &[12, 16]),
        ("AMD Radeon(TM) Graphics (0x00001638)", &[12, 16]),
        ("AMD Radeon(TM) Vega 8 Graphics (0x000015D8)", &[8]),
    ],
};
const INTEL_WIN: GpuFamily = GpuFamily {
    vendor: "Intel",
    models: &[
        ("Intel(R) UHD Graphics 620 (0x00005917)", &[4, 8]),
        ("Intel(R) Iris(R) Xe Graphics (0x00009A49)", &[8, 12]),
        ("Intel(R) UHD Graphics 630 (0x00003E92)", &[6, 8, 12]),
        ("Intel(R) UHD Graphics (0x00009A78)", &[8]),
        ("Intel(R) UHD Graphics 770 (0x00004680)", &[12, 16, 20, 24]),
        ("Intel(R) HD Graphics 620 (0x00005916)", &[4]),
    ],
};
const INTEL_LINUX: GpuFamily = GpuFamily {
    vendor: "Intel",
    models: &[
        ("Mesa Intel(R) UHD Graphics 620 (KBL GT2)", &[4, 8]),
        ("Mesa Intel(R) Xe Graphics (TGL GT2)", &[8, 12]),
        ("Mesa Intel(R) UHD Graphics 630 (CFL GT2)", &[6, 8, 12]),
        ("Mesa Intel(R) UHD Graphics 770 (ADL-S GT1)", &[12, 16, 20, 24]),
    ],
};
const AMD_LINUX: GpuFamily = GpuFamily {
    vendor: "AMD",
    models: &[
        ("AMD Radeon RX 6600 (radeonsi, navi23, LLVM 19.1.7, DRM 3.61, 6.14.0)", &[6, 8, 12, 16]),
        ("AMD Radeon Graphics (radeonsi, renoir, LLVM 19.1.7, DRM 3.61, 6.14.0)", &[12, 16]),
        ("AMD Radeon RX 580 Series (radeonsi, polaris10, LLVM 19.1.7, DRM 3.61, 6.14.0)", &[4, 6, 8, 12]),
    ],
};

fn format_renderer(os: OsChoice, vendor: &str, model: &str) -> (String, String) {
    let renderer = match os {
        OsChoice::Mac => format!("ANGLE (Apple, ANGLE Metal Renderer: {model}, Unspecified Version)"),
        OsChoice::Windows => format!("ANGLE ({vendor}, {model} Direct3D11 vs_5_0 ps_5_0, D3D11)"),
        _ => format!("ANGLE ({vendor}, {model}, OpenGL 4.6)"),
    };
    (format!("Google Inc. ({vendor})"), renderer)
}

/// The device a profile presents: graphics strings and CPU cores (`None` keeps the real value).
/// Memory is this computer's unless the profile sets one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hardware {
    pub webgl: Option<(String, String)>,
    pub cores: Option<u32>,
    pub memory: Option<u32>,
}

/// Pick the profile's GPU model, and the core counts that go with it.
fn pick_gpu(fp: &Fingerprint, host: &HostFacts) -> Option<((String, String), &'static [u8])> {
    let os = fp.os.resolve();
    let host_renderer = host.renderer.as_deref().unwrap_or("").to_ascii_lowercase();
    let claims_other_os = fp.os != OsChoice::Host;
    let mut rng = SeedRng::new(fp.seed, "gpu-model");
    if os == OsChoice::Mac {
        if !claims_other_os && !host_renderer.is_empty() && !host_renderer.contains("apple") {
            // An Intel Mac or a Mac with a discrete GPU: keep the real strings.
            return None;
        }
        // Only chips that shipped with as much memory as this computer reports, since the
        // reported memory is the real one.
        let fits = |c: &&Chip| {
            host.memory_gb <= 0.0 || c.memory.iter().any(|gb| chrome_device_memory(*gb as u64 * 1024, host.browser_major) == host.memory_gb)
        };
        let mut chips: Vec<(&Chip, u32)> = APPLE_CHIPS.iter().filter(fits).map(|c| (c, c.weight)).collect();
        if chips.is_empty() {
            chips = APPLE_CHIPS.iter().map(|c| (c, c.weight)).collect();
        }
        let chip = *rng.weighted(&chips);
        return Some((format_renderer(os, "Apple", chip.name), chip.cores));
    }
    let family: &GpuFamily = match os {
        OsChoice::Windows => {
            if host_renderer.contains("nvidia") || host_renderer.contains("geforce") {
                &NVIDIA_WIN
            } else if host_renderer.contains("amd") || host_renderer.contains("radeon") {
                &AMD_WIN
            } else if host_renderer.contains("intel") {
                &INTEL_WIN
            } else if claims_other_os || host_renderer.is_empty() {
                [&NVIDIA_WIN, &INTEL_WIN, &AMD_WIN][SeedRng::new(fp.seed, "gpu-vendor").below(3)]
            } else {
                return None;
            }
        }
        _ => {
            if host_renderer.contains("amd") || host_renderer.contains("radeon") {
                &AMD_LINUX
            } else if host_renderer.contains("intel") || claims_other_os || host_renderer.is_empty() {
                &INTEL_LINUX
            } else {
                // NVIDIA's proprietary Linux driver strings vary too much to imitate.
                return None;
            }
        }
    };
    let (model, cores) = family.models[rng.below(family.models.len())];
    Some((format_renderer(os, family.vendor, model), cores))
}

/// Everything a profile claims about its device, resolved for this computer.
pub fn resolve_hardware(fp: &Fingerprint, host: &HostFacts) -> Hardware {
    let (webgl, model_cores): (Option<(String, String)>, &[u8]) = match &fp.webgl {
        WebGlSetting::Real => (None, &[]),
        WebGlSetting::Custom { vendor, renderer } => {
            if vendor.trim().is_empty() && renderer.trim().is_empty() {
                (None, &[])
            } else {
                (Some((vendor.clone(), renderer.clone())), &[])
            }
        }
        WebGlSetting::Auto => match pick_gpu(fp, host) {
            Some((strings, cores)) => (Some(strings), cores),
            None => (None, &[]),
        },
    };
    let cores = if fp.hardware_concurrency > 0 {
        Some(fp.hardware_concurrency as u32)
    } else if model_cores.is_empty() {
        None
    } else {
        Some(model_cores[SeedRng::new(fp.seed, "cores").below(model_cores.len())] as u32)
    };
    let memory = (fp.device_memory > 0).then_some(fp.device_memory as u32);
    Hardware { webgl, cores, memory }
}

/// The WebGL vendor and renderer a profile reports, or `None` to keep the real ones.
pub fn resolve_webgl(fp: &Fingerprint, host: &HostFacts) -> Option<(String, String)> {
    resolve_hardware(fp, host).webgl
}

/// A first window size for a profile, so that profiles don't all open (and measure) alike.
pub fn first_window_size(seed: u64) -> (u32, u32) {
    let mut rng = SeedRng::new(seed, "window");
    (1120 + 20 * rng.below(15) as u32, 740 + 20 * rng.below(8) as u32)
}

/// Where a profile's very first window opens (later the browser remembers its windows), so that new
/// profiles don't all start at the same spot.
pub fn first_window_position(seed: u64) -> (u32, u32) {
    let mut rng = SeedRng::new(seed, "window-position");
    (24 + 8 * rng.below(20) as u32, 40 + 8 * rng.below(10) as u32)
}

/// The name the identity script runs under, as it appears in stack traces: an address like any
/// extension's page script, different for every profile.
pub fn source_name(seed: u64) -> String {
    let mut rng = SeedRng::new(seed, "source");
    let id: String = (0..32).map(|_| (b'a' + rng.below(16) as u8) as char).collect();
    let file = ["content.js", "inject.js", "page.js", "main.js"][rng.below(4)];
    format!("chrome-extension://{id}/{file}")
}

/// Configuration handed to the injected script. Field names are short because the object is
/// embedded in every document; keep them in sync with `payload.js`.
#[derive(Clone, Debug, Serialize, Default, PartialEq)]
pub struct PayloadConfig {
    /// Noise seed as a 32-bit integer (the script works in 32-bit arithmetic).
    pub seed: u32,
    /// The script's own source name, used to drop its frames from stack traces.
    pub mark: String,
    /// CPU cores and memory to report; 0 keeps the real value.
    pub hw: u32,
    pub mem: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ua: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screen: Option<ScreenCfg>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub webgl: Option<(String, String)>,
    pub canvas: bool,
    pub webgl_noise: bool,
    pub audio: bool,
    pub rects: bool,
    pub dnt: bool,
}

#[derive(Clone, Debug, Serialize, Default, PartialEq)]
pub struct ScreenCfg {
    pub w: u32,
    pub h: u32,
    pub aw: u32,
    pub ah: u32,
    pub depth: u32,
}

impl PayloadConfig {
    pub fn build(fp: &Fingerprint, host: &HostFacts, ua: Option<String>) -> Self {
        let os = fp.os.resolve();
        let hw = resolve_hardware(fp, host);
        // The size itself is set natively (see the supervisor); the script supplies the room left
        // by the dock or task bar, the way real systems report it.
        let screen = resolve_screen(fp, host).map(|(width, height)| {
            let reserved = match os {
                OsChoice::Windows => 48,
                OsChoice::Mac => 25 + 70,
                _ => 32,
            };
            ScreenCfg { w: width, h: height, aw: width, ah: height.saturating_sub(reserved), depth: if os == OsChoice::Mac { 30 } else { 24 } }
        });
        PayloadConfig {
            // Mix before narrowing so related 64-bit seeds can't fold onto the same value.
            seed: (mix64(fp.seed ^ 0x6775_6973_6521) & 0xffff_ffff) as u32,
            mark: source_name(fp.seed),
            hw: hw.cores.unwrap_or(0),
            mem: hw.memory.unwrap_or(0),
            platform: if fp.os == OsChoice::Host { None } else { Some(crate::ua::navigator_platform(fp.os).to_string()) },
            ua,
            screen,
            webgl: hw.webgl,
            canvas: fp.canvas_noise,
            webgl_noise: fp.webgl_noise,
            audio: fp.audio_noise,
            rects: fp.rects_noise,
            dnt: fp.do_not_track,
        }
    }
}

/// The script injected into every page and frame before any site script runs.
pub fn page_script(cfg: &PayloadConfig) -> String {
    let json = serde_json::to_string(cfg).unwrap_or_else(|_| "{}".into());
    format!("(function(cfg){{{}}})({json});\n//# sourceURL={}", PAYLOAD, cfg.mark)
}

/// The same script for dedicated, shared and service workers.
pub fn worker_script(cfg: &PayloadConfig) -> String {
    page_script(cfg)
}

const PAYLOAD: &str = include_str!("payload.js");

/// One-line summary for lists: "macOS · 10 cores · Apple M2 Pro".
pub fn summary(fp: &Fingerprint, host: &HostFacts) -> String {
    let hw = resolve_hardware(fp, host);
    let mut parts = vec![match fp.os {
        OsChoice::Host => host_os().label().to_string(),
        other => other.label().to_string(),
    }];
    if let Some(c) = hw.cores {
        parts.push(format!("{c} cores"));
    }
    if let Some(m) = hw.memory {
        parts.push(format!("{m} GB"));
    }
    if let Some((width, height)) = resolve_screen(fp, host) {
        parts.push(format!("{width}×{height}"));
    }
    if let Some((_, renderer)) = &hw.webgl {
        parts.push(short_gpu(renderer));
    }
    parts.join(" · ")
}

/// "ANGLE (Apple, ANGLE Metal Renderer: Apple M2 Pro, Unspecified Version)" -> "Apple M2 Pro".
pub fn short_gpu(renderer: &str) -> String {
    let inner = renderer.trim_start_matches("ANGLE (").trim_end_matches(')');
    let parts: Vec<&str> = inner.split(", ").collect();
    let body = parts.get(1).copied().unwrap_or(inner);
    let body = body.trim_start_matches("ANGLE Metal Renderer: ");
    let body = body.split(" (0x").next().unwrap_or(body);
    let body = body.split(" Direct3D").next().unwrap_or(body);
    body.replace("(R)", "").replace("(TM)", "").replace("Mesa ", "").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mac_host(memory_gb: f32) -> HostFacts {
        HostFacts {
            renderer: Some("ANGLE (Apple, ANGLE Metal Renderer: Apple M2, Unspecified Version)".into()),
            memory_gb,
            browser_major: 158,
            screen: None,
            scale: 0.0,
        }
    }

    #[test]
    fn generation_is_deterministic_and_varied() {
        let d = NewProfileDefaults::default();
        assert_eq!(generate(42, &d), generate(42, &d));
        let with_screen = NewProfileDefaults { randomize_screen: true, ..d.clone() };
        assert!(matches!(generate(7, &with_screen).screen, ScreenSetting::Auto));
        // An automatic screen is never smaller than this computer's, and profiles differ.
        let host = HostFacts::default().with_screen(1512, 982);
        let mut seen = std::collections::HashSet::new();
        for s in 0..60u64 {
            let mut fp = generate(s, &with_screen);
            fp.os = OsChoice::Mac;
            let (w, h) = resolve_screen(&fp, &host).unwrap();
            assert!(w >= 1512 && h >= 982, "{w}x{h}");
            seen.insert((w, h));
        }
        assert!(seen.len() >= 6, "{seen:?}");
        assert_eq!(resolve_screen(&generate(1, &with_screen), &HostFacts::default()), None, "unknown host screen: the real one");
        let mut seen = std::collections::HashSet::new();
        for s in 0..300u64 {
            let mut fp = generate(s, &d);
            fp.os = OsChoice::Mac;
            let hw = resolve_hardware(&fp, &mac_host(16.0));
            seen.insert((hw.webgl.unwrap().1, hw.cores.unwrap()));
        }
        assert!(seen.len() >= 12, "{seen:?}");
    }

    #[test]
    fn apple_hardware_is_a_real_machine() {
        // Every pick is a chip that shipped with this much memory, with one of its core counts.
        for (memory, bucket) in [(8.0, 8u32), (16.0, 16), (32.0, 32)] {
            for s in 0..300u64 {
                let mut fp = generate(s, &NewProfileDefaults::default());
                fp.os = OsChoice::Mac;
                let hw = resolve_hardware(&fp, &mac_host(memory));
                let renderer = hw.webgl.unwrap().1;
                let chip = APPLE_CHIPS.iter().find(|c| renderer.contains(&format!("{}, ", c.name))).expect(&renderer);
                assert!(chip.cores.contains(&(hw.cores.unwrap() as u8)), "{renderer} {:?}", hw.cores);
                assert!(chip.memory.iter().any(|gb| chrome_device_memory(*gb as u64 * 1024, 158) as u32 == bucket), "{renderer} with {memory} GB");
                assert_eq!(hw.memory, None);
            }
        }
    }

    #[test]
    fn device_memory_follows_chromium() {
        assert_eq!(chrome_device_memory(16 * 1024, 158), 16.0);
        assert_eq!(chrome_device_memory(18 * 1024, 158), 16.0);
        assert_eq!(chrome_device_memory(24 * 1024, 158), 16.0);
        assert_eq!(chrome_device_memory(36 * 1024, 158), 32.0);
        assert_eq!(chrome_device_memory(128 * 1024, 158), 32.0);
        assert_eq!(chrome_device_memory(15_872, 158), 16.0);
        assert_eq!(chrome_device_memory(16 * 1024, 140), 8.0);
        assert_eq!(chrome_device_memory(1024, 140), 1.0);
        assert_eq!(chrome_device_memory(1024, 158), 2.0);
    }

    #[test]
    fn explicit_values_win() {
        let mut fp = generate(3, &NewProfileDefaults::default());
        fp.os = OsChoice::Mac;
        fp.hardware_concurrency = 6;
        fp.device_memory = 4;
        let hw = resolve_hardware(&fp, &mac_host(16.0));
        assert_eq!((hw.cores, hw.memory), (Some(6), Some(4)));
        fp.webgl = WebGlSetting::Real;
        fp.hardware_concurrency = 0;
        assert_eq!(resolve_hardware(&fp, &mac_host(16.0)), Hardware { webgl: None, cores: None, memory: Some(4) });
    }

    #[test]
    fn webgl_auto_stays_within_vendor() {
        let mut fp = generate(9, &NewProfileDefaults::default());
        fp.os = OsChoice::Host;
        if host_os() == OsChoice::Mac {
            let (v, r) = resolve_webgl(&fp, &mac_host(16.0)).unwrap();
            assert_eq!(v, "Google Inc. (Apple)");
            assert!(r.starts_with("ANGLE (Apple, ANGLE Metal Renderer: Apple M"), "{r}");
        }
        fp.os = OsChoice::Windows;
        let nvidia =
            HostFacts { renderer: Some("ANGLE (NVIDIA, NVIDIA GeForce RTX 3080 Direct3D11 vs_5_0 ps_5_0, D3D11)".into()), ..Default::default() };
        let (v, r) = resolve_webgl(&fp, &nvidia).unwrap();
        assert_eq!(v, "Google Inc. (NVIDIA)");
        assert!(r.contains("Direct3D11"));
        fp.webgl = WebGlSetting::Real;
        assert!(resolve_webgl(&fp, &mac_host(16.0)).is_none());
    }

    #[test]
    fn many_profiles_get_many_gpus() {
        let models: std::collections::HashSet<String> = (0..100u64)
            .map(|s| {
                let mut fp = generate(s, &NewProfileDefaults::default());
                fp.os = OsChoice::Mac;
                resolve_webgl(&fp, &HostFacts::default()).unwrap().1
            })
            .collect();
        assert!(models.len() >= 8);
    }

    #[test]
    fn source_names_differ_and_are_not_guise() {
        let a = source_name(1);
        assert!(a.starts_with("chrome-extension://") && !a.to_lowercase().contains("guise"));
        assert_ne!(a, source_name(2));
        assert_eq!(a, source_name(1));
    }

    #[test]
    fn script_embeds_config() {
        let fp = generate(1, &NewProfileDefaults::default());
        let cfg = PayloadConfig::build(&fp, &mac_host(16.0), None);
        let s = page_script(&cfg);
        assert!(s.starts_with("(function(cfg){"));
        assert!(s.contains(&format!("\"hw\":{}", cfg.hw)));
        assert!(s.ends_with(&cfg.mark));
    }

    #[test]
    fn payload_seeds_stay_distinct() {
        let mut fp = generate(1, &NewProfileDefaults::default());
        fp.seed = 0x1234_5678_9abc_def0;
        let a = PayloadConfig::build(&fp, &HostFacts::default(), None).seed;
        fp.seed = 0x0fed_cba9_8765_4321;
        let b = PayloadConfig::build(&fp, &HostFacts::default(), None).seed;
        assert_ne!(a, b);
    }

    #[test]
    fn gpu_names() {
        assert_eq!(short_gpu("ANGLE (Apple, ANGLE Metal Renderer: Apple M2 Pro, Unspecified Version)"), "Apple M2 Pro");
        assert_eq!(short_gpu("ANGLE (NVIDIA, NVIDIA GeForce RTX 3060 (0x00002503) Direct3D11 vs_5_0 ps_5_0, D3D11)"), "NVIDIA GeForce RTX 3060");
        assert_eq!(short_gpu("ANGLE (Intel, Mesa Intel(R) UHD Graphics 620 (KBL GT2), OpenGL 4.6)"), "Intel UHD Graphics 620 (KBL GT2)");
    }
}
