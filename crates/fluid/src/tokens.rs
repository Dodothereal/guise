//! Generated from tokens.css by tools/kits.py. Change the tokens there, then rebuild.
#![allow(dead_code, clippy::approx_constant, clippy::excessive_precision)]

/// Straight sRGB, each channel 0.0 to 1.0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba(pub f32, pub f32, pub f32, pub f32);

/// One colour token with its value in each theme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tone {
    pub dark: Rgba,
    pub light: Rgba,
}

pub mod color {
    use super::{Rgba, Tone};
    pub const BG: Tone = Tone { dark: Rgba(0.0428, 0.0387, 0.0345, 1.0), light: Rgba(0.973, 0.9664, 0.9559, 1.0) };
    pub const BG_SUNKEN: Tone = Tone { dark: Rgba(0.0138, 0.0119, 0.01, 1.0), light: Rgba(0.9417, 0.9336, 0.9205, 1.0) };
    pub const SURFACE_1: Tone = Tone { dark: Rgba(0.0892, 0.0834, 0.077, 1.0), light: Rgba(0.9964, 0.9931, 0.9878, 1.0) };
    pub const SURFACE_2: Tone = Tone { dark: Rgba(0.1286, 0.121, 0.1126, 1.0), light: Rgba(0.9599, 0.9534, 0.9428, 1.0) };
    pub const SURFACE_3: Tone = Tone { dark: Rgba(0.1776, 0.1679, 0.1574, 1.0), light: Rgba(0.9172, 0.9075, 0.8918, 1.0) };
    pub const THUMB: Tone = Tone { dark: Rgba(0.965, 0.9601, 0.9522, 1.0), light: Rgba(1.0, 1.0, 1.0, 1.0) };
    pub const TRACK: Tone = Tone { dark: Rgba(0.1776, 0.1679, 0.1574, 1.0), light: Rgba(0.0982, 0.0835, 0.0674, 0.34) };
    pub const FIELD: Tone = Tone { dark: Rgba(1.0, 1.0, 1.0, 0.08), light: Rgba(0.0982, 0.0835, 0.0674, 0.045) };
    pub const FIELD_HI: Tone = Tone { dark: Rgba(1.0, 1.0, 1.0, 0.115), light: Rgba(0.0982, 0.0835, 0.0674, 0.08) };
    pub const LINE: Tone = Tone { dark: Rgba(1.0, 1.0, 1.0, 0.07), light: Rgba(0.0982, 0.0835, 0.0674, 0.1) };
    pub const EDGE: Tone = Tone { dark: Rgba(1.0, 1.0, 1.0, 0.3), light: Rgba(0.0982, 0.0835, 0.0674, 0.46) };
    pub const SCRIM: Tone = Tone { dark: Rgba(0.0152, 0.0125, 0.0099, 0.26), light: Rgba(0.1443, 0.1289, 0.1118, 0.3) };
    pub const LINE_STRONG: Tone = Tone { dark: Rgba(1.0, 1.0, 1.0, 0.13), light: Rgba(0.0982, 0.0835, 0.0674, 0.16) };
    pub const TEXT: Tone = Tone { dark: Rgba(0.965, 0.9601, 0.9522, 1.0), light: Rgba(0.0869, 0.0754, 0.0626, 1.0) };
    pub const TEXT_2: Tone = Tone { dark: Rgba(0.7502, 0.7424, 0.7298, 1.0), light: Rgba(0.2609, 0.2472, 0.2323, 1.0) };
    pub const TEXT_3: Tone = Tone { dark: Rgba(0.6165, 0.6075, 0.5929, 1.0), light: Rgba(0.3788, 0.3642, 0.3483, 1.0) };
    pub const TEXT_ON_ACCENT: Tone = Tone { dark: Rgba(0.0649, 0.0482, 0.0353, 1.0), light: Rgba(0.9912, 0.9863, 0.9784, 1.0) };
    pub const ACCENT: Tone = Tone { dark: Rgba(0.9998, 0.5669, 0.218, 1.0), light: Rgba(0.8294, 0.2531, 0.0, 1.0) };
    pub const ACCENT_HI: Tone = Tone { dark: Rgba(1.0, 0.6822, 0.3624, 1.0), light: Rgba(0.7404, 0.1716, 0.0, 1.0) };
    pub const ACCENT_SOFT: Tone = Tone { dark: Rgba(0.9998, 0.5669, 0.218, 0.14), light: Rgba(0.8294, 0.2531, 0.0, 0.1) };
    pub const ACCENT_RING: Tone = Tone { dark: Rgba(0.9998, 0.5669, 0.218, 0.4), light: Rgba(0.8294, 0.2531, 0.0, 0.32) };
    pub const OK: Tone = Tone { dark: Rgba(0.3144, 0.8306, 0.5722, 1.0), light: Rgba(0.0, 0.4778, 0.2025, 1.0) };
    pub const OK_SOFT: Tone = Tone { dark: Rgba(0.3144, 0.8306, 0.5722, 0.13), light: Rgba(0.0, 0.4778, 0.2025, 0.12) };
    pub const WARN: Tone = Tone { dark: Rgba(0.9225, 0.7812, 0.3192, 1.0), light: Rgba(0.6418, 0.3721, 0.0, 1.0) };
    pub const WARN_SOFT: Tone = Tone { dark: Rgba(0.9225, 0.7812, 0.3192, 0.13), light: Rgba(0.8304, 0.5581, 0.0, 0.18) };
    pub const DANGER: Tone = Tone { dark: Rgba(0.986, 0.3408, 0.3664, 1.0), light: Rgba(0.8023, 0.0824, 0.1497, 1.0) };
    pub const DANGER_SOFT: Tone = Tone { dark: Rgba(0.986, 0.3408, 0.3664, 0.15), light: Rgba(0.8023, 0.0824, 0.1497, 0.1) };
    pub const INFO: Tone = Tone { dark: Rgba(0.3926, 0.7378, 0.929, 1.0), light: Rgba(0.0, 0.4053, 0.7395, 1.0) };
    pub const INFO_SOFT: Tone = Tone { dark: Rgba(0.3926, 0.7378, 0.929, 0.14), light: Rgba(0.0, 0.4053, 0.7395, 0.1) };
    pub const MERGE: Tone = Tone { dark: Rgba(0.7823, 0.6204, 0.967, 1.0), light: Rgba(0.4839, 0.1939, 0.6803, 1.0) };
    pub const MERGE_SOFT: Tone = Tone { dark: Rgba(0.7318, 0.542, 0.9384, 0.15), light: Rgba(0.4839, 0.1939, 0.6803, 0.1) };
}

/// Spacing steps in logical pixels.
pub mod space {
    pub const S1: f32 = 4.0;
    pub const S2: f32 = 8.0;
    pub const S3: f32 = 12.0;
    pub const S4: f32 = 16.0;
    pub const S5: f32 = 20.0;
    pub const S6: f32 = 24.0;
    pub const S8: f32 = 32.0;
    pub const S10: f32 = 40.0;
    pub const S12: f32 = 48.0;
    pub const S16: f32 = 64.0;
    pub const S20: f32 = 80.0;
    pub const S24: f32 = 96.0;
}

pub mod radius {
    pub const R1: f32 = 6.0;
    pub const R2: f32 = 10.0;
    pub const R3: f32 = 14.0;
    pub const R4: f32 = 20.0;
    pub const FULL: f32 = 999.0;
}

pub mod height {
    pub const SM: f32 = 28.0;
    pub const MD: f32 = 36.0;
    pub const LG: f32 = 44.0;
}

pub mod font_size {
    pub const XS: f32 = 11.0;
    pub const SM: f32 = 12.5;
    pub const MD: f32 = 14.0;
    pub const LG: f32 = 16.0;
    pub const XL: f32 = 20.0;
    pub const X2XL: f32 = 28.0;
    pub const X3XL: f32 = 40.0;
    pub const X4XL: f32 = 56.0;
}

/// Durations in milliseconds.
pub mod duration {
    pub const D1: u32 = 70;
    pub const D2: u32 = 110;
    pub const D3: u32 = 160;
    pub const D4: u32 = 220;
    pub const D5: u32 = 320;
    pub const D6: u32 = 520;
}

/// Cubic-bezier control points (x1, y1, x2, y2).
pub mod ease {
    use crate::Bezier;
    pub const ENTER: Bezier = Bezier::new(0.16, 1.0, 0.3, 1.0);
    pub const ENTER_SOFT: Bezier = Bezier::new(0.25, 0.8, 0.3, 1.0);
    pub const EXIT: Bezier = Bezier::new(0.6, 0.0, 0.9, 0.3);
    pub const MOVE: Bezier = Bezier::new(0.7, 0.0, 0.2, 1.0);
    pub const ANTICIPATE: Bezier = Bezier::new(0.5, -0.35, 0.2, 1.0);
}

/// Springs by stiffness and damping, mass 1.
pub mod spring {
    use crate::Spring;
    pub const SNAPPY: Spring = Spring::new(1000.0, 56.0, 299);
    pub const SMOOTH: Spring = Spring::new(620.0, 46.0, 340);
    pub const BOUNCY: Spring = Spring::new(820.0, 34.0, 455);
    pub const GENTLE: Spring = Spring::new(340.0, 34.0, 471);
}
