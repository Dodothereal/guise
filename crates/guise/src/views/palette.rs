//! The command palette (Cmd/Ctrl+K): find any profile or command and run it from the keyboard.

use egui::epaint::{Shadow, StrokeKind};
use egui::{Align2, Context, Id, Key, Order, Rect, Sense, Stroke, pos2, vec2};
use fluid::{duration, ease, font_size, radius, space};
use guise_core::ipc::RunState;

use crate::app::{App, View};
use crate::ui::icons;
use crate::ui::theme::{self, fade};
use crate::ui::widgets::{self as w, cr, eased, paint_text_clipped, pal};
use crate::views::dialogs::Dialog;

#[derive(Default)]
pub struct PaletteState {
    pub open: bool,
    query: String,
    highlight: usize,
    just_opened: bool,
}

impl PaletteState {
    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.query.clear();
        self.highlight = 0;
        self.just_opened = self.open;
    }
}

#[derive(Clone)]
enum Action {
    Launch(String),
    Stop(String),
    Focus(String),
    Edit(String),
    NewProfile,
    Bulk,
    Import,
    AddProxy,
    GoProfiles,
    GoProxies,
    GoSettings,
    StopAll,
    ToggleTheme,
}

struct Entry {
    icon: &'static str,
    title: String,
    hint: String,
    action: Action,
    score: i32,
}

fn score(hay: &str, q: &str) -> Option<i32> {
    if q.is_empty() {
        return Some(0);
    }
    let hay_l = hay.to_lowercase();
    if hay_l.starts_with(q) {
        return Some(300 - hay.len() as i32);
    }
    if let Some(pos) = hay_l.find(q) {
        return Some(200 - pos as i32);
    }
    // Letters in order (fuzzy).
    let mut it = hay_l.chars();
    let mut gaps = 0;
    for c in q.chars() {
        let mut found = false;
        for h in it.by_ref() {
            if h == c {
                found = true;
                break;
            }
            gaps += 1;
        }
        if !found {
            return None;
        }
    }
    Some(100 - gaps.min(99))
}

fn entries(app: &App, q: &str) -> Vec<Entry> {
    let mut out = Vec::new();
    let q = q.trim().to_lowercase();
    for p in &app.profiles {
        let Some(s) = score(&p.name, &q).or_else(|| p.tags.iter().find_map(|t| score(t, &q).map(|x| x - 40))) else { continue };
        let state = app.run(&p.id).map(|r| r.state);
        match state {
            Some(RunState::Running) => {
                out.push(Entry {
                    icon: "maximize",
                    title: format!("Show {}", p.name),
                    hint: "Running".into(),
                    action: Action::Focus(p.id.clone()),
                    score: s + 5,
                });
                out.push(Entry {
                    icon: "power",
                    title: format!("Stop {}", p.name),
                    hint: String::new(),
                    action: Action::Stop(p.id.clone()),
                    score: s,
                });
            }
            Some(RunState::Starting) | Some(RunState::Stopping) => {}
            _ => out.push(Entry {
                icon: "play",
                title: format!("Launch {}", p.name),
                hint: app.group_name(&p.group).unwrap_or("").to_string(),
                action: Action::Launch(p.id.clone()),
                score: s + 5,
            }),
        }
        out.push(Entry { icon: "edit", title: format!("Edit {}", p.name), hint: String::new(), action: Action::Edit(p.id.clone()), score: s - 10 });
    }
    let cmd = crate::platform::cmd_key();
    let commands: Vec<(&'static str, &str, String, Action)> = vec![
        ("plus", "New profile", format!("{cmd}N"), Action::NewProfile),
        ("layers", "Create several profiles", format!("{cmd}⇧N"), Action::Bulk),
        ("download", "Import proxies", String::new(), Action::Import),
        ("globe", "Add a proxy", String::new(), Action::AddProxy),
        ("grid", "Go to Profiles", format!("{cmd}1"), Action::GoProfiles),
        ("globe", "Go to Proxies", format!("{cmd}2"), Action::GoProxies),
        ("settings", "Go to Settings", format!("{cmd}3"), Action::GoSettings),
        ("power", "Stop all profiles", String::new(), Action::StopAll),
        ("moon", "Switch between dark and light", String::new(), Action::ToggleTheme),
    ];
    for (icon, title, hint, action) in commands {
        if let Some(s) = score(title, &q) {
            out.push(Entry { icon, title: title.to_string(), hint, action, score: s - if q.is_empty() { 0 } else { 3 } });
        }
    }
    if q.is_empty() {
        // Commands first, then recent profiles.
        out.sort_by_key(|e| match e.action {
            Action::Launch(_) | Action::Focus(_) | Action::Stop(_) | Action::Edit(_) => 1,
            _ => 0,
        });
        out.retain(|e| !matches!(e.action, Action::Edit(_) | Action::Stop(_)));
    } else {
        out.sort_by_key(|e| std::cmp::Reverse(e.score));
    }
    out.truncate(60);
    out
}

pub fn show(app: &mut App, ctx: &Context) {
    let id = Id::unique("palette");
    let open = app.palette.open;
    let t = eased(ctx, id.with("t"), open, ease::ENTER, duration::D3);
    // Keyboard and clicks stay inside while it is open; focus goes back afterwards.
    crate::ui::overlay::manage_focus(ctx, id, open, egui::LayerId::new(Order::Foreground, id.with("panel")));
    if !open && t <= 0.001 {
        return;
    }
    let p = pal();
    let screen = ctx.content_rect();
    // Scrim.
    let painter = ctx.layer_painter(egui::LayerId::new(Order::Middle, id.with("scrim")));
    painter.rect_filled(screen, 0.0, fade(p.scrim, t * if p.is_dark() { 2.0 } else { 1.0 }));
    let scrim = egui::Area::new(id.with("scrim-area"))
        .order(Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| ui.allocate_response(screen.size(), Sense::CLICK));
    if scrim.inner.clicked() && open {
        app.palette.open = false;
    }
    let width = 600.0_f32.min(screen.width() - 40.0);
    let pos = pos2(screen.center().x - width / 2.0, screen.top() + screen.height() * 0.14 - (1.0 - t) * 8.0);
    let list = entries(app, &app.palette.query);
    let n = list.len();
    if open {
        let (down, up, enter, esc) =
            ctx.input(|i| (i.key_pressed(Key::ArrowDown), i.key_pressed(Key::ArrowUp), i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        if down {
            app.palette.highlight = (app.palette.highlight + 1).min(n.saturating_sub(1));
        }
        if up {
            app.palette.highlight = app.palette.highlight.saturating_sub(1);
        }
        if esc {
            app.palette.open = false;
        }
        if enter && n > 0 {
            let a = list[app.palette.highlight.min(n - 1)].action.clone();
            app.palette.open = false;
            run(app, ctx, a);
            return;
        }
    }
    let mut picked: Option<Action> = None;
    egui::Area::new(id.with("panel")).order(Order::Foreground).fixed_pos(pos).show(ctx, |ui| {
        ui.multiply_opacity(t);
        if !open {
            ui.disable();
        }
        let frame = egui::Frame::new().fill(p.surface2).stroke(Stroke::new(1.0, p.line_strong)).corner_radius(cr(radius::R4)).shadow(Shadow {
            offset: [0, 20],
            blur: 48,
            spread: 0,
            color: p.shadow,
        });
        frame.show(ui, |ui| {
            ui.set_width(width);
            // Search line.
            let (r, _) = ui.allocate_exact_size(vec2(width, 54.0), Sense::hover());
            icons::paint(ui.painter(), "search", Rect::from_center_size(pos2(r.left() + space::S5 + 9.0, r.center().y), vec2(18.0, 18.0)), p.text3);
            let edit_rect = Rect::from_min_max(pos2(r.left() + space::S5 + 30.0, r.top()), pos2(r.right() - space::S5 - 40.0, r.bottom()));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(edit_rect));
            let before = app.palette.query.clone();
            let te = egui::TextEdit::singleline(&mut app.palette.query)
                .id(id.with("query"))
                .frame(egui::Frame::NONE)
                .hint_text(egui::RichText::new("Search profiles and commands").color(p.text3).font(theme::sans(font_size::LG)))
                .font(theme::sans(font_size::LG))
                .text_color(p.text)
                .align(egui::Align2::LEFT_CENTER)
                .min_size(edit_rect.size())
                .desired_width(edit_rect.width())
                .show(&mut child);
            te.response.response.clone().accessible_name("Search profiles and commands");
            if app.palette.just_opened {
                te.response.response.request_focus();
                app.palette.just_opened = false;
            }
            if app.palette.query != before {
                app.palette.highlight = 0;
            }
            ui.painter().text(pos2(r.right() - space::S5, r.center().y), Align2::RIGHT_CENTER, "Esc", theme::mono(font_size::XS), p.text3);
            ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(1.0, p.line));
            // Results.
            if list.is_empty() {
                let (r, _) = ui.allocate_exact_size(vec2(width, 64.0), Sense::hover());
                ui.painter().text(r.center(), Align2::CENTER_CENTER, "Nothing found", theme::sans(font_size::MD), p.text3);
                return;
            }
            egui::ScrollArea::vertical().max_height(380.0).auto_shrink([false, true]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space(space::S1);
                for (i, e) in list.iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(vec2(width, 40.0), Sense::click());
                    let row = r.shrink2(vec2(space::S2, 2.0));
                    let hl = i == app.palette.highlight;
                    resp.widget_info(|| {
                        let mut info = egui::WidgetInfo::labeled(egui::Role::Button, true, &e.title);
                        info.selected = Some(hl);
                        info
                    });
                    if hl || resp.hovered() {
                        ui.painter().rect_filled(row, cr(radius::R2), if hl { p.accent_soft } else { p.field });
                    }
                    if hl {
                        resp.scroll_to_me(None);
                    }
                    icons::paint(
                        ui.painter(),
                        e.icon,
                        Rect::from_center_size(pos2(row.left() + space::S3 + 8.0, row.center().y), vec2(16.0, 16.0)),
                        if hl { p.accent_hi } else { p.text2 },
                    );
                    let hint_w = if e.hint.is_empty() { 0.0 } else { w::text_width(ui, &e.hint, &theme::mono(font_size::XS)) + space::S4 };
                    paint_text_clipped(
                        ui,
                        pos2(row.left() + space::S3 + 28.0, row.center().y),
                        Align2::LEFT_CENTER,
                        &e.title,
                        theme::sans(font_size::MD),
                        p.text,
                        row.width() - 60.0 - hint_w,
                    );
                    if !e.hint.is_empty() {
                        ui.painter().text(
                            pos2(row.right() - space::S3, row.center().y),
                            Align2::RIGHT_CENTER,
                            &e.hint,
                            theme::mono(font_size::XS),
                            p.text3,
                        );
                    }
                    if resp.clicked() {
                        picked = Some(e.action.clone());
                    }
                    if resp.hovered() && ui.input(|i| i.pointer.delta().length() > 0.0) {
                        app.palette.highlight = i;
                    }
                }
                ui.add_space(space::S1);
            });
        });
    });
    if let Some(a) = picked {
        app.palette.open = false;
        run(app, ctx, a);
    }
    let _ = StrokeKind::Inside;
}

fn run(app: &mut App, ctx: &Context, a: Action) {
    match a {
        Action::Launch(id) => app.launch(&id),
        Action::Stop(id) => app.stop(&id),
        Action::Focus(id) => app.focus(&id),
        Action::Edit(id) => app.open_editor(&id, None),
        Action::NewProfile => app.open_new_profile(None),
        Action::Bulk => app.dialog = Some(Dialog::bulk(app, None)),
        Action::Import => app.dialog = Some(Dialog::import_proxies(None)),
        Action::AddProxy => app.dialog = Some(Dialog::add_proxy(None)),
        Action::GoProfiles => {
            app.view = View::Profiles;
            app.group_filter = None;
            app.touch();
        }
        Action::GoProxies => app.view = View::Proxies,
        Action::GoSettings => app.view = View::Settings,
        Action::StopAll => {
            let ids: Vec<String> = app.runs.iter().filter(|(_, r)| r.is_live()).map(|(k, _)| k.clone()).collect();
            for id in ids {
                app.stop(&id);
            }
        }
        Action::ToggleTheme => {
            let dark = app.theme(ctx) == fluid::Theme::Dark;
            app.settings.theme = if dark { guise_core::model::ThemePref::Light } else { guise_core::model::ThemePref::Dark };
            app.save_settings();
        }
    }
}
