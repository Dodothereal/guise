//! The profile editor: a drawer with one tab per part of a profile.

use std::collections::HashMap;

use egui::{Align, Align2, Context, Id, Layout, Rect, Sense, Stroke, Ui, pos2, vec2};
use fluid::{font_size, height, space};
use guise_core::model::*;
use guise_core::{fingerprint, geo, proxy, store::ClearKind};

use crate::app::{App, Check};
use crate::ui::overlay;
use crate::ui::theme::{self, Tone};
use crate::ui::widgets::{self as w, Button, Field, paint_avatar, pal};
use crate::views::dialogs::Dialog;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Overview,
    Proxy,
    Identity,
    Location,
    Advanced,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ProxyMode {
    Direct,
    Saved,
    Custom,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StartMode {
    Restore,
    NewTab,
    Urls,
}

pub struct Editor {
    pub draft: Profile,
    pub is_new: bool,
    pub open: bool,
    pub tab: Tab,
    proxy_mode: ProxyMode,
    saved_proxy: String,
    proxy_paste: String,
    paste_error: Option<String>,
    host: String,
    port: String,
    user: String,
    pass: String,
    kind: ProxyKind,
    start: StartMode,
    urls: String,
    args: String,
    tag_input: String,
    languages: String,
    timezone: String,
    lat: String,
    lon: String,
    acc: String,
    vendor: String,
    renderer: String,
    screen: String,
    win_w: String,
    win_h: String,
    errors: HashMap<&'static str, String>,
    check_key: u64,
    initial: String,
    confirm_discard: bool,
}

impl Editor {
    pub fn new(p: Profile, is_new: bool, origin: Option<Rect>, app: &App) -> Self {
        let mut ed = Self::build(p, is_new, origin, app);
        ed.initial = ed.snapshot();
        ed
    }

    /// Everything the user can change, to tell whether closing would lose edits.
    fn snapshot(&self) -> String {
        format!(
            "{}|{:?}|{}|{}|{}|{}|{}|{:?}|{:?}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}x{}",
            serde_json::to_string(&self.draft).unwrap_or_default(),
            self.proxy_mode as u8,
            self.saved_proxy,
            self.host,
            self.port,
            self.user,
            self.pass,
            self.kind,
            self.start as u8,
            self.urls,
            self.args,
            self.tag_input,
            self.languages,
            self.timezone,
            self.lat,
            self.lon,
            self.acc,
            self.vendor,
            self.renderer,
            self.screen,
            self.win_w,
            self.win_h,
        )
    }

    fn build(p: Profile, is_new: bool, _origin: Option<Rect>, app: &App) -> Self {
        let (proxy_mode, saved_proxy, custom) = match &p.proxy {
            ProxySetting::Direct => (ProxyMode::Direct, app.proxies.first().map(|s| s.id.clone()).unwrap_or_default(), ProxyConfig::default()),
            ProxySetting::Saved { id } => (ProxyMode::Saved, id.clone(), ProxyConfig::default()),
            ProxySetting::Custom(c) => (ProxyMode::Custom, app.proxies.first().map(|s| s.id.clone()).unwrap_or_default(), c.clone()),
        };
        let (start, urls) = match &p.startup {
            Startup::Restore => (StartMode::Restore, String::new()),
            Startup::NewTab => (StartMode::NewTab, String::new()),
            Startup::Urls(u) => (StartMode::Urls, u.join("\n")),
        };
        let fp = &p.fingerprint;
        let languages = match &fp.locale {
            LocaleSetting::Custom(l) => l.join(", "),
            _ => String::new(),
        };
        let timezone = match &fp.timezone {
            TimezoneSetting::Custom(t) => t.clone(),
            _ => String::new(),
        };
        let (lat, lon, acc) = match fp.geolocation {
            GeoSetting::Custom { latitude, longitude, accuracy } => (latitude.to_string(), longitude.to_string(), accuracy.to_string()),
            _ => (String::new(), String::new(), "50".into()),
        };
        let (vendor, renderer) = match &fp.webgl {
            WebGlSetting::Custom { vendor, renderer } => (vendor.clone(), renderer.clone()),
            _ => (String::new(), String::new()),
        };
        let screen = match fp.screen {
            ScreenSetting::Custom { width, height } => format!("{width}x{height}"),
            ScreenSetting::Real | ScreenSetting::Auto => String::new(),
        };
        let (win_w, win_h) = p.window.size.map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or_default();
        Editor {
            proxy_mode,
            saved_proxy,
            proxy_paste: String::new(),
            paste_error: None,
            host: custom.host.clone(),
            port: if custom.port == 0 { String::new() } else { custom.port.to_string() },
            user: custom.username.clone(),
            pass: custom.password.clone(),
            kind: custom.kind,
            start,
            urls,
            args: p.extra_args.join("\n"),
            tag_input: String::new(),
            languages,
            timezone,
            lat,
            lon,
            acc,
            vendor,
            renderer,
            screen,
            win_w,
            win_h,
            errors: HashMap::new(),
            check_key: fastrand::u64(..),
            initial: String::new(),
            confirm_discard: false,
            draft: p,
            is_new,
            open: true,
            tab: Tab::Overview,
        }
    }

    fn custom_proxy(&self) -> ProxyConfig {
        ProxyConfig {
            kind: self.kind,
            host: self.host.trim().to_string(),
            port: self.port.trim().parse().unwrap_or(0),
            username: self.user.clone(),
            password: self.pass.clone(),
        }
    }

    /// Fold the text fields back into the draft. Returns the first tab with an error.
    fn commit(&mut self, app: &App) -> Option<Tab> {
        self.errors.clear();
        let mut first: Option<Tab> = None;
        let mut err = |e: &mut HashMap<&'static str, String>, key: &'static str, tab: Tab, msg: &str| {
            e.insert(key, msg.to_string());
            if first.is_none() {
                first = Some(tab);
            }
        };
        let name = self.draft.name.trim().to_string();
        if name.is_empty() {
            err(&mut self.errors, "name", Tab::Overview, "Give the profile a name.");
        } else if name.chars().count() > 80 {
            err(&mut self.errors, "name", Tab::Overview, "Keep the name under 80 characters.");
        }
        self.draft.startup = match self.start {
            StartMode::Restore => Startup::Restore,
            StartMode::NewTab => Startup::NewTab,
            StartMode::Urls => {
                let urls: Vec<String> = self.urls.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
                if urls.is_empty() {
                    err(&mut self.errors, "urls", Tab::Overview, "Add at least one page, one per line.");
                }
                Startup::Urls(urls)
            }
        };
        self.draft.proxy = match self.proxy_mode {
            ProxyMode::Direct => ProxySetting::Direct,
            ProxyMode::Saved => {
                if app.proxies.iter().any(|s| s.id == self.saved_proxy) {
                    ProxySetting::Saved { id: self.saved_proxy.clone() }
                } else {
                    err(&mut self.errors, "saved", Tab::Proxy, "Choose a saved proxy, or add one on the Proxies page.");
                    ProxySetting::Direct
                }
            }
            ProxyMode::Custom => {
                let c = self.custom_proxy();
                if c.host.is_empty() {
                    err(&mut self.errors, "host", Tab::Proxy, "Enter the proxy's host name or IP address.");
                } else if c.host.contains(char::is_whitespace) || c.host.contains('/') {
                    err(&mut self.errors, "host", Tab::Proxy, "Only the host goes here, without spaces or slashes.");
                }
                if c.port == 0 {
                    err(&mut self.errors, "port", Tab::Proxy, "Enter a port from 1 to 65535.");
                }
                ProxySetting::Custom(c)
            }
        };
        let fp = &mut self.draft.fingerprint;
        if let TimezoneSetting::Custom(_) = fp.timezone {
            let tz = self.timezone.trim().to_string();
            if tz.is_empty() || (!geo::TIMEZONES.contains(&tz.as_str()) && !tz.contains('/')) {
                err(&mut self.errors, "timezone", Tab::Location, "Choose a time zone such as Europe/Berlin.");
            }
            fp.timezone = TimezoneSetting::Custom(tz);
        }
        if let LocaleSetting::Custom(_) = fp.locale {
            let list: Vec<String> = self.languages.split([',', ' ', '\n']).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
            if list.is_empty() || list.iter().any(|t| t.len() > 12 || !t.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')) {
                err(&mut self.errors, "languages", Tab::Location, "Use language tags like en-US, de-DE, separated by commas.");
            }
            fp.locale = LocaleSetting::Custom(list);
        }
        if let GeoSetting::Custom { .. } = fp.geolocation {
            let lat: f64 = self.lat.trim().parse().unwrap_or(f64::NAN);
            let lon: f64 = self.lon.trim().parse().unwrap_or(f64::NAN);
            let acc: f64 = self.acc.trim().parse().unwrap_or(50.0);
            if !(-90.0..=90.0).contains(&lat) {
                err(&mut self.errors, "lat", Tab::Location, "Latitude is a number from -90 to 90.");
            }
            if !(-180.0..=180.0).contains(&lon) {
                err(&mut self.errors, "lon", Tab::Location, "Longitude is a number from -180 to 180.");
            }
            fp.geolocation = GeoSetting::Custom { latitude: lat, longitude: lon, accuracy: acc.clamp(1.0, 100_000.0) };
        }
        if let WebGlSetting::Custom { .. } = fp.webgl {
            fp.webgl = WebGlSetting::Custom { vendor: self.vendor.trim().to_string(), renderer: self.renderer.trim().to_string() };
        }
        if let ScreenSetting::Custom { .. } = fp.screen {
            match parse_size(&self.screen) {
                Some((w, h)) if (320..=10_000).contains(&w) && (240..=10_000).contains(&h) => {
                    fp.screen = ScreenSetting::Custom { width: w, height: h }
                }
                _ => err(&mut self.errors, "screen", Tab::Identity, "Write the size as width × height, for example 1920x1080."),
            }
        }
        self.draft.extra_args = self.args.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
        if let Some(bad) = self.draft.extra_args.iter().find(|a| !a.starts_with("--")) {
            err(&mut self.errors, "args", Tab::Advanced, &format!("Each line must be one switch starting with --; \"{bad}\" isn't."));
        }
        self.draft.window.size = if self.win_w.trim().is_empty() && self.win_h.trim().is_empty() {
            None
        } else {
            match (self.win_w.trim().parse::<u32>(), self.win_h.trim().parse::<u32>()) {
                (Ok(a), Ok(b)) if (400..=8000).contains(&a) && (300..=8000).contains(&b) => Some((a, b)),
                _ => {
                    err(&mut self.errors, "window", Tab::Advanced, "Window size needs a width of 400 to 8000 and a height of 300 to 8000.");
                    None
                }
            }
        };
        first
    }
}

fn parse_size(s: &str) -> Option<(u32, u32)> {
    let s = s.replace(['×', 'X', '*', ' '], "x");
    let (a, b) = s.split_once('x')?;
    Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
}

pub fn show(app: &mut App, ctx: &Context) {
    let Some(mut ed) = app.editor.take() else { return };
    let id = Id::unique("editor");
    let open = ed.open;
    let mut save = false;
    let mut save_launch = false;
    let mut delete = false;
    let keep = overlay::drawer(ctx, id, open, 560.0, |ui, keep| {
        body(app, ui, &mut ed, keep, &mut save, &mut save_launch, &mut delete);
    });
    if !keep && ed.open {
        // Closing would lose edits: ask first.
        if ed.confirm_discard || ed.snapshot() == ed.initial {
            ed.open = false;
        } else {
            ed.confirm_discard = true;
        }
    }
    if save || save_launch {
        match ed.commit(app) {
            Some(tab) => {
                ed.tab = tab;
                ed.open = true;
            }
            None => {
                let draft = ed.draft.clone();
                let id = draft.id.clone();
                match app.save_profile(draft) {
                    Ok(()) => {
                        if ed.is_new {
                            app.toast(ctx, Tone::Ok, "Profile created", ed.draft.name.clone());
                        }
                        if save_launch {
                            app.launch(&id);
                        }
                        ed.open = false;
                    }
                    Err(e) => app.toast(ctx, Tone::Danger, "Couldn't save the profile", e),
                }
            }
        }
    }
    if delete {
        app.dialog = Some(Dialog::ConfirmDelete { ids: vec![ed.draft.id.clone()], origin: None });
        ed.open = false;
    }
    // Keep it while it animates out.
    let animating =
        ctx.data(|d| d.get_temp::<(f32, f32, f64)>(id.with("t"))).is_some_and(|(_, to, start)| to < 0.5 && ctx.input(|i| i.time) - start < 0.4);
    if ed.open || animating || keep {
        app.editor = Some(ed);
    } else {
        app.editor = None;
    }
}

#[allow(clippy::too_many_arguments)]
fn body(app: &mut App, ui: &mut Ui, ed: &mut Editor, keep: &mut bool, save: &mut bool, save_launch: &mut bool, delete: &mut bool) {
    let p = pal();
    let rect = ui.max_rect();
    let pad = space::S6;
    let inner = rect.shrink2(vec2(pad, 0.0));
    let running = app.is_live(&ed.draft.id);

    // Header.
    let top = rect.top() + space::S5;
    let header = Rect::from_min_size(pos2(inner.left(), top), vec2(inner.width(), 48.0));
    paint_avatar(
        ui,
        Rect::from_min_size(header.min + vec2(0.0, 4.0), vec2(40.0, 40.0)),
        if ed.draft.name.trim().is_empty() { "?" } else { &ed.draft.name },
        p.tag(ed.draft.color),
    );
    let title = if ed.is_new {
        "New profile".to_string()
    } else if ed.draft.name.trim().is_empty() {
        "Untitled profile".into()
    } else {
        ed.draft.name.clone()
    };
    w::paint_text_clipped(
        ui,
        pos2(header.left() + 52.0, header.top() + 14.0),
        Align2::LEFT_CENTER,
        &title,
        theme::display(font_size::XL),
        p.text,
        header.width() - 100.0,
    );
    let (sub, font) = if ed.is_new {
        ("Its own storage and its own fingerprint".to_string(), theme::sans(font_size::SM))
    } else {
        (format!("ID {}", ed.draft.id), theme::mono(font_size::XS))
    };
    w::paint_text_clipped(ui, pos2(header.left() + 52.0, header.top() + 36.0), Align2::LEFT_CENTER, &sub, font, p.text3, header.width() - 100.0);
    let close_r = Rect::from_center_size(pos2(header.right() - 14.0, header.top() + 22.0), vec2(28.0, 28.0));
    if ui.put(close_r, CloseBtn).clicked() {
        *keep = false;
    }

    // Tabs.
    let tabs_rect = Rect::from_min_size(pos2(inner.left(), header.bottom() + space::S3), vec2(inner.width(), 40.0));
    let mut tab_ui = ui.new_child(egui::UiBuilder::new().max_rect(tabs_rect));
    w::tabs(
        &mut tab_ui,
        "editor-tabs",
        &mut ed.tab,
        &[(Tab::Overview, "Overview"), (Tab::Proxy, "Proxy"), (Tab::Identity, "Identity"), (Tab::Location, "Location"), (Tab::Advanced, "Advanced")],
    );

    // Footer.
    let footer_h = 68.0;
    let footer = Rect::from_min_max(pos2(rect.left(), rect.bottom() - footer_h), rect.max);
    ui.painter().hline(footer.x_range(), footer.top(), Stroke::new(1.0, p.line));
    let mut f_ui = ui.new_child(egui::UiBuilder::new().max_rect(footer.shrink2(vec2(pad, 16.0))).layout(Layout::right_to_left(Align::Center)));
    if ed.confirm_discard {
        if f_ui.add(Button::new("Discard changes").kind(w::Kind::DangerSolid)).clicked() {
            ed.confirm_discard = false;
            ed.open = false;
        }
        if f_ui.add(Button::new("Keep editing")).clicked() {
            ed.confirm_discard = false;
        }
        f_ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            w::label(ui, "You have unsaved changes.", theme::medium(font_size::MD), p.text);
        });
    } else if ed.is_new {
        if f_ui.add(Button::primary("Create profile")).clicked() {
            *save = true;
        }
        if f_ui.add(Button::new("Create and launch").icon("play")).clicked() {
            *save_launch = true;
        }
        f_ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            if ui.add(Button::ghost("Cancel")).clicked() {
                *keep = false;
            }
        });
    } else {
        if f_ui.add(Button::primary("Save changes")).clicked() {
            *save = true;
        }
        if f_ui.add(Button::new("Cancel")).clicked() {
            *keep = false;
        }
    }
    if !ed.is_new && !ed.confirm_discard {
        f_ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            if ui
                .add(Button::ghost("Delete").icon("trash").enabled(!running))
                .on_hover_text(if running { "Stop the profile first" } else { "Delete this profile" })
                .clicked()
            {
                *delete = true;
            }
        });
    }
    if ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter)) {
        *save = true;
    }

    // Body.
    let body = Rect::from_min_max(pos2(rect.left(), tabs_rect.bottom() + 1.0), pos2(rect.right(), footer.top() - 1.0));
    let mut b_ui = ui.new_child(egui::UiBuilder::new().max_rect(body).layout(Layout::top_down(Align::LEFT)));
    b_ui.set_clip_rect(body);
    egui::ScrollArea::vertical().id_salt(("editor-body", ed.tab as u8)).auto_shrink([false, false]).show(&mut b_ui, |ui| {
        egui::Frame::new().inner_margin(egui::Margin { left: pad as i8, right: pad as i8, top: space::S5 as i8, bottom: space::S8 as i8 }).show(
            ui,
            |ui| {
                ui.set_width(inner.width());
                ui.spacing_mut().item_spacing = vec2(space::S2, space::S2);
                if running && !ed.is_new {
                    w::callout(ui, Tone::Info, "info", "This profile is running", "Changes take effect the next time it starts.");
                    ui.add_space(space::S4);
                }
                match ed.tab {
                    Tab::Overview => overview(app, ui, ed),
                    Tab::Proxy => proxy_tab(app, ui, ed),
                    Tab::Identity => identity(app, ui, ed),
                    Tab::Location => location(app, ui, ed),
                    Tab::Advanced => advanced(app, ui, ed),
                }
            },
        );
    });
}

struct CloseBtn;
impl egui::Widget for CloseBtn {
    fn ui(self, ui: &mut Ui) -> egui::Response {
        w::icon_button(ui, "x", "Close")
    }
}

fn heading(ui: &mut Ui, text: &str) {
    let p = pal();
    ui.add_space(space::S3);
    w::label(ui, text, theme::semibold(font_size::LG), p.text);
    ui.add_space(space::S1);
}

fn hint(ui: &mut Ui, text: &str) {
    let p = pal();
    w::wrapped(ui, text, theme::sans(font_size::SM), p.text3);
}

/// The line under a control: its help, replaced by the error when there is one, so that
/// nothing moves when an error appears.
fn message(ui: &mut Ui, error: Option<&String>, help: &str) {
    let p = pal();
    match error {
        Some(e) => {
            w::wrapped(ui, e, theme::sans(font_size::SM), p.danger);
        }
        None if !help.is_empty() => hint(ui, help),
        None => {}
    }
}

fn field_label(ui: &mut Ui, text: &str) {
    let p = pal();
    w::label(ui, text, theme::medium(font_size::SM), p.text2);
}

fn overview(app: &mut App, ui: &mut Ui, ed: &mut Editor) {
    let p = pal();
    Field::new(&mut ed.draft.name)
        .label("Name")
        .hint("Work, Shop 3, Client A…")
        .error(ed.errors.get("name").map(|s| s.as_str()))
        .reserve()
        .limit(80)
        .id(Id::unique("ed-name"))
        .show(ui);
    ui.add_space(space::S2);
    field_label(ui, "Colour");
    let colors = p.tags();
    w::swatches(ui, &mut ed.draft.color, &colors, Some(&["Ember", "Sky", "Lilac", "Mint", "Amber", "Coral", "Teal", "Rose", "Lime", "Stone"]));
    ui.add_space(space::S4);
    field_label(ui, "Group");
    let mut options: Vec<(Option<String>, String)> = vec![(None, "No group".into())];
    options.extend(app.groups.iter().map(|g| (Some(g.id.clone()), g.name.clone())));
    w::select(ui, "ed-group", "Group", &mut ed.draft.group, &options, ui.available_width());
    ui.add_space(space::S4);
    field_label(ui, "Tags");
    ui.horizontal_wrapped(|ui| {
        let mut remove = None;
        for (i, t) in ed.draft.tags.iter().enumerate() {
            if w::tag_chip(ui, &format!("#{t}")).on_hover_text("Remove").clicked() {
                remove = Some(i);
            }
        }
        if let Some(i) = remove {
            ed.draft.tags.remove(i);
        }
    });
    let out = Field::new(&mut ed.tag_input).hint("Add a tag and press Enter").limit(32).id(Id::unique("ed-tag")).show(ui);
    if out.submitted || (ed.tag_input.ends_with(',') && !ed.tag_input.trim_end_matches(',').trim().is_empty()) {
        let t = ed.tag_input.trim().trim_end_matches(',').trim().trim_start_matches('#').to_string();
        if !t.is_empty() && !ed.draft.tags.contains(&t) && ed.draft.tags.len() < 20 {
            ed.draft.tags.push(t);
        }
        ed.tag_input.clear();
        out.response.request_focus();
    }
    ui.add_space(space::S4);
    heading(ui, "On start");
    w::segmented_ex(
        ui,
        "start",
        &mut ed.start,
        &[(StartMode::Restore, "Restore last session"), (StartMode::NewTab, "New tab"), (StartMode::Urls, "Open pages")],
        None,
        true,
    );
    ui.add_space(space::S1);
    match ed.start {
        StartMode::Restore => hint(ui, "Windows and tabs reopen where you left them, like a normal browser."),
        StartMode::NewTab => hint(ui, "Starts with a new tab. Cookies, logins and extensions are kept as always."),
        StartMode::Urls => {
            Field::new(&mut ed.urls)
                .hint("https://example.com\nmail.example.com")
                .multiline(4)
                .error(ed.errors.get("urls").map(|s| s.as_str()))
                .reserve()
                .show(ui);
        }
    }
    ui.add_space(space::S4);
    heading(ui, "Notes");
    Field::new(&mut ed.draft.notes).hint("Anything worth remembering about this profile").multiline(4).limit(4000).show(ui);
    ui.add_space(space::S4);
    w::switch_row(
        ui,
        &mut ed.draft.mark_windows,
        "Name its windows",
        "Shows the profile's name in its browser window title and profile menu, so windows are easy to tell apart.",
    );
    ui.add_space(space::S2);
    w::switch_row(ui, &mut ed.draft.pinned, "Pin to top", "Keep this profile above the others in the list.");
}

fn proxy_tab(app: &mut App, ui: &mut Ui, ed: &mut Editor) {
    hint(ui, "A proxy gives the profile its own IP address and location. Without one, every profile shares this computer's address.");
    ui.add_space(space::S3);
    w::segmented_ex(
        ui,
        "proxy-mode",
        &mut ed.proxy_mode,
        &[(ProxyMode::Direct, "No proxy"), (ProxyMode::Saved, "Saved proxy"), (ProxyMode::Custom, "Custom")],
        None,
        true,
    );
    ui.add_space(space::S4);
    let mut to_check: Option<Option<ProxyConfig>> = None;
    match ed.proxy_mode {
        ProxyMode::Direct => {
            w::callout(
                ui,
                Tone::Neutral,
                "info",
                "Uses this computer's connection",
                "Fingerprint and storage stay separate, but sites can see that profiles share an IP address.",
            );
            ui.add_space(space::S3);
            if ui.add(Button::new("Check my IP").icon("globe")).clicked() {
                to_check = Some(None);
            }
        }
        ProxyMode::Saved => {
            if app.proxies.is_empty() {
                w::callout(ui, Tone::Info, "globe", "No saved proxies yet", "Add or import proxies on the Proxies page, then pick one here.");
                ui.add_space(space::S3);
                if ui.add(Button::new("Go to Proxies").icon("arrow-right")).clicked() {
                    app.view = crate::app::View::Proxies;
                    ed.open = false;
                }
            } else {
                field_label(ui, "Proxy");
                let options: Vec<(String, String)> = app
                    .proxies
                    .iter()
                    .map(|s| {
                        let used = app
                            .profiles
                            .iter()
                            .filter(|x| matches!(&x.proxy, ProxySetting::Saved { id } if id == &s.id) && x.id != ed.draft.id)
                            .count();
                        let name = if s.label.is_empty() { s.config.display() } else { format!("{} · {}", s.label, s.config.display()) };
                        let others = match used {
                            0 => String::new(),
                            1 => " · also used by 1 other profile".to_string(),
                            n => format!(" · also used by {n} other profiles"),
                        };
                        (s.id.clone(), format!("{name}{others}"))
                    })
                    .collect();
                w::select(ui, "ed-saved-proxy", "Saved proxy", &mut ed.saved_proxy, &options, ui.available_width());
                message(ui, ed.errors.get("saved"), "");
                if let Some(sp) = app.proxies.iter().find(|s| s.id == ed.saved_proxy) {
                    ui.add_space(space::S2);
                    let shared =
                        app.profiles.iter().filter(|x| matches!(&x.proxy, ProxySetting::Saved { id } if id == &sp.id) && x.id != ed.draft.id).count();
                    if shared > 0 {
                        hint(
                            ui,
                            &format!(
                                "{shared} other profile{} use{} this proxy, so they share an IP address.",
                                if shared == 1 { "" } else { "s" },
                                if shared == 1 { "s" } else { "" }
                            ),
                        );
                    }
                    if !app.checks.contains_key(&ed.check_key)
                        && let Some(c) = &sp.last_check
                    {
                        match (&c.geo, c.ok) {
                            (Some(g), true) => hint(
                                ui,
                                &format!(
                                    "Last checked {}: exits at {} in {}, {} ms.",
                                    crate::views::profiles::fmt_ago(c.at).to_lowercase(),
                                    g.ip,
                                    if g.city.is_empty() { &g.country } else { &g.city },
                                    c.latency_ms
                                ),
                            ),
                            _ => hint(
                                ui,
                                &format!(
                                    "Last check {} failed: {}",
                                    crate::views::profiles::fmt_ago(c.at).to_lowercase(),
                                    c.error.clone().unwrap_or_default()
                                ),
                            ),
                        }
                    }
                    if ui.add(Button::new("Check proxy").icon("activity")).clicked() {
                        to_check = Some(Some(sp.config.clone()));
                    }
                }
            }
        }
        ProxyMode::Custom => {
            field_label(ui, "Paste a proxy");
            let before = ed.proxy_paste.clone();
            Field::new(&mut ed.proxy_paste)
                .hint("socks5://user:pass@host:1080 or host:port:user:pass")
                .mono()
                .error(ed.paste_error.as_deref())
                .reserve()
                .show(ui);
            if ed.proxy_paste != before && !ed.proxy_paste.trim().is_empty() {
                match proxy::parse(&ed.proxy_paste, ed.kind) {
                    Ok(c) => {
                        ed.kind = c.kind;
                        ed.host = c.host;
                        ed.port = c.port.to_string();
                        ed.user = c.username;
                        ed.pass = c.password;
                        ed.paste_error = None;
                    }
                    Err(e) => ed.paste_error = Some(e),
                }
            }
            ui.add_space(space::S2);
            field_label(ui, "Type");
            w::segmented_ex(
                ui,
                "proxy-kind",
                &mut ed.kind,
                &[(ProxyKind::Http, "HTTP"), (ProxyKind::Https, "HTTPS"), (ProxyKind::Socks5, "SOCKS5"), (ProxyKind::Socks4, "SOCKS4")],
                None,
                true,
            );
            ui.add_space(space::S3);
            let wdt = ui.available_width();
            let gap = ui.spacing().item_spacing.x;
            ui.horizontal_top(|ui| {
                Field::new(&mut ed.host)
                    .label("Host")
                    .hint("proxy.example.com")
                    .mono()
                    .width(wdt - 120.0 - gap)
                    .error(ed.errors.get("host").map(|s| s.as_str()))
                    .reserve()
                    .show(ui);
                Field::new(&mut ed.port)
                    .label("Port")
                    .hint(&ed.kind.default_port().to_string())
                    .mono()
                    .width(120.0)
                    .error(ed.errors.get("port").map(|s| s.as_str()).map(|_| "Use 1 to 65535"))
                    .reserve()
                    .show(ui);
            });
            ui.horizontal_top(|ui| {
                let half = (wdt - gap) / 2.0;
                Field::new(&mut ed.user).label("Username").hint("Optional").width(half).show(ui);
                Field::new(&mut ed.pass).label("Password").hint("Optional").password(true).width(half).id(Id::unique("ed-pass")).show(ui);
            });
            ui.add_space(space::S2);
            let valid = !ed.host.trim().is_empty() && ed.port.trim().parse::<u16>().is_ok_and(|p| p > 0);
            if ui.add(Button::new("Check proxy").icon("activity").enabled(valid)).clicked() {
                to_check = Some(Some(ed.custom_proxy()));
            }
            if ed.kind == ProxyKind::Socks4 || !ed.user.is_empty() {
                ui.add_space(space::S1);
                hint(
                    ui,
                    "Guise relays this proxy through a private local bridge so the browser never asks for the password and host names are resolved by the proxy.",
                );
            }
        }
    }
    if let Some(cfg) = to_check {
        app.check_proxy(ed.check_key, cfg);
    }
    ui.add_space(space::S3);
    check_result(app, ui, ed.check_key);
    ui.add_space(space::S5);
    heading(ui, "WebRTC");
    hint(ui, "WebRTC can reveal a real IP address even behind a proxy. Automatic keeps it inside the proxy when there is one.");
    ui.add_space(space::S2);
    let options: Vec<(WebRtcPolicy, String)> = [WebRtcPolicy::Auto, WebRtcPolicy::ProxyOnly, WebRtcPolicy::PublicOnly, WebRtcPolicy::Default]
        .iter()
        .map(|x| (*x, x.label().to_string()))
        .collect();
    w::select(ui, "ed-webrtc", "WebRTC", &mut ed.draft.fingerprint.webrtc, &options, ui.available_width());
}

/// The result line of a proxy check (shared with the proxies page).
pub fn check_result(app: &App, ui: &mut Ui, key: u64) {
    let p = pal();
    match app.checks.get(&key) {
        None => {}
        Some(Check::Running) => {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                w::spinner_at(ui, r.center(), 6.0, p.accent);
                w::label(ui, "Checking…", theme::sans(font_size::SM), p.text2);
            });
        }
        Some(Check::Done(Ok((g, ms)))) => {
            let place =
                [g.city.as_str(), g.region.as_str(), g.country.as_str()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(", ");
            w::callout(
                ui,
                Tone::Ok,
                "check-circle",
                &format!("Exits at {} in {}", g.ip, if place.is_empty() { "an unknown place" } else { &place }),
                &format!(
                    "{} · time zone {} · answered in {} ms",
                    if g.org.is_empty() { "Unknown network" } else { &g.org },
                    if g.timezone.is_empty() { "unknown" } else { &g.timezone },
                    ms
                ),
            );
        }
        Some(Check::Done(Err(e))) => {
            w::callout(ui, Tone::Danger, "x-circle", "The check failed", e);
        }
    }
}

fn identity(app: &mut App, ui: &mut Ui, ed: &mut Editor) {
    hint(ui, "Every profile presents a different device. Values stay the same across restarts so sites see a consistent visitor.");
    ui.add_space(space::S3);
    heading(ui, "Operating system");
    let options: Vec<(OsChoice, String)> = OsChoice::ALL
        .iter()
        .map(|o| (*o, if *o == OsChoice::Host { format!("This computer ({}) — recommended", host_os().label()) } else { o.label().to_string() }))
        .collect();
    let before = ed.draft.fingerprint.os;
    w::select(ui, "ed-os", "Operating system", &mut ed.draft.fingerprint.os, &options, ui.available_width());
    if ed.draft.fingerprint.os != before {
        let list = guise_core::ua::platform_versions(ed.draft.fingerprint.os);
        ed.draft.fingerprint.platform_version = if ed.draft.fingerprint.os == OsChoice::Host { String::new() } else { list[0].to_string() };
    }
    if ed.draft.fingerprint.os != OsChoice::Host {
        ui.add_space(space::S2);
        w::callout(
            ui,
            Tone::Warn,
            "alert",
            "Claiming another system can't be perfect",
            "Fonts and a few request headers still come from this computer. Keep \"This computer\" for the strongest disguise.",
        );
    }
    ui.add_space(space::S4);
    heading(ui, "Hardware");
    let mut auto_fp = ed.draft.fingerprint.clone();
    auto_fp.hardware_concurrency = 0;
    let auto_cores = fingerprint::resolve_hardware(&auto_fp, &app.facts).cores;
    let half = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(half);
            field_label(ui, "CPU cores");
            let mut options: Vec<(u8, String)> = vec![(
                0,
                match auto_cores {
                    Some(c) => format!("Automatic ({c})"),
                    None => "This computer's".into(),
                },
            )];
            options.extend([2u8, 4, 6, 8, 10, 12, 14, 16, 20, 24, 32].iter().map(|c| (*c, c.to_string())));
            w::select(ui, "ed-cores", "CPU cores", &mut ed.draft.fingerprint.hardware_concurrency, &options, half);
        });
        ui.vertical(|ui| {
            ui.set_width(half);
            field_label(ui, "Memory");
            let real = app.facts.memory_gb;
            let mut options: Vec<(u8, String)> =
                vec![(0, if real >= 1.0 { format!("This computer's ({} GB)", real as u32) } else { "This computer's".into() })];
            options.extend([2u8, 4, 8, 16, 32].iter().map(|m| (*m, format!("{m} GB"))));
            w::select(ui, "ed-mem", "Memory", &mut ed.draft.fingerprint.device_memory, &options, half);
        });
    });
    hint(
        ui,
        "Automatic cores follow the graphics model below, as on a real machine. Memory is reported the way this computer's browser reports it; a fixed value differs from what the browser sends in request headers.",
    );
    ui.add_space(space::S4);
    heading(ui, "Screen");
    let mut mode = match ed.draft.fingerprint.screen {
        ScreenSetting::Auto => 0u8,
        ScreenSetting::Real => 1,
        ScreenSetting::Custom { .. } => 2,
    };
    if w::segmented_full(ui, "screen-mode", &mut mode, &[(0, "Its own"), (1, "This computer's"), (2, "Custom")]).changed() {
        ed.draft.fingerprint.screen = match mode {
            0 => ScreenSetting::Auto,
            1 => ScreenSetting::Real,
            _ => {
                let list = fingerprint::screen_presets(ed.draft.fingerprint.os);
                let (w_, h_) = list[(ed.draft.fingerprint.seed as usize) % list.len()];
                ed.screen = format!("{w_}x{h_}");
                ScreenSetting::Custom { width: w_, height: h_ }
            }
        };
    }
    let custom_screen = mode == 2;
    if mode == 0 {
        ui.add_space(space::S1);
        hint(
            ui,
            &match fingerprint::resolve_screen(&ed.draft.fingerprint, &app.facts) {
                Some((sw, sh)) => {
                    format!("Reports {sw} \u{d7} {sh}: a common size at least as large as this computer's screen, so windows always fit.")
                }
                None => "A common size at least as large as this computer's screen, picked once the manager has seen it.".into(),
            },
        );
    } else if mode == 1 {
        ui.add_space(space::S1);
        let real = app.facts.screen.map(|(sw, sh)| format!("Reports {sw} \u{d7} {sh}, ")).unwrap_or_else(|| "Reports ".into());
        hint(ui, &format!("{real}the same as every other profile set to this computer's screen."));
    }
    if custom_screen {
        ui.add_space(space::S2);
        let presets = fingerprint::screen_presets(ed.draft.fingerprint.os);
        let mut current = ed.screen.clone();
        let mut options: Vec<(String, String)> = presets.iter().map(|(a, b)| (format!("{a}x{b}"), format!("{a} × {b}"))).collect();
        if !options.iter().any(|(k, _)| *k == current) {
            options.insert(0, (current.clone(), current.replace('x', " × ")));
        }
        if w::select(ui, "ed-screen", "Screen size", &mut current, &options, 220.0).changed() {
            ed.screen = current;
        }
        message(ui, ed.errors.get("screen"), "");
        hint(ui, "Reported to sites, and set in the browser so CSS media queries agree. Keep it at least as large as this computer's screen.");
    }
    ui.add_space(space::S4);
    heading(ui, "Graphics");
    let mut mode = match ed.draft.fingerprint.webgl {
        WebGlSetting::Auto => 0u8,
        WebGlSetting::Real => 1,
        WebGlSetting::Custom { .. } => 2,
    };
    if w::segmented_full(ui, "gpu-mode", &mut mode, &[(0, "Automatic"), (1, "This computer's"), (2, "Custom")]).changed() {
        ed.draft.fingerprint.webgl = match mode {
            0 => WebGlSetting::Auto,
            1 => WebGlSetting::Real,
            _ => WebGlSetting::Custom { vendor: ed.vendor.clone(), renderer: ed.renderer.clone() },
        };
    }
    ui.add_space(space::S1);
    match mode {
        0 => {
            let shown = fingerprint::resolve_webgl(&ed.draft.fingerprint, &app.facts).map(|(_, r)| fingerprint::short_gpu(&r));
            hint(
                ui,
                &match shown {
                    Some(g) => format!("Presents {g}: a model of the same make as this computer's graphics, picked for this profile."),
                    None => "Keeps this computer's graphics name; the picture output still differs per profile.".into(),
                },
            );
        }
        1 => hint(ui, "Reports this computer's real graphics name. Pixel noise below still keeps profiles apart."),
        _ => {
            Field::new(&mut ed.vendor).label("Vendor").hint("Google Inc. (NVIDIA)").mono().show(ui);
            Field::new(&mut ed.renderer).label("Renderer").hint("ANGLE (NVIDIA, NVIDIA GeForce RTX 3060 …)").mono().show(ui);
        }
    }
    ui.add_space(space::S4);
    heading(ui, "Noise");
    hint(ui, "Tiny, stable changes that make each profile measure differently, invisible to people.");
    ui.add_space(space::S2);
    let fp = &mut ed.draft.fingerprint;
    w::switch_row(ui, &mut fp.canvas_noise, "Canvas", "Images drawn by scripts come out slightly different per profile.");
    w::switch_row(ui, &mut fp.webgl_noise, "WebGL", "3D graphics read back differently per profile.");
    w::switch_row(ui, &mut fp.audio_noise, "Audio", "Audio processing produces a different signature per profile.");
    w::switch_row(ui, &mut fp.rects_noise, "Element and text sizes", "Measurements differ by a fraction of a pixel, so font fingerprints differ.");
    w::switch_row(ui, &mut fp.do_not_track, "Send Do Not Track", "Most people leave this off; turning it on makes a profile rarer.");
    ui.add_space(space::S5);
    ui.horizontal(|ui| {
        if ui.add(Button::new("Generate a new identity").icon("refresh")).clicked() {
            let keep = (fp.os, fp.webrtc, fp.timezone.clone(), fp.locale.clone(), fp.ui_language, fp.geolocation.clone());
            let d = NewProfileDefaults { os: fp.os, randomize_screen: !matches!(fp.screen, ScreenSetting::Real), ..app.settings.new_profile.clone() };
            let mut fresh = fingerprint::generate(fingerprint::random_seed(), &d);
            fresh.webrtc = keep.1;
            fresh.timezone = keep.2;
            fresh.locale = keep.3;
            fresh.ui_language = keep.4;
            fresh.geolocation = keep.5;
            if let ScreenSetting::Custom { width, height } = fresh.screen {
                ed.screen = format!("{width}x{height}");
            }
            *fp = fresh;
        }
        hint(ui, "Sites will see this profile as a new device.");
    });
}

fn location(app: &mut App, ui: &mut Ui, ed: &mut Editor) {
    let has_proxy = ed.proxy_mode != ProxyMode::Direct;
    hint(ui, "Time zone, language and position should match where the proxy's IP address is. Automatic does that for you.");
    ui.add_space(space::S3);
    heading(ui, "Time zone");
    let mut tz_mode = match ed.draft.fingerprint.timezone {
        TimezoneSetting::Auto => 0u8,
        TimezoneSetting::Real => 1,
        TimezoneSetting::Custom(_) => 2,
    };
    if w::segmented_full(ui, "tz", &mut tz_mode, &[(0, "From proxy"), (1, "This computer's"), (2, "Custom")]).changed() {
        ed.draft.fingerprint.timezone = match tz_mode {
            0 => TimezoneSetting::Auto,
            1 => TimezoneSetting::Real,
            _ => {
                if ed.timezone.is_empty() {
                    ed.timezone = "America/New_York".into();
                }
                TimezoneSetting::Custom(ed.timezone.clone())
            }
        };
    }
    ui.add_space(space::S1);
    match tz_mode {
        0 if !has_proxy => hint(ui, "No proxy: uses this computer's time zone."),
        0 => hint(ui, "Looked up from the proxy's IP address when the profile starts."),
        1 => hint(ui, "Always this computer's time zone."),
        _ => {
            let mut options: Vec<(String, String)> = geo::TIMEZONES.iter().map(|t| (t.to_string(), t.replace('_', " "))).collect();
            if !ed.timezone.is_empty() && !geo::TIMEZONES.contains(&ed.timezone.as_str()) {
                options.insert(0, (ed.timezone.clone(), ed.timezone.clone()));
            }
            w::select(ui, "ed-tz", "Time zone", &mut ed.timezone, &options, ui.available_width());
            message(ui, ed.errors.get("timezone"), "");
        }
    }
    ui.add_space(space::S4);
    heading(ui, "Languages");
    let mut lang_mode = match ed.draft.fingerprint.locale {
        LocaleSetting::Auto => 0u8,
        LocaleSetting::Real => 1,
        LocaleSetting::Custom(_) => 2,
    };
    if w::segmented_full(ui, "lang", &mut lang_mode, &[(0, "From proxy"), (1, "This computer's"), (2, "Custom")]).changed() {
        ed.draft.fingerprint.locale = match lang_mode {
            0 => LocaleSetting::Auto,
            1 => LocaleSetting::Real,
            _ => {
                if ed.languages.is_empty() {
                    ed.languages = "en-US, en".into();
                }
                LocaleSetting::Custom(ed.languages.split(',').map(|s| s.trim().to_string()).collect())
            }
        };
    }
    ui.add_space(space::S1);
    match lang_mode {
        0 => hint(
            ui,
            if has_proxy {
                "The main language of the proxy's country first, English after it, as real visitors from there have."
            } else {
                "No proxy: uses this computer's languages."
            },
        ),
        1 => hint(ui, "This computer's languages."),
        _ => {
            Field::new(&mut ed.languages)
                .hint("de-DE, de, en-US, en")
                .mono()
                .error(ed.errors.get("languages").map(|s| s.as_str()))
                .reserve()
                .show(ui);
            let mut pick = String::new();
            let options: Vec<(String, String)> = std::iter::once((String::new(), "Add a language…".to_string()))
                .chain(geo::LANGUAGES.iter().map(|(t, n)| (t.to_string(), format!("{n}  ({t})"))))
                .collect();
            if w::select(ui, "ed-lang-add", "Add a language", &mut pick, &options, ui.available_width()).changed() && !pick.is_empty() {
                let mut list: Vec<String> = ed.languages.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                if !list.contains(&pick) {
                    list.push(pick);
                }
                ed.languages = list.join(", ");
            }
        }
    }
    ui.add_space(space::S3);
    w::switch_row(
        ui,
        &mut ed.draft.fingerprint.ui_language,
        "Browser menus in this language too",
        "The most consistent choice: the browser's own interface uses the profile's language.",
    );
    ui.add_space(space::S4);
    heading(ui, "Location");
    let mut geo_mode = match ed.draft.fingerprint.geolocation {
        GeoSetting::Prompt => 0u8,
        GeoSetting::Auto => 1,
        GeoSetting::Custom { .. } => 2,
        GeoSetting::Block => 3,
    };
    if w::segmented_ex(ui, "geo", &mut geo_mode, &[(0, "Ask"), (1, "From proxy"), (2, "Custom"), (3, "Block")], None, true).changed() {
        ed.draft.fingerprint.geolocation = match geo_mode {
            0 => GeoSetting::Prompt,
            1 => GeoSetting::Auto,
            2 => GeoSetting::Custom {
                latitude: ed.lat.parse().unwrap_or(0.0),
                longitude: ed.lon.parse().unwrap_or(0.0),
                accuracy: ed.acc.parse().unwrap_or(50.0),
            },
            _ => GeoSetting::Block,
        };
    }
    ui.add_space(space::S1);
    match geo_mode {
        0 => hint(ui, "Sites ask, and if you allow it they get this computer's real position."),
        1 => hint(ui, "When you allow a site, it gets a position near the proxy's city."),
        3 => hint(ui, "Sites are told no without asking you."),
        _ => {
            let wdt = (ui.available_width() - ui.spacing().item_spacing.x * 2.0) / 3.0;
            ui.horizontal_top(|ui| {
                Field::new(&mut ed.lat)
                    .label("Latitude")
                    .hint("52.52")
                    .mono()
                    .width(wdt)
                    .error(ed.errors.get("lat").map(|_| "-90 to 90"))
                    .reserve()
                    .show(ui);
                Field::new(&mut ed.lon)
                    .label("Longitude")
                    .hint("13.40")
                    .mono()
                    .width(wdt)
                    .error(ed.errors.get("lon").map(|_| "-180 to 180"))
                    .reserve()
                    .show(ui);
                Field::new(&mut ed.acc).label("Accuracy (m)").hint("50").mono().width(wdt).reserve().show(ui);
            });
        }
    }
    let _ = app;
}

fn advanced(app: &mut App, ui: &mut Ui, ed: &mut Editor) {
    let p = pal();
    heading(ui, "Browser");
    let mut options: Vec<(Option<String>, String)> =
        vec![(None, format!("Default ({})", app.default_engine().map(|e| e.label()).unwrap_or_else(|| "none found".into())))];
    options.extend(
        app.engines.iter().map(|e| (Some(e.path.to_string_lossy().to_string()), format!("{} {}", e.name, e.version.clone().unwrap_or_default()))),
    );
    if let Some(cur) = &ed.draft.engine
        && !options.iter().any(|(k, _)| k.as_ref() == Some(cur))
    {
        options.push((Some(cur.clone()), cur.clone()));
    }
    w::select(ui, "ed-engine", "Browser", &mut ed.draft.engine, &options, ui.available_width());
    hint(
        ui,
        "Any Chromium-based browser works: Chrome, Chromium, Edge or Brave. Extensions from the Chrome Web Store install normally and stay with the profile.",
    );
    ui.add_space(space::S4);
    heading(ui, "Window size");
    let wdt = (ui.available_width() - ui.spacing().item_spacing.x) / 2.0;
    ui.horizontal_top(|ui| {
        Field::new(&mut ed.win_w).label("Width").hint("Last used").width(wdt).show(ui);
        Field::new(&mut ed.win_h).label("Height").hint("Last used").width(wdt).show(ui);
    });
    message(ui, ed.errors.get("window"), "Leave both empty and the browser keeps the size you last used.");
    ui.add_space(space::S4);
    heading(ui, "Command-line switches");
    Field::new(&mut ed.args)
        .hint("--disable-features=Translate\n--force-dark-mode")
        .multiline(4)
        .mono()
        .error(ed.errors.get("args").map(|s| s.as_str()))
        .help("One per line, added when this profile starts.")
        .show(ui);
    let ignored: Vec<String> = ed
        .args
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("--"))
        .filter_map(|l| guise_core::launch::arg_problem(l).map(|why| format!("{}: {why}", l.split('=').next().unwrap_or(l))))
        .collect();
    if !ignored.is_empty() {
        ui.add_space(space::S1);
        w::callout(
            ui,
            Tone::Warn,
            "alert",
            if ignored.len() == 1 { "This switch will be left out" } else { "These switches will be left out" },
            &ignored.join("\n"),
        );
    }
    let notes: Vec<&str> = {
        let mut v: Vec<&str> = ed.args.lines().map(str::trim).filter(|l| l.starts_with("--")).filter_map(guise_core::launch::arg_note).collect();
        v.dedup();
        v
    };
    for note in notes {
        ui.add_space(space::S1);
        w::callout(ui, Tone::Info, "info", "About this switch", note);
    }
    if !ed.is_new {
        ui.add_space(space::S5);
        heading(ui, "Data");
        let dir = app.store.dir.browser_dir(&ed.draft.id);
        let size = app.sizes.get(&ed.draft.id).map(|b| guise_core::util::format_bytes(*b)).unwrap_or_else(|| "measuring…".into());
        ui.horizontal(|ui| {
            w::label(ui, format!("Uses {size}"), theme::sans(font_size::MD), p.text2);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(Button::new("Show folder").icon("folder").small()).clicked() {
                    crate::platform::reveal(&dir);
                }
            });
        });
        w::paint_text_clipped(
            ui,
            ui.cursor().min + vec2(0.0, 8.0),
            Align2::LEFT_CENTER,
            &dir.to_string_lossy(),
            theme::mono(font_size::XS),
            p.text3,
            ui.available_width(),
        );
        ui.add_space(space::S5);
        let running = app.is_live(&ed.draft.id);
        ui.horizontal_wrapped(|ui| {
            let id = ed.draft.id.clone();
            let c = ui.add(Button::new("Clear cookies and site data").small().enabled(!running));
            if c.clicked() {
                app.dialog = Some(Dialog::ConfirmClear { id: id.clone(), kind: ClearKind::Cookies, origin: Some(c.rect) });
            }
            let h = ui.add(Button::new("Clear history").small().enabled(!running));
            if h.clicked() {
                app.dialog = Some(Dialog::ConfirmClear { id: id.clone(), kind: ClearKind::History, origin: Some(h.rect) });
            }
            let k = ui.add(Button::new("Clear cache").small().enabled(!running));
            if k.clicked() {
                match app.store.clear_browser_data(&id, ClearKind::Cache) {
                    Ok(()) => {
                        let ctx = ui.ctx().clone();
                        app.toast(&ctx, Tone::Ok, "Cache cleared", "");
                        app.bg.send(crate::bg::Cmd::Size { id: id.clone() });
                    }
                    Err(e) => {
                        let ctx = ui.ctx().clone();
                        app.toast(&ctx, Tone::Danger, "Couldn't clear the cache", e.to_string());
                    }
                }
            }
        });
        if running {
            hint(ui, "Stop the profile to clear its data.");
        }
        ui.add_space(space::S5);
        heading(ui, "Fingerprint seed");
        ui.horizontal(|ui| {
            w::label(ui, format!("{:016x}", ed.draft.fingerprint.seed), theme::mono(font_size::SM), p.text2);
            let copied_id = egui::Id::unique(("seed-copied", ed.draft.id.as_str()));
            let now = ui.input(|i| i.time);
            let copied = ui.ctx().data(|d| d.get_temp::<f64>(copied_id)).is_some_and(|t| now - t < 1.6);
            if w::icon_button(ui, if copied { "check" } else { "copy" }, if copied { "Copied" } else { "Copy seed" }).clicked() {
                ui.ctx().copy_text(format!("{:016x}", ed.draft.fingerprint.seed));
                ui.ctx().data_mut(|d| d.insert_temp(copied_id, now));
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(1700));
            }
            if copied {
                w::label(ui, "Copied", theme::sans(font_size::SM), p.ok);
            }
        });
    }
    let _ = height::MD;
}
