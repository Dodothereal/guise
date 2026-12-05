//! The Fluid design tokens resolved for the current theme and accent, plus fonts and the base
//! egui style. Every colour on screen comes from a `Palette`.

use std::sync::Arc;

use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId};
use fluid::{Rgba, Theme, color};
use guise_core::model::{AccentPref, Density};

pub fn c32(c: Rgba) -> Color32 {
    let [r, g, b, a] = c.to_u8();
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// Linear blend in sRGB space (unmultiplied), like the kit's `mix`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let [ar, ag, ab, aa] = a.to_srgba_unmultiplied();
    let [br, bg, bb, ba] = b.to_srgba_unmultiplied();
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(l(ar, br), l(ag, bg), l(ab, bb), l(aa, ba))
}

/// The same colour with its opacity multiplied by `f`.
pub fn fade(c: Color32, f: f32) -> Color32 {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, (a as f32 * f.clamp(0.0, 1.0)).round() as u8)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub theme: Theme,
    pub bg: Color32,
    pub bg_sunken: Color32,
    pub surface1: Color32,
    pub surface2: Color32,
    pub surface3: Color32,
    pub field: Color32,
    pub field_hi: Color32,
    pub line: Color32,
    pub line_strong: Color32,
    pub edge: Color32,
    pub scrim: Color32,
    pub thumb: Color32,
    pub text: Color32,
    pub text2: Color32,
    pub text3: Color32,
    pub text_on_accent: Color32,
    pub accent: Color32,
    pub accent_hi: Color32,
    pub accent_soft: Color32,
    pub accent_ring: Color32,
    pub ok: Color32,
    pub ok_soft: Color32,
    pub warn: Color32,
    pub warn_soft: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    pub info: Color32,
    pub info_soft: Color32,
    pub merge: Color32,
    pub merge_soft: Color32,
    pub shadow: Color32,
}

/// Base accent colours per preset (dark theme, light theme). Ember is the kit's own accent.
fn accent_base(a: AccentPref) -> (Rgba, Rgba) {
    match a {
        AccentPref::Ember => (color::ACCENT.dark, color::ACCENT.light),
        // Hues kept clear of the status colours (green ok, yellow warning, red danger, sky-blue
        // info), so a selection never reads as a status.
        AccentPref::Iris => (Rgba(0.66, 0.56, 1.0, 1.0), Rgba(0.42, 0.22, 0.86, 1.0)),
        AccentPref::Azure => (Rgba(0.5, 0.6, 1.0, 1.0), Rgba(0.17, 0.3, 0.86, 1.0)),
        AccentPref::Jade => (Rgba(0.24, 0.8, 0.78, 1.0), Rgba(0.0, 0.43, 0.45, 1.0)),
        AccentPref::Rose => (Rgba(0.94, 0.5, 0.86, 1.0), Rgba(0.64, 0.12, 0.52, 1.0)),
        AccentPref::Gold => (Rgba(0.7, 0.86, 0.3, 1.0), Rgba(0.4, 0.42, 0.0, 1.0)),
        AccentPref::Graphite => (Rgba(0.9, 0.89, 0.88, 1.0), Rgba(0.17, 0.15, 0.14, 1.0)),
    }
}

/// Swatch colour for an accent preset (used in the picker).
pub fn accent_swatch(a: AccentPref, theme: Theme) -> Color32 {
    let (d, l) = accent_base(a);
    c32(if theme == Theme::Dark { d } else { l })
}

impl Palette {
    pub fn new(theme: Theme, accent: AccentPref) -> Self {
        let g = |t: fluid::Tone| c32(t.get(theme));
        let (ad, al) = accent_base(accent);
        let base = if theme == Theme::Dark { ad } else { al };
        let accent_c = c32(base);
        let (accent_hi, soft_a, ring_a) = if theme == Theme::Dark {
            (c32(base.mix(Rgba(1.0, 1.0, 1.0, 1.0), 0.2)), 0.14, 0.4)
        } else {
            (c32(base.mix(Rgba(0.0, 0.0, 0.0, 1.0), 0.12)), 0.1, 0.32)
        };
        let text_on_accent = if base.luminance() > 0.33 { c32(color::TEXT_ON_ACCENT.dark) } else { c32(color::TEXT_ON_ACCENT.light) };
        Palette {
            theme,
            bg: g(color::BG),
            bg_sunken: g(color::BG_SUNKEN),
            surface1: g(color::SURFACE_1),
            surface2: g(color::SURFACE_2),
            surface3: g(color::SURFACE_3),
            field: g(color::FIELD),
            field_hi: g(color::FIELD_HI),
            line: g(color::LINE),
            line_strong: g(color::LINE_STRONG),
            edge: g(color::EDGE),
            scrim: g(color::SCRIM),
            thumb: g(color::THUMB),
            text: g(color::TEXT),
            text2: g(color::TEXT_2),
            text3: g(color::TEXT_3),
            text_on_accent,
            accent: accent_c,
            accent_hi,
            accent_soft: c32(base.with_alpha(soft_a)),
            accent_ring: c32(base.with_alpha(ring_a)),
            ok: g(color::OK),
            ok_soft: g(color::OK_SOFT),
            warn: g(color::WARN),
            warn_soft: g(color::WARN_SOFT),
            danger: g(color::DANGER),
            danger_soft: g(color::DANGER_SOFT),
            info: g(color::INFO),
            info_soft: g(color::INFO_SOFT),
            merge: g(color::MERGE),
            merge_soft: g(color::MERGE_SOFT),
            shadow: if theme == Theme::Dark { Color32::from_black_alpha(140) } else { Color32::from_rgba_unmultiplied(40, 30, 20, 46) },
        }
    }

    pub fn is_dark(&self) -> bool {
        self.theme == Theme::Dark
    }

    /// Colour tags for profiles and groups: the kit's status hues plus blends of them.
    pub fn tag(&self, index: u8) -> Color32 {
        let list = self.tags();
        list[index as usize % list.len()]
    }

    pub fn tags(&self) -> [Color32; 10] {
        [
            self.accent_for_tags(),
            self.info,
            self.merge,
            // Never the exact status colours, so a group's dot can't read as "Running" or "Failed".
            mix(self.ok, self.info, 0.3),
            mix(self.warn, self.ok, 0.2),
            mix(self.danger, self.merge, 0.25),
            mix(self.ok, self.info, 0.6),
            mix(self.danger, self.warn, 0.5),
            mix(self.ok, self.warn, 0.55),
            self.text3,
        ]
    }

    fn accent_for_tags(&self) -> Color32 {
        // Tags must not change when the accent changes: always use the kit's Ember.
        c32(color::ACCENT.get(self.theme))
    }

    pub fn tone(&self, t: Tone) -> (Color32, Color32) {
        match t {
            Tone::Ok => (self.ok, self.ok_soft),
            Tone::Warn => (self.warn, self.warn_soft),
            Tone::Danger => (self.danger, self.danger_soft),
            Tone::Info => (self.info, self.info_soft),
            Tone::Neutral => (self.text2, self.field),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Ok,
    Warn,
    Danger,
    Info,
    Neutral,
}

// ---------------------------------------------------------------------------------------------
// Type
// ---------------------------------------------------------------------------------------------

pub const SANS: &str = "sans";
pub const MEDIUM: &str = "medium";
pub const SEMIBOLD: &str = "semibold";
pub const DISPLAY: &str = "display";
pub const SERIF: &str = "serif";

pub fn sans(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(MEDIUM.into()))
}
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}
pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(DISPLAY.into()))
}
pub fn serif(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SERIF.into()))
}
pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

/// The kit's four typefaces (SIL OFL 1.1), embedded. egui's own fonts stay as fallbacks for
/// symbols and scripts these do not cover; eframe adds system fonts for anything else.
pub fn fonts() -> FontDefinitions {
    let mut defs = FontDefinitions::default();
    let add = |defs: &mut FontDefinitions, name: &str, bytes: &'static [u8]| {
        defs.font_data.insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    };
    add(&mut defs, "InstrumentSans-Regular", include_bytes!("../../../../assets/fonts/InstrumentSans-Regular.ttf"));
    add(&mut defs, "InstrumentSans-Medium", include_bytes!("../../../../assets/fonts/InstrumentSans-Medium.ttf"));
    add(&mut defs, "InstrumentSans-SemiBold", include_bytes!("../../../../assets/fonts/InstrumentSans-SemiBold.ttf"));
    add(&mut defs, "BricolageGrotesque-SemiBold", include_bytes!("../../../../assets/fonts/BricolageGrotesque-SemiBold.ttf"));
    add(&mut defs, "GeistMono-Regular", include_bytes!("../../../../assets/fonts/GeistMono-Regular.ttf"));
    add(&mut defs, "InstrumentSerif-Italic", include_bytes!("../../../../assets/fonts/InstrumentSerif-Italic.ttf"));

    // Keyboard symbols (⌘ ⇧ ⌥ ⏎) and arrows, which none of the four typefaces carry.
    add(&mut defs, "GuiseSymbols", include_bytes!("../../../../assets/fonts/GuiseSymbols.ttf"));
    add(&mut defs, "GuiseArrows", include_bytes!("../../../../assets/fonts/GuiseArrows.ttf"));
    let symbols = ["GuiseSymbols".to_string(), "GuiseArrows".to_string()];
    let mut fallbacks: Vec<String> = symbols.to_vec();
    fallbacks.extend(defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default());
    let mut mono_fallbacks: Vec<String> = symbols.to_vec();
    mono_fallbacks.extend(defs.families.get(&FontFamily::Monospace).cloned().unwrap_or_default());
    let with = |first: &str, rest: &[String]| -> Vec<String> {
        let mut v = vec![first.to_owned()];
        v.extend(rest.iter().cloned());
        v
    };
    defs.families.insert(FontFamily::Proportional, with("InstrumentSans-Regular", &fallbacks));
    defs.families.insert(FontFamily::Monospace, with("GeistMono-Regular", &mono_fallbacks));
    defs.families.insert(FontFamily::Name(SANS.into()), with("InstrumentSans-Regular", &fallbacks));
    defs.families.insert(FontFamily::Name(MEDIUM.into()), with("InstrumentSans-Medium", &fallbacks));
    defs.families.insert(FontFamily::Name(SEMIBOLD.into()), with("InstrumentSans-SemiBold", &fallbacks));
    defs.families.insert(FontFamily::Name(DISPLAY.into()), with("BricolageGrotesque-SemiBold", &fallbacks));
    defs.families.insert(FontFamily::Name(SERIF.into()), with("InstrumentSerif-Italic", &fallbacks));
    defs
}

/// Row and control sizes that follow the density setting.
#[derive(Clone, Copy, Debug)]
pub struct Metrics {
    pub row: f32,
    pub pad: f32,
}

impl Metrics {
    pub fn new(d: Density) -> Self {
        match d {
            Density::Comfortable => Metrics { row: 56.0, pad: fluid::space::S6 },
            Density::Compact => Metrics { row: 42.0, pad: fluid::space::S5 },
        }
    }
}

/// Apply the palette to egui's built-in widgets (text edits, scroll bars, selection, tooltips).
pub fn apply_style(ctx: &egui::Context, p: &Palette) {
    use egui::{CornerRadius, Stroke};
    use fluid::{radius, space};
    let r2 = CornerRadius::same(radius::R2 as u8);
    ctx.global_style_mut(|s| {
        let v = &mut s.visuals;
        v.dark_mode = p.is_dark();
        v.override_text_color = Some(p.text);
        v.panel_fill = p.bg;
        v.window_fill = p.surface2;
        v.extreme_bg_color = p.bg_sunken;
        v.faint_bg_color = p.surface1;
        v.text_edit_bg_color = Some(Color32::TRANSPARENT);
        v.window_corner_radius = CornerRadius::same(radius::R4 as u8);
        v.menu_corner_radius = CornerRadius::same(radius::R3 as u8);
        v.window_stroke = Stroke::new(1.0, p.line);
        v.hyperlink_color = p.accent_hi;
        v.selection.bg_fill = fade(p.accent, 0.32);
        v.selection.stroke = Stroke::new(1.0, p.accent_hi);
        v.text_cursor.stroke = Stroke::new(1.5, p.accent);
        v.warn_fg_color = p.warn;
        v.error_fg_color = p.danger;
        v.window_shadow = egui::Shadow { offset: [0, 12], blur: 40, spread: 0, color: p.shadow };
        v.popup_shadow = egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: p.shadow };
        v.button_frame = true;
        v.interact_cursor = Some(egui::CursorIcon::PointingHand);
        for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.corner_radius = r2;
            w.bg_stroke = Stroke::new(1.0, p.line);
            w.fg_stroke = Stroke::new(1.0, p.text);
            w.expansion = 0.0;
        }
        v.widgets.noninteractive.bg_fill = p.surface1;
        v.widgets.noninteractive.weak_bg_fill = p.surface1;
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text2);
        v.widgets.inactive.bg_fill = p.field;
        v.widgets.inactive.weak_bg_fill = p.field;
        v.widgets.hovered.bg_fill = p.field_hi;
        v.widgets.hovered.weak_bg_fill = p.field_hi;
        v.widgets.active.bg_fill = p.field_hi;
        v.widgets.active.weak_bg_fill = p.field_hi;
        v.widgets.open.bg_fill = p.field_hi;
        v.widgets.open.weak_bg_fill = p.field_hi;
        s.spacing.item_spacing = egui::vec2(space::S2, space::S2);
        s.spacing.button_padding = egui::vec2(space::S4, space::S2);
        s.spacing.interact_size.y = fluid::height::SM;
        s.spacing.scroll.bar_width = 8.0;
        s.spacing.scroll.floating = true;
        s.spacing.scroll.bar_inner_margin = 4.0;
        // A light fade where a list continues out of view, never strong enough to make a control
        // under it look disabled. (Dialogs have none: their buttons stay in view.)
        s.spacing.scroll.fade = egui::style::ScrollFadeStyle { strength: 0.55, size: 24.0 };
        s.spacing.tooltip_width = 320.0;
        s.interaction.tooltip_delay = 0.35;
        s.interaction.selectable_labels = false;
        s.animation_time = fluid::duration::D3 as f32 / 1000.0;
        s.text_styles.insert(egui::TextStyle::Body, sans(fluid::font_size::MD));
        s.text_styles.insert(egui::TextStyle::Button, sans(fluid::font_size::MD));
        s.text_styles.insert(egui::TextStyle::Small, sans(fluid::font_size::SM));
        s.text_styles.insert(egui::TextStyle::Monospace, mono(fluid::font_size::SM));
        s.text_styles.insert(egui::TextStyle::Heading, display(fluid::font_size::X2XL));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn palettes_build_for_every_accent() {
        for a in AccentPref::ALL {
            for t in [Theme::Dark, Theme::Light] {
                let p = Palette::new(t, a);
                assert_ne!(p.accent, p.bg);
                // Text on accent stays readable.
                let la = Rgba(p.accent.r() as f32 / 255.0, p.accent.g() as f32 / 255.0, p.accent.b() as f32 / 255.0, 1.0).luminance();
                let lt = Rgba(p.text_on_accent.r() as f32 / 255.0, p.text_on_accent.g() as f32 / 255.0, p.text_on_accent.b() as f32 / 255.0, 1.0)
                    .luminance();
                let contrast = (la.max(lt) + 0.05) / (la.min(lt) + 0.05);
                assert!(contrast >= 4.5, "{a:?} {t:?} contrast {contrast}");
            }
        }
    }
}
