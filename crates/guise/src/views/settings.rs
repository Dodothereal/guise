//! Settings: a section list and one form column. Every change applies and saves immediately.

use egui::epaint::StrokeKind;
use egui::{Align, Align2, Layout, Rect, Sense, Stroke, Ui, pos2, vec2};
use fluid::{duration, ease, font_size, height, radius, space};
use guise_core::model::*;

use crate::app::App;
use crate::ui::icons;
use crate::ui::theme::{self, Tone, accent_swatch, fade, mix};
use crate::ui::widgets::{self as w, Button, Field, cr, eased, pal};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Appearance,
    Browser,
    NewProfiles,
    Behavior,
    Network,
    Data,
    Shortcuts,
    About,
}

const SECTIONS: [(Section, &str, &str); 8] = [
    (Section::Appearance, "droplet", "Appearance"),
    (Section::Browser, "compass", "Browser"),
    (Section::NewProfiles, "user", "New profiles"),
    (Section::Behavior, "pointer", "Behaviour"),
    (Section::Network, "globe", "Network"),
    (Section::Data, "database", "Data and storage"),
    (Section::Shortcuts, "command", "Shortcuts"),
    (Section::About, "info", "About"),
];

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
        w::label(ui, "Settings", theme::display(font_size::X2XL), p.text);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let t = (app.now - app.saved_at) as f32;
            let fresh = t < 3.0;
            let label = "All changes saved";
            let tw = w::text_width(ui, label, &theme::sans(font_size::SM));
            let (r, _) = ui.allocate_exact_size(vec2(tw + 22.0, 20.0), Sense::hover());
            icons::paint(
                ui.painter(),
                "check",
                Rect::from_center_size(pos2(r.left() + 7.0, r.center().y), vec2(14.0, 14.0)),
                if fresh { p.ok } else { p.text3 },
            );
            ui.painter().text(
                pos2(r.right(), r.center().y),
                Align2::RIGHT_CENTER,
                label,
                theme::sans(font_size::SM),
                if fresh { p.text2 } else { p.text3 },
            );
            if fresh {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
            }
        });
    });
    w::label(ui, "Applied right away and kept for next time.", theme::sans(font_size::MD), p.text2);
    ui.add_space(space::S5);

    let area = ui.available_rect_before_wrap();
    let nav_w = if area.width() < 760.0 { 170.0 } else { 210.0 };
    let nav = Rect::from_min_size(area.min, vec2(nav_w, area.height()));
    let form = Rect::from_min_max(pos2(nav.right() + space::S8, area.top()), area.max);
    // Section list.
    let mut nav_ui = ui.new_child(egui::UiBuilder::new().max_rect(nav).layout(Layout::top_down(Align::LEFT)));
    nav_ui.spacing_mut().item_spacing.y = 2.0;
    // The highlight slides to the chosen section, like the sidebar's.
    let row_h = 36.0;
    let step = row_h + 2.0;
    let index = SECTIONS.iter().position(|(s, _, _)| *s == app.settings_section).unwrap_or(0) as f32;
    let target = nav.top() + index * step;
    let hl_y = if w::reduced_motion() { target } else { w::sprung(ui.ctx(), egui::Id::unique("settings-nav-hl"), target, fluid::spring::SMOOTH) };
    let hl = Rect::from_min_size(pos2(nav.left(), hl_y), vec2(nav_w, row_h));
    nav_ui.painter().rect(hl, cr(radius::R2), if p.is_dark() { p.surface2 } else { p.surface1 }, Stroke::new(1.0, p.line), StrokeKind::Inside);
    for (s, icon, label) in SECTIONS {
        let (r, resp) = nav_ui.allocate_exact_size(vec2(nav_w, row_h), Sense::click());
        let selected = app.settings_section == s;
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, label));
        let hover = eased(nav_ui.ctx(), resp.id.with("h"), resp.hovered() && !selected, ease::ENTER, duration::D2);
        if hover > 0.0 {
            nav_ui.painter().rect_filled(r, cr(radius::R2), fade(p.field, hover));
        }
        if resp.has_focus() {
            nav_ui.painter().rect_stroke(r.shrink(1.0), cr(radius::R2), Stroke::new(2.0, p.accent_ring), StrokeKind::Inside);
        }
        icons::paint(
            nav_ui.painter(),
            icon,
            Rect::from_center_size(pos2(r.left() + space::S3 + 8.0, r.center().y), vec2(16.0, 16.0)),
            if selected { p.accent_hi } else { p.text3 },
        );
        nav_ui.painter().text(
            pos2(r.left() + space::S3 + 26.0, r.center().y),
            Align2::LEFT_CENTER,
            label,
            theme::medium(font_size::MD),
            if selected { p.text } else { mix(p.text2, p.text, hover) },
        );
        if resp.clicked() {
            app.settings_section = s;
        }
    }
    // Form column.
    let mut f_ui = ui.new_child(egui::UiBuilder::new().max_rect(form).layout(Layout::top_down(Align::LEFT)));
    egui::ScrollArea::vertical().id_salt(("settings", app.settings_section as u8)).auto_shrink([false, false]).show(&mut f_ui, |ui| {
        let width = ui.available_width().min(580.0);
        ui.set_width(width);
        ui.spacing_mut().item_spacing = vec2(space::S2, space::S2);
        let before = app.settings.clone();
        match app.settings_section {
            Section::Appearance => appearance(app, ui),
            Section::Browser => browser(app, ui),
            Section::NewProfiles => new_profiles(app, ui),
            Section::Behavior => behavior(app, ui),
            Section::Network => network(app, ui),
            Section::Data => data(app, ui),
            Section::Shortcuts => shortcuts(ui),
            Section::About => about(app, ui),
        }
        ui.add_space(space::S10);
        if app.settings != before {
            if app.settings.ui_scale != before.ui_scale {
                ui.ctx().set_zoom_factor(app.effective_zoom(ui.ctx()));
            }
            app.save_settings();
        }
    });
    ui.allocate_rect(area, Sense::hover());
}

fn title(ui: &mut Ui, text: &str, description: &str) {
    let p = pal();
    w::label(ui, text, theme::display(font_size::XL), p.text);
    if !description.is_empty() {
        w::wrapped(ui, description, theme::sans(font_size::MD), p.text2);
    }
    ui.add_space(space::S4);
}

fn group(ui: &mut Ui, text: &str) {
    ui.add_space(space::S5);
    w::section_label(ui, text);
    ui.add_space(space::S1);
}

fn note(ui: &mut Ui, text: &str) {
    let p = pal();
    w::wrapped(ui, text, theme::sans(font_size::SM), p.text3);
}

fn appearance(app: &mut App, ui: &mut Ui) {
    let p = pal();
    title(ui, "Appearance", "Make Guise look the way you like. Every combination stays easy to read.");
    group(ui, "Theme");
    w::segmented_ex(
        ui,
        "theme",
        &mut app.settings.theme,
        &[(ThemePref::System, "System"), (ThemePref::Dark, "Dark"), (ThemePref::Light, "Light")],
        Some(&["cpu", "moon", "sun"]),
        false,
    );
    group(ui, "Accent colour");
    let theme_now = p.theme;
    let colors: Vec<egui::Color32> = AccentPref::ALL.iter().map(|a| accent_swatch(*a, theme_now)).collect();
    let names: Vec<&str> = AccentPref::ALL.iter().map(|a| a.label()).collect();
    let mut idx = AccentPref::ALL.iter().position(|a| *a == app.settings.accent).unwrap_or(0) as u8;
    if w::swatches(ui, &mut idx, &colors, Some(&names)).changed() {
        app.settings.accent = AccentPref::ALL[idx as usize];
    }
    note(ui, app.settings.accent.label());
    group(ui, "Density");
    w::segmented(ui, "density", &mut app.settings.density, &[(Density::Comfortable, "Comfortable"), (Density::Compact, "Compact")]);
    note(ui, "Compact fits more profiles on screen.");
    group(ui, "Interface size");
    let mut pct = (app.settings.ui_scale * 100.0).round() as u32;
    let options: Vec<(u32, String)> = [80u32, 90, 100, 110, 125, 140, 160].iter().map(|v| (*v, format!("{v}%"))).collect();
    if w::select(ui, "ui-scale", "Interface scale", &mut pct, &options, 140.0).changed() {
        app.settings.ui_scale = pct as f32 / 100.0;
    }
    let shown = (app.effective_zoom(ui.ctx()) * 100.0).round() as u32;
    if shown < pct {
        note(ui, &format!("Shown at {shown}% so that everything fits this window. Make the window larger to use {pct}%."));
    }
    group(ui, "Motion");
    w::segmented(
        ui,
        "motion",
        &mut app.settings.motion,
        &[(MotionPref::System, "System"), (MotionPref::Full, "Full"), (MotionPref::Reduced, "Reduced")],
    );
    note(ui, "Reduced makes every change instant. System follows your computer's accessibility setting.");
    group(ui, "Profiles page");
    w::segmented_ex(
        ui,
        "layout",
        &mut app.settings.layout,
        &[(ProfilesLayout::Table, "Table"), (ProfilesLayout::Grid, "Cards")],
        Some(&["list", "grid"]),
        false,
    );
    ui.add_space(space::S2);
    let c = &mut app.settings.columns;
    ui.horizontal_wrapped(|ui| {
        for (label, v) in [
            ("Status", &mut c.status),
            ("Group", &mut c.group),
            ("Proxy", &mut c.proxy),
            ("Identity", &mut c.identity),
            ("Tags", &mut c.tags),
            ("Last opened", &mut c.last_opened),
            ("Created", &mut c.created),
        ] {
            w::checkbox(ui, v, label);
            ui.add_space(space::S3);
        }
    });
    note(ui, "Columns that don't fit the window hide themselves.");
}

fn browser(app: &mut App, ui: &mut Ui) {
    let p = pal();
    title(ui, "Browser", "Profiles run in a Chromium-based browser installed on this computer.");
    group(ui, "Default browser");
    let mut options: Vec<(Option<String>, String)> = vec![(
        None,
        format!("Best available ({})", guise_core::engine::choose(None, &app.engines).map(|e| e.label()).unwrap_or_else(|| "none found".into())),
    )];
    options.extend(
        app.engines.iter().map(|e| (Some(e.path.to_string_lossy().to_string()), format!("{} {}", e.name, e.version.clone().unwrap_or_default()))),
    );
    if let Some(cur) = &app.settings.default_engine
        && !options.iter().any(|(k, _)| k.as_ref() == Some(cur))
    {
        options.push((Some(cur.clone()), cur.clone()));
    }
    w::select(ui, "default-engine", "Default browser", &mut app.settings.default_engine, &options, ui.available_width());
    ui.add_space(space::S3);
    group(ui, "Found on this computer");
    if !app.engines_loaded {
        note(ui, "Looking…");
    } else if app.engines.is_empty() {
        w::callout(ui, Tone::Warn, "alert", "No browser found", "Install Google Chrome, Chromium, Microsoft Edge or Brave, then choose Look again.");
    } else {
        for e in app.engines.clone() {
            w::card(ui, space::S3, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                    icons::paint(ui.painter(), "compass", r, p.text2);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        w::label(ui, format!("{} {}", e.name, e.version.clone().unwrap_or_default()), theme::medium(font_size::MD), p.text);
                        w::paint_text_clipped(
                            ui,
                            ui.cursor().min + vec2(0.0, 7.0),
                            Align2::LEFT_CENTER,
                            &e.path.to_string_lossy(),
                            theme::mono(font_size::XS),
                            p.text3,
                            ui.available_width() - 20.0,
                        );
                        ui.add_space(14.0);
                    });
                });
            });
        }
    }
    ui.add_space(space::S2);
    if ui.add(Button::new("Look again").icon("refresh").small()).clicked() {
        app.engines_loaded = false;
        app.bg.send(crate::bg::Cmd::DetectEngines);
    }
    group(ui, "A browser somewhere else");
    let id = egui::Id::unique("custom-engine");
    let mut path: String = ui.ctx().data(|d| d.get_temp::<String>(id)).unwrap_or_default();
    let out = Field::new(&mut path).hint(if cfg!(windows) { r"C:\Path\to\chrome.exe" } else { "/path/to/chrome" }).mono().show(ui);
    let valid = std::path::Path::new(path.trim()).is_file();
    ui.horizontal(|ui| {
        if ui.add(Button::new("Use this browser").small().enabled(valid)).clicked() || (out.submitted && valid) {
            app.settings.default_engine = Some(path.trim().to_string());
            path.clear();
        }
        if !path.trim().is_empty() && !valid {
            w::label(ui, "No file at this path.", theme::sans(font_size::SM), p.warn);
        }
    });
    ui.ctx().data_mut(|d| d.insert_temp(id, path));
    group(ui, "Graphics");
    let text = match app.facts.renderer.as_deref() {
        Some(r) => {
            format!("This computer has {}. Automatic graphics in profiles pick models of the same make.", guise_core::fingerprint::short_gpu(r))
        }
        None => {
            "This computer's graphics are detected the first time a profile starts. Automatic graphics in profiles then pick models of the same make."
                .into()
        }
    };
    note(ui, &text);
    group(ui, "Switches for every profile");
    let id = egui::Id::unique("global-args");
    let mut text: String = ui.ctx().data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| app.settings.global_args.join("\n"));
    let out = Field::new(&mut text).hint("--disable-features=Translate").multiline(3).mono().show(ui);
    if out.response.lost_focus() || out.response.changed() {
        app.settings.global_args = text.lines().map(|l| l.trim().to_string()).filter(|l| l.starts_with("--")).collect();
    }
    ui.ctx().data_mut(|d| d.insert_temp(id, text));
    note(ui, "One per line, each starting with --. Applied when a profile starts.");
}

fn new_profiles(app: &mut App, ui: &mut Ui) {
    title(ui, "New profiles", "What a new profile starts with. Every value can be changed per profile later.");
    let d = &mut app.settings.new_profile;
    group(ui, "On start");
    let mut mode = match d.startup {
        Startup::Restore => 0u8,
        Startup::NewTab => 1,
        Startup::Urls(_) => 1,
    };
    if w::segmented(ui, "np-start", &mut mode, &[(0, "Restore last session"), (1, "New tab")]).changed() {
        d.startup = if mode == 0 { Startup::Restore } else { Startup::NewTab };
    }
    group(ui, "Operating system");
    let options: Vec<(OsChoice, String)> = OsChoice::ALL
        .iter()
        .map(|o| (*o, if *o == OsChoice::Host { "This computer (recommended)".to_string() } else { o.label().to_string() }))
        .collect();
    w::select(ui, "np-os", "Operating system", &mut d.os, &options, ui.available_width());
    group(ui, "Identity");
    w::switch_row(ui, &mut d.canvas_noise, "Canvas noise", "");
    w::switch_row(ui, &mut d.webgl_noise, "WebGL noise", "");
    w::switch_row(ui, &mut d.audio_noise, "Audio noise", "");
    w::switch_row(ui, &mut d.rects_noise, "Element and text size noise", "");
    w::switch_row(
        ui,
        &mut d.randomize_screen,
        "Give each profile its own screen size",
        "A common size at least as large as this computer's screen, so windows always fit. CSS media queries agree with it.",
    );
    w::switch_row(ui, &mut d.do_not_track, "Send Do Not Track", "");
    group(ui, "Location");
    w::switch_row(ui, &mut d.ui_language, "Browser menus in the profile's language", "");
    group(ui, "Windows");
    w::switch_row(ui, &mut d.mark_windows, "Name profile windows", "Shows the profile's name in its browser window title.");
    group(ui, "WebRTC");
    let options: Vec<(WebRtcPolicy, String)> = [WebRtcPolicy::Auto, WebRtcPolicy::ProxyOnly, WebRtcPolicy::PublicOnly, WebRtcPolicy::Default]
        .iter()
        .map(|x| (*x, x.label().to_string()))
        .collect();
    w::select(ui, "np-webrtc", "WebRTC", &mut d.webrtc, &options, ui.available_width());
}

fn behavior(app: &mut App, ui: &mut Ui) {
    title(ui, "Behaviour", "How Guise reacts when you start and stop profiles.");
    let s = &mut app.settings;
    w::switch_row(ui, &mut s.launch_on_double_click, "Double-click starts a profile", "Off: double-click opens its settings.");
    w::switch_row(ui, &mut s.minimize_on_launch, "Minimise Guise when a profile starts", "Keeps the browser window in front.");
    w::switch_row(ui, &mut s.confirm_stop, "Ask before stopping a profile", "");
    group(ui, "Starting many at once");
    let mut n = s.bulk_concurrency as u32;
    if w::stepper(ui, "bulk", "Profiles started at a time", &mut n, 1..=12, 1, " at a time").changed() {
        s.bulk_concurrency = n as u8;
    }
    note(ui, "When you start several profiles, this many open at the same time; the rest wait their turn.");
    group(ui, "Closing Guise");
    note(ui, "Profiles keep running when you close this window. Open Guise again to see and stop them.");
}

fn network(app: &mut App, ui: &mut Ui) {
    title(ui, "Network", "How Guise finds out where a proxy is.");
    group(ui, "Location look-up");
    let options: Vec<(GeoProvider, String)> = [GeoProvider::Auto, GeoProvider::IpWhoIs, GeoProvider::IpInfo, GeoProvider::IpApiCo, GeoProvider::Off]
        .iter()
        .map(|g| (*g, g.label().to_string()))
        .collect();
    w::select(ui, "geo-provider", "Location look-up", &mut app.settings.geo_provider, &options, ui.available_width());
    note(
        ui,
        "Used to match a profile's time zone and language to its proxy, and by the Check buttons. The request goes through the proxy itself. Off means automatic time zone and language follow this computer.",
    );
    ui.add_space(space::S3);
    let key = guise_core::util::hash64(b"settings-my-ip");
    if ui.add(Button::new("Check this computer's IP").icon("globe").small()).clicked() {
        app.check_proxy(key, None);
    }
    crate::views::editor::check_result(app, ui, key);
}

fn data(app: &mut App, ui: &mut Ui) {
    let p = pal();
    title(ui, "Data and storage", "Everything Guise keeps is in one folder on this computer.");
    group(ui, "Data folder");
    let dir = app.store.dir.root().to_path_buf();
    w::card(ui, space::S3, |ui| {
        ui.set_width(ui.available_width());
        w::paint_text_clipped(
            ui,
            ui.cursor().min + vec2(0.0, 9.0),
            Align2::LEFT_CENTER,
            &dir.to_string_lossy(),
            theme::mono(font_size::SM),
            p.text2,
            ui.available_width(),
        );
        ui.add_space(18.0);
    });
    ui.horizontal(|ui| {
        if ui.add(Button::new("Show folder").icon("folder").small()).clicked() {
            crate::platform::open(&dir.to_string_lossy());
        }
        if ui.add(Button::new("Show logs").icon("file").small()).clicked() {
            crate::platform::open(&app.store.dir.logs_dir().to_string_lossy());
        }
    });
    note(ui, "To use another folder, start Guise with GUISE_DATA_DIR set to it, or with --data-dir.");
    group(ui, "Space used");
    // The size of the whole profiles folder arrives as the size of profile "".
    match app.sizes.get("") {
        Some(b) => {
            w::label(ui, format!("{} for {} profiles", guise_core::util::format_bytes(*b), app.profiles.len()), theme::sans(font_size::MD), p.text2);
        }
        None => {
            if ui.add(Button::new("Measure").icon("database").small()).clicked() {
                app.bg.send(crate::bg::Cmd::Size { id: String::new() });
            }
        }
    }
    group(ui, "Privacy");
    note(
        ui,
        "Guise sends nothing about you anywhere. The only network requests it makes itself are the location look-ups above and, if allowed, one check for new versions.",
    );
}

fn shortcuts(ui: &mut Ui) {
    let p = pal();
    title(ui, "Shortcuts", "");
    let cmd = crate::platform::cmd_key();
    let rows: Vec<(String, &str)> = vec![
        (format!("{cmd}K"), "Find anything, run any command"),
        (format!("{cmd}N"), "New profile"),
        (format!("{cmd}⇧N"), "Create several profiles"),
        (format!("{cmd}F"), "Search profiles"),
        (format!("{cmd}1  {cmd}2  {cmd}3"), "Profiles, Proxies, Settings"),
        (format!("{cmd},"), "Settings"),
        (format!("{cmd}A"), "Select all profiles"),
        ("Enter".to_string(), "Start the selected profiles"),
        (if cfg!(target_os = "macos") { format!("{cmd}⌫") } else { "Delete".to_string() }, "Delete the selected profiles"),
        ("Esc".to_string(), "Close, or clear the selection"),
        (format!("{cmd}Enter"), "Save in the profile editor"),
    ];
    for (keys, what) in rows {
        ui.horizontal(|ui| {
            ui.set_height(32.0);
            let (r, _) = ui.allocate_exact_size(vec2(170.0, 24.0), Sense::hover());
            let mut x = r.left();
            for k in keys.split("  ") {
                let tw = w::text_width(ui, k, &theme::mono(font_size::XS)) + 12.0;
                let kr = Rect::from_min_size(pos2(x, r.center().y - 11.0), vec2(tw.max(24.0), 22.0));
                ui.painter().rect(kr, cr(radius::R1 - 1.0), p.field, Stroke::new(1.0, p.line_strong), StrokeKind::Inside);
                ui.painter().text(kr.center(), Align2::CENTER_CENTER, k, theme::mono(font_size::XS), p.text2);
                x += kr.width() + space::S1;
            }
            w::label(ui, what, theme::sans(font_size::MD), p.text);
        });
    }
}

fn about(app: &mut App, ui: &mut Ui) {
    let p = pal();
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(52.0, 52.0), Sense::hover());
        crate::views::sidebar::logo(ui, r);
        ui.add_space(space::S3);
        ui.vertical(|ui| {
            w::label(ui, "Guise", theme::display(font_size::X2XL), p.text);
            w::label(ui, format!("Version {}", guise_core::VERSION), theme::mono(font_size::SM), p.text3);
        });
    });
    ui.add_space(space::S4);
    w::wrapped(
        ui,
        "Isolated, persistent browser profiles, each with its own fingerprint and proxy. Free and open source under the MIT licence.",
        theme::sans(font_size::MD),
        p.text2,
    );
    group(ui, "Updates");
    w::switch_row(
        ui,
        &mut app.settings.check_updates,
        "Check for new versions",
        "Once a day, Guise asks GitHub for the latest release. Nothing is downloaded or installed by itself.",
    );
    ui.horizontal(|ui| {
        if ui.add(Button::new("Check now").icon("refresh").small()).clicked() {
            app.update_status = Some("Checking…".into());
            app.bg.send(crate::bg::Cmd::CheckUpdate);
        }
        if let Some(s) = &app.update_status {
            w::label(ui, s, theme::sans(font_size::SM), p.text2);
        }
    });
    if let Some((tag, url)) = app.update.clone()
        && ui.add(Button::primary(&format!("Download {}", tag.trim_start_matches('v'))).icon("download")).clicked()
    {
        crate::platform::open(&url);
    }
    group(ui, "Links");
    ui.horizontal_wrapped(|ui| {
        if ui.add(Button::new("Source code").icon("code").small()).clicked() {
            crate::platform::open(&format!("https://github.com/{}", guise_core::REPOSITORY));
        }
        if ui.add(Button::new("Releases").icon("download").small()).clicked() {
            crate::platform::open(&format!("https://github.com/{}/releases", guise_core::REPOSITORY));
        }
        if ui.add(Button::new("Report a problem").icon("bug").small()).clicked() {
            crate::platform::open(&format!("https://github.com/{}/issues/new", guise_core::REPOSITORY));
        }
    });
    group(ui, "Credits");
    note(
        ui,
        "Design: the Fluid design system. Type: Instrument Sans, Bricolage Grotesque, Geist Mono and Instrument Serif (SIL Open Font License). Built with Rust and egui.",
    );
    let _ = height::MD;
}
