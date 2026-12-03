//! Fluid design tokens and motion maths, ported from the Fluid agent kit (MIT).
//!
//! The kit is the visual source of truth for Guise: every colour, size, radius, duration and
//! curve used by the app comes from here. Nothing in this crate depends on a UI library, so the
//! same values drive the egui widgets in the app and any future front end.
//!
//! ```
//! use fluid::{color, ease, space, spring, Theme, Tween};
//!
//! let accent = color::ACCENT.get(Theme::Dark);
//! let pad = space::S4;
//! let t = ease::ENTER.at(0.5);
//! let x = spring::BOUNCY.at(0.12);
//! let mut slide = Tween::new(0.0, 240.0, spring::SNAPPY);
//! let now = slide.sample(0.1);
//! assert!(accent.0 > 0.0 && pad == 16.0 && t > 0.5 && x > 0.5 && now > 0.0);
//! ```

pub mod tokens;
pub use tokens::*;

/// Which set of colours to read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Theme {
    Dark,
    Light,
}

impl Tone {
    pub const fn get(&self, theme: Theme) -> Rgba {
        match theme {
            Theme::Dark => self.dark,
            Theme::Light => self.light,
        }
    }
}

impl Rgba {
    /// 8-bit channels, straight alpha.
    pub fn to_u8(self) -> [u8; 4] {
        [self.0, self.1, self.2, self.3].map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8)
    }
    /// `#rrggbbaa`
    pub fn to_hex(self) -> String {
        let [r, g, b, a] = self.to_u8();
        format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
    }
    /// Linear blend towards `other`, for colour transitions.
    pub fn mix(self, other: Rgba, t: f32) -> Rgba {
        let l = |a: f32, b: f32| a + (b - a) * t;
        Rgba(l(self.0, other.0), l(self.1, other.1), l(self.2, other.2), l(self.3, other.3))
    }
    /// The same colour with a different alpha.
    pub const fn with_alpha(self, a: f32) -> Rgba {
        Rgba(self.0, self.1, self.2, a)
    }
    /// Relative luminance (sRGB, WCAG definition).
    pub fn luminance(self) -> f32 {
        let lin = |c: f32| {
            if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * lin(self.0) + 0.7152 * lin(self.1) + 0.0722 * lin(self.2)
    }
}

/// Anything that maps linear progress to eased progress.
pub trait Easing {
    /// Total time in seconds this easing is designed to run for, if it has one.
    fn duration(&self) -> Option<f32> {
        None
    }
    /// Eased value for `t`. For a [`Bezier`] `t` is progress 0..1; for a [`Spring`] it is seconds since the start.
    fn at(&self, t: f32) -> f32;
}

/// A CSS `cubic-bezier(x1, y1, x2, y2)` timing curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bezier {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
}

impl Bezier {
    pub const fn new(x1: f32, y1: f32, x2: f32, y2: f32) -> Self {
        Self { x1, y1, x2, y2 }
    }
    fn axis(a: f32, b: f32, s: f32) -> f32 {
        let u = 1.0 - s;
        3.0 * u * u * s * a + 3.0 * u * s * s * b + s * s * s
    }
    /// Eased progress for linear progress `t` in 0..1.
    pub fn at(&self, t: f32) -> f32 {
        if t <= 0.0 {
            return 0.0;
        }
        if t >= 1.0 {
            return 1.0;
        }
        let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
        for _ in 0..24 {
            let mid = (lo + hi) / 2.0;
            if Self::axis(self.x1, self.x2, mid) < t { lo = mid } else { hi = mid }
        }
        Self::axis(self.y1, self.y2, (lo + hi) / 2.0)
    }
}
impl Easing for Bezier {
    fn at(&self, t: f32) -> f32 {
        Bezier::at(self, t)
    }
}

/// A damped spring with mass 1. `ms` is the time it takes to settle within 0.05% of the target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub stiffness: f32,
    pub damping: f32,
    pub ms: u32,
}

impl Spring {
    pub const fn new(stiffness: f32, damping: f32, ms: u32) -> Self {
        Self { stiffness, damping, ms }
    }
    /// Position after `seconds`, starting at 0 and settling at 1. Bouncy springs pass 1 before settling.
    pub fn at(&self, seconds: f32) -> f32 {
        if seconds <= 0.0 {
            return 0.0;
        }
        let w0 = self.stiffness.sqrt();
        let zeta = self.damping / (2.0 * w0);
        let t = seconds;
        if zeta < 1.0 {
            let wd = w0 * (1.0 - zeta * zeta).sqrt();
            1.0 - (-zeta * w0 * t).exp() * ((wd * t).cos() + (zeta * w0 / wd) * (wd * t).sin())
        } else {
            1.0 - (-w0 * t).exp() * (1.0 + w0 * t)
        }
    }
    /// Settling time in seconds.
    pub fn seconds(&self) -> f32 {
        self.ms as f32 / 1000.0
    }
}
impl Easing for Spring {
    fn duration(&self) -> Option<f32> {
        Some(self.seconds())
    }
    fn at(&self, t: f32) -> f32 {
        Spring::at(self, t)
    }
}

/// A curve paired with a duration from [`duration`], so it can be sampled by elapsed seconds like a spring.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timed {
    pub curve: Bezier,
    pub ms: u32,
}
impl Timed {
    pub const fn new(curve: Bezier, ms: u32) -> Self {
        Self { curve, ms }
    }
}
impl Easing for Timed {
    fn duration(&self) -> Option<f32> {
        Some(self.ms as f32 / 1000.0)
    }
    fn at(&self, seconds: f32) -> f32 {
        if self.ms == 0 { 1.0 } else { self.curve.at(seconds * 1000.0 / self.ms as f32) }
    }
}

/// A value moving from `from` to `to`. Sample it with the seconds elapsed since it started.
#[derive(Clone, Copy, Debug)]
pub struct Tween<E: Easing> {
    pub from: f32,
    pub to: f32,
    pub easing: E,
}

impl<E: Easing> Tween<E> {
    pub fn new(from: f32, to: f32, easing: E) -> Self {
        Self { from, to, easing }
    }
    pub fn sample(&mut self, seconds: f32) -> f32 {
        if self.done(seconds) { self.to } else { self.from + (self.to - self.from) * self.easing.at(seconds) }
    }
    pub fn done(&self, seconds: f32) -> bool {
        self.easing.duration().is_some_and(|d| seconds >= d)
    }
    /// Start again from wherever it is now towards a new target, so an interrupted move never jumps.
    pub fn retarget(&mut self, seconds: f32, to: f32) {
        self.from = self.sample(seconds);
        self.to = to;
    }
}

/// Reduced motion: use this in place of any easing to make every change instant.
#[derive(Clone, Copy, Debug)]
pub struct Instant;
impl Easing for Instant {
    fn duration(&self) -> Option<f32> {
        Some(0.0)
    }
    fn at(&self, _: f32) -> f32 {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bezier_ends_and_shape() {
        assert_eq!(ease::ENTER.at(0.0), 0.0);
        assert_eq!(ease::ENTER.at(1.0), 1.0);
        assert!(ease::ENTER.at(0.3) > 0.7);
        assert!(ease::EXIT.at(0.5) < 0.3);
        assert!(ease::ANTICIPATE.at(0.15) < 0.0);
    }
    #[test]
    fn spring_settles_at_its_duration() {
        for s in [spring::SNAPPY, spring::SMOOTH, spring::BOUNCY, spring::GENTLE] {
            assert!((s.at(s.seconds()) - 1.0).abs() < 0.002, "{s:?}");
        }
    }
    #[test]
    fn bouncy_overshoots_and_snappy_does_not() {
        let peak = |s: Spring| (0..600).map(|i| s.at(i as f32 / 1000.0)).fold(0.0, f32::max);
        assert!(peak(spring::BOUNCY) > 1.05);
        assert!(peak(spring::SNAPPY) < 1.01);
    }
    #[test]
    fn tween_reaches_target_and_retargets_without_a_jump() {
        let mut t = Tween::new(0.0, 100.0, spring::SNAPPY);
        let mid = t.sample(0.05);
        assert!(mid > 0.0 && mid < 100.0);
        t.retarget(0.05, 0.0);
        assert!((t.sample(0.0) - mid).abs() < 0.001);
        assert_eq!(t.sample(1.0), 0.0);
    }
    #[test]
    fn timed_curve_and_instant() {
        let mut t = Tween::new(10.0, 20.0, Timed::new(ease::MOVE, duration::D4));
        assert_eq!(t.sample(0.0), 10.0);
        assert_eq!(t.sample(0.22), 20.0);
        assert_eq!(Tween::new(0.0, 1.0, Instant).sample(0.0), 1.0);
    }
    #[test]
    fn colours() {
        assert_eq!(color::TEXT.get(Theme::Dark).to_hex().len(), 9);
        assert_ne!(color::BG.get(Theme::Dark), color::BG.get(Theme::Light));
        let m = Rgba(0.0, 0.0, 0.0, 1.0).mix(Rgba(1.0, 1.0, 1.0, 1.0), 0.5);
        assert_eq!(m.to_u8(), [128, 128, 128, 255]);
        assert!(color::TEXT.get(Theme::Dark).luminance() > color::BG.get(Theme::Dark).luminance());
    }
}
