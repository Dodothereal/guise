//! Fluid widgets for egui. Every widget takes its colours from the current palette and its
//! sizes, radii and motion from the kit's tokens. Ported from the kit's `egui.rs` and extended
//! with the components Guise needs (derived per STYLE.md).

use std::cell::RefCell;
use std::sync::Arc;

use egui::epaint::{CornerRadius, Shadow, StrokeKind};
use egui::{
    Align, Align2, Color32, Context, FontId, Id, Key, Layout, Order, Pos2, Rect, Response, Sense, Stroke, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};
use fluid::{Bezier, Spring, duration, ease, font_size, height, radius, space, spring};

use super::icons;
use super::theme::{self, Palette, Tone, fade, mix};

// ---------------------------------------------------------------------------------------------
// Frame-wide state: palette and motion preference
// ---------------------------------------------------------------------------------------------

thread_local! {
    static PALETTE: RefCell<Arc<Palette>> = RefCell::new(Arc::new(Palette::new(fluid::Theme::Dark, Default::default())));
    static REDUCED: RefCell<bool> = const { RefCell::new(false) };
}

pub fn set_palette(p: Arc<Palette>) {
    PALETTE.with(|c| *c.borrow_mut() = p);
}
pub fn pal() -> Arc<Palette> {
    PALETTE.with(|c| c.borrow().clone())
}
pub fn set_reduced_motion(on: bool) {
    REDUCED.with(|c| *c.borrow_mut() = on);
}
pub fn reduced_motion() -> bool {
    REDUCED.with(|c| *c.borrow())
}

pub fn cr(r: f32) -> CornerRadius {
    CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)
}

// ---------------------------------------------------------------------------------------------
// Motion
// ---------------------------------------------------------------------------------------------

/// Progress 0..1 towards `on`, eased with a token curve over `ms`. Instant with reduced motion.
pub fn eased(ctx: &Context, id: Id, on: bool, curve: Bezier, ms: u32) -> f32 {
    if reduced_motion() {
        return if on { 1.0 } else { 0.0 };
    }
    let t = ctx.animate_bool_with_time(id, on, ms as f32 / 1000.0);
    if on { curve.at(t) } else { 1.0 - curve.at(1.0 - t) }
}

/// A value that follows `target` on a token spring; may overshoot; retargets without a jump.
pub fn sprung(ctx: &Context, id: Id, target: f32, s: Spring) -> f32 {
    if reduced_motion() {
        return target;
    }
    let now = ctx.input(|i| i.time);
    let Some((from, to, start)) = ctx.data(|d| d.get_temp::<(f32, f32, f64)>(id)) else {
        ctx.data_mut(|d| d.insert_temp(id, (target, target, now - 10.0)));
        return target;
    };
    let elapsed = (now - start) as f32;
    let value = if elapsed >= s.seconds() { to } else { from + (to - from) * s.at(elapsed) };
    if (to - target).abs() > 0.001 {
        ctx.data_mut(|d| d.insert_temp(id, (value, target, now)));
        ctx.request_repaint();
        return value;
    }
    if elapsed >= s.seconds() {
        to
    } else {
        ctx.request_repaint();
        value
    }
}

// ---------------------------------------------------------------------------------------------
// Text helpers
// ---------------------------------------------------------------------------------------------

pub fn text_width(ui: &Ui, text: &str, font: &FontId) -> f32 {
    ui.painter().layout_no_wrap(text.to_owned(), font.clone(), Color32::PLACEHOLDER).size().x
}

/// Paint `text` clipped to `max_w`, with an ellipsis when it does not fit. Returns the width used.
pub fn paint_text_clipped(ui: &Ui, pos: Pos2, anchor: Align2, text: &str, font: FontId, color: Color32, max_w: f32) -> f32 {
    let painter = ui.painter();
    let galley = painter.layout_no_wrap(text.to_owned(), font.clone(), color);
    if galley.size().x <= max_w {
        let r = anchor.anchor_size(pos, galley.size());
        let w = galley.size().x;
        painter.galley(r.min, galley, color);
        return w;
    }
    // Keep the start of the text (in reading order, so right-to-left names stay intact) and end it
    // with an ellipsis: the longest start that fits, cut between whole characters.
    let cuts: Vec<usize> = text.char_indices().map(|(i, _)| i).filter(|&i| i > 0 && clean_cut(text, i)).collect();
    let shortened = |n: usize| -> String {
        let end = if n == 0 { 0 } else { cuts[n - 1] };
        format!("{}\u{2026}", text[..end].trim_end())
    };
    let (mut lo, mut hi) = (0usize, cuts.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if painter.layout_no_wrap(shortened(mid), font.clone(), color).size().x <= max_w { lo = mid } else { hi = mid - 1 }
    }
    let galley = painter.layout_no_wrap(shortened(lo), font, color);
    let r = anchor.anchor_size(pos, galley.size());
    let w = galley.size().x;
    painter.galley(r.min, galley, color);
    w
}

/// True if `text` can be cut at byte `i` without splitting a character from its marks, an emoji
/// sequence, or a variation.
fn clean_cut(text: &str, i: usize) -> bool {
    let next = text[i..].chars().next();
    let prev = text[..i].chars().next_back();
    let joins = |c: char| {
        matches!(c, '\u{200D}' | '\u{FE0E}' | '\u{FE0F}' | '\u{20E3}')
            || ('\u{0300}'..='\u{036F}').contains(&c)
            || ('\u{064B}'..='\u{065F}').contains(&c)
            || c == '\u{0670}'
            || ('\u{1F3FB}'..='\u{1F3FF}').contains(&c)
            || ('\u{E0020}'..='\u{E007F}').contains(&c)
    };
    !(next.is_some_and(joins) || prev == Some('\u{200D}'))
}

pub fn label(ui: &mut Ui, text: impl Into<String>, font: FontId, color: Color32) -> Response {
    ui.add(egui::Label::new(egui::RichText::new(text.into()).font(font).color(color)).selectable(false))
}

pub fn wrapped(ui: &mut Ui, text: impl Into<String>, font: FontId, color: Color32) -> Response {
    ui.add(egui::Label::new(egui::RichText::new(text.into()).font(font).color(color)).wrap().selectable(false))
}

/// Uppercase section label (`--t-xs`, `--text-3`).
pub fn section_label(ui: &mut Ui, text: &str) {
    let p = pal();
    let font = theme::medium(font_size::XS);
    let (rect, res) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
    res.widget_info(|| WidgetInfo::labeled(egui::Role::Heading, true, text));
    let mut job = egui::text::LayoutJob::default();
    job.append(&text.to_uppercase(), 0.0, egui::TextFormat { font_id: font, color: p.text3, extra_letter_spacing: 0.8, ..Default::default() });
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(pos2(rect.left(), rect.center().y - galley.size().y / 2.0), galley, p.text3);
}

// ---------------------------------------------------------------------------------------------
// Buttons
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Primary,
    Secondary,
    Ghost,
    Danger,
    DangerSolid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    Sm,
    Md,
    Lg,
}

pub struct Button<'a> {
    label: &'a str,
    kind: Kind,
    size: Size,
    icon: Option<&'a str>,
    trailing_icon: Option<&'a str>,
    enabled: bool,
    loading: bool,
    min_width: f32,
    full_width: bool,
    /// Accessible name when the button shows no text.
    name: &'a str,
    selected: bool,
}

impl<'a> Button<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            kind: Kind::Secondary,
            size: Size::Md,
            icon: None,
            trailing_icon: None,
            enabled: true,
            loading: false,
            min_width: 0.0,
            full_width: false,
            name: "",
            selected: false,
        }
    }
    pub fn primary(label: &'a str) -> Self {
        Self::new(label).kind(Kind::Primary)
    }
    pub fn ghost(label: &'a str) -> Self {
        Self::new(label).kind(Kind::Ghost)
    }
    pub fn danger(label: &'a str) -> Self {
        Self::new(label).kind(Kind::Danger)
    }
    pub fn kind(mut self, k: Kind) -> Self {
        self.kind = k;
        self
    }
    pub fn size(mut self, s: Size) -> Self {
        self.size = s;
        self
    }
    pub fn small(self) -> Self {
        self.size(Size::Sm)
    }
    pub fn icon(mut self, icon: &'a str) -> Self {
        self.icon = Some(icon);
        self
    }
    pub fn trailing(mut self, icon: &'a str) -> Self {
        self.trailing_icon = Some(icon);
        self
    }
    pub fn enabled(mut self, e: bool) -> Self {
        self.enabled = e;
        self
    }
    pub fn loading(mut self, l: bool) -> Self {
        self.loading = l;
        self
    }
    pub fn min_width(mut self, w: f32) -> Self {
        self.min_width = w;
        self
    }
    /// What assistive technology calls an icon-only button.
    pub fn name(mut self, name: &'a str) -> Self {
        self.name = name;
        self
    }
    pub fn full_width(mut self) -> Self {
        self.full_width = true;
        self
    }
}

impl egui::Widget for Button<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let p = pal();
        let (h, fs, pad, icon_s) = match self.size {
            Size::Sm => (height::SM, font_size::SM, space::S3, 14.0),
            Size::Md => (height::MD, font_size::MD, space::S4, 16.0),
            Size::Lg => (height::LG, font_size::LG, space::S5, 18.0),
        };
        let font = theme::medium(fs);
        let text_w = if self.label.is_empty() { 0.0 } else { text_width(ui, self.label, &font) };
        let gap = space::S2;
        let mut content_w = text_w;
        if self.icon.is_some() {
            content_w += icon_s + if text_w > 0.0 { gap } else { 0.0 };
        }
        if self.trailing_icon.is_some() {
            content_w += icon_s + gap;
        }
        let pad_x = if self.label.is_empty() { (h - icon_s) / 2.0 } else { pad };
        let mut w = (content_w + pad_x * 2.0).max(self.min_width);
        if self.full_width {
            w = w.max(ui.available_width());
        }
        let sense = if self.enabled && !self.loading { Sense::click() } else { Sense::hover() };
        let (rect, res) = ui.allocate_exact_size(vec2(w, h), sense);
        let enabled = self.enabled;
        let name = if self.label.is_empty() { self.name } else { self.label };
        res.widget_info(|| WidgetInfo::labeled(egui::Role::Button, enabled, name));
        if !ui.is_rect_visible(rect) {
            return res;
        }
        let ctx = ui.ctx();
        let hover = eased(ctx, res.id.with("h"), enabled && (res.hovered() || self.selected), ease::ENTER, duration::D2);
        let press = sprung(ctx, res.id.with("p"), if res.is_pointer_button_down_on() { 1.0 } else { 0.0 }, spring::SNAPPY);
        let (bg, bg_hi, fg, border) = match self.kind {
            Kind::Primary => (p.accent, p.accent_hi, p.text_on_accent, Color32::TRANSPARENT),
            Kind::Secondary => (p.field, p.field_hi, p.text, p.line),
            Kind::Ghost => (Color32::TRANSPARENT, p.field, if self.selected { p.text } else { p.text2 }, Color32::TRANSPARENT),
            Kind::Danger => (p.danger_soft, p.danger, p.danger, Color32::TRANSPARENT),
            Kind::DangerSolid => (p.danger, mix(p.danger, p.text, 0.12), p.text_on_accent, Color32::TRANSPARENT),
        };
        let mut fg = if self.kind == Kind::Danger { mix(fg, p.text_on_accent, hover) } else { fg };
        if self.kind == Kind::Ghost {
            fg = mix(fg, p.text, hover);
        }
        let r = Rect::from_center_size(rect.center(), rect.size() * (1.0 - 0.03 * press));
        let alpha = if enabled { 1.0 } else { 0.4 };
        let fill = mix(bg, bg_hi, hover);
        let painter = ui.painter();
        painter.rect(r, cr(radius::R2), fade(fill, alpha), Stroke::new(1.0, fade(border, alpha)), StrokeKind::Inside);
        if res.has_focus() {
            painter.rect_stroke(r.expand(2.5), cr(radius::R2 + 2.5), Stroke::new(2.0, p.accent_ring), StrokeKind::Outside);
        }
        let fg = fade(fg, alpha);
        let mut x = r.center().x - content_w / 2.0;
        if self.loading {
            spinner_at(ui, pos2(r.center().x, r.center().y), icon_s * 0.42, fg);
            return res;
        }
        if let Some(icon) = self.icon {
            icons::paint(painter, icon, Rect::from_center_size(pos2(x + icon_s / 2.0, r.center().y), vec2(icon_s, icon_s)), fg);
            x += icon_s + if text_w > 0.0 { gap } else { 0.0 };
        }
        if text_w > 0.0 {
            painter.text(pos2(x, r.center().y), Align2::LEFT_CENTER, self.label, font, fg);
            x += text_w + gap;
        }
        if let Some(icon) = self.trailing_icon {
            icons::paint(painter, icon, Rect::from_center_size(pos2(x + icon_s / 2.0, r.center().y), vec2(icon_s, icon_s)), fade(fg, 0.8));
        }
        res
    }
}

/// A square icon-only button with a tooltip (also its accessible name).
pub fn icon_button(ui: &mut Ui, icon: &str, tip: &str) -> Response {
    icon_button_sized(ui, icon, tip, height::SM, false)
}

pub fn icon_button_sized(ui: &mut Ui, icon: &str, tip: &str, size: f32, active: bool) -> Response {
    let p = pal();
    let (rect, res) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    res.widget_info(|| WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), tip));
    if ui.is_rect_visible(rect) {
        let hover = eased(ui.ctx(), res.id.with("h"), res.hovered() || active, ease::ENTER, duration::D2);
        let press = sprung(ui.ctx(), res.id.with("p"), if res.is_pointer_button_down_on() { 1.0 } else { 0.0 }, spring::SNAPPY);
        let r = Rect::from_center_size(rect.center(), rect.size() * (1.0 - 0.06 * press));
        ui.painter().rect_filled(r, cr(radius::R2), fade(p.field, hover));
        if res.has_focus() {
            ui.painter().rect_stroke(r.expand(2.0), cr(radius::R2 + 2.0), Stroke::new(2.0, p.accent_ring), StrokeKind::Outside);
        }
        let s = (size * 0.56).round();
        icons::paint(ui.painter(), icon, Rect::from_center_size(r.center(), vec2(s, s)), mix(p.text2, p.text, hover));
    }
    if tip.is_empty() { res } else { res.on_hover_text(tip) }
}

// ---------------------------------------------------------------------------------------------
// Fields
// ---------------------------------------------------------------------------------------------

pub struct Field<'a> {
    text: &'a mut String,
    label: Option<&'a str>,
    hint: &'a str,
    icon: Option<&'a str>,
    password: bool,
    error: Option<&'a str>,
    help: Option<&'a str>,
    width: Option<f32>,
    mono: bool,
    id: Option<Id>,
    multiline: Option<usize>,
    reserve_message: bool,
    char_limit: usize,
}

pub struct FieldOutput {
    pub response: Response,
    pub submitted: bool,
}

impl<'a> Field<'a> {
    pub fn new(text: &'a mut String) -> Self {
        Self {
            text,
            label: None,
            hint: "",
            icon: None,
            password: false,
            error: None,
            help: None,
            width: None,
            mono: false,
            id: None,
            multiline: None,
            reserve_message: false,
            char_limit: 4096,
        }
    }
    pub fn label(mut self, l: &'a str) -> Self {
        self.label = Some(l);
        self
    }
    pub fn hint(mut self, h: &'a str) -> Self {
        self.hint = h;
        self
    }
    pub fn icon(mut self, i: &'a str) -> Self {
        self.icon = Some(i);
        self
    }
    pub fn password(mut self, p: bool) -> Self {
        self.password = p;
        self
    }
    pub fn error(mut self, e: Option<&'a str>) -> Self {
        self.error = e;
        self
    }
    pub fn help(mut self, h: &'a str) -> Self {
        self.help = Some(h);
        self
    }
    /// Keep a line under the field for messages so nothing shifts when one appears.
    pub fn reserve(mut self) -> Self {
        self.reserve_message = true;
        self
    }
    pub fn width(mut self, w: f32) -> Self {
        self.width = Some(w);
        self
    }
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }
    pub fn id(mut self, id: Id) -> Self {
        self.id = Some(id);
        self
    }
    pub fn multiline(mut self, rows: usize) -> Self {
        self.multiline = Some(rows);
        self
    }
    pub fn limit(mut self, n: usize) -> Self {
        self.char_limit = n;
        self
    }

    pub fn show(self, ui: &mut Ui) -> FieldOutput {
        let p = pal();
        let width = self.width.unwrap_or_else(|| ui.available_width());
        let mut submitted = false;
        let response = ui
            .vertical(|ui| {
                ui.spacing_mut().item_spacing.y = space::S1 + 2.0;
                ui.set_width(width);
                let label_id = self.label.map(|l| label(ui, l, theme::medium(font_size::SM), p.text2).id);
                let font = if self.mono { theme::mono(font_size::MD) } else { theme::sans(font_size::MD) };
                let rows = self.multiline.unwrap_or(1);
                let h = if rows > 1 { (rows as f32) * 20.0 + 18.0 } else { height::MD };
                let (outer, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
                let pad_l = if self.icon.is_some() { space::S3 + 18.0 + space::S2 } else { space::S3 };
                let reveal_w = if self.password { 30.0 } else { 0.0 };
                let id_base = self.id.unwrap_or_else(|| ui.next_auto_id());
                let reveal_id = id_base.with("reveal");
                let revealed = ui.ctx().data(|d| d.get_temp::<bool>(reveal_id).unwrap_or(false));
                let inner = Rect::from_min_max(pos2(outer.left() + pad_l, outer.top()), pos2(outer.right() - space::S3 - reveal_w, outer.bottom()));
                let invalid = self.error.is_some();
                // The background goes under the text: reserve its place before the text is drawn.
                let bg_slot = ui.painter().add(egui::Shape::Noop);
                let mut edit_ui = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::LEFT)));
                let mut te = if rows > 1 {
                    egui::TextEdit::multiline(self.text).desired_rows(rows)
                } else {
                    egui::TextEdit::singleline(self.text).align(Align2::LEFT_CENTER)
                };
                te = te
                    .id(id_base)
                    .frame(egui::Frame::NONE)
                    .hint_text(egui::RichText::new(self.hint).color(p.text3).font(font.clone()))
                    .font(font.clone())
                    .text_color(p.text)
                    .desired_width(inner.width())
                    .margin(egui::Margin::symmetric(0, if rows > 1 { 9 } else { 0 }))
                    .char_limit(self.char_limit)
                    .password(self.password && !revealed);
                if rows == 1 {
                    te = te.min_size(vec2(inner.width(), h));
                }
                let out = te.show(&mut edit_ui);
                // Screen readers (and UI tests) find the field by its visible label, or its hint.
                let res = match label_id {
                    Some(id) => out.response.response.labelled_by(id),
                    None if !self.hint.is_empty() => out.response.response.accessible_name(self.hint.lines().next().unwrap_or("")),
                    None => out.response.response,
                };
                if res.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    submitted = true;
                }
                let focused = res.has_focus();
                let hover = eased(ui.ctx(), id_base.with("hov"), res.hovered(), ease::ENTER, duration::D2);
                let painter = ui.painter();
                let fill = mix(p.field, p.field_hi, hover * 0.6);
                painter.set(
                    bg_slot,
                    egui::epaint::RectShape::new(
                        outer,
                        cr(radius::R2),
                        fill,
                        Stroke::new(1.0, if invalid { fade(p.danger, 0.7) } else { p.line }),
                        StrokeKind::Inside,
                    ),
                );
                if let Some(icon) = self.icon {
                    icons::paint(
                        painter,
                        icon,
                        Rect::from_center_size(pos2(outer.left() + space::S3 + 9.0, outer.top() + height::MD / 2.0), vec2(16.0, 16.0)),
                        p.text3,
                    );
                }
                // The focus bar draws out from where the field was clicked.
                let origin_id = id_base.with("origin");
                if (res.clicked() || res.drag_started())
                    && let Some(pos) = res.interact_pointer_pos()
                {
                    ui.ctx().data_mut(|d| d.insert_temp(origin_id, pos.x));
                }
                let t = eased(ui.ctx(), id_base.with("bar"), focused, ease::ENTER, duration::D4);
                if t > 0.001 {
                    let ox =
                        ui.ctx().data(|d| d.get_temp::<f32>(origin_id)).unwrap_or(outer.center().x).clamp(outer.left() + 6.0, outer.right() - 6.0);
                    let l = ox - (ox - outer.left() - radius::R2 / 2.0) * t;
                    let r = ox + (outer.right() - radius::R2 / 2.0 - ox) * t;
                    let y = outer.bottom() - 1.0;
                    painter.line_segment([pos2(l, y), pos2(r, y)], Stroke::new(2.0, if invalid { p.danger } else { p.accent }));
                    painter.rect_stroke(
                        outer.expand(1.5),
                        cr(radius::R2 + 1.5),
                        Stroke::new(1.5, fade(if invalid { p.danger } else { p.accent_ring }, t * 0.7)),
                        StrokeKind::Outside,
                    );
                }
                if self.password {
                    let rr = Rect::from_center_size(pos2(outer.right() - 6.0 - 13.0, outer.top() + height::MD / 2.0), vec2(26.0, 26.0));
                    let eye = ui.interact(rr, reveal_id.with("btn"), Sense::click());
                    let ehov = eye.hovered();
                    icons::paint(
                        ui.painter(),
                        if revealed { "eye-off" } else { "eye" },
                        Rect::from_center_size(rr.center(), vec2(16.0, 16.0)),
                        if ehov { p.text } else { p.text3 },
                    );
                    if eye.clicked() {
                        ui.ctx().data_mut(|d| d.insert_temp(reveal_id, !revealed));
                    }
                    eye.on_hover_text(if revealed { "Hide" } else { "Show" });
                }
                let message = self.error.or(self.help);
                if message.is_some() || self.reserve_message {
                    let (mrect, _) = ui.allocate_exact_size(vec2(width, 16.0), Sense::hover());
                    if let Some(m) = message {
                        // A real label, so screen readers announce errors and hints too.
                        let color = if self.error.is_some() { p.danger } else { p.text3 };
                        ui.scope_builder(UiBuilder::new().max_rect(mrect).layout(Layout::left_to_right(Align::Center)), |ui| {
                            ui.add(
                                egui::Label::new(egui::RichText::new(m).font(theme::sans(font_size::SM)).color(color)).truncate().selectable(false),
                            );
                        });
                    }
                }
                res
            })
            .inner;
        FieldOutput { response, submitted }
    }
}

// ---------------------------------------------------------------------------------------------
// Toggles
// ---------------------------------------------------------------------------------------------

/// A bare switch control. The thumb travels on the bouncy spring and stretches while held.
pub fn switch_control(ui: &mut Ui, on: &mut bool, accessible: &str) -> Response {
    let p = pal();
    let (rect, mut res) = ui.allocate_exact_size(vec2(40.0, 24.0), Sense::click());
    if res.clicked() {
        *on = !*on;
        res.mark_changed();
    }
    let value = *on;
    res.widget_info(|| WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), value, accessible));
    if ui.is_rect_visible(rect) {
        let t = sprung(ui.ctx(), res.id.with("t"), if *on { 1.0 } else { 0.0 }, spring::BOUNCY);
        let held = eased(ui.ctx(), res.id.with("held"), res.is_pointer_button_down_on(), ease::ENTER, duration::D2);
        let alpha = if ui.is_enabled() { 1.0 } else { 0.4 };
        ui.painter().rect_filled(rect, cr(12.0), fade(mix(p.field_hi, p.accent, t.clamp(0.0, 1.0)), alpha));
        if res.has_focus() {
            ui.painter().rect_stroke(rect.expand(2.0), cr(14.0), Stroke::new(2.0, p.accent_ring), StrokeKind::Outside);
        }
        let (w, travel) = (18.0 + 5.0 * held, 16.0 - 5.0 * held);
        let thumb = Rect::from_min_size(pos2(rect.left() + 3.0 + travel * t, rect.top() + 3.0), vec2(w, 18.0));
        let thumb_color = if p.is_dark() { mix(p.text, p.text_on_accent, t.clamp(0.0, 1.0)) } else { p.thumb };
        ui.painter().rect_filled(thumb, cr(9.0), fade(thumb_color, alpha));
    }
    res
}

/// A settings row: title and description on the left, switch on the right, both centred on
/// the row however many lines the text takes.
pub fn switch_row(ui: &mut Ui, on: &mut bool, title: &str, description: &str) -> Response {
    let p = pal();
    let width = ui.available_width();
    let switch_w = 40.0;
    let text_w = (width - switch_w - space::S4).max(80.0);
    let title_g = ui.painter().layout(title.to_string(), theme::medium(font_size::MD), p.text, text_w);
    let desc_g = (!description.is_empty()).then(|| ui.painter().layout(description.to_string(), theme::sans(font_size::SM), p.text3, text_w));
    let text_h = title_g.size().y + desc_g.as_ref().map(|g| 2.0 + g.size().y).unwrap_or(0.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, text_h.max(24.0) + space::S3 * 2.0), Sense::hover());
    let top = rect.center().y - text_h / 2.0;
    let title_h = title_g.size().y;
    ui.painter().galley(pos2(rect.left(), top), title_g, p.text);
    if let Some(g) = desc_g {
        ui.painter().galley(pos2(rect.left(), top + title_h + 2.0), g, p.text3);
    }
    let sw = Rect::from_min_size(pos2(rect.right() - switch_w, rect.center().y - 12.0), vec2(switch_w, 24.0));
    // A child, not `put`: `put` would move the layout cursor back up to the switch's bottom edge.
    let res = {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(sw));
        switch_control(&mut child, on, title)
    };
    if !description.is_empty() {
        let d = description.to_string();
        ui.ctx().accesskit_node_builder(res.id, |b| b.set_description(d));
    }
    res
}

/// A checkbox with a label. The tick draws itself from left to right.
pub fn checkbox(ui: &mut Ui, on: &mut bool, text: &str) -> Response {
    let p = pal();
    let font = theme::sans(font_size::MD);
    let tw = if text.is_empty() { 0.0 } else { text_width(ui, text, &font) + space::S2 };
    let (rect, mut res) = ui.allocate_exact_size(vec2(18.0 + tw, 24.0), Sense::click());
    if res.clicked() {
        *on = !*on;
        res.mark_changed();
    }
    let value = *on;
    res.widget_info(|| WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), value, text));
    if ui.is_rect_visible(rect) {
        let b = Rect::from_min_size(pos2(rect.left(), rect.center().y - 9.0), vec2(18.0, 18.0));
        paint_check(ui, res.id, b, *on, res.hovered(), res.has_focus(), false);
        if !text.is_empty() {
            ui.painter().text(pos2(b.right() + space::S2, rect.center().y), Align2::LEFT_CENTER, text, font, p.text);
        }
    }
    res
}

/// Paint a checkbox (`mixed` draws a dash for "some selected").
pub fn paint_check(ui: &Ui, id: Id, b: Rect, on: bool, hovered: bool, focused: bool, mixed: bool) {
    let p = pal();
    let t = eased(ui.ctx(), id.with("t"), on || mixed, ease::ENTER, duration::D4);
    let painter = ui.painter();
    let base = if hovered { p.field_hi } else { p.field };
    painter.rect(b, cr(5.0), mix(base, p.accent, t), Stroke::new(1.0, fade(p.line_strong, 1.0 - t)), StrokeKind::Inside);
    if focused {
        painter.rect_stroke(b.expand(2.0), cr(7.0), Stroke::new(2.0, p.accent_ring), StrokeKind::Outside);
    }
    if t > 0.0 {
        let s = Stroke::new(2.0, p.text_on_accent);
        if mixed && !on {
            painter.line_segment([b.left_center() + vec2(4.5, 0.0), b.right_center() - vec2(4.5, 0.0)], s);
        } else {
            let (p0, p1, p2) = (b.min + vec2(4.5, 9.5), b.min + vec2(7.8, 12.6), b.min + vec2(13.5, 5.8));
            let a = (t / 0.4).min(1.0);
            painter.line_segment([p0, p0 + (p1 - p0) * a], s);
            if t > 0.4 {
                painter.line_segment([p1, p1 + (p2 - p1) * ((t - 0.4) / 0.6)], s);
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Segmented control and tabs
// ---------------------------------------------------------------------------------------------

/// One of 2-5 options. A pill slides between them on the smooth spring.
pub fn segmented<T: PartialEq + Clone>(ui: &mut Ui, id_salt: &str, value: &mut T, options: &[(T, &str)]) -> Response {
    segmented_ex(ui, id_salt, value, options, None, false)
}

/// A segmented control as wide as the column it is in.
pub fn segmented_full<T: PartialEq + Clone>(ui: &mut Ui, id_salt: &str, value: &mut T, options: &[(T, &str)]) -> Response {
    segmented_ex(ui, id_salt, value, options, None, true)
}

pub fn segmented_ex<T: PartialEq + Clone>(
    ui: &mut Ui,
    id_salt: &str,
    value: &mut T,
    options: &[(T, &str)],
    icons_: Option<&[&str]>,
    full: bool,
) -> Response {
    segmented_impl(ui, id_salt, value, options, icons_, full, false)
}

/// Icons only; the option names become tooltips and accessible names.
pub fn segmented_icons<T: PartialEq + Clone>(ui: &mut Ui, id_salt: &str, value: &mut T, options: &[(T, &str)], icons_: &[&str]) -> Response {
    segmented_impl(ui, id_salt, value, options, Some(icons_), false, true)
}

fn segmented_impl<T: PartialEq + Clone>(
    ui: &mut Ui,
    id_salt: &str,
    value: &mut T,
    options: &[(T, &str)],
    icons_: Option<&[&str]>,
    full: bool,
    icon_only: bool,
) -> Response {
    let p = pal();
    let font = theme::medium(font_size::SM);
    let mut widths: Vec<f32> = options
        .iter()
        .enumerate()
        .map(|(i, (_, l))| {
            let shown = !icon_only && !l.is_empty();
            let mut w = if shown { text_width(ui, l, &font) } else { 0.0 };
            if icons_.and_then(|ic| ic.get(i)).is_some() {
                w += 16.0 + if shown { space::S2 } else { 0.0 };
            }
            w + if icon_only { space::S2 * 2.0 + 4.0 } else { space::S4 * 2.0 - 4.0 }
        })
        .collect();
    let mut total: f32 = widths.iter().sum::<f32>() + 6.0;
    if full {
        let avail = ui.available_width();
        if avail > total {
            let extra = (avail - total) / widths.len() as f32;
            widths.iter_mut().for_each(|w| *w += extra);
            total = avail;
        }
    }
    let id = ui.scope_id().with(("seg", id_salt));
    let (rect, mut res) = ui.allocate_exact_size(vec2(total, height::MD - 4.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, cr(radius::R2), p.field);
    let mut x = rect.left() + 3.0;
    let cells: Vec<Rect> = widths
        .iter()
        .map(|w| {
            let r = Rect::from_min_size(pos2(x, rect.top() + 3.0), vec2(*w, rect.height() - 6.0));
            x += w;
            r
        })
        .collect();
    let current = options.iter().position(|(v, _)| v == value).unwrap_or(0);
    let left = sprung(ui.ctx(), id.with("x"), cells[current].left(), spring::SMOOTH);
    let width = sprung(ui.ctx(), id.with("w"), cells[current].width(), spring::SMOOTH);
    let pill = Rect::from_min_size(pos2(left, cells[current].top()), vec2(width, cells[current].height()));
    ui.painter().rect_filled(pill, cr(radius::R1 + 1.0), if p.is_dark() { p.surface3 } else { p.surface1 });
    if !p.is_dark() {
        ui.painter().rect_stroke(pill, cr(radius::R1 + 1.0), Stroke::new(1.0, p.line), StrokeKind::Inside);
    }
    for (i, ((v, text), cell)) in options.iter().zip(&cells).enumerate() {
        let r = ui.interact(*cell, id.with(i), Sense::click());
        let selected = i == current;
        r.widget_info(|| WidgetInfo::selected(egui::Role::RadioButton, true, selected, *text));
        if r.clicked() && !selected {
            *value = v.clone();
            res.mark_changed();
        }
        if r.has_focus() {
            ui.painter().rect_stroke(*cell, cr(radius::R1), Stroke::new(2.0, p.accent_ring), StrokeKind::Inside);
        }
        let fg = if selected {
            p.text
        } else if r.hovered() {
            p.text2
        } else {
            p.text3
        };
        let icon = icons_.and_then(|ic| ic.get(i)).copied();
        let text: &str = if icon_only { "" } else { text };
        let tw = if text.is_empty() { 0.0 } else { text_width(ui, text, &font) };
        let cw = tw + if icon.is_some() { 16.0 + if text.is_empty() { 0.0 } else { space::S2 } } else { 0.0 };
        let mut cx = cell.center().x - cw / 2.0;
        if let Some(ic) = icon {
            icons::paint(ui.painter(), ic, Rect::from_center_size(pos2(cx + 8.0, cell.center().y), vec2(15.0, 15.0)), fg);
            cx += 16.0 + space::S2;
        }
        if !text.is_empty() {
            ui.painter().text(pos2(cx, cell.center().y), Align2::LEFT_CENTER, text, font.clone(), fg);
        }
        if icon_only {
            let _ = r.on_hover_text(options[i].1);
        }
    }
    res
}

/// Underline tabs: the indicator slides in the direction of travel.
pub fn tabs<T: PartialEq + Clone>(ui: &mut Ui, id_salt: &str, value: &mut T, options: &[(T, &str)]) -> Response {
    let p = pal();
    let font = theme::medium(font_size::MD);
    let id = ui.scope_id().with(("tabs", id_salt));
    let widths: Vec<f32> = options.iter().map(|(_, l)| text_width(ui, l, &font) + space::S2 * 2.0).collect();
    let gap = space::S4;
    let total: f32 = widths.iter().sum::<f32>() + gap * (widths.len().saturating_sub(1)) as f32;
    let (rect, mut res) = ui.allocate_exact_size(vec2(ui.available_width().max(total), 40.0), Sense::hover());
    let mut x = rect.left();
    let cells: Vec<Rect> = widths
        .iter()
        .map(|w| {
            let r = Rect::from_min_size(pos2(x, rect.top()), vec2(*w, rect.height()));
            x += w + gap;
            r
        })
        .collect();
    ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, p.line));
    let current = options.iter().position(|(v, _)| v == value).unwrap_or(0);
    let left = sprung(ui.ctx(), id.with("x"), cells[current].left() + space::S2, spring::SMOOTH);
    let width = sprung(ui.ctx(), id.with("w"), cells[current].width() - space::S2 * 2.0, spring::SMOOTH);
    ui.painter().rect_filled(Rect::from_min_size(pos2(left, rect.bottom() - 2.0), vec2(width, 2.0)), cr(1.0), p.accent);
    for (i, ((v, text), cell)) in options.iter().zip(&cells).enumerate() {
        let r = ui.interact(*cell, id.with(i), Sense::click());
        let selected = i == current;
        r.widget_info(|| WidgetInfo::selected(egui::Role::Tab, true, selected, *text));
        if r.clicked() && !selected {
            *value = v.clone();
            res.mark_changed();
        }
        if r.has_focus() {
            ui.painter().rect_stroke(cell.shrink2(vec2(0.0, 6.0)), cr(radius::R1), Stroke::new(2.0, p.accent_ring), StrokeKind::Inside);
        }
        let fg = if selected {
            p.text
        } else if r.hovered() {
            p.text2
        } else {
            p.text3
        };
        ui.painter().text(cell.center() - vec2(0.0, 1.0), Align2::CENTER_CENTER, *text, font.clone(), fg);
    }
    res
}

// ---------------------------------------------------------------------------------------------
// Badges, chips, keys, avatars
// ---------------------------------------------------------------------------------------------

pub fn paint_badge(ui: &Ui, rect: Rect, text: &str, tone: Tone, dot: bool) {
    let p = pal();
    let (fg, bg) = p.tone(tone);
    let font = theme::medium(font_size::XS);
    let painter = ui.painter();
    painter.rect_filled(rect, cr(rect.height() / 2.0), bg);
    let mut x = rect.left() + space::S2;
    if dot {
        painter.circle_filled(pos2(x + 3.0, rect.center().y), 3.0, fg);
        x += 6.0 + space::S1 + 2.0;
    }
    painter.text(pos2(x, rect.center().y), Align2::LEFT_CENTER, text, font, fg);
}

pub fn badge_width(ui: &Ui, text: &str, dot: bool) -> f32 {
    text_width(ui, text, &theme::medium(font_size::XS)) + if dot { 6.0 + space::S1 + 2.0 } else { 0.0 } + space::S2 * 2.0
}

/// A filter chip. Draws its check when chosen and makes room for it.
pub fn chip(ui: &mut Ui, text: &str, selected: bool, count: Option<usize>) -> Response {
    let p = pal();
    let font = theme::medium(font_size::SM);
    let id = ui.next_auto_id();
    let t = eased(ui.ctx(), id.with("sel"), selected, ease::ENTER, duration::D3);
    let tw = text_width(ui, text, &font);
    let count_s = count.map(|c| c.to_string());
    let cw = count_s.as_ref().map(|c| text_width(ui, c, &theme::mono(font_size::XS)) + space::S2).unwrap_or(0.0);
    let check_w = 14.0 * t;
    let (rect, res) = ui.allocate_exact_size(vec2(tw + cw + check_w + space::S3 * 2.0, height::SM), Sense::click());
    res.widget_info(|| WidgetInfo::selected(egui::Role::CheckBox, true, selected, text));
    let hover = eased(ui.ctx(), id.with("h"), res.hovered(), ease::ENTER, duration::D2);
    let painter = ui.painter();
    let fill = mix(mix(Color32::TRANSPARENT, p.field, hover), p.accent_soft, t);
    painter.rect(rect, cr(rect.height() / 2.0), fill, Stroke::new(1.0, mix(p.line_strong, Color32::TRANSPARENT, t)), StrokeKind::Inside);
    if res.has_focus() {
        painter.rect_stroke(rect.expand(2.0), cr(rect.height() / 2.0 + 2.0), Stroke::new(2.0, p.accent_ring), StrokeKind::Outside);
    }
    let fg = mix(p.text2, p.accent_hi, t);
    let mut x = rect.left() + space::S3;
    if t > 0.05 {
        let c = pos2(x + 5.0, rect.center().y);
        let s = Stroke::new(1.6, fade(fg, t));
        painter.line_segment([c + vec2(-4.0, 0.0), c + vec2(-1.0, 3.0)], s);
        painter.line_segment([c + vec2(-1.0, 3.0), c + vec2(4.5, -3.5)], s);
    }
    x += check_w;
    painter.text(pos2(x, rect.center().y), Align2::LEFT_CENTER, text, font, fg);
    if let Some(c) = count_s {
        painter.text(
            pos2(x + tw + space::S2, rect.center().y),
            Align2::LEFT_CENTER,
            c,
            theme::mono(font_size::XS),
            mix(p.text3, p.accent_hi, t * 0.6),
        );
    }
    res
}

/// The width `chip` will take, for laying out toolbars before drawing them.
pub fn chip_width(ui: &Ui, text: &str, count: Option<usize>, selected: bool) -> f32 {
    let tw = text_width(ui, text, &theme::medium(font_size::SM));
    let cw = count.map(|c| text_width(ui, &c.to_string(), &theme::mono(font_size::XS)) + space::S2).unwrap_or(0.0);
    tw + cw + if selected { 14.0 } else { 0.0 } + space::S3 * 2.0
}

/// A removable tag: the text and a small cross.
pub fn tag_chip(ui: &mut Ui, text: &str) -> Response {
    let p = pal();
    let font = theme::medium(font_size::SM);
    let tw = text_width(ui, text, &font);
    let (rect, res) = ui.allocate_exact_size(vec2(tw + space::S3 + 26.0, height::SM - 2.0), Sense::click());
    let label = format!("Remove {text}");
    res.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &label));
    let hover = eased(ui.ctx(), res.id.with("h"), res.hovered(), ease::ENTER, duration::D2);
    let painter = ui.painter();
    painter.rect_filled(rect, cr(rect.height() / 2.0), mix(p.accent_soft, p.danger_soft, hover));
    if res.has_focus() {
        painter.rect_stroke(rect.expand(2.0), cr(rect.height() / 2.0 + 2.0), Stroke::new(2.0, p.accent_ring), StrokeKind::Outside);
    }
    painter.text(pos2(rect.left() + space::S3, rect.center().y), Align2::LEFT_CENTER, text, font, mix(p.accent_hi, p.danger, hover));
    let x = Rect::from_center_size(pos2(rect.right() - 13.0, rect.center().y), vec2(12.0, 12.0));
    icons::paint(painter, "x", x, mix(p.text3, p.danger, hover));
    res
}

/// Initials of a name: "Work account" -> "WA".
pub fn initials(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().filter(|w| w.chars().next().is_some_and(|c| c.is_alphanumeric())).collect();
    let mut out = String::new();
    match words.len() {
        0 => out.push('?'),
        1 => out.extend(words[0].chars().take(2)),
        _ => {
            out.extend(words[0].chars().take(1));
            out.extend(words[1].chars().take(1));
        }
    }
    out.to_uppercase()
}

/// A rounded-square avatar tinted with the profile's colour.
pub fn paint_avatar(ui: &Ui, rect: Rect, name: &str, color: Color32) {
    let p = pal();
    let painter = ui.painter();
    painter.rect_filled(rect, cr((rect.height() * 0.3).min(radius::R2)), fade(color, if p.is_dark() { 0.2 } else { 0.16 }));
    painter.rect_stroke(rect, cr((rect.height() * 0.3).min(radius::R2)), Stroke::new(1.0, fade(color, 0.28)), StrokeKind::Inside);
    let fs = (rect.height() * 0.38).round();
    let fg = if p.is_dark() { mix(color, p.text, 0.25) } else { mix(color, Color32::BLACK, 0.2) };
    painter.text(rect.center() + vec2(0.0, 0.5), Align2::CENTER_CENTER, initials(name), theme::semibold(fs), fg);
}

// ---------------------------------------------------------------------------------------------
// Progress
// ---------------------------------------------------------------------------------------------

/// An arc chasing round a faint ring: only for short, unknown durations.
pub fn spinner_at(ui: &Ui, center: Pos2, r: f32, color: Color32) {
    let painter = ui.painter();
    painter.circle_stroke(center, r, Stroke::new(2.0, fade(color, 0.22)));
    let turn = if reduced_motion() {
        0.0
    } else {
        ui.ctx().request_repaint();
        (ui.input(|i| i.time) * 1.4).fract() as f32
    };
    let pts: Vec<Pos2> = (0..=20)
        .map(|i| {
            let a = (turn + i as f32 / 20.0 * 0.28) * std::f32::consts::TAU;
            center + vec2(a.cos(), a.sin()) * r
        })
        .collect();
    painter.add(egui::Shape::line(pts, Stroke::new(2.0, color)));
}

// ---------------------------------------------------------------------------------------------
// Surfaces
// ---------------------------------------------------------------------------------------------

pub fn card<R>(ui: &mut Ui, pad: f32, content: impl FnOnce(&mut Ui) -> R) -> R {
    let p = pal();
    egui::Frame::new()
        .fill(p.surface1)
        .corner_radius(cr(radius::R3))
        .stroke(Stroke::new(1.0, p.line))
        .inner_margin(egui::Margin::same(pad.round() as i8))
        .show(ui, content)
        .inner
}

/// A page- or section-level notice with one tone, an icon and one line of detail.
pub fn callout(ui: &mut Ui, tone: Tone, icon: &str, title: &str, body: &str) {
    let p = pal();
    let (fg, bg) = p.tone(tone);
    egui::Frame::new().fill(bg).corner_radius(cr(radius::R2)).inner_margin(egui::Margin::symmetric(14, 11)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
            icons::paint(ui.painter(), icon, r, fg);
            ui.add_space(space::S1);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                if !title.is_empty() {
                    wrapped(ui, title, theme::medium(font_size::MD), p.text);
                }
                if !body.is_empty() {
                    wrapped(ui, body, theme::sans(font_size::SM), p.text2);
                }
            });
        });
    });
}

/// Empty state: what the thing is, and the one action that fixes it, with an optional icon. The
/// page's header keeps the one primary button, so this one is secondary.
pub fn empty_state(ui: &mut Ui, icon: &str, title: &str, body: &str, action: Option<&str>, action_icon: Option<&str>) -> bool {
    let p = pal();
    let mut clicked = false;
    ui.vertical_centered(|ui| {
        ui.add_space(space::S8);
        let (r, _) = ui.allocate_exact_size(vec2(64.0, 64.0), Sense::hover());
        ui.painter().rect(r, cr(radius::R4), p.surface2, Stroke::new(1.0, p.line), StrokeKind::Inside);
        icons::paint(ui.painter(), icon, Rect::from_center_size(r.center(), vec2(28.0, 28.0)), p.accent_hi);
        ui.add_space(space::S4);
        label(ui, title, theme::display(font_size::XL), p.text);
        ui.add_space(space::S1);
        ui.scope(|ui| {
            ui.set_max_width(420.0);
            ui.add(
                egui::Label::new(egui::RichText::new(body).font(theme::sans(font_size::MD)).color(p.text2))
                    .wrap()
                    .halign(Align::Center)
                    .selectable(false),
            );
        });
        if let Some(a) = action {
            ui.add_space(space::S5);
            let b = match action_icon {
                Some(ic) => Button::new(a).icon(ic),
                None => Button::new(a),
            };
            if ui.add(b).clicked() {
                clicked = true;
            }
        }
        ui.add_space(space::S8);
    });
    clicked
}

/// A hairline between groups.
pub fn separator(ui: &mut Ui) {
    let p = pal();
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, p.line));
}

/// Colour swatches (for profile and group colours, or accents).
pub fn swatches(ui: &mut Ui, selected: &mut u8, colors: &[Color32], names: Option<&[&str]>) -> Response {
    let p = pal();
    let size = 26.0;
    let (rect, mut res) = ui.allocate_exact_size(vec2(colors.len() as f32 * (size + space::S2), size + 6.0), Sense::hover());
    for (i, c) in colors.iter().enumerate() {
        let r = Rect::from_min_size(pos2(rect.left() + i as f32 * (size + space::S2) + 3.0, rect.top() + 3.0), vec2(size, size));
        let resp = ui.interact(r, res.id.with(i), Sense::click());
        let name = names.and_then(|n| n.get(i)).copied().unwrap_or("Colour");
        resp.widget_info(|| WidgetInfo::selected(egui::Role::RadioButton, true, *selected as usize == i, name));
        let sel = *selected as usize == i;
        let t = eased(ui.ctx(), res.id.with(("sw", i)), sel, ease::ENTER, duration::D3);
        ui.painter().circle_filled(r.center(), size / 2.0 - 3.0 * t, *c);
        if t > 0.0 {
            ui.painter().circle_stroke(r.center(), size / 2.0 + 1.0, Stroke::new(2.0, fade(p.text, t * 0.9)));
        }
        if resp.hovered() && !sel {
            ui.painter().circle_stroke(r.center(), size / 2.0 + 1.0, Stroke::new(1.0, p.line_strong));
        }
        if resp.has_focus() {
            ui.painter().circle_stroke(r.center(), size / 2.0 + 3.5, Stroke::new(2.0, p.accent_ring));
        }
        if resp.clicked() {
            *selected = i as u8;
            res.mark_changed();
        }
        if names.is_some() {
            let _ = resp.on_hover_text(name);
        }
    }
    res
}

/// `- 8 +` number control for small ranges. `label` names it for assistive technology.
pub fn stepper(ui: &mut Ui, id_salt: &str, label: &str, value: &mut u32, range: std::ops::RangeInclusive<u32>, step: u32, suffix: &str) -> Response {
    let (min, max) = (*range.start(), *range.end());
    let p = pal();
    let mut changed = false;
    let r = ui
        .push_id(id_salt, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let frame_rect = ui.available_rect_before_wrap();
                let _ = frame_rect;
                if ui.add_enabled(*value > min, IconBtn("minus", "Decrease")).clicked() {
                    *value = value.saturating_sub(step).max(min);
                    changed = true;
                }
                let text = format!("{value}{suffix}");
                let font = theme::sans(font_size::MD);
                let (r, shown) = ui.allocate_exact_size(vec2(text_width(ui, &text, &font).max(28.0) + space::S4, height::SM), Sense::hover());
                let current = *value as f64;
                shown.widget_info(|| {
                    let mut info = WidgetInfo::labeled(egui::Role::SpinButton, true, label);
                    info.value = Some(current);
                    info
                });
                ui.painter().text(r.center(), Align2::CENTER_CENTER, text, font, p.text);
                if ui.add_enabled(*value < max, IconBtn("plus", "Increase")).clicked() {
                    *value = (*value + step).min(max);
                    changed = true;
                }
            })
            .response
        })
        .inner;
    let mut r = r;
    if changed {
        r.mark_changed();
    }
    r
}

struct IconBtn(&'static str, &'static str);
impl egui::Widget for IconBtn {
    fn ui(self, ui: &mut Ui) -> Response {
        let p = pal();
        let (rect, res) = ui.allocate_exact_size(vec2(height::SM, height::SM), Sense::click());
        res.widget_info(|| WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), self.1));
        let hover = eased(ui.ctx(), res.id.with("h"), res.hovered(), ease::ENTER, duration::D2);
        let alpha = if ui.is_enabled() { 1.0 } else { 0.35 };
        ui.painter().rect_filled(rect, cr(radius::R2), fade(mix(p.field, p.field_hi, hover), alpha));
        if res.has_focus() {
            ui.painter().rect_stroke(rect.expand(2.0), cr(radius::R2 + 2.0), Stroke::new(2.0, p.accent_ring), StrokeKind::Outside);
        }
        icons::paint(ui.painter(), self.0, Rect::from_center_size(rect.center(), vec2(14.0, 14.0)), fade(p.text2, alpha));
        res
    }
}

// ---------------------------------------------------------------------------------------------
// Popups: select, menu
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Default)]
struct PopupState {
    open: bool,
    highlight: usize,
    opened_at: f64,
}

pub fn popup_is_open(ctx: &Context, id: Id) -> bool {
    ctx.data(|d| d.get_temp::<PopupState>(id).map(|s| s.open).unwrap_or(false))
}

fn popup_stamp_id() -> Id {
    Id::unique("guise-open-popup-pass")
}

/// True if any list or menu was open this frame or the last one. Overlays leave Escape to it.
pub fn any_popup_open(ctx: &Context) -> bool {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<u64>(popup_stamp_id())).is_some_and(|p| p + 1 >= pass)
}

pub fn popup_set(ctx: &Context, id: Id, open: bool) {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| {
        let s = d.get_temp_mut_or_default::<PopupState>(id);
        if open && !s.open {
            s.opened_at = now;
        }
        s.open = open;
    });
}

/// Draw a popup surface anchored under (or above) `anchor`, on whichever side has room. It is
/// never taller than the window: its rows scroll instead. Returns the content's result.
pub fn popup<R>(ctx: &Context, id: Id, anchor: Rect, width: f32, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    popup_capped(ctx, id, anchor, width, f32::INFINITY, add)
}

/// [`popup`] with a height limit, for long lists.
pub fn popup_capped<R>(ctx: &Context, id: Id, anchor: Rect, width: f32, max_height: f32, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    let open = popup_is_open(ctx, id);
    let t = eased(ctx, id.with("anim"), open, ease::ENTER, duration::D3);
    if !open && t <= 0.001 {
        return None;
    }
    if open {
        let pass = ctx.cumulative_pass_nr();
        ctx.data_mut(|d| d.insert_temp(popup_stamp_id(), pass));
    }
    let p = pal();
    let screen = ctx.content_rect();
    let margin = 8.0;
    let gap = 6.0;
    // The content's natural height, measured last frame (frame padding included).
    let natural = ctx.data(|d| d.get_temp::<f32>(id.with("h"))).unwrap_or(200.0) + 10.0;
    let room_below = screen.bottom() - margin - (anchor.bottom() + gap);
    let room_above = anchor.top() - gap - (screen.top() + margin);
    let above = natural > room_below && room_above > room_below;
    let room = if above { room_above } else { room_below };
    let height = natural.min(room.max(64.0)).min(max_height);
    let x = anchor.left().min(screen.right() - width - margin).max(screen.left() + margin);
    let y =
        if above { (anchor.top() - gap - height).max(screen.top() + margin) } else { (anchor.bottom() + gap).min(screen.bottom() - margin - height) };
    let offset = (1.0 - t) * if above { 4.0 } else { -4.0 };
    // Above dialogs and drawers, which keep the keyboard to themselves otherwise.
    let area = egui::Area::new(id.with("area")).order(Order::Tooltip).fixed_pos(pos2(x, y + offset)).constrain(false).show(ctx, |ui| {
        ui.multiply_opacity(t);
        let frame = egui::Frame::new()
            .fill(p.surface2)
            .stroke(Stroke::new(1.0, p.line_strong))
            .corner_radius(cr(radius::R3))
            .inner_margin(egui::Margin::same(4))
            .shadow(Shadow { offset: [0, 8], blur: 28, spread: 0, color: p.shadow });
        frame
            .show(ui, |ui| {
                ui.set_width(width - 8.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                // The area offers last frame's size; a minimum lets the list grow to what it needs.
                let out = egui::ScrollArea::vertical()
                    .id_salt(id.with("scroll"))
                    .max_height(height - 10.0)
                    .min_scrolled_height(height - 10.0)
                    .auto_shrink([false, true])
                    .show(ui, add);
                ctx.data_mut(|d| d.insert_temp(id.with("h"), out.content_size.y));
                out.inner
            })
            .inner
    });
    if open {
        // Close on Escape (taking the key, so a dialog underneath stays open) or on a click
        // anywhere else (but not the click that opened it).
        let opened_at = ctx.data(|d| d.get_temp::<PopupState>(id).map(|s| s.opened_at).unwrap_or(0.0));
        let now = ctx.input(|i| i.time);
        let clicked_outside = ctx.input(|i| i.pointer.any_pressed())
            && ctx.input(|i| i.pointer.interact_pos()).is_some_and(|pos| !area.response.rect.contains(pos) && !anchor.contains(pos));
        let escape = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        if escape || (clicked_outside && now - opened_at > 0.05) {
            popup_set(ctx, id, false);
        }
    }
    Some(area.inner)
}

/// A select (one of 5-15 options): a button showing the choice, with a list underneath.
pub fn select<T: PartialEq + Clone>(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    label: &str,
    value: &mut T,
    options: &[(T, String)],
    width: f32,
) -> Response {
    let p = pal();
    let id = ui.scope_id().with(("select", id_salt));
    let current = options.iter().position(|(v, _)| v == value);
    let text = current.map(|i| options[i].1.clone()).unwrap_or_else(|| "Choose…".into());
    let open = popup_is_open(ui.ctx(), id);
    let (rect, mut res) = ui.allocate_exact_size(vec2(width, height::MD), Sense::click());
    let rtext = text.clone();
    res.widget_info(|| {
        // Named by what it sets; the choice is its value.
        let mut info = WidgetInfo::labeled(egui::Role::ComboBox, true, label);
        info.current_text_value = Some(rtext.clone());
        info
    });
    let hover = eased(ui.ctx(), id.with("h"), res.hovered() || open, ease::ENTER, duration::D2);
    let painter = ui.painter();
    painter.rect(
        rect,
        cr(radius::R2),
        mix(p.field, p.field_hi, hover * 0.7),
        Stroke::new(1.0, if open { p.accent_ring } else { p.line }),
        StrokeKind::Inside,
    );
    if res.has_focus() {
        painter.rect_stroke(rect.expand(2.0), cr(radius::R2 + 2.0), Stroke::new(2.0, p.accent_ring), StrokeKind::Outside);
    }
    paint_text_clipped(
        ui,
        pos2(rect.left() + space::S3, rect.center().y),
        Align2::LEFT_CENTER,
        &text,
        theme::sans(font_size::MD),
        p.text,
        rect.width() - space::S3 * 2.0 - 18.0,
    );
    let turn = eased(ui.ctx(), id.with("chev"), open, ease::ENTER, duration::D3);
    let chev = Rect::from_center_size(pos2(rect.right() - space::S3 - 7.0, rect.center().y), vec2(14.0, 14.0));
    icons::paint(ui.painter(), if turn > 0.5 { "chevron-up" } else { "chevron-down" }, chev, p.text3);
    if res.clicked() {
        popup_set(ui.ctx(), id, !open);
        if let Some(i) = current {
            ui.ctx().data_mut(|d| d.get_temp_mut_or_default::<PopupState>(id).highlight = i);
        }
    }
    // Keyboard: open with Space/Enter/arrows while focused.
    if res.has_focus() && !open && ui.input(|i| i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::Space) || i.key_pressed(Key::Enter)) {
        popup_set(ui.ctx(), id, true);
        ui.ctx().data_mut(|d| d.get_temp_mut_or_default::<PopupState>(id).highlight = current.unwrap_or(0));
    }
    let mut chosen: Option<usize> = None;
    if popup_is_open(ui.ctx(), id) {
        let n = options.len();
        let (down, up, enter) = ui.input(|i| (i.key_pressed(Key::ArrowDown), i.key_pressed(Key::ArrowUp), i.key_pressed(Key::Enter)));
        ui.ctx().data_mut(|d| {
            let s = d.get_temp_mut_or_default::<PopupState>(id);
            if down {
                s.highlight = (s.highlight + 1).min(n.saturating_sub(1));
            }
            if up {
                s.highlight = s.highlight.saturating_sub(1);
            }
        });
        if enter && ui.ctx().data(|d| d.get_temp::<PopupState>(id).map(|s| ui.ctx().input(|i| i.time) - s.opened_at > 0.05).unwrap_or(false)) {
            chosen = ui.ctx().data(|d| d.get_temp::<PopupState>(id).map(|s| s.highlight));
        }
    }
    let highlight = ui.ctx().data(|d| d.get_temp::<PopupState>(id).map(|s| s.highlight).unwrap_or(0));
    let moved = ui.input(|i| i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::ArrowUp));
    let just_opened = !open && popup_is_open(ui.ctx(), id);
    let picked = popup_capped(ui.ctx(), id, rect, width.max(180.0), 330.0, |ui| {
        let mut picked = None;
        for (i, (_, l)) in options.iter().enumerate() {
            let r = menu_row(ui, None, l, None, Some(current == Some(i)), i == highlight, Tone::Neutral);
            if i == highlight && (moved || just_opened) {
                r.scroll_to_me(None);
            }
            if r.clicked() {
                picked = Some(i);
            }
        }
        picked
    })
    .flatten();
    if let Some(i) = picked.or(chosen) {
        if current != Some(i) {
            *value = options[i].0.clone();
            res.mark_changed();
        }
        popup_set(ui.ctx(), id, false);
    }
    res
}

/// One row in a menu or list popup. `checked` draws a tick column.
pub fn menu_row(
    ui: &mut Ui,
    icon: Option<&str>,
    text: &str,
    shortcut: Option<&str>,
    checked: Option<bool>,
    highlighted: bool,
    tone: Tone,
) -> Response {
    let p = pal();
    let (rect, res) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    res.widget_info(|| WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text));
    let hover = eased(ui.ctx(), res.id.with("h"), res.hovered() || highlighted, ease::ENTER, duration::D1);
    let danger = tone == Tone::Danger;
    let painter = ui.painter();
    if hover > 0.0 {
        painter.rect_filled(rect, cr(radius::R2 - 2.0), fade(if danger { p.danger_soft } else { p.field_hi }, hover));
    }
    let alpha = if ui.is_enabled() { 1.0 } else { 0.4 };
    let fg = fade(if danger { p.danger } else { p.text }, alpha);
    let mut x = rect.left() + space::S2 + 2.0;
    if let Some(c) = checked {
        if c {
            icons::paint(painter, "check", Rect::from_center_size(pos2(x + 7.0, rect.center().y), vec2(14.0, 14.0)), p.accent_hi);
        }
        x += 14.0 + space::S2;
    }
    if let Some(ic) = icon {
        icons::paint(
            painter,
            ic,
            Rect::from_center_size(pos2(x + 8.0, rect.center().y), vec2(16.0, 16.0)),
            fade(if danger { p.danger } else { p.text2 }, alpha),
        );
        x += 16.0 + space::S2 + 2.0;
    }
    let sc_w = shortcut.map(|s| text_width(ui, s, &theme::mono(font_size::XS)) + space::S3).unwrap_or(0.0);
    paint_text_clipped(ui, pos2(x, rect.center().y), Align2::LEFT_CENTER, text, theme::sans(font_size::MD), fg, rect.right() - x - sc_w - space::S2);
    if let Some(s) = shortcut {
        ui.painter().text(pos2(rect.right() - space::S2 - 2.0, rect.center().y), Align2::RIGHT_CENTER, s, theme::mono(font_size::XS), p.text3);
    }
    res
}

pub fn menu_separator(ui: &mut Ui) {
    let p = pal();
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
    ui.painter().hline(r.shrink2(vec2(6.0, 0.0)).x_range(), r.center().y, Stroke::new(1.0, p.line));
}

/// Run `add` as a menu anchored to `trigger` when it is open; clicking a row closes it.
pub fn menu<R>(ui: &Ui, id: Id, trigger: &Response, width: f32, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    if trigger.clicked() {
        let open = popup_is_open(ui.ctx(), id);
        popup_set(ui.ctx(), id, !open);
    }

    popup(ui.ctx(), id, trigger.rect, width, |ui| {
        let r = add(ui);
        if ui.ctx().input(|i| i.pointer.any_released()) && ui.ui_contains_pointer() {
            // A row was clicked: close after this frame's handlers ran.
            popup_set(ui.ctx(), id, false);
        }
        r
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn initials_of_names() {
        assert_eq!(initials("Work account"), "WA");
        assert_eq!(initials("shopping"), "SH");
        assert_eq!(initials(""), "?");
        assert_eq!(initials("  ünïcode name "), "ÜN");
        assert_eq!(initials("#1 test"), "TE");
    }
}
