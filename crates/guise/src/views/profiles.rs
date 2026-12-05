//! The profiles page: header, toolbar, table or grid, and empty states.

use egui::epaint::StrokeKind;
use egui::{Align, Align2, Id, Layout, Rect, Sense, Stroke, Ui, pos2, vec2};
use fluid::{duration, ease, font_size, height, radius, space};
use guise_core::ipc::RunState;
use guise_core::model::*;
use guise_core::{fingerprint, store::ClearKind};

use crate::app::{App, StatusFilter};
use crate::ui::icons;
use crate::ui::theme::{self, Tone, fade, mix};
use crate::ui::widgets::{self as w, Button, Field, cr, eased, menu_row, menu_separator, paint_avatar, paint_badge, paint_text_clipped, pal};
use crate::views::dialogs::{CloneDialog, Dialog};

pub fn fmt_ago(secs: i64) -> String {
    let d = guise_core::util::now() - secs;
    if secs <= 0 {
        return "Never".into();
    }
    match d {
        i64::MIN..=44 => "Just now".into(),
        45..=3599 => format!("{} min ago", (d / 60).max(1)),
        3600..=86_399 => format!("{} h ago", d / 3600),
        86_400..=172_799 => "Yesterday".into(),
        172_800..=604_799 => format!("{} days ago", d / 86_400),
        _ => {
            let local = secs + guise_core::util::local_utc_offset();
            let (y, m, day) = guise_core::util::civil_from_days(local.div_euclid(86_400));
            const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
            let (cy, _, _) = guise_core::util::civil_from_days((guise_core::util::now() + guise_core::util::local_utc_offset()).div_euclid(86_400));
            if y == cy { format!("{day} {}", MONTHS[(m - 1) as usize]) } else { format!("{day} {} {y}", MONTHS[(m - 1) as usize]) }
        }
    }
}

pub fn fmt_uptime(secs: i64) -> String {
    let d = (guise_core::util::now() - secs).max(0);
    if d < 60 {
        "<1m".into()
    } else if d < 3600 {
        format!("{}m", d / 60)
    } else if d < 86_400 {
        format!("{}h {}m", d / 3600, (d % 3600) / 60)
    } else {
        format!("{}d {}h", d / 86_400, (d % 86_400) / 3600)
    }
}

/// What a page shows for a profile's state: a label, its tone, whether it has a dot, and the
/// detail shown on hover.
pub struct Status {
    pub label: String,
    pub tone: Tone,
    pub dot: bool,
    /// In progress (starting or stopping): shown with a spinner.
    pub busy: bool,
    pub detail: Option<String>,
}

pub fn status(app: &App, id: &str) -> Status {
    let failed = |e: String| Status {
        label: if e.contains("crashed") { "Crashed".into() } else { "Failed".into() },
        tone: Tone::Danger,
        dot: true,
        busy: false,
        detail: Some(e),
    };
    let plain = |label: &str, tone: Tone, busy: bool| Status { label: label.into(), tone, dot: false, busy, detail: None };
    match app.run(id) {
        Some(r) => match r.state {
            RunState::Starting => plain("Starting", Tone::Info, true),
            RunState::Running => match &r.warning {
                Some(w) => Status { label: "Running".into(), tone: Tone::Warn, dot: true, busy: false, detail: Some(w.clone()) },
                None => Status { label: "Running".into(), tone: Tone::Ok, dot: true, busy: false, detail: None },
            },
            RunState::Stopping => plain("Stopping", Tone::Warn, true),
            RunState::Exited => match &r.error {
                Some(e) => failed(e.clone()),
                None => plain("Stopped", Tone::Neutral, false),
            },
        },
        None => match app.stats.get(id).and_then(|s| s.last_error.clone()) {
            Some(e) => failed(e),
            None => plain("Stopped", Tone::Neutral, false),
        },
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let p = pal();
    let full = ui.max_rect();
    let pad_x = app.metrics.pad + space::S1;
    let top = if cfg!(target_os = "macos") { 34.0 } else { space::S5 };
    let content = Rect::from_min_max(pos2(full.left() + pad_x, full.top() + top), pos2(full.right() - pad_x, full.bottom() - space::S5));
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(content).layout(Layout::top_down(Align::LEFT)));
    let ui = &mut ui;

    let group_name = app.group_name(&app.group_filter).map(|s| s.to_string());
    let title = group_name.clone().unwrap_or_else(|| "Profiles".into());
    let total_in_scope = app.profiles.iter().filter(|x| app.group_filter.is_none() || x.group == app.group_filter).count();
    let running_in_scope = app.profiles.iter().filter(|x| (app.group_filter.is_none() || x.group == app.group_filter) && app.is_live(&x.id)).count();

    // Header: title and the page's one primary action. The actions keep their place; the title
    // takes the room that is left and is cut short if it has to be.
    let row = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover()).0;
    let mut right = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(Layout::right_to_left(Align::Center)));
    {
        let ui = &mut right;
        // With no profiles yet the welcome card below has the one primary button.
        if !app.profiles.is_empty() {
            let new = ui.add(Button::primary("New profile").icon("plus"));
            if new.clicked() {
                app.open_new_profile(Some(new.rect));
            }
            new.on_hover_text(format!("{}N", crate::platform::cmd_key()));
            ui.add_space(space::S2);
        }
        // It belongs to "New profile": with no profiles yet, the welcome card offers both.
        if !app.profiles.is_empty() {
            let more = w::icon_button_sized(ui, "chevron-down", "More ways to create", height::MD, false);
            let menu_id = Id::unique("create-menu");
            w::menu(ui, menu_id, &more, 240.0, |ui| {
                if menu_row(ui, Some("layers"), "Create several…", Some(&format!("{}⇧N", crate::platform::cmd_key())), None, false, Tone::Neutral)
                    .clicked()
                {
                    app.dialog = Some(Dialog::bulk(app, Some(more.rect)));
                }
                if menu_row(ui, Some("download"), "Import proxies…", None, None, false, Tone::Neutral).clicked() {
                    app.dialog = Some(Dialog::import_proxies(Some(more.rect)));
                }
            });
            ui.add_space(space::S2);
        }
        let palette = ui.add(Button::ghost("").name("Find anything").icon("search"));
        if palette.clicked() {
            app.palette.toggle();
        }
        palette.on_hover_text(format!("Find anything  {}K", crate::platform::cmd_key()));
    }
    let actions_left = right.min_rect().left();
    let title_area = Rect::from_min_max(row.min, pos2((actions_left - space::S4).max(row.left()), row.max.y));
    let mut left = ui.new_child(egui::UiBuilder::new().max_rect(title_area).layout(Layout::left_to_right(Align::Center)));
    {
        let ui = &mut left;
        let group = app.group_filter.clone().and_then(|gid| app.groups.iter().find(|g| g.id == gid).map(|g| (gid, g.color)));
        if let Some((_, color)) = &group {
            let (r, _) = ui.allocate_exact_size(vec2(14.0, 40.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 6.0, p.tag(*color));
            ui.add_space(space::S2);
        }
        let font = theme::display(font_size::X2XL);
        let edit_w = if group.is_some() { 28.0 + space::S1 } else { 0.0 };
        let room = (ui.available_width() - edit_w).max(24.0);
        let width = w::text_width(ui, &title, &font).min(room);
        let (r, heading) = ui.allocate_exact_size(vec2(width, 40.0), Sense::hover());
        heading.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Heading, true, &title));
        w::paint_text_clipped(ui, pos2(r.left(), r.center().y), Align2::LEFT_CENTER, &title, font, p.text, room);
        if let Some((gid, _)) = group {
            // A group's own settings sit next to its name.
            ui.add_space(space::S1);
            let edit = w::icon_button(ui, "edit", "Edit group");
            if edit.clicked() {
                app.dialog = Some(Dialog::edit_group(app, &gid, Some(edit.rect)));
            }
        }
    }
    let sub = if total_in_scope == 0 {
        "No profiles yet".to_string()
    } else {
        format!("{} profile{}  \u{b7}  {} running", total_in_scope, if total_in_scope == 1 { "" } else { "s" }, running_in_scope)
    };
    w::label(ui, sub, theme::sans(font_size::MD), p.text2);
    ui.add_space(space::S5);

    // Problems with the data stay here until dismissed.
    let mut dismissed = None;
    for (i, (title, body)) in app.notices.iter().enumerate() {
        ui.horizontal_top(|ui| {
            let close_w = 28.0 + space::S2;
            ui.allocate_ui(vec2(ui.available_width() - close_w, 0.0), |ui| w::callout(ui, Tone::Warn, "alert", title, body));
            if w::icon_button(ui, "x", "Dismiss").clicked() {
                dismissed = Some(i);
            }
        });
        ui.add_space(space::S2);
    }
    if let Some(i) = dismissed {
        app.notices.remove(i);
    }

    if app.profiles.is_empty() {
        // It scrolls when the window is too short for all of it.
        egui::ScrollArea::vertical().id_salt("welcome").auto_shrink([false, false]).show(ui, |ui| welcome(app, ui));
        return;
    }

    toolbar(app, ui);
    ui.add_space(space::S3);

    let indices = app.visible_indices();
    if indices.is_empty() {
        w::card(ui, space::S6, |ui| {
            ui.set_width(ui.available_width());
            let q = app.search.trim().to_string();
            let (title, body, action) = if !q.is_empty() {
                (format!("Nothing matches “{q}”"), "Search looks at names, tags, notes, groups and proxy hosts.".to_string(), "Clear search")
            } else if let Some(g) = &group_name {
                (format!("{g} is empty"), "Create a profile here, or select profiles and choose More, then Move to group.".to_string(), "New profile")
            } else {
                ("No profiles here".to_string(), "Change the filter to see your other profiles.".to_string(), "Show all")
            };
            let icon = if group_name.is_some() && q.is_empty() { Some("plus") } else { None };
            if w::empty_state(ui, "search", &title, &body, Some(action), icon) {
                if !q.is_empty() {
                    app.search.clear();
                } else if group_name.is_some() {
                    app.open_new_profile(None);
                } else {
                    app.status_filter = StatusFilter::All;
                }
                app.touch();
            }
        });
        return;
    }

    match app.settings.layout {
        ProfilesLayout::Table => table(app, ui, &indices),
        ProfilesLayout::Grid => grid(app, ui, &indices),
    }
}

fn welcome(app: &mut App, ui: &mut Ui) {
    let p = pal();
    w::card(ui, space::S10, |ui| {
        ui.set_width(ui.available_width());
        ui.vertical_centered(|ui| {
            ui.add_space(space::S6);
            let (r, _) = ui.allocate_exact_size(vec2(72.0, 72.0), Sense::hover());
            crate::views::sidebar::logo(ui, r);
            ui.add_space(space::S6);
            // One accent-serif word in the headline.
            let mut job = egui::text::LayoutJob::default();
            let fmt = |font: egui::FontId, color| egui::TextFormat { font_id: font, color, ..Default::default() };
            job.append("Every profile is its own ", 0.0, fmt(theme::display(34.0), p.text));
            job.append("browser", 0.0, fmt(theme::serif(40.0), p.accent_hi));
            job.append(".", 0.0, fmt(theme::display(34.0), p.text));
            ui.label(job);
            ui.add_space(space::S3);
            ui.scope(|ui| {
                ui.set_max_width(520.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(
                            "Each profile keeps its own cookies, logins, extensions and history, has its own fingerprint, and can use its own proxy. Sites can't tell two profiles belong together.",
                        )
                        .font(theme::sans(font_size::LG))
                        .color(p.text2),
                    )
                    .wrap()
                    .halign(Align::Center)
                    .selectable(false),
                );
            });
            ui.add_space(space::S6);
            ui.horizontal(|ui| {
                let w_total = 160.0 + 190.0 + space::S3;
                ui.add_space(((ui.available_width() - w_total) / 2.0).max(0.0));
                let first = ui.add(Button::primary("Create a profile").icon("plus").size(w::Size::Lg).min_width(160.0));
                if first.clicked() {
                    app.open_new_profile(Some(first.rect));
                }
                ui.add_space(space::S3);
                let many = ui.add(Button::new("Create several").icon("layers").size(w::Size::Lg).min_width(190.0));
                if many.clicked() {
                    app.dialog = Some(Dialog::bulk(app, Some(many.rect)));
                }
            });
            ui.add_space(space::S5);
            let engine = if !app.engines_loaded {
                "Looking for installed browsers…".to_string()
            } else if let Some(e) = app.default_engine() {
                format!("Profiles open in {} from this computer.", e.label())
            } else {
                "No Chrome, Chromium, Edge or Brave found yet. Install one to start profiles.".to_string()
            };
            w::label(ui, engine, theme::sans(font_size::SM), p.text3);
            ui.add_space(space::S4);
        });
    });
}

fn toolbar(app: &mut App, ui: &mut Ui) {
    let running = app.profiles.iter().filter(|x| (app.group_filter.is_none() || x.group == app.group_filter) && app.is_live(&x.id)).count();
    let total = app.profiles.iter().filter(|x| app.group_filter.is_none() || x.group == app.group_filter).count();
    let chips = [(StatusFilter::All, "All", total), (StatusFilter::Running, "Running", running), (StatusFilter::Stopped, "Stopped", total - running)];
    let gap = ui.spacing().item_spacing.x;
    let chips_w: f32 = chips.iter().map(|(f, l, c)| w::chip_width(ui, l, Some(*c), app.status_filter == *f) + space::S1 + gap).sum();
    let controls_w = 150.0 + 62.0 + (height::MD - 4.0) + space::S2 * 2.0 + gap * 4.0;
    let avail = ui.available_width();
    // One row when everything fits; otherwise the filter chips move to a second row.
    let one_row = avail >= 240.0 + space::S3 + chips_w + space::S4 + controls_w;
    let search_w = if one_row { (avail * 0.3).clamp(240.0, 320.0) } else { (avail - controls_w - space::S4).max(160.0) };
    if !app.selection.is_empty() {
        bulk_bar(app, ui);
        // The bar is one row; keep the table where the two-row toolbar left it (its second row,
        // the gap above it, and the spacing after it).
        if !one_row {
            ui.add_space(space::S2 + height::SM + ui.spacing().item_spacing.y);
        }
        return;
    }
    ui.horizontal(|ui| {
        ui.set_height(height::MD);
        search_field(app, ui, search_w);
        if one_row {
            ui.add_space(space::S3);
            filter_chips(app, ui, &chips);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| view_controls(app, ui));
    });
    if !one_row {
        ui.add_space(space::S2);
        ui.horizontal(|ui| {
            ui.set_height(height::SM);
            filter_chips(app, ui, &chips);
        });
    }
}

fn search_field(app: &mut App, ui: &mut Ui, width: f32) {
    let before = app.search.clone();
    let out = Field::new(&mut app.search).hint("Search profiles").icon("search").width(width).id(Id::unique("profile-search")).limit(200).show(ui);
    if app.focus_search {
        out.response.request_focus();
        app.focus_search = false;
    }
    if app.search != before {
        app.touch();
    }
}

fn filter_chips(app: &mut App, ui: &mut Ui, chips: &[(StatusFilter, &str, usize)]) {
    for (f, label, count) in chips {
        if w::chip(ui, label, app.status_filter == *f, Some(*count)).clicked() {
            app.status_filter = *f;
            app.touch();
        }
        ui.add_space(space::S1);
    }
}

fn view_controls(app: &mut App, ui: &mut Ui) {
    let cols = w::icon_button_sized(ui, "sliders", "Columns", height::MD - 4.0, false);
    w::menu(ui, Id::unique("columns-menu"), &cols, 210.0, |ui| {
        let c = &mut app.settings.columns;
        let mut changed = false;
        for (label, v) in [
            ("Status", &mut c.status),
            ("Group", &mut c.group),
            ("Proxy", &mut c.proxy),
            ("Identity", &mut c.identity),
            ("Tags", &mut c.tags),
            ("Last opened", &mut c.last_opened),
            ("Created", &mut c.created),
        ] {
            if menu_row(ui, None, label, None, Some(*v), false, Tone::Neutral).clicked() {
                *v = !*v;
                changed = true;
            }
        }
        // Say which chosen columns the window is too narrow for, instead of ticking them silently.
        let width = ui.ctx().data(|d| d.get_temp::<f32>(Id::unique("profiles-table-width"))).unwrap_or(f32::MAX);
        let c = &app.settings.columns;
        let hidden: Vec<&str> = [
            ("Group", c.group, 900.0),
            ("Proxy", c.proxy, 760.0),
            ("Identity", c.identity, 1060.0),
            ("Tags", c.tags, 1180.0),
            ("Last opened", c.last_opened, 680.0),
            ("Created", c.created, 1240.0),
        ]
        .into_iter()
        .filter(|(_, on, min)| *on && width <= *min)
        .map(|(l, _, _)| l)
        .collect();
        if app.settings.layout == ProfilesLayout::Table && !hidden.is_empty() {
            menu_separator(ui);
            ui.add_space(space::S1);
            ui.horizontal(|ui| {
                ui.add_space(space::S2 + 2.0);
                w::wrapped(ui, format!("Shown when the window is wider: {}.", hidden.join(", ")), theme::sans(font_size::SM), pal().text3);
            });
            ui.add_space(space::S1);
        }
        if changed {
            app.save_settings();
            w::popup_set(ui.ctx(), Id::unique("columns-menu"), true);
        }
    });
    ui.add_space(space::S2);
    let mut layout = app.settings.layout;
    if w::segmented_icons(ui, "layout", &mut layout, &[(ProfilesLayout::Table, "Table"), (ProfilesLayout::Grid, "Cards")], &["list", "grid"])
        .changed()
    {
        app.settings.layout = layout;
        app.save_settings();
    }
    ui.add_space(space::S2);
    let mut sort = app.settings.sort;
    let options = vec![
        (SortKey::LastOpened, "Last opened".to_string()),
        (SortKey::Name, "Name".to_string()),
        (SortKey::Created, "Date created".to_string()),
        (SortKey::Status, "Running first".to_string()),
    ];
    if w::select(ui, "sort", "Sort by", &mut sort, &options, 150.0).changed() {
        app.settings.sort = sort;
        app.settings.sort_desc = !matches!(sort, SortKey::Name);
        app.save_settings();
    }
}

/// Width of a small button, as `Button` lays it out.
fn small_button_width(ui: &Ui, label: &str, icon: bool, trailing: bool) -> f32 {
    let text_w = if label.is_empty() { 0.0 } else { w::text_width(ui, label, &theme::medium(font_size::SM)) };
    let mut content = text_w;
    if icon {
        content += 14.0 + if text_w > 0.0 { space::S2 } else { 0.0 };
    }
    if trailing {
        content += 14.0 + space::S2;
    }
    content + 2.0 * if label.is_empty() { (height::SM - 14.0) / 2.0 } else { space::S3 }
}

fn bulk_bar(app: &mut App, ui: &mut Ui) {
    let p = pal();
    let ids: Vec<String> = app.selection.iter().cloned().collect();
    let n = ids.len();
    let any_live = ids.iter().any(|i| app.is_live(i));
    let any_stopped = ids.iter().any(|i| !app.is_live(i));
    let width = ui.available_width();
    // Labels stay on as long as they fit: first the less common actions fold into "More", then
    // (in very narrow windows) the main ones lose their words but keep their names and tooltips.
    let gap = ui.spacing().item_spacing.x;
    let count = format!("{n} selected");
    let fixed = 32.0 + w::text_width(ui, &count, &theme::medium(font_size::MD)) + space::S4 + 24.0 + gap * 4.0;
    let main: f32 = [("Launch", false), ("Stop", false), ("Delete", false)].iter().map(|(l, t)| small_button_width(ui, l, true, *t) + gap).sum();
    let extra: f32 = [("Move to group", true), ("Assign proxies", false), ("Open a page", false)]
        .iter()
        .map(|(l, t)| small_button_width(ui, l, true, *t) + gap)
        .sum();
    let more_w = small_button_width(ui, "More", true, true) + gap;
    let (labels, fold) = if fixed + main + extra <= width {
        (true, false)
    } else if fixed + main + more_w <= width {
        (true, true)
    } else {
        (false, true)
    };
    let label = |text: &'static str| if labels { text } else { "" };
    egui::Frame::new().fill(p.accent_soft).corner_radius(cr(radius::R2)).inner_margin(egui::Margin::symmetric(6, 4)).show(ui, |ui| {
        ui.set_width(width - 12.0);
        ui.horizontal(|ui| {
            ui.set_height(height::MD - 8.0);
            if w::icon_button(ui, "x", "Clear selection").clicked() {
                app.selection.clear();
            }
            w::label(ui, count.clone(), theme::medium(font_size::MD), p.text);
            ui.add_space(space::S4);
            if ui.add(Button::new(label("Launch")).name("Launch").icon("play").small().enabled(any_stopped)).on_hover_text("Launch").clicked() {
                app.launch_many(ids.clone());
            }
            if ui.add(Button::new(label("Stop")).name("Stop").icon("power").small().enabled(any_live)).on_hover_text("Stop").clicked() {
                for id in &ids {
                    app.stop(id);
                }
            }
            let group_rows = |app: &mut App, ui: &mut Ui, anchor: Rect| {
                // An empty icon slot keeps it in line with the groups under it.
                if menu_row(ui, Some(""), "No group", None, None, false, Tone::Neutral).clicked() {
                    move_to_group(app, &ids, None);
                }
                let groups: Vec<(String, String)> = app.groups.iter().map(|g| (g.id.clone(), g.name.clone())).collect();
                for (gid, name) in groups {
                    if menu_row(ui, Some("folder"), &name, None, None, false, Tone::Neutral).clicked() {
                        move_to_group(app, &ids, Some(gid));
                    }
                }
                if menu_row(ui, Some("plus"), "New group…", None, None, false, Tone::Neutral).clicked() {
                    app.dialog = Some(Dialog::new_group(app, Some(anchor), ids.clone()));
                }
            };
            if fold {
                let more = if labels {
                    ui.add(Button::new("More").icon("more").trailing("chevron-down").small())
                } else {
                    ui.add(Button::new("").name("More actions").icon("more").small()).on_hover_text("More actions")
                };
                let anchor = more.rect;
                w::menu(ui, Id::unique("bulk-more-menu"), &more, 240.0, |ui| {
                    if menu_row(ui, Some("globe"), "Assign proxies…", None, None, false, Tone::Neutral).clicked() {
                        app.dialog = Some(Dialog::assign_proxies(ids.clone()));
                    }
                    if menu_row(ui, Some("external"), "Open a page in each…", None, None, false, Tone::Neutral).clicked() {
                        app.dialog = Some(Dialog::OpenPage { ids: ids.clone(), url: String::new() });
                    }
                    menu_separator(ui);
                    w::section_label(ui, "Move to group");
                    group_rows(app, ui, anchor);
                });
            } else {
                let group_btn = ui.add(Button::new("Move to group").icon("folder").trailing("chevron-down").small());
                let anchor = group_btn.rect;
                w::menu(ui, Id::unique("bulk-group-menu"), &group_btn, 220.0, |ui| group_rows(app, ui, anchor));
                if ui.add(Button::new("Assign proxies").icon("globe").small()).clicked() {
                    app.dialog = Some(Dialog::assign_proxies(ids.clone()));
                }
                if ui.add(Button::new("Open a page").icon("external").small()).on_hover_text("Open a page in each").clicked() {
                    app.dialog = Some(Dialog::OpenPage { ids: ids.clone(), url: String::new() });
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let del = ui.add(Button::danger(label("Delete")).name("Delete").icon("trash").small()).on_hover_text("Delete");
                if del.clicked() {
                    app.dialog = Some(Dialog::ConfirmDelete { ids: ids.clone(), origin: Some(del.rect) });
                }
            });
        });
    });
}

fn move_to_group(app: &mut App, ids: &[String], group: Option<String>) {
    for id in ids {
        if let Some(mut p) = app.profile(id).cloned() {
            p.group = group.clone();
            let _ = app.save_profile(p);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Col {
    Check,
    Name,
    Status,
    Group,
    Proxy,
    Identity,
    Tags,
    Last,
    Created,
    Actions,
}

fn columns(app: &App, width: f32) -> Vec<(Col, f32)> {
    let c = &app.settings.columns;
    let mut cols: Vec<(Col, f32)> = vec![(Col::Check, 36.0), (Col::Name, 0.0)];
    if c.status {
        cols.push((Col::Status, 136.0));
    }
    if c.group && width > 900.0 && !app.groups.is_empty() {
        cols.push((Col::Group, 124.0));
    }
    if c.proxy && width > 760.0 {
        cols.push((Col::Proxy, 200.0));
    }
    if c.identity && width > 1060.0 {
        cols.push((Col::Identity, 0.0));
    }
    if c.tags && width > 1180.0 {
        cols.push((Col::Tags, 150.0));
    }
    if c.last_opened && width > 680.0 {
        cols.push((Col::Last, 104.0));
    }
    if c.created && width > 1240.0 {
        cols.push((Col::Created, 104.0));
    }
    cols.push((Col::Actions, 124.0));
    let fixed: f32 = cols.iter().map(|(_, w)| *w).sum();
    let flex_count = cols.iter().filter(|(_, w)| *w == 0.0).count().max(1) as f32;
    let flex = ((width - fixed) / flex_count).max(150.0);
    let has_identity = cols.iter().any(|(c, _)| *c == Col::Identity);
    cols.iter_mut().for_each(|(c, w)| {
        if *w == 0.0 {
            *w = if has_identity && *c == Col::Name {
                flex * 1.1
            } else if *c == Col::Identity {
                flex * 0.9
            } else {
                flex
            };
        }
    });
    cols
}

fn table(app: &mut App, ui: &mut Ui, indices: &[usize]) {
    let p = pal();
    let row_h = app.metrics.row;
    let avail = ui.available_rect_before_wrap();
    let card = Rect::from_min_max(avail.min, pos2(ui.max_rect().right(), ui.max_rect().bottom()));
    ui.painter().rect(card, cr(radius::R3), p.surface1, Stroke::new(1.0, p.line), StrokeKind::Inside);
    let inner = card.shrink2(vec2(space::S2, 0.0));
    let cols = columns(app, inner.width());
    ui.ctx().data_mut(|d| d.insert_temp(Id::unique("profiles-table-width"), inner.width()));

    // Header.
    let header = Rect::from_min_size(inner.min, vec2(inner.width(), 40.0));
    let mut x = header.left();
    let visible_ids: Vec<String> = indices.iter().map(|i| app.profiles[*i].id.clone()).collect();
    let all_selected = !visible_ids.is_empty() && visible_ids.iter().all(|i| app.selection.contains(i));
    let some_selected = visible_ids.iter().any(|i| app.selection.contains(i));
    for (col, wdt) in &cols {
        let cell = Rect::from_min_size(pos2(x, header.top()), vec2(*wdt, header.height()));
        let (title, sort) = match col {
            Col::Check => ("", None),
            Col::Name => ("Name", Some(SortKey::Name)),
            Col::Status => ("Status", Some(SortKey::Status)),
            Col::Group => ("Group", None),
            Col::Proxy => ("Proxy", None),
            Col::Identity => ("Identity", None),
            Col::Tags => ("Tags", None),
            Col::Last => ("Last opened", Some(SortKey::LastOpened)),
            Col::Created => ("Created", Some(SortKey::Created)),
            Col::Actions => ("", None),
        };
        if *col == Col::Check {
            let b = Rect::from_center_size(cell.center(), vec2(18.0, 18.0));
            let resp = ui.interact(b.expand(4.0), Id::unique("check-all"), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, all_selected, "Select all profiles"));
            w::paint_check(ui, resp.id, b, all_selected, resp.hovered(), resp.has_focus(), some_selected && !all_selected);
            if resp.clicked() {
                if all_selected {
                    app.selection.clear();
                } else {
                    app.selection.extend(visible_ids.iter().cloned());
                }
            }
            resp.on_hover_text(if all_selected { "Clear selection" } else { "Select all" });
        } else if !title.is_empty() {
            let active = sort == Some(app.settings.sort);
            let font = theme::medium(font_size::XS);
            let mut job = egui::text::LayoutJob::default();
            job.append(
                &title.to_uppercase(),
                0.0,
                egui::TextFormat { font_id: font, color: if active { p.text2 } else { p.text3 }, extra_letter_spacing: 0.6, ..Default::default() },
            );
            let galley = ui.painter().layout_job(job);
            let tw = galley.size().x;
            let tpos = pos2(cell.left() + space::S2, cell.center().y - galley.size().y / 2.0);
            if let Some(key) = sort {
                let resp = ui.interact(
                    Rect::from_min_size(pos2(cell.left(), cell.top() + 8.0), vec2(tw + space::S2 * 2.0 + 14.0, 24.0)),
                    Id::unique(("sort", title)),
                    Sense::click(),
                );
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Sort by {}", title.to_lowercase())));
                if resp.has_focus() {
                    ui.painter().rect_stroke(resp.rect.expand(1.0), cr(radius::R1 + 1.0), Stroke::new(2.0, p.accent_ring), StrokeKind::Outside);
                }
                if resp.hovered() {
                    ui.painter().rect_filled(resp.rect, cr(radius::R1), p.field);
                }
                if resp.clicked() {
                    if app.settings.sort == key {
                        app.settings.sort_desc = !app.settings.sort_desc;
                    } else {
                        app.settings.sort = key;
                        app.settings.sort_desc = key != SortKey::Name;
                    }
                    app.save_settings();
                }
                if active {
                    let ic = Rect::from_center_size(pos2(tpos.x + tw + 9.0, cell.center().y), vec2(12.0, 12.0));
                    icons::paint(ui.painter(), if app.settings.sort_desc { "arrow-down" } else { "arrow-up" }, ic, p.text2);
                }
            }
            ui.painter().galley(tpos, galley, p.text3);
        }
        x += wdt;
    }
    ui.painter().hline(card.x_range(), header.bottom(), Stroke::new(1.0, p.line));

    // Rows.
    let body = Rect::from_min_max(pos2(card.left(), header.bottom() + 1.0), pos2(card.right(), card.bottom() - 1.0));
    let mut body_ui = ui.new_child(egui::UiBuilder::new().max_rect(body).layout(Layout::top_down(Align::LEFT)));
    body_ui.set_clip_rect(body);
    body_ui.spacing_mut().item_spacing.y = 0.0;
    let mut actions: Vec<RowAction> = Vec::new();
    egui::ScrollArea::vertical().id_salt("profiles-table").auto_shrink([false, false]).show_rows(&mut body_ui, row_h, indices.len(), |ui, range| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        for vis in range {
            let i = indices[vis];
            let profile = app.profiles[i].clone();
            ui.push_id(&profile.id, |ui| {
                let row_rect = ui.allocate_exact_size(vec2(body.width(), row_h), Sense::hover()).0;
                row(app, ui, &profile, row_rect.shrink2(vec2(space::S2, 0.0)), &cols, vis + 1 < indices.len(), &mut actions);
            });
        }
    });
    for a in actions {
        apply(app, ui, a);
    }
    ui.allocate_rect(card, Sense::hover());
}

enum RowAction {
    Select { id: String, toggle: bool, range: bool },
    Launch(String),
    Stop(String),
    Focus(String),
    Edit(String, Rect),
    Menu(String, Rect),
}

fn row(app: &mut App, ui: &mut Ui, profile: &Profile, rect: Rect, cols: &[(Col, f32)], divider: bool, actions: &mut Vec<RowAction>) {
    let p = pal();
    let id = profile.id.clone();
    let resp = ui.interact(rect, ui.scope_id().with("row"), Sense::click());
    let selected = app.selection.contains(&id);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Row, true, selected, &profile.name));
    let hover = eased(ui.ctx(), resp.id.with("h"), resp.hovered(), ease::ENTER, duration::D2);
    let painter = ui.painter().clone();
    if selected {
        painter.rect_filled(rect.shrink2(vec2(0.0, 2.0)), cr(radius::R2), p.accent_soft);
    } else if hover > 0.0 {
        painter.rect_filled(rect.shrink2(vec2(0.0, 2.0)), cr(radius::R2), fade(p.field, hover));
    }
    if divider && !selected {
        painter.hline(rect.shrink2(vec2(space::S2, 0.0)).x_range(), rect.bottom() - 0.5, Stroke::new(1.0, fade(p.line, 0.8)));
    }
    let run = app.run(&id).cloned();
    let live = run.as_ref().is_some_and(|r| r.is_live());
    let compact = app.settings.density == Density::Compact;
    let mut x = rect.left();
    for (col, wdt) in cols {
        let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(*wdt, rect.height()));
        let cy = cell.center().y;
        match col {
            Col::Check => {
                let b = Rect::from_center_size(cell.center(), vec2(18.0, 18.0));
                let c = ui.interact(b.expand(5.0), ui.scope_id().with("check"), Sense::click());
                c.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, selected, format!("Select {}", profile.name)));
                if selected || hover > 0.05 || !app.selection.is_empty() || c.has_focus() {
                    w::paint_check(ui, c.id, b, selected, c.hovered(), c.has_focus(), false);
                }
                if c.clicked() {
                    actions.push(RowAction::Select { id: id.clone(), toggle: true, range: ui.input(|i| i.modifiers.shift) });
                }
            }
            Col::Name => {
                let av = if compact { 26.0 } else { 34.0 };
                let a = Rect::from_min_size(pos2(cell.left() + space::S1, cy - av / 2.0), vec2(av, av));
                paint_avatar(ui, a, &profile.name, p.tag(profile.color));
                if live {
                    let dot = pos2(a.right() - 1.0, a.bottom() - 1.0);
                    painter.circle_filled(dot, 5.0, p.surface1);
                    painter.circle_filled(dot, 3.5, p.ok);
                }
                let tx = a.right() + space::S3;
                let max = cell.right() - tx - space::S2;
                let name_font = theme::medium(font_size::MD);
                let mut secondary = Vec::new();
                if !profile.tags.is_empty() && !app.settings.columns.tags {
                    secondary.push(profile.tags.iter().map(|t| format!("#{t}")).collect::<Vec<_>>().join(" "));
                }
                if !profile.notes.trim().is_empty() {
                    secondary.push(profile.notes.lines().next().unwrap_or("").to_string());
                }
                // Pinned profiles carry a pin after the name, as on the cards.
                let pin_w = if profile.pinned { 18.0 } else { 0.0 };
                let name_y = if compact || secondary.is_empty() { cy } else { cy - 9.0 };
                let name_w = paint_text_clipped(ui, pos2(tx, name_y), Align2::LEFT_CENTER, &profile.name, name_font, p.text, max - pin_w);
                if profile.pinned {
                    let pin = Rect::from_center_size(pos2(tx + name_w + 11.0, name_y), vec2(13.0, 13.0));
                    icons::paint(&painter, "pin", pin, p.text3);
                    ui.interact(pin.expand(2.0), ui.scope_id().with("pinned"), Sense::hover()).on_hover_text("Pinned");
                }
                if !(compact || secondary.is_empty()) {
                    paint_text_clipped(
                        ui,
                        pos2(tx, cy + 10.0),
                        Align2::LEFT_CENTER,
                        &secondary.join(" · "),
                        theme::sans(font_size::SM),
                        p.text3,
                        max,
                    );
                }
            }
            Col::Status => {
                let st = status(app, &id);
                let (label, tone, dot) = (st.label.clone(), st.tone, st.dot);
                let bw = w::badge_width(ui, &label, dot || tone == Tone::Info);
                let br = Rect::from_min_size(pos2(cell.left() + space::S2, cy - 11.0), vec2(bw, 22.0));
                if st.busy {
                    paint_badge(ui, br, &label, tone, false);
                    w::spinner_at(ui, pos2(br.right() + 12.0, cy), 5.0, p.tone(tone).0);
                } else if tone == Tone::Warn {
                    // Running, with a problem that lasts (the proxy stopped working, say).
                    paint_badge(ui, br, &label, tone, true);
                    icons::paint(&painter, "alert", Rect::from_center_size(pos2(br.right() + 12.0, cy), vec2(14.0, 14.0)), p.warn);
                    let hr = ui.interact(
                        br.union(Rect::from_center_size(pos2(br.right() + 12.0, cy), vec2(16.0, 16.0))),
                        ui.scope_id().with("warn"),
                        Sense::hover(),
                    );
                    hr.on_hover_text(st.detail.clone().unwrap_or_default());
                } else if tone == Tone::Neutral {
                    painter.text(pos2(cell.left() + space::S2, cy), Align2::LEFT_CENTER, label, theme::sans(font_size::SM), p.text3);
                } else {
                    paint_badge(ui, br, &label, tone, dot);
                    if tone == Tone::Ok
                        && let Some(r) = &run
                        && r.started_at > 0
                        && cell.width() - bw > 50.0
                    {
                        painter.text(
                            pos2(br.right() + space::S2, cy),
                            Align2::LEFT_CENTER,
                            fmt_uptime(r.started_at),
                            theme::mono(font_size::XS),
                            p.text3,
                        );
                    }
                    if tone == Tone::Danger {
                        let err = run
                            .as_ref()
                            .and_then(|r| r.error.clone())
                            .or_else(|| app.stats.get(&id).and_then(|s| s.last_error.clone()))
                            .unwrap_or_default();
                        let hr = ui.interact(br, ui.scope_id().with("err"), Sense::hover());
                        hr.on_hover_text(err);
                    }
                }
            }
            Col::Group => {
                if let Some(g) = profile.group.as_ref().and_then(|g| app.groups.iter().find(|x| &x.id == g)) {
                    painter.circle_filled(pos2(cell.left() + space::S2 + 4.0, cy), 4.0, p.tag(g.color));
                    paint_text_clipped(
                        ui,
                        pos2(cell.left() + space::S2 + 14.0, cy),
                        Align2::LEFT_CENTER,
                        &g.name,
                        theme::sans(font_size::SM),
                        p.text2,
                        cell.width() - 30.0,
                    );
                } else {
                    painter.text(pos2(cell.left() + space::S2, cy), Align2::LEFT_CENTER, "No group", theme::sans(font_size::SM), p.text3);
                }
            }
            Col::Proxy => {
                let (text, saved_label) = match &profile.proxy {
                    ProxySetting::Direct => (None, None),
                    ProxySetting::Saved { id: pid } => {
                        let sp = app.proxies.iter().find(|s| &s.id == pid);
                        (sp.map(|s| format!("{}:{}", s.config.host, s.config.port)), sp.map(|s| s.label.clone()).filter(|l| !l.is_empty()))
                    }
                    ProxySetting::Custom(c) => (Some(format!("{}:{}", c.host, c.port)), None),
                };
                match text {
                    None => {
                        painter.text(pos2(cell.left() + space::S2, cy), Align2::LEFT_CENTER, "No proxy", theme::sans(font_size::SM), p.text3);
                    }
                    Some(t) => {
                        let mut tx = cell.left() + space::S2;
                        if let Some(g) = app.profile_geo(profile)
                            && !g.country_code.is_empty()
                        {
                            let cc = g.country_code.to_uppercase();
                            let cw = w::text_width(ui, &cc, &theme::mono(font_size::XS)) + 10.0;
                            let r = Rect::from_min_size(pos2(tx, cy - 10.0), vec2(cw, 20.0));
                            painter.rect_filled(r, cr(radius::R1 - 1.0), p.field_hi);
                            painter.text(r.center(), Align2::CENTER_CENTER, cc, theme::mono(font_size::XS), p.text2);
                            tx += cw + space::S2;
                            let hr = ui.interact(r, ui.scope_id().with("geo"), Sense::hover());
                            let place =
                                [g.city.as_str(), g.country.as_str()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(", ");
                            hr.on_hover_text(format!("Exits in {place}\n{}  {}", g.ip, g.timezone));
                        }
                        // A saved proxy's name reads as text; a bare address as an address.
                        let (shown, font) = match saved_label {
                            Some(l) => (l, theme::sans(font_size::SM)),
                            None => (t, theme::mono(font_size::SM)),
                        };
                        paint_text_clipped(ui, pos2(tx, cy), Align2::LEFT_CENTER, &shown, font, p.text2, cell.right() - tx - space::S2);
                    }
                }
            }
            Col::Identity => {
                let s = fingerprint::summary(&profile.fingerprint, &app.facts);
                paint_text_clipped(
                    ui,
                    pos2(cell.left() + space::S2, cy),
                    Align2::LEFT_CENTER,
                    &s,
                    theme::sans(font_size::SM),
                    p.text2,
                    cell.width() - space::S4,
                );
            }
            Col::Tags => {
                let s = profile.tags.iter().map(|t| format!("#{t}")).collect::<Vec<_>>().join(" ");
                paint_text_clipped(
                    ui,
                    pos2(cell.left() + space::S2, cy),
                    Align2::LEFT_CENTER,
                    if s.is_empty() { "—" } else { &s },
                    theme::sans(font_size::SM),
                    p.text3,
                    cell.width() - space::S4,
                );
            }
            Col::Last => {
                let t = app.stats.get(&id).map(|s| s.last_opened_at).unwrap_or(0);
                painter.text(pos2(cell.left() + space::S2, cy), Align2::LEFT_CENTER, fmt_ago(t), theme::sans(font_size::SM), p.text3);
            }
            Col::Created => {
                painter.text(
                    pos2(cell.left() + space::S2, cy),
                    Align2::LEFT_CENTER,
                    fmt_ago(profile.created_at),
                    theme::sans(font_size::SM),
                    p.text3,
                );
            }
            Col::Actions => {
                let more_r = Rect::from_center_size(pos2(cell.right() - 16.0, cy), vec2(28.0, 28.0));
                let main_r = Rect::from_min_max(pos2(cell.left() + space::S1, cy - 14.0), pos2(more_r.left() - space::S1, cy + 14.0));
                let state = run.as_ref().map(|r| r.state);
                let main = match state {
                    Some(RunState::Running) => ui.put(main_r, Button::new("Stop").icon("power").small().full_width()),
                    Some(RunState::Starting) => ui.put(main_r, Button::new("Stop").icon("power").small().full_width()),
                    Some(RunState::Stopping) => ui.put(main_r, Button::new("Stopping").small().full_width().loading(true)),
                    _ => ui.put(main_r, Button::new("Launch").icon("play").small().full_width()),
                };
                let verb = match state {
                    Some(RunState::Running) | Some(RunState::Starting) => "Stop",
                    Some(RunState::Stopping) => "Stopping",
                    _ => "Launch",
                };
                let main = main.accessible_name(format!("{verb} {}", profile.name));
                if main.clicked() {
                    match state {
                        Some(RunState::Running) | Some(RunState::Starting) => actions.push(RowAction::Stop(id.clone())),
                        Some(RunState::Stopping) => {}
                        _ => actions.push(RowAction::Launch(id.clone())),
                    }
                }
                let more = ui.put(more_r, MoreButton).accessible_name(format!("More actions for {}", profile.name));
                if more.clicked() {
                    actions.push(RowAction::Menu(id.clone(), more.rect));
                }
            }
        }
        x += wdt;
    }
    if resp.clicked() {
        let m = ui.input(|i| i.modifiers);
        actions.push(RowAction::Select { id: id.clone(), toggle: m.command, range: m.shift });
    }
    if resp.double_clicked() {
        if app.settings.launch_on_double_click {
            if live {
                actions.push(RowAction::Focus(id.clone()));
            } else {
                actions.push(RowAction::Launch(id.clone()));
            }
        } else {
            actions.push(RowAction::Edit(id.clone(), rect));
        }
    }
    if resp.secondary_clicked() {
        let pos = resp.interact_pointer_pos().unwrap_or(rect.center());
        actions.push(RowAction::Menu(id.clone(), Rect::from_min_size(pos, vec2(1.0, 1.0))));
    }
    row_menu(app, ui, profile);
}

struct MoreButton;
impl egui::Widget for MoreButton {
    fn ui(self, ui: &mut Ui) -> egui::Response {
        w::icon_button(ui, "more", "More actions")
    }
}

fn row_menu_id(id: &str) -> Id {
    Id::unique(("row-menu", id))
}

fn row_menu(app: &mut App, ui: &mut Ui, profile: &Profile) {
    let id = row_menu_id(&profile.id);
    if !w::popup_is_open(ui.ctx(), id) && !ui.ctx().animate_bool_with_time(id.with("anim"), false, 0.0).eq(&0.0) {
        // still fading out
    }
    let anchor = ui.ctx().data(|d| d.get_temp::<Rect>(id.with("anchor"))).unwrap_or(Rect::NOTHING);
    let pid = profile.id.clone();
    let live = app.is_live(&pid);
    let running = app.run(&pid).is_some_and(|r| r.state == RunState::Running);
    let picked = w::popup(ui.ctx(), id, anchor, 270.0, |ui| {
        let mut act: Option<&'static str> = None;
        if running {
            if menu_row(ui, Some("maximize"), "Show window", None, None, false, Tone::Neutral).clicked() {
                act = Some("focus");
            }
            if menu_row(ui, Some("power"), "Stop", None, None, false, Tone::Neutral).clicked() {
                act = Some("stop");
            }
        } else if !live && menu_row(ui, Some("play"), "Launch", None, None, false, Tone::Neutral).clicked() {
            act = Some("launch");
        }
        if menu_row(ui, Some("external"), "Open a page…", None, None, false, Tone::Neutral).clicked() {
            act = Some("open-page");
        }
        if menu_row(ui, Some("edit"), "Edit", None, None, false, Tone::Neutral).clicked() {
            act = Some("edit");
        }
        if menu_row(ui, Some("layers"), "Duplicate…", None, None, false, Tone::Neutral).clicked() {
            act = Some("clone");
        }
        if menu_row(ui, Some("pin"), if profile.pinned { "Unpin" } else { "Pin to top" }, None, None, false, Tone::Neutral).clicked() {
            act = Some("pin");
        }
        menu_separator(ui);
        if menu_row(ui, Some("folder"), "Show data folder", None, None, false, Tone::Neutral).clicked() {
            act = Some("reveal");
        }
        if menu_row(ui, Some("copy"), "Copy profile ID", None, None, false, Tone::Neutral).clicked() {
            act = Some("copy-id");
        }
        ui.add_enabled_ui(!live, |ui| {
            if menu_row(ui, Some("refresh"), "Clear cookies and site data…", None, None, false, Tone::Neutral).clicked() {
                act = Some("clear-cookies");
            }
            if menu_row(ui, Some("clock"), "Clear history…", None, None, false, Tone::Neutral).clicked() {
                act = Some("clear-history");
            }
            if menu_row(ui, Some("database"), "Clear cache", None, None, false, Tone::Neutral).clicked() {
                act = Some("clear-cache");
            }
        });
        menu_separator(ui);
        ui.add_enabled_ui(!live, |ui| {
            if menu_row(ui, Some("trash"), "Delete…", None, None, false, Tone::Danger).clicked() {
                act = Some("delete");
            }
        });
        act
    })
    .flatten();
    if let Some(a) = picked {
        w::popup_set(ui.ctx(), id, false);
        let ctx = ui.ctx().clone();
        match a {
            "focus" => app.focus(&pid),
            "stop" => app.stop(&pid),
            "launch" => app.launch(&pid),
            "edit" => app.open_editor(&pid, Some(anchor)),
            "open-page" => app.dialog = Some(Dialog::OpenPage { ids: vec![pid.clone()], url: String::new() }),
            "clone" => app.dialog = Some(Dialog::Clone(CloneDialog::new(profile, Some(anchor)))),
            "pin" => {
                let mut np = profile.clone();
                np.pinned = !np.pinned;
                let _ = app.save_profile(np);
            }
            "reveal" => crate::platform::reveal(&app.store.dir.browser_dir(&pid)),
            "copy-id" => {
                ctx.copy_text(pid.clone());
                app.toast(&ctx, Tone::Ok, "Copied", format!("Profile ID {pid}"));
            }
            "clear-cookies" => app.dialog = Some(Dialog::ConfirmClear { id: pid.clone(), kind: ClearKind::Cookies, origin: Some(anchor) }),
            "clear-history" => app.dialog = Some(Dialog::ConfirmClear { id: pid.clone(), kind: ClearKind::History, origin: Some(anchor) }),
            "clear-cache" => match app.store.clear_browser_data(&pid, ClearKind::Cache) {
                Ok(()) => app.toast(&ctx, Tone::Ok, "Cache cleared", profile.name.clone()),
                Err(e) => app.toast(&ctx, Tone::Danger, "Couldn't clear the cache", e.to_string()),
            },
            "delete" => app.dialog = Some(Dialog::ConfirmDelete { ids: vec![pid.clone()], origin: Some(anchor) }),
            _ => {}
        }
    }
}

fn apply(app: &mut App, ui: &mut Ui, a: RowAction) {
    match a {
        RowAction::Select { id, toggle, range } => {
            if range && let Some(anchor) = app.anchor.clone() {
                let ids = app.visible_ids();
                let (a, b) = (ids.iter().position(|x| *x == anchor), ids.iter().position(|x| *x == id));
                if let (Some(a), Some(b)) = (a, b) {
                    let (lo, hi) = (a.min(b), a.max(b));
                    app.selection.extend(ids[lo..=hi].iter().cloned());
                    return;
                }
            }
            if toggle {
                if !app.selection.remove(&id) {
                    app.selection.insert(id.clone());
                }
            } else if app.selection.len() == 1 && app.selection.contains(&id) {
                app.selection.clear();
            } else {
                app.selection.clear();
                app.selection.insert(id.clone());
            }
            app.anchor = Some(id);
        }
        RowAction::Launch(id) => app.launch(&id),
        RowAction::Stop(id) => {
            if app.settings.confirm_stop {
                app.dialog = Some(Dialog::ConfirmStop { ids: vec![id] });
            } else {
                app.stop(&id);
            }
        }
        RowAction::Focus(id) => app.focus(&id),
        RowAction::Edit(id, r) => app.open_editor(&id, Some(r)),
        RowAction::Menu(id, r) => {
            let mid = row_menu_id(&id);
            ui.ctx().data_mut(|d| d.insert_temp(mid.with("anchor"), r));
            let open = w::popup_is_open(ui.ctx(), mid);
            w::popup_set(ui.ctx(), mid, !open);
        }
    }
}

fn grid(app: &mut App, ui: &mut Ui, indices: &[usize]) {
    let p = pal();
    let avail = ui.available_rect_before_wrap();
    let avail = Rect::from_min_max(avail.min, pos2(ui.max_rect().right(), ui.max_rect().bottom()));
    let min_w = 268.0;
    let gap = space::S3;
    let cols = ((avail.width() + gap) / (min_w + gap)).floor().max(1.0) as usize;
    let card_w = (avail.width() - gap * (cols as f32 - 1.0)) / cols as f32;
    let card_h = 176.0;
    let rows = indices.len().div_ceil(cols);
    let mut actions = Vec::new();
    // show_rows measures rows with the spacing in effect when it is called.
    ui.spacing_mut().item_spacing.y = 0.0;
    egui::ScrollArea::vertical().id_salt("profiles-grid").auto_shrink([false, false]).show_rows(ui, card_h + gap, rows, |ui, range| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        for r in range {
            let (row_rect, _) = ui.allocate_exact_size(vec2(avail.width(), card_h + gap), Sense::hover());
            for c in 0..cols {
                let k = r * cols + c;
                if k >= indices.len() {
                    break;
                }
                let profile = app.profiles[indices[k]].clone();
                let rect = Rect::from_min_size(pos2(row_rect.left() + c as f32 * (card_w + gap), row_rect.top()), vec2(card_w, card_h));
                ui.push_id(&profile.id, |ui| grid_card(app, ui, &profile, rect, &mut actions));
            }
        }
    });
    for a in actions {
        apply(app, ui, a);
    }
    let _ = p;
}

fn grid_card(app: &mut App, ui: &mut Ui, profile: &Profile, rect: Rect, actions: &mut Vec<RowAction>) {
    let p = pal();
    let id = profile.id.clone();
    let resp = ui.interact(rect, ui.scope_id().with("card"), Sense::click());
    let selected = app.selection.contains(&id);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, selected, &profile.name));
    let hover = eased(ui.ctx(), resp.id.with("h"), resp.hovered(), ease::ENTER, duration::D2);
    let painter = ui.painter().clone();
    painter.rect(
        rect,
        cr(radius::R3),
        mix(p.surface1, p.surface2, hover * 0.6),
        Stroke::new(1.0, if selected { p.accent } else { mix(p.line, p.line_strong, hover) }),
        StrokeKind::Inside,
    );
    let pad = space::S4;
    let a = Rect::from_min_size(rect.min + vec2(pad, pad), vec2(40.0, 40.0));
    paint_avatar(ui, a, &profile.name, p.tag(profile.color));
    let st = status(app, &id);
    let (label, tone, dot) = (st.label.clone(), st.tone, st.dot);
    let bw = if tone == Tone::Neutral { w::text_width(ui, &label, &theme::sans(font_size::SM)) } else { w::badge_width(ui, &label, dot) };
    let br = Rect::from_min_size(pos2(rect.right() - pad - bw, rect.top() + pad + 9.0), vec2(bw, 22.0));
    if tone == Tone::Neutral {
        // Stopped reads as plain text, as in the table.
        painter.text(pos2(br.right(), br.center().y), Align2::RIGHT_CENTER, &label, theme::sans(font_size::SM), p.text3);
    } else {
        paint_badge(ui, br, &label, tone, dot && !st.busy);
        if st.busy {
            // Starting or stopping: the same spinner as in the table.
            w::spinner_at(ui, pos2(br.left() - 12.0, br.center().y), 5.0, p.tone(tone).0);
        }
        if let Some(d) = st.detail.clone() {
            ui.interact(br, ui.scope_id().with("status"), Sense::hover()).on_hover_text(d);
        }
    }
    let tx = a.right() + space::S3;
    let pin_w = if profile.pinned { 18.0 } else { 0.0 };
    let max = rect.right() - pad - bw - space::S2 - tx - pin_w;
    let name_w = paint_text_clipped(ui, pos2(tx, a.top() + 10.0), Align2::LEFT_CENTER, &profile.name, theme::medium(font_size::MD), p.text, max);
    if profile.pinned {
        let pin = Rect::from_center_size(pos2(tx + name_w + 11.0, a.top() + 10.0), vec2(13.0, 13.0));
        icons::paint(&painter, "pin", pin, p.text3);
        ui.interact(pin.expand(2.0), ui.scope_id().with("pinned"), Sense::hover()).on_hover_text("Pinned");
    }
    // The group as in the table: a coloured dot and its name.
    match profile.group.as_ref().and_then(|g| app.groups.iter().find(|x| &x.id == g)) {
        Some(g) => {
            painter.circle_filled(pos2(tx + 4.0, a.top() + 30.0), 4.0, p.tag(g.color));
            paint_text_clipped(ui, pos2(tx + 14.0, a.top() + 30.0), Align2::LEFT_CENTER, &g.name, theme::sans(font_size::SM), p.text2, max - 14.0);
        }
        None => {
            paint_text_clipped(ui, pos2(tx, a.top() + 30.0), Align2::LEFT_CENTER, "No group", theme::sans(font_size::SM), p.text3, max);
        }
    }
    let proxy = match &profile.proxy {
        ProxySetting::Direct => "No proxy".to_string(),
        ProxySetting::Saved { id: pid } => app
            .proxies
            .iter()
            .find(|s| &s.id == pid)
            .map(|s| if s.label.is_empty() { s.config.display() } else { s.label.clone() })
            .unwrap_or_else(|| "Missing proxy".into()),
        ProxySetting::Custom(c) => format!("{}:{}", c.host, c.port),
    };
    let geo = app.profile_geo(profile).map(|g| g.country_code.to_uppercase()).filter(|c| !c.is_empty());
    let y = a.bottom() + space::S4;
    icons::paint(&painter, "globe", Rect::from_min_size(pos2(rect.left() + pad, y), vec2(14.0, 14.0)), p.text3);
    // The proxy as in the table: the exit country as a small chip, then the proxy's name.
    let mut px = rect.left() + pad + 20.0;
    if let Some(cc) = geo {
        let cw = w::text_width(ui, &cc, &theme::mono(font_size::XS)) + 10.0;
        let chip = Rect::from_min_size(pos2(px, y + 7.0 - 10.0), vec2(cw, 20.0));
        painter.rect_filled(chip, cr(radius::R1 - 1.0), p.field_hi);
        painter.text(chip.center(), Align2::CENTER_CENTER, cc, theme::mono(font_size::XS), p.text2);
        px += cw + space::S2;
    }
    paint_text_clipped(ui, pos2(px, y + 7.0), Align2::LEFT_CENTER, &proxy, theme::sans(font_size::SM), p.text2, rect.right() - pad - px);
    icons::paint(&painter, "cpu", Rect::from_min_size(pos2(rect.left() + pad, y + 22.0), vec2(14.0, 14.0)), p.text3);
    let summary = fingerprint::summary(&profile.fingerprint, &app.facts);
    paint_text_clipped(
        ui,
        pos2(rect.left() + pad + 20.0, y + 29.0),
        Align2::LEFT_CENTER,
        &summary,
        theme::sans(font_size::SM),
        p.text2,
        rect.width() - pad * 2.0 - 20.0,
    );
    let btn_y = rect.bottom() - pad - height::SM;
    let more_r = Rect::from_min_size(pos2(rect.right() - pad - 28.0, btn_y), vec2(28.0, 28.0));
    let main_r = Rect::from_min_max(pos2(rect.left() + pad, btn_y), pos2(more_r.left() - space::S2, btn_y + height::SM));
    let state = app.run(&id).map(|r| r.state);
    let main = match state {
        Some(RunState::Running) | Some(RunState::Starting) => ui.put(main_r, Button::new("Stop").icon("power").small().full_width()),
        Some(RunState::Stopping) => ui.put(main_r, Button::new("Stopping").small().full_width().loading(true)),
        _ => ui.put(main_r, Button::new("Launch").icon("play").small().full_width()),
    };
    let verb = match state {
        Some(RunState::Running) | Some(RunState::Starting) => "Stop",
        Some(RunState::Stopping) => "Stopping",
        _ => "Launch",
    };
    let main = main.accessible_name(format!("{verb} {}", profile.name));
    if main.clicked() {
        match state {
            Some(RunState::Running) | Some(RunState::Starting) => actions.push(RowAction::Stop(id.clone())),
            Some(RunState::Stopping) => {}
            _ => actions.push(RowAction::Launch(id.clone())),
        }
    }
    let more = ui.put(more_r, MoreButton).accessible_name(format!("More actions for {}", profile.name));
    if more.clicked() {
        actions.push(RowAction::Menu(id.clone(), more.rect));
    }
    if resp.clicked() {
        let m = ui.input(|i| i.modifiers);
        actions.push(RowAction::Select { id: id.clone(), toggle: m.command, range: m.shift });
    }
    if resp.double_clicked() {
        actions.push(if app.settings.launch_on_double_click { RowAction::Launch(id.clone()) } else { RowAction::Edit(id.clone(), rect) });
    }
    if resp.secondary_clicked() {
        let pos = resp.interact_pointer_pos().unwrap_or(rect.center());
        actions.push(RowAction::Menu(id.clone(), Rect::from_min_size(pos, vec2(1.0, 1.0))));
    }
    row_menu(app, ui, profile);
}
