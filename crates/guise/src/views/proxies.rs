//! The proxies page: the saved proxy list, checks, import and editing.

use egui::epaint::StrokeKind;
use egui::{Align, Align2, Id, Layout, Rect, Sense, Stroke, Ui, pos2, vec2};
use fluid::{duration, ease, font_size, height, radius, space};
use guise_core::model::*;

use crate::app::{App, Check};
use crate::ui::icons;
use crate::ui::theme::{self, Tone, fade};
use crate::ui::widgets::{self as w, Button, Field, cr, eased, menu_row, menu_separator, paint_badge, paint_text_clipped, pal};
use crate::views::dialogs::Dialog;

/// Check results for saved proxies are keyed by their id.
pub fn check_key(id: &str) -> u64 {
    guise_core::util::hash64(format!("proxy:{id}").as_bytes())
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let p = pal();
    let full = ui.max_rect();
    let pad_x = app.metrics.pad + space::S1;
    let top = if cfg!(target_os = "macos") { 34.0 } else { space::S5 };
    let content = Rect::from_min_max(pos2(full.left() + pad_x, full.top() + top), pos2(full.right() - pad_x, full.bottom() - space::S5));
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(content).layout(Layout::top_down(Align::LEFT)));
    let ui = &mut ui;

    ui.horizontal(|ui| {
        ui.set_height(40.0);
        w::label(ui, "Proxies", theme::display(font_size::X2XL), p.text);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let add = ui.add(Button::primary("Add proxy").icon("plus"));
            if add.clicked() {
                app.dialog = Some(Dialog::add_proxy(Some(add.rect)));
            }
            ui.add_space(space::S2);
            let imp = ui.add(Button::new("Import").icon("download"));
            if imp.clicked() {
                app.dialog = Some(Dialog::import_proxies(Some(imp.rect)));
            }
        });
    });
    let checked_ok = app.proxies.iter().filter(|s| s.last_check.as_ref().is_some_and(|c| c.ok)).count();
    let failing = app.proxies.iter().filter(|s| s.last_check.as_ref().is_some_and(|c| !c.ok)).count();
    let sub = if app.proxies.is_empty() {
        "Give profiles their own IP address and location".to_string()
    } else {
        let mut s = format!("{} saved  \u{b7}  {} working", app.proxies.len(), checked_ok);
        if failing > 0 {
            s.push_str(&format!("  \u{b7}  {failing} failing"));
        }
        s
    };
    w::label(ui, sub, theme::sans(font_size::MD), p.text2);
    ui.add_space(space::S5);

    if app.proxies.is_empty() {
        w::card(ui, space::S6, |ui| {
            ui.set_width(ui.available_width());
            if w::empty_state(
                ui,
                "globe",
                "No saved proxies",
                "Saved proxies can be shared out across many profiles at once. Paste a whole list from your provider, in any common format.",
                Some("Import proxies"),
                Some("download"),
            ) {
                app.dialog = Some(Dialog::import_proxies(None));
            }
        });
        return;
    }

    // Toolbar.
    let search_id = Id::unique("proxy-search");
    let mut query: String = ui.ctx().data(|d| d.get_temp::<String>(search_id)).unwrap_or_default();
    ui.horizontal(|ui| {
        ui.set_height(height::MD);
        Field::new(&mut query).hint("Search proxies").icon("search").width(280.0).id(search_id.with("field")).show(ui);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let running = app.proxies.iter().filter(|s| matches!(app.checks.get(&check_key(&s.id)), Some(Check::Running))).count();
            let label = if running > 0 { format!("Checking {running}…") } else { "Check all".to_string() };
            if ui.add(Button::new(&label).icon("activity").loading(false).enabled(running == 0)).clicked() {
                let all: Vec<(String, ProxyConfig)> = app.proxies.iter().map(|s| (s.id.clone(), s.config.clone())).collect();
                for (sid, c) in all {
                    app.check_proxy(check_key(&sid), Some(c));
                }
            }
        });
    });
    ui.ctx().data_mut(|d| d.insert_temp(search_id, query.clone()));
    ui.add_space(space::S3);

    let q = query.trim().to_lowercase();
    let list: Vec<usize> = (0..app.proxies.len())
        .filter(|i| {
            let s = &app.proxies[*i];
            q.is_empty()
                || s.label.to_lowercase().contains(&q)
                || s.config.host.to_lowercase().contains(&q)
                || s.last_check
                    .as_ref()
                    .and_then(|c| c.geo.as_ref())
                    .is_some_and(|g| g.country_code.to_lowercase() == q || g.city.to_lowercase().contains(&q) || g.ip.contains(&q))
        })
        .collect();

    let avail = ui.available_rect_before_wrap();
    let avail = Rect::from_min_max(avail.min, pos2(ui.max_rect().right(), ui.max_rect().bottom()));
    ui.painter().rect(avail, cr(radius::R3), p.surface1, Stroke::new(1.0, p.line), StrokeKind::Inside);
    let inner = avail.shrink2(vec2(space::S2, 0.0));
    // Columns give way from the right as the window narrows.
    let w_ = inner.width();
    let cols: Vec<(&str, f32)> = {
        let mut v: Vec<(&str, f32)> = vec![("Proxy", 0.0), ("Type", 86.0), ("Location", if w_ > 900.0 { 190.0 } else { 150.0 })];
        if w_ > 1040.0 {
            v.push(("Exit IP", 150.0));
        }
        if w_ > 680.0 {
            v.push(("Speed", 92.0));
        }
        if w_ > 800.0 {
            v.push(("Used by", 90.0));
        }
        v.push(("", 132.0));
        let fixed: f32 = v.iter().map(|(_, w)| *w).sum();
        let flex = (w_ - fixed).max(160.0);
        v.iter_mut().for_each(|(_, w)| {
            if *w == 0.0 {
                *w = flex;
            }
        });
        v
    };
    let header = Rect::from_min_size(inner.min, vec2(inner.width(), 40.0));
    let mut x = header.left();
    for (name, wdt) in &cols {
        if !name.is_empty() {
            let mut job = egui::text::LayoutJob::default();
            job.append(
                &name.to_uppercase(),
                0.0,
                egui::TextFormat { font_id: theme::medium(font_size::XS), color: p.text3, extra_letter_spacing: 0.6, ..Default::default() },
            );
            let g = ui.painter().layout_job(job);
            ui.painter().galley(pos2(x + space::S2, header.center().y - g.size().y / 2.0), g, p.text3);
        }
        x += wdt;
    }
    ui.painter().hline(avail.x_range(), header.bottom(), Stroke::new(1.0, p.line));
    let body = Rect::from_min_max(pos2(avail.left(), header.bottom() + 1.0), pos2(avail.right(), avail.bottom() - 1.0));
    let mut b_ui = ui.new_child(egui::UiBuilder::new().max_rect(body).layout(Layout::top_down(Align::LEFT)));
    b_ui.set_clip_rect(body);
    b_ui.spacing_mut().item_spacing.y = 0.0;
    let row_h = app.metrics.row - 4.0;
    let mut edit: Option<(String, Rect)> = None;
    let mut delete: Option<(String, Rect)> = None;
    let mut check: Option<(String, ProxyConfig)> = None;
    let mut copy: Option<String> = None;
    egui::ScrollArea::vertical().id_salt("proxy-table").auto_shrink([false, false]).show_rows(&mut b_ui, row_h, list.len(), |ui, range| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        for vis in range {
            let sp = app.proxies[list[vis]].clone();
            ui.push_id(&sp.id, |ui| {
                let (row, _) = ui.allocate_exact_size(vec2(body.width(), row_h), Sense::hover());
                let rect = row.shrink2(vec2(space::S2, 0.0));
                let resp = ui.interact(rect, ui.scope_id().with("row"), Sense::click());
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Row, true, if sp.label.is_empty() { sp.config.display() } else { sp.label.clone() })
                });
                let hover = eased(ui.ctx(), resp.id.with("h"), resp.hovered(), ease::ENTER, duration::D2);
                if hover > 0.0 {
                    ui.painter().rect_filled(rect.shrink2(vec2(0.0, 2.0)), cr(radius::R2), fade(p.field, hover));
                }
                if vis + 1 < list.len() {
                    ui.painter().hline(rect.shrink2(vec2(space::S2, 0.0)).x_range(), rect.bottom() - 0.5, Stroke::new(1.0, fade(p.line, 0.8)));
                }
                let key = check_key(&sp.id);
                let live = app.checks.get(&key).cloned();
                let last = sp.last_check.clone();
                let used = app.profiles.iter().filter(|x| matches!(&x.proxy, ProxySetting::Saved { id } if id == &sp.id)).count();
                let mut x = rect.left();
                for (name, wdt) in &cols {
                    let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(*wdt, rect.height()));
                    let cy = cell.center().y;
                    match *name {
                        "Proxy" => {
                            // A fixed column for the lock, so every name starts at the same place.
                            let lock = Rect::from_center_size(pos2(cell.left() + space::S2 + 7.0, cy), vec2(14.0, 14.0));
                            if sp.config.has_auth() {
                                icons::paint(ui.painter(), "lock", lock, p.text3);
                                ui.interact(lock.expand(3.0), ui.scope_id().with("lock"), Sense::hover())
                                    .on_hover_text("Signs in with a username and password");
                            }
                            let tx = cell.left() + space::S2 + 20.0;
                            let addr = format!("{}:{}", sp.config.host, sp.config.port);
                            if sp.label.is_empty() {
                                paint_text_clipped(
                                    ui,
                                    pos2(tx, cy),
                                    Align2::LEFT_CENTER,
                                    &addr,
                                    theme::mono(font_size::SM),
                                    p.text,
                                    cell.right() - tx - space::S2,
                                );
                            } else {
                                paint_text_clipped(
                                    ui,
                                    pos2(tx, cy - 9.0),
                                    Align2::LEFT_CENTER,
                                    &sp.label,
                                    theme::medium(font_size::MD),
                                    p.text,
                                    cell.right() - tx - space::S2,
                                );
                                paint_text_clipped(
                                    ui,
                                    pos2(tx, cy + 10.0),
                                    Align2::LEFT_CENTER,
                                    &addr,
                                    theme::mono(font_size::XS),
                                    p.text3,
                                    cell.right() - tx - space::S2,
                                );
                            }
                        }
                        "Type" => {
                            let t = sp.config.kind.label();
                            let bw = w::badge_width(ui, t, false);
                            paint_badge(ui, Rect::from_min_size(pos2(cell.left() + space::S2, cy - 11.0), vec2(bw, 22.0)), t, Tone::Neutral, false);
                        }
                        "Location" => match (&live, &last) {
                            (Some(Check::Running), _) => {
                                w::spinner_at(ui, pos2(cell.left() + space::S2 + 7.0, cy), 6.0, p.accent);
                                ui.painter().text(
                                    pos2(cell.left() + space::S2 + 20.0, cy),
                                    Align2::LEFT_CENTER,
                                    "Checking…",
                                    theme::sans(font_size::SM),
                                    p.text3,
                                );
                            }
                            (_, Some(c)) if c.ok => {
                                if let Some(g) = &c.geo {
                                    let cc = g.country_code.to_uppercase();
                                    let cw = w::text_width(ui, &cc, &theme::mono(font_size::XS)) + 10.0;
                                    let r = Rect::from_min_size(pos2(cell.left() + space::S2, cy - 10.0), vec2(cw, 20.0));
                                    ui.painter().rect_filled(r, cr(radius::R1 - 1.0), p.field_hi);
                                    ui.painter().text(r.center(), Align2::CENTER_CENTER, cc, theme::mono(font_size::XS), p.text2);
                                    let place = if g.city.is_empty() { g.country.clone() } else { g.city.clone() };
                                    paint_text_clipped(
                                        ui,
                                        pos2(r.right() + space::S2, cy),
                                        Align2::LEFT_CENTER,
                                        &place,
                                        theme::sans(font_size::SM),
                                        p.text2,
                                        cell.right() - r.right() - space::S3,
                                    );
                                }
                            }
                            (_, Some(c)) => {
                                // Named by what went wrong; the full message is in the tooltip.
                                let err = c.error.clone().unwrap_or_default();
                                let label = if err.contains("username or password") || err.contains("user id") {
                                    "Login refused"
                                } else if err.contains("in time") || err.contains("timed out") {
                                    "No answer"
                                } else if err.contains("Could not reach") || err.contains("refused") || err.is_empty() {
                                    "Unreachable"
                                } else {
                                    "Failed"
                                };
                                let br = Rect::from_min_size(pos2(cell.left() + space::S2, cy - 11.0), vec2(w::badge_width(ui, label, true), 22.0));
                                paint_badge(ui, br, label, Tone::Danger, true);
                                let hr = ui.interact(br, ui.scope_id().with("err"), Sense::hover());
                                hr.on_hover_text(c.error.clone().unwrap_or_default());
                            }
                            _ => {
                                ui.painter().text(
                                    pos2(cell.left() + space::S2, cy),
                                    Align2::LEFT_CENTER,
                                    "Not checked",
                                    theme::sans(font_size::SM),
                                    p.text3,
                                );
                            }
                        },
                        "Exit IP" => {
                            let ip = last.as_ref().and_then(|c| c.geo.as_ref()).map(|g| g.ip.clone()).unwrap_or_else(|| "—".into());
                            paint_text_clipped(
                                ui,
                                pos2(cell.left() + space::S2, cy),
                                Align2::LEFT_CENTER,
                                &ip,
                                theme::mono(font_size::SM),
                                p.text2,
                                cell.width() - space::S4,
                            );
                        }
                        "Speed" => {
                            if let Some(c) = last.as_ref().filter(|c| c.ok) {
                                let (color, _) = p.tone(if c.latency_ms < 800 {
                                    Tone::Ok
                                } else if c.latency_ms < 2000 {
                                    Tone::Warn
                                } else {
                                    Tone::Danger
                                });
                                ui.painter().circle_filled(pos2(cell.left() + space::S2 + 4.0, cy), 3.5, color);
                                ui.painter().text(
                                    pos2(cell.left() + space::S2 + 14.0, cy),
                                    Align2::LEFT_CENTER,
                                    format!("{} ms", c.latency_ms),
                                    theme::mono(font_size::SM),
                                    p.text2,
                                );
                            } else {
                                ui.painter().text(pos2(cell.left() + space::S2, cy), Align2::LEFT_CENTER, "—", theme::sans(font_size::SM), p.text3);
                            }
                        }
                        "Used by" => {
                            let t = if used == 0 {
                                "Unused".to_string()
                            } else if used == 1 {
                                "1 profile".to_string()
                            } else {
                                format!("{used} profiles")
                            };
                            ui.painter().text(
                                pos2(cell.left() + space::S2, cy),
                                Align2::LEFT_CENTER,
                                t,
                                theme::sans(font_size::SM),
                                if used == 0 { p.text3 } else { p.text2 },
                            );
                        }
                        _ => {
                            let more_r = Rect::from_center_size(pos2(cell.right() - 16.0, cy), vec2(28.0, 28.0));
                            let check_r = Rect::from_min_max(pos2(cell.left() + space::S1, cy - 14.0), pos2(more_r.left() - space::S1, cy + 14.0));
                            let checking = matches!(live, Some(Check::Running));
                            if ui.put(check_r, Button::new("Check").icon("activity").small().full_width().loading(checking)).clicked() {
                                check = Some((sp.id.clone(), sp.config.clone()));
                            }
                            let more = ui.put(more_r, More);
                            let mid = Id::unique(("proxy-menu", &sp.id));
                            w::menu(ui, mid, &more, 210.0, |ui| {
                                if menu_row(ui, Some("edit"), "Edit", None, None, false, Tone::Neutral).clicked() {
                                    edit = Some((sp.id.clone(), more.rect));
                                }
                                if menu_row(ui, Some("copy"), "Copy address", None, None, false, Tone::Neutral).clicked() {
                                    copy = Some(guise_core::proxy::to_url(&sp.config));
                                }
                                menu_separator(ui);
                                if menu_row(ui, Some("trash"), "Delete\u{2026}", None, None, false, Tone::Danger).clicked() {
                                    delete = Some((sp.id.clone(), more.rect));
                                }
                            });
                        }
                    }
                    x += wdt;
                }
                if resp.double_clicked() {
                    edit = Some((sp.id.clone(), rect));
                }
            });
        }
    });
    if let Some((sid, c)) = check {
        app.check_proxy(check_key(&sid), Some(c));
    }
    if let Some((sid, r)) = edit
        && let Some(sp) = app.proxies.iter().find(|s| s.id == sid)
    {
        app.dialog = Some(Dialog::edit_proxy(sp, Some(r)));
    }
    if let Some(text) = copy {
        ui.ctx().copy_text(text);
        let ctx = ui.ctx().clone();
        app.toast(&ctx, Tone::Ok, "Copied", "The proxy address, with its credentials.");
    }
    if let Some((sid, r)) = delete {
        app.dialog = Some(Dialog::ConfirmDeleteProxy { id: sid, origin: Some(r) });
    }
    ui.allocate_rect(avail, Sense::hover());
}

/// How a saved proxy is named in titles: its label, or its address.
pub fn proxy_name(sp: &SavedProxy) -> String {
    if sp.label.trim().is_empty() { format!("{}:{}", sp.config.host, sp.config.port) } else { sp.label.trim().to_string() }
}

/// Delete a saved proxy; the profiles that used it are left without one.
pub fn delete_proxy(app: &mut App, ctx: &egui::Context, sid: &str) {
    let users: Vec<String> =
        app.profiles.iter().filter(|x| matches!(&x.proxy, ProxySetting::Saved { id } if id == sid)).map(|x| x.id.clone()).collect();
    for pid in &users {
        if let Some(mut prof) = app.profile(pid).cloned() {
            prof.proxy = ProxySetting::Direct;
            let _ = app.save_profile(prof);
        }
    }
    app.proxies.retain(|s| s.id != sid);
    app.save_proxies();
    let body = if users.is_empty() {
        String::new()
    } else {
        format!("{} profile{} now use{} no proxy.", users.len(), if users.len() == 1 { "" } else { "s" }, if users.len() == 1 { "s" } else { "" })
    };
    app.toast(ctx, Tone::Ok, "Proxy deleted", body);
}

struct More;
impl egui::Widget for More {
    fn ui(self, ui: &mut Ui) -> egui::Response {
        w::icon_button(ui, "more", "More actions")
    }
}
