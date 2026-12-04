//! The navigation rail: brand, destinations, groups and a quiet status card.

use egui::epaint::StrokeKind;
use egui::{Align2, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};
use fluid::{duration, ease, font_size, radius, space, spring};

use crate::app::{App, View};
use crate::ui::icons;
use crate::ui::theme::{self, fade, mix};
use crate::ui::widgets::{self as w, cr, eased, paint_text_clipped, pal, sprung};
use crate::views::dialogs::Dialog;

/// The brand mark: two offset rounded masks in the accent colour.
pub fn logo(ui: &Ui, rect: Rect) {
    let p = pal();
    let painter = ui.painter();
    let s = rect.width();
    let back = Rect::from_min_size(rect.min + vec2(s * 0.30, 0.0), vec2(s * 0.70, s * 0.70));
    let front = Rect::from_min_size(rect.min + vec2(0.0, s * 0.30), vec2(s * 0.70, s * 0.70));
    painter.rect_filled(back, cr(s * 0.22), fade(p.accent, 0.45));
    painter.rect_filled(front, cr(s * 0.22), p.accent);
    // Two eyes cut into the front mask.
    let eye = s * 0.075;
    let c = front.center();
    painter.circle_filled(pos2(c.x - s * 0.13, c.y - s * 0.02), eye, p.text_on_accent);
    painter.circle_filled(pos2(c.x + s * 0.13, c.y - s * 0.02), eye, p.text_on_accent);
}

struct Item<'a> {
    icon: &'a str,
    label: &'a str,
    count: Option<usize>,
    dot: Option<egui::Color32>,
}

fn nav_item(ui: &mut Ui, item: &Item<'_>, selected: bool, collapsed: bool) -> egui::Response {
    let p = pal();
    let h = 36.0;
    let (rect, res) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    res.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, item.label));
    let hover = eased(ui.ctx(), res.id.with("h"), res.hovered() && !selected, ease::ENTER, duration::D2);
    let painter = ui.painter();
    if hover > 0.0 {
        painter.rect_filled(rect, cr(radius::R2), fade(p.field, hover));
    }
    if res.has_focus() {
        painter.rect_stroke(rect.shrink(1.0), cr(radius::R2), Stroke::new(2.0, p.accent_ring), StrokeKind::Inside);
    }
    let fg = if selected { p.text } else { mix(p.text2, p.text, hover) };
    let icon_x = if collapsed { rect.center().x } else { rect.left() + space::S3 + 9.0 };
    if let Some(dot) = item.dot {
        painter.circle_filled(pos2(icon_x, rect.center().y), 4.5, dot);
    } else {
        icons::paint(
            painter,
            item.icon,
            Rect::from_center_size(pos2(icon_x, rect.center().y), vec2(18.0, 18.0)),
            if selected { p.accent_hi } else { fg },
        );
    }
    if !collapsed {
        let count_w = item.count.map(|c| w::text_width(ui, &c.to_string(), &theme::mono(font_size::XS)) + space::S3).unwrap_or(0.0);
        paint_text_clipped(
            ui,
            pos2(rect.left() + space::S3 + 18.0 + space::S3, rect.center().y),
            Align2::LEFT_CENTER,
            item.label,
            theme::medium(font_size::MD),
            fg,
            rect.width() - 52.0 - count_w,
        );
        if let Some(c) = item.count {
            ui.painter().text(
                pos2(rect.right() - space::S3, rect.center().y),
                Align2::RIGHT_CENTER,
                c.to_string(),
                theme::mono(font_size::XS),
                p.text3,
            );
        }
    }
    if collapsed { res.on_hover_text(item.label) } else { res }
}

pub fn show(app: &mut App, ui: &mut Ui, collapsed: bool) {
    let p = pal();
    let full = ui.max_rect();
    let pad = if collapsed { space::S3 } else { space::S3 + 2.0 };
    let inner = full.shrink2(vec2(pad, 0.0));
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::LEFT)));
    let ui = &mut ui;
    ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
    // Room for the macOS traffic lights, which sit over the sidebar.
    ui.add_space(if cfg!(target_os = "macos") { 38.0 } else { space::S4 });

    // Brand row.
    let (brand, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    if collapsed {
        logo(ui, Rect::from_center_size(brand.center(), vec2(24.0, 24.0)));
    } else {
        logo(ui, Rect::from_min_size(pos2(brand.left() + 6.0, brand.center().y - 12.0), vec2(24.0, 24.0)));
        ui.painter().text(pos2(brand.left() + 40.0, brand.center().y), Align2::LEFT_CENTER, "Guise", theme::display(19.0), p.text);
        let btn = Rect::from_center_size(pos2(brand.right() - 14.0, brand.center().y), vec2(28.0, 28.0));
        let resp = ui.interact(btn, ui.scope_id().with("collapse"), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Collapse sidebar"));
        let hov = resp.hovered();
        if hov {
            ui.painter().rect_filled(btn, cr(radius::R2), p.field);
        }
        if resp.has_focus() {
            ui.painter().rect_stroke(btn.expand(1.0), cr(radius::R2 + 1.0), Stroke::new(2.0, p.accent_ring), StrokeKind::Outside);
        }
        icons::paint(ui.painter(), "sidebar", Rect::from_center_size(btn.center(), vec2(16.0, 16.0)), if hov { p.text } else { p.text3 });
        if resp.clicked() {
            app.settings.sidebar_collapsed = true;
            app.save_settings();
        }
        resp.on_hover_text("Collapse sidebar");
    }
    if collapsed && app.settings.sidebar_collapsed {
        let resp = ui.interact(brand, ui.scope_id().with("expand"), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Expand sidebar"));
        if resp.has_focus() {
            ui.painter().rect_stroke(brand.shrink(2.0), cr(radius::R2), Stroke::new(2.0, p.accent_ring), StrokeKind::Inside);
        }
        if resp.clicked() {
            app.settings.sidebar_collapsed = false;
            app.save_settings();
        }
        resp.on_hover_text("Expand sidebar");
    }
    ui.add_space(space::S5);

    // The highlight slides between destinations: paint it after we know where the selection is.
    let highlight_slot = ui.painter().add(Shape::Noop);
    let mut selected_rect: Option<Rect> = None;

    if !collapsed {
        w::section_label(ui, "Library");
        ui.add_space(space::S1);
    }
    let total = app.profiles.len();
    let running = app.running_count();
    let profiles_selected = app.view == View::Profiles && app.group_filter.is_none();
    let r = nav_item(ui, &Item { icon: "grid", label: "Profiles", count: Some(total), dot: None }, profiles_selected, collapsed);
    if profiles_selected {
        selected_rect = Some(r.rect);
    }
    if r.clicked() {
        app.view = View::Profiles;
        app.group_filter = None;
        app.selection.clear();
        app.touch();
    }
    let r = nav_item(ui, &Item { icon: "globe", label: "Proxies", count: Some(app.proxies.len()), dot: None }, app.view == View::Proxies, collapsed);
    if app.view == View::Proxies {
        selected_rect = Some(r.rect);
    }
    if r.clicked() {
        app.view = View::Proxies;
    }
    let r = nav_item(ui, &Item { icon: "settings", label: "Settings", count: None, dot: None }, app.view == View::Settings, collapsed);
    if app.view == View::Settings {
        selected_rect = Some(r.rect);
    }
    if r.clicked() {
        app.view = View::Settings;
    }

    ui.add_space(space::S5);
    if !collapsed {
        ui.horizontal(|ui| {
            ui.set_width(ui.available_width());
            w::section_label(ui, "Groups");
        });
        let row = ui.min_rect();
        let add_rect = Rect::from_center_size(pos2(row.right() - 12.0, row.bottom() - 9.0), vec2(22.0, 22.0));
        let add = ui.interact(add_rect, ui.scope_id().with("add-group"), Sense::click());
        add.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "New group"));
        if add.hovered() {
            ui.painter().rect_filled(add_rect, cr(radius::R1), p.field);
        }
        if add.has_focus() {
            ui.painter().rect_stroke(add_rect.expand(1.0), cr(radius::R1 + 1.0), Stroke::new(2.0, p.accent_ring), StrokeKind::Outside);
        }
        icons::paint(ui.painter(), "plus", add_rect.shrink(4.0), if add.hovered() { p.text } else { p.text3 });
        if add.clicked() {
            app.dialog = Some(Dialog::new_group(app, Some(add.rect), Vec::new()));
        }
        add.on_hover_text("New group");
        ui.add_space(space::S1);
    } else {
        ui.add_space(space::S1);
        w::separator(ui);
        ui.add_space(space::S2);
    }
    let groups: Vec<(String, String, u8)> = app.groups.iter().map(|g| (g.id.clone(), g.name.clone(), g.color)).collect();
    egui::ScrollArea::vertical().id_salt("groups").max_height((ui.available_height() - 110.0).max(60.0)).auto_shrink([false, true]).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
        if groups.is_empty() && !collapsed {
            w::wrapped(ui, "Groups keep related profiles together.", theme::sans(font_size::SM), p.text3);
        }
        for (gid, name, color) in &groups {
            let count = app.profiles.iter().filter(|x| x.group.as_ref() == Some(gid)).count();
            let selected = app.view == View::Profiles && app.group_filter.as_ref() == Some(gid);
            let r = nav_item(ui, &Item { icon: "", label: name, count: Some(count), dot: Some(p.tag(*color)) }, selected, collapsed);
            if selected {
                selected_rect = Some(r.rect);
            }
            if r.clicked() {
                app.view = View::Profiles;
                app.group_filter = Some(gid.clone());
                app.selection.clear();
                app.touch();
            }
            if r.secondary_clicked() {
                app.dialog = Some(Dialog::edit_group(app, gid, Some(r.rect)));
            }
            if r.double_clicked() {
                app.dialog = Some(Dialog::edit_group(app, gid, Some(r.rect)));
            }
        }
    });

    if let Some(sel) = selected_rect {
        let id = ui.scope_id().with("nav-highlight");
        let y = sprung(ui.ctx(), id.with("y"), sel.top(), spring::SMOOTH);
        let h = sprung(ui.ctx(), id.with("h"), sel.height(), spring::SMOOTH);
        let rect = Rect::from_min_size(pos2(sel.left(), y), vec2(sel.width(), h));
        let fill = if p.is_dark() { p.surface2 } else { p.surface1 };
        ui.painter().set(highlight_slot, egui::epaint::RectShape::new(rect, cr(radius::R2), fill, Stroke::new(1.0, p.line), StrokeKind::Inside));
    }

    // Status card at the bottom.
    let bottom = inner.bottom() - space::S3;
    let card_h = if collapsed {
        44.0
    } else if app.update.is_some() {
        92.0
    } else {
        62.0
    };
    let card = Rect::from_min_max(pos2(inner.left(), bottom - card_h), pos2(inner.right(), bottom));
    let painter = ui.painter();
    if collapsed {
        let c = card.center();
        let color = if running > 0 { p.ok } else { p.text3 };
        painter.circle_filled(c - vec2(0.0, 8.0), 4.0, color);
        painter.text(c + vec2(0.0, 8.0), Align2::CENTER_CENTER, running.to_string(), theme::mono(font_size::XS), p.text2);
        return;
    }
    painter.rect(card, cr(radius::R3), p.surface1, Stroke::new(1.0, p.line), StrokeKind::Inside);
    let x = card.left() + space::S3;
    let dot_c = if running > 0 { p.ok } else { p.text3 };
    painter.circle_filled(pos2(x + 4.0, card.top() + 20.0), 4.0, dot_c);
    let label = if running == 0 {
        "Nothing running".to_string()
    } else if running == 1 {
        "1 profile running".to_string()
    } else {
        format!("{running} profiles running")
    };
    painter.text(pos2(x + 16.0, card.top() + 20.0), Align2::LEFT_CENTER, label, theme::medium(font_size::SM), p.text);
    let engine = if !app.engines_loaded {
        "Looking for browsers…".to_string()
    } else {
        app.default_engine().map(|e| e.label()).unwrap_or_else(|| "No browser found".into())
    };
    painter.text(pos2(x + 16.0, card.top() + 40.0), Align2::LEFT_CENTER, engine, theme::mono(font_size::XS), p.text3);
    if let Some((tag, url)) = app.update.clone() {
        let btn = Rect::from_min_size(pos2(x, card.bottom() - 32.0), vec2(card.width() - space::S3 * 2.0, 24.0));
        let resp = ui.interact(btn, ui.scope_id().with("update"), Sense::click());
        let label = format!("Update to {}", tag.trim_start_matches('v'));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, &label));
        ui.painter().rect_filled(btn, cr(radius::R1), if resp.hovered() { p.accent_soft } else { fade(p.accent_soft, 0.7) });
        ui.painter().text(
            btn.center(),
            Align2::CENTER_CENTER,
            format!("Update to {}", tag.trim_start_matches('v')),
            theme::medium(font_size::SM),
            p.accent_hi,
        );
        if resp.clicked() {
            crate::platform::open(&url);
        }
    }
}
