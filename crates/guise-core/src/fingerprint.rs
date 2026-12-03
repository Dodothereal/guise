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
    let mut rng = SeedRng::new(seed, "hardware");
    let cores: &[(u8, u32)] = match resolved {
        OsChoice::Mac => &[(8, 40), (10, 22), (12, 18), (11, 5), (14, 8), (16, 7)],
        OsChoice::Windows => &[(4, 14), (6, 12), (8, 26), (12, 18), (16, 20), (20, 5), (24, 5)],
        _ => &[(4, 20), (6, 10), (8, 34), (12, 16), (16, 20)],
    };
    let hardware_concurrency = *rng.weighted(cores);
    let device_memory = *rng.weighted(&[(8u8, 74), (4, 26)]);
    let screen = if d.randomize_screen {
        let list = screen_presets(resolved);
        let (w, h) = list[SeedRng::new(seed, "screen").below(list.len())];
        ScreenSetting::Custom { width: w, height: h }
    } else {
        ScreenSetting::Real
    };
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
        hardware_concurrency,
        device_memory,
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
        OsChoice::Mac => &[(1440, 900), (1470, 956), (1512, 982), (1680, 1050), (1728, 1117), (1800, 1169), (1920, 1080), (2560, 1440)],
        OsChoice::Windows => &[(1920, 1080), (1366, 768), (1536, 864), (1440, 900), (1600, 900), (2560, 1440), (1280, 720), (1920, 1200)],
        _ => &[(1920, 1080), (1366, 768), (2560, 1440), (1600, 900), (1920, 1200), (1440, 900)],
    }
}

/// GPU models by vendor, as they appear inside ANGLE renderer strings.
struct GpuFamily {
    vendor: &'static str,
    models: &'static [&'static str],
}

const APPLE: GpuFamily = GpuFamily {
    vendor: "Apple",
    models: &[
        "Apple M1",
        "Apple M1 Pro",
        "Apple M1 Max",
        "Apple M2",
        "Apple M2 Pro",
        "Apple M2 Max",
        "Apple M3",
        "Apple M3 Pro",
        "Apple M3 Max",
        "Apple M4",
        "Apple M4 Pro",
        "Apple M4 Max",
    ],
};
/// Windows D3D11 renderer bodies (model plus PCI device id), most common first.
const NVIDIA_WIN: GpuFamily = GpuFamily {
    vendor: "NVIDIA",
    models: &[
        "NVIDIA GeForce RTX 3060 (0x00002503)",
        "NVIDIA GeForce RTX 3060 Laptop GPU (0x00002560)",
        "NVIDIA GeForce RTX 3070 (0x00002484)",
        "NVIDIA GeForce RTX 4060 (0x00002882)",
        "NVIDIA GeForce RTX 4060 Laptop GPU (0x000028E0)",
        "NVIDIA GeForce RTX 4070 (0x00002786)",
        "NVIDIA GeForce RTX 2060 (0x00001F08)",
        "NVIDIA GeForce GTX 1650 (0x00001F82)",
        "NVIDIA GeForce GTX 1660 SUPER (0x000021C4)",
        "NVIDIA GeForce RTX 3050 Laptop GPU (0x000025A2)",
    ],
};
const AMD_WIN: GpuFamily = GpuFamily {
    vendor: "AMD",
    models: &[
        "AMD Radeon RX 6600 (0x000073FF)",
        "AMD Radeon RX 580 2048SP (0x00006FDF)",
        "AMD Radeon RX 6700 XT (0x000073DF)",
        "AMD Radeon RX 7600 (0x00007480)",
        "AMD Radeon(TM) Graphics (0x00001638)",
        "AMD Radeon(TM) Vega 8 Graphics (0x000015D8)",
    ],
};
const INTEL_WIN: GpuFamily = GpuFamily {
    vendor: "Intel",
    models: &[
        "Intel(R) UHD Graphics 620 (0x00005917)",
        "Intel(R) Iris(R) Xe Graphics (0x00009A49)",
        "Intel(R) UHD Graphics 630 (0x00003E92)",
        "Intel(R) UHD Graphics (0x00009A78)",
        "Intel(R) UHD Graphics 770 (0x00004680)",
        "Intel(R) HD Graphics 620 (0x00005916)",
    ],
};
const INTEL_LINUX: GpuFamily = GpuFamily {
    vendor: "Intel",
    models: &[
        "Mesa Intel(R) UHD Graphics 620 (KBL GT2)",
        "Mesa Intel(R) Xe Graphics (TGL GT2)",
        "Mesa Intel(R) UHD Graphics 630 (CFL GT2)",
        "Mesa Intel(R) UHD Graphics 770 (ADL-S GT1)",
    ],
};
const AMD_LINUX: GpuFamily = GpuFamily {
    vendor: "AMD",
    models: &[
        "AMD Radeon RX 6600 (radeonsi, navi23, LLVM 19.1.7, DRM 3.61, 6.14.0)",
        "AMD Radeon Graphics (radeonsi, renoir, LLVM 19.1.7, DRM 3.61, 6.14.0)",
        "AMD Radeon RX 580 Series (radeonsi, polaris10, LLVM 19.1.7, DRM 3.61, 6.14.0)",
    ],
};

fn format_renderer(os: OsChoice, family: &GpuFamily, model: &str) -> (String, String) {
    let vendor = format!("Google Inc. ({})", family.vendor);
    let renderer = match os {
        OsChoice::Mac => format!("ANGLE (Apple, ANGLE Metal Renderer: {model}, Unspecified Version)"),
        OsChoice::Windows => format!("ANGLE ({}, {model} Direct3D11 vs_5_0 ps_5_0, D3D11)", family.vendor),
        _ => format!("ANGLE ({}, {model}, OpenGL 4.6)", family.vendor),
    };
    (vendor, renderer)
}

/// The WebGL vendor and renderer a profile reports, or `None` to keep the real ones.
///
/// `host_renderer` is this machine's real unmasked renderer, when known. Auto picks a model of the
/// same vendor so that the claim matches what the GPU can actually do.
pub fn resolve_webgl(fp: &Fingerprint, host_renderer: Option<&str>) -> Option<(String, String)> {
    match &fp.webgl {
        WebGlSetting::Real => None,
        WebGlSetting::Custom { vendor, renderer } => {
            if vendor.trim().is_empty() && renderer.trim().is_empty() {
                None
            } else {
                Some((vendor.clone(), renderer.clone()))
            }
        }
        WebGlSetting::Auto => {
            let os = fp.os.resolve();
            let host = host_renderer.unwrap_or("").to_ascii_lowercase();
            let claims_other_os = fp.os != OsChoice::Host;
            let family: &GpuFamily = match os {
                OsChoice::Mac => {
                    if !claims_other_os && !host.is_empty() && !host.contains("apple") {
                        // An Intel Mac or a Mac with a discrete GPU: keep the real strings.
                        return None;
                    }
                    &APPLE
                }
                OsChoice::Windows => {
                    if host.contains("nvidia") || host.contains("geforce") {
                        &NVIDIA_WIN
                    } else if host.contains("amd") || host.contains("radeon") {
                        &AMD_WIN
                    } else if host.contains("intel") {
                        &INTEL_WIN
                    } else if claims_other_os || host.is_empty() {
                        [&NVIDIA_WIN, &INTEL_WIN, &AMD_WIN][SeedRng::new(fp.seed, "gpu-vendor").below(3)]
                    } else {
                        return None;
                    }
                }
                _ => {
                    if host.contains("amd") || host.contains("radeon") {
                        &AMD_LINUX
                    } else if host.contains("intel") || claims_other_os || host.is_empty() {
                        &INTEL_LINUX
                    } else {
                        // NVIDIA's proprietary Linux driver strings vary too much to imitate.
                        return None;
                    }
                }
            };
            let model = family.models[SeedRng::new(fp.seed, "gpu-model").below(family.models.len())];
            Some(format_renderer(os, family, model))
        }
    }
}

/// Configuration handed to the injected script. Field names are short because the object is
/// embedded in every document; keep them in sync with `payload.js`.
#[derive(Clone, Debug, Serialize, Default, PartialEq)]
pub struct PayloadConfig {
    /// Noise seed as a 32-bit integer (the script works in 32-bit arithmetic).
    pub seed: u32,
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
    pub fn build(fp: &Fingerprint, host_renderer: Option<&str>, ua: Option<String>) -> Self {
        let os = fp.os.resolve();
        let screen = match &fp.screen {
            ScreenSetting::Real => None,
            ScreenSetting::Custom { width, height } => {
                // Leave room for the dock or task bar the way real systems do.
                let reserved = match os {
                    OsChoice::Windows => 48,
                    OsChoice::Mac => 25 + 70,
                    _ => 32,
                };
                Some(ScreenCfg {
                    w: *width,
                    h: *height,
                    aw: *width,
                    ah: height.saturating_sub(reserved),
                    depth: if os == OsChoice::Mac { 30 } else { 24 },
                })
            }
        };
        PayloadConfig {
            // Mix before narrowing so related 64-bit seeds can't fold onto the same value.
            seed: (mix64(fp.seed ^ 0x6775_6973_6521) & 0xffff_ffff) as u32,
            hw: fp.hardware_concurrency.max(1) as u32,
            mem: fp.device_memory.max(1) as u32,
            platform: if fp.os == OsChoice::Host { None } else { Some(crate::ua::navigator_platform(fp.os).to_string()) },
            ua,
            screen,
            webgl: resolve_webgl(fp, host_renderer),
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
    format!("(function(cfg){{{}}})({json});\n//# sourceURL=chrome-native-bindings", PAYLOAD)
}

/// The same script for dedicated, shared and service workers.
pub fn worker_script(cfg: &PayloadConfig) -> String {
    page_script(cfg)
}

const PAYLOAD: &str = include_str!("payload.js");

/// One-line summary for lists: "macOS · 8 cores · 8 GB · M2 Pro".
pub fn summary(fp: &Fingerprint, host_renderer: Option<&str>) -> String {
    let mut parts = vec![match fp.os {
        OsChoice::Host => host_os().label().to_string(),
        other => other.label().to_string(),
    }];
    parts.push(format!("{} cores", fp.hardware_concurrency));
    parts.push(format!("{} GB", fp.device_memory));
    if let ScreenSetting::Custom { width, height } = fp.screen {
        parts.push(format!("{width}×{height}"));
    }
    if let Some((_, renderer)) = resolve_webgl(fp, host_renderer) {
        parts.push(short_gpu(&renderer));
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

    #[test]
    fn generation_is_deterministic_and_varied() {
        let d = NewProfileDefaults::default();
        assert_eq!(generate(42, &d), generate(42, &d));
        let distinct: std::collections::HashSet<(u8, u8)> =
            (0..200u64).map(|s| generate(s, &d)).map(|f| (f.hardware_concurrency, f.device_memory)).collect();
        assert!(distinct.len() >= 6, "{distinct:?}");
        let with_screen = NewProfileDefaults { randomize_screen: true, ..d };
        assert!(matches!(generate(7, &with_screen).screen, ScreenSetting::Custom { .. }));
    }

    #[test]
    fn webgl_auto_stays_within_vendor() {
        let mut fp = generate(9, &NewProfileDefaults::default());
        fp.os = OsChoice::Host;
        let apple = "ANGLE (Apple, ANGLE Metal Renderer: Apple M2, Unspecified Version)";
        if host_os() == OsChoice::Mac {
            let (v, r) = resolve_webgl(&fp, Some(apple)).unwrap();
            assert_eq!(v, "Google Inc. (Apple)");
            assert!(r.starts_with("ANGLE (Apple, ANGLE Metal Renderer: Apple M"), "{r}");
        }
        fp.os = OsChoice::Windows;
        let (v, r) = resolve_webgl(&fp, Some("ANGLE (NVIDIA, NVIDIA GeForce RTX 3080 Direct3D11 vs_5_0 ps_5_0, D3D11)")).unwrap();
        assert_eq!(v, "Google Inc. (NVIDIA)");
        assert!(r.contains("Direct3D11"));
        fp.webgl = WebGlSetting::Real;
        assert!(resolve_webgl(&fp, Some(apple)).is_none());
    }

    #[test]
    fn many_profiles_get_many_gpus() {
        let models: std::collections::HashSet<String> = (0..100u64)
            .map(|s| {
                let mut fp = generate(s, &NewProfileDefaults::default());
                fp.os = OsChoice::Mac;
                resolve_webgl(&fp, None).unwrap().1
            })
            .collect();
        assert!(models.len() >= 8);
    }

    #[test]
    fn script_embeds_config() {
        let fp = generate(1, &NewProfileDefaults::default());
        let cfg = PayloadConfig::build(&fp, None, None);
        let s = page_script(&cfg);
        assert!(s.starts_with("(function(cfg){"));
        assert!(s.contains(&format!("\"hw\":{}", fp.hardware_concurrency)));
    }

    #[test]
    fn payload_seeds_stay_distinct() {
        let mut fp = generate(1, &NewProfileDefaults::default());
        fp.seed = 0x1234_5678_9abc_def0;
        let a = PayloadConfig::build(&fp, None, None).seed;
        fp.seed = 0x0fed_cba9_8765_4321;
        let b = PayloadConfig::build(&fp, None, None).seed;
        assert_ne!(a, b);
    }

    #[test]
    fn gpu_names() {
        assert_eq!(short_gpu("ANGLE (Apple, ANGLE Metal Renderer: Apple M2 Pro, Unspecified Version)"), "Apple M2 Pro");
        assert_eq!(short_gpu("ANGLE (NVIDIA, NVIDIA GeForce RTX 3060 (0x00002503) Direct3D11 vs_5_0 ps_5_0, D3D11)"), "NVIDIA GeForce RTX 3060");
        assert_eq!(short_gpu("ANGLE (Intel, Mesa Intel(R) UHD Graphics 620 (KBL GT2), OpenGL 4.6)"), "Intel UHD Graphics 620 (KBL GT2)");
    }
}
