//! Dialogs, the side drawer and toasts.

use egui::epaint::{Shadow, StrokeKind};
use egui::{Align2, Color32, Context, Id, Key, Order, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use fluid::{duration, ease, font_size, radius, space, spring};

use super::icons;
use super::theme::{self, Tone, fade};
use super::widgets::{cr, eased, icon_button, paint_text_clipped, pal, reduced_motion, sprung};

fn scrim(ctx: &Context, id: Id, t: f32) -> bool {
    let p = pal();
    let screen = ctx.content_rect();
    let layer = egui::LayerId::new(Order::Middle, id.with("scrim"));
    let painter = ctx.layer_painter(layer);
    painter.rect_filled(screen, 0.0, fade(p.scrim, t * if p.is_dark() { 2.2 } else { 1.0 }));
    // Swallow clicks behind the overlay.
    let resp = egui::Area::new(id.with("scrim-area"))
        .order(Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| ui.allocate_response(screen.size(), Sense::click()));
    resp.inner.clicked()
}

/// A modal dialog. It grows from `origin` (the control that opened it) and returns to it.
/// Returns false once it should close (Escape, the close button or a click on the scrim).
pub fn dialog(ctx: &Context, id: Id, open: bool, origin: Option<Rect>, title: &str, width: f32, body: impl FnOnce(&mut Ui)) -> bool {
    let t = eased(ctx, id.with("t"), open, if open { ease::ENTER } else { ease::EXIT }, if open { duration::D4 } else { duration::D3 });
    if !open && t <= 0.001 {
        return false;
    }
    let p = pal();
    let mut keep = open;
    if scrim(ctx, id, t) {
        keep = false;
    }
    let screen = ctx.content_rect();
    let w = width.min(screen.width() - 32.0);
    let center = screen.center() - vec2(0.0, screen.height() * 0.06);
    let from = origin.map(|o| o.center()).unwrap_or(center);
    let pos = from + (center - from) * t;
    let scale = 0.94 + 0.06 * t;
    let area = egui::Area::new(id.with("dialog")).order(Order::Foreground).pivot(Align2::CENTER_CENTER).fixed_pos(pos).show(ctx, |ui| {
        ui.multiply_opacity(t.clamp(0.0, 1.0));
        if !open {
            // Leaving: still visible for a moment, but no longer interactive.
            ui.disable();
        }
        let frame = egui::Frame::new()
            .fill(p.surface2)
            .stroke(Stroke::new(1.0, p.line_strong))
            .corner_radius(cr(radius::R4))
            .inner_margin(egui::Margin::same(space::S6 as i8))
            .shadow(Shadow { offset: [0, 18], blur: 48, spread: 0, color: p.shadow });
        frame.show(ui, |ui| {
            ui.set_width(w * scale - space::S6 * 2.0);
            ui.horizontal(|ui| {
                super::widgets::label(ui, title, theme::display(font_size::XL), p.text);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(ui, "x", "Close").clicked() {
                        keep = false;
                    }
                });
            });
            ui.add_space(space::S4);
            body(ui);
        });
    });
    if open && ctx.input(|i| i.key_pressed(Key::Escape)) && !super::widgets::popup_is_open(ctx, Id::NULL) {
        keep = false;
    }
    let _ = area;
    keep
}

/// A drawer from the right edge for side tasks that keep the page in view.
/// Returns false once it should close.
pub fn drawer(ctx: &Context, id: Id, open: bool, width: f32, body: impl FnOnce(&mut Ui, &mut bool)) -> bool {
    let p = pal();
    let target = if open { 1.0 } else { 0.0 };
    let t = if reduced_motion() { target } else { sprung(ctx, id.with("t"), target, spring::SMOOTH) };
    if !open && t <= 0.002 {
        return false;
    }
    let mut keep = open;
    if scrim(ctx, id, t.clamp(0.0, 1.0)) {
        keep = false;
    }
    let screen = ctx.content_rect();
    let w = width.min(screen.width() - 48.0);
    let x = screen.right() - w * t.clamp(0.0, 1.06);
    let rect = Rect::from_min_size(pos2(x, screen.top()), vec2(w, screen.height()));
    egui::Area::new(id.with("drawer")).order(Order::Foreground).fixed_pos(rect.min).constrain(false).show(ctx, |ui| {
        let painter = ui.painter();
        painter.add(Shadow { offset: [-8, 0], blur: 40, spread: 0, color: fade(p.shadow, t.clamp(0.0, 1.0)) }.as_shape(rect, cr(0.0)));
        painter.rect(rect, cr(0.0), p.surface1, Stroke::NONE, StrokeKind::Inside);
        painter.vline(rect.left(), rect.y_range(), Stroke::new(1.0, p.line_strong));
        let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
        child.set_clip_rect(rect);
        body(&mut child, &mut keep);
    });
    if open && ctx.input(|i| i.key_pressed(Key::Escape)) {
        keep = false;
    }
    keep
}

// ---------------------------------------------------------------------------------------------
// Toasts
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Toast {
    pub id: u64,
    pub tone: Tone,
    pub title: String,
    pub body: String,
    pub created: f64,
    pub ttl: f64,
    pub closing: Option<f64>,
}

#[derive(Default)]
pub struct Toasts {
    list: Vec<Toast>,
    next: u64,
}

impl Toasts {
    pub fn push(&mut self, ctx: &Context, tone: Tone, title: impl Into<String>, body: impl Into<String>) {
        let now = ctx.input(|i| i.time);
        self.next += 1;
        let ttl = if tone == Tone::Danger { 9.0 } else { 5.0 };
        self.list.push(Toast { id: self.next, tone, title: title.into(), body: body.into(), created: now, ttl, closing: None });
        if self.list.len() > 4 {
            self.list.remove(0);
        }
        ctx.request_repaint();
    }

    pub fn show(&mut self, ctx: &Context) {
        if self.list.is_empty() {
            return;
        }
        let p = pal();
        let now = ctx.input(|i| i.time);
        let screen = ctx.content_rect();
        let w = 360.0_f32.min(screen.width() - 32.0);
        let mut y = screen.bottom() - space::S5;
        let mut remove = Vec::new();
        let n = self.list.len();
        for (idx, t) in self.list.iter_mut().enumerate().rev() {
            let id = Id::unique(("toast", t.id));
            let alive = t.closing.is_none();
            let appear = sprung(ctx, id.with("in"), if alive { 1.0 } else { 0.0 }, spring::SNAPPY);
            let h = 64.0 + if t.body.is_empty() { -18.0 } else { 0.0 };
            let target_y = y - h;
            let ty = sprung(ctx, id.with("y"), target_y, spring::SMOOTH);
            let rect = Rect::from_min_size(pos2(screen.right() - space::S5 - w, ty + (1.0 - appear) * 24.0), vec2(w, h));
            let resp = egui::Area::new(id).order(Order::Tooltip).fixed_pos(rect.min).show(ctx, |ui| {
                ui.multiply_opacity(appear.clamp(0.0, 1.0));
                let (r, resp) = ui.allocate_exact_size(rect.size(), Sense::click());
                let painter = ui.painter();
                painter.add(Shadow { offset: [0, 10], blur: 30, spread: 0, color: p.shadow }.as_shape(r, cr(radius::R3)));
                painter.rect(r, cr(radius::R3), p.surface2, Stroke::new(1.0, p.line_strong), StrokeKind::Inside);
                let (fg, bg) = p.tone(t.tone);
                let icon = match t.tone {
                    Tone::Ok => "check-circle",
                    Tone::Danger => "x-circle",
                    Tone::Warn => "alert",
                    _ => "info",
                };
                let ic = Rect::from_min_size(r.min + vec2(space::S4, space::S4 - 2.0), vec2(26.0, 26.0));
                painter.circle_filled(ic.center(), 13.0, bg);
                icons::paint(painter, icon, ic.shrink(5.0), fg);
                let tx = ic.right() + space::S3;
                let max_w = r.right() - tx - space::S4 - 16.0;
                paint_text_clipped(ui, pos2(tx, r.top() + space::S4 + 2.0), Align2::LEFT_TOP, &t.title, theme::medium(font_size::MD), p.text, max_w);
                if !t.body.is_empty() {
                    paint_text_clipped(
                        ui,
                        pos2(tx, r.top() + space::S4 + 22.0),
                        Align2::LEFT_TOP,
                        &t.body,
                        theme::sans(font_size::SM),
                        p.text2,
                        max_w,
                    );
                }
                let close = Rect::from_center_size(pos2(r.right() - space::S3 - 6.0, r.top() + space::S3 + 6.0), vec2(14.0, 14.0));
                icons::paint(ui.painter(), "x", close, if resp.hovered() { p.text2 } else { Color32::TRANSPARENT });
                resp
            });
            let hovered = resp.inner.hovered();
            if hovered {
                // Hover pauses the countdown.
                t.created = now - (t.ttl - 2.0).min(now - t.created);
            }
            if alive && (resp.inner.clicked() || now - t.created > t.ttl) {
                t.closing = Some(now);
            }
            if let Some(c) = t.closing {
                if now - c > 0.35 || reduced_motion() {
                    remove.push(t.id);
                }
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64((t.ttl - (now - t.created)).max(0.05)));
            }
            y = target_y - space::S2;
            let _ = (idx, n);
        }
        self.list.retain(|t| !remove.contains(&t.id));
    }
}
