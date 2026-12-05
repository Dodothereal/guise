//! Modal dialogs: confirmations and the multi-step tasks that need focus.

use egui::{Align, Context, Id, Layout, Rect, Sense, Ui, pos2, vec2};
use fluid::{font_size, height, space};
use guise_core::model::*;
use guise_core::store::{self, ClearKind, CloneMode};
use guise_core::{fingerprint, proxy};

use crate::app::App;
use crate::ui::icons;
use crate::ui::overlay;
use crate::ui::theme::{self, Tone};
use crate::ui::widgets::{self as w, Button, Field, Kind, pal};

pub enum Dialog {
    Welcome,
    NoBrowser,
    ConfirmDelete { ids: Vec<String>, origin: Option<Rect> },
    ConfirmDeleteProxy { id: String, origin: Option<Rect> },
    ConfirmClear { id: String, kind: ClearKind, origin: Option<Rect> },
    ConfirmStop { ids: Vec<String> },
    Bulk(BulkDialog),
    Import(ImportDialog),
    Proxy(ProxyDialog),
    Group(GroupDialog),
    Assign(AssignDialog),
    Clone(CloneDialog),
    OpenPage { ids: Vec<String>, url: String },
}

impl Dialog {
    pub fn bulk(app: &App, origin: Option<Rect>) -> Self {
        Dialog::Bulk(BulkDialog {
            count: "10".into(),
            pattern: "Profile {n}".into(),
            group: app.group_filter.clone(),
            proxies: if app.proxies.is_empty() { BulkProxy::None } else { BulkProxy::RoundRobin },
            pasted: String::new(),
            os: app.settings.new_profile.os,
            launch: false,
            origin,
            error: None,
        })
    }
    pub fn import_proxies(origin: Option<Rect>) -> Self {
        Dialog::Import(ImportDialog { text: String::new(), kind: ProxyKind::Http, check: true, origin })
    }
    pub fn new_group(app: &App, origin: Option<Rect>, assign: Vec<String>) -> Self {
        Dialog::Group(GroupDialog {
            id: None,
            name: String::new(),
            color: (app.groups.len() % 10) as u8,
            origin,
            assign,
            confirm_delete: false,
            error: None,
        })
    }
    pub fn edit_group(app: &App, gid: &str, origin: Option<Rect>) -> Self {
        let g = app.groups.iter().find(|g| g.id == gid);
        Dialog::Group(GroupDialog {
            id: Some(gid.to_string()),
            name: g.map(|g| g.name.clone()).unwrap_or_default(),
            color: g.map(|g| g.color).unwrap_or(0),
            origin,
            assign: Vec::new(),
            confirm_delete: false,
            error: None,
        })
    }
    pub fn assign_proxies(ids: Vec<String>) -> Self {
        Dialog::Assign(AssignDialog { ids, mode: AssignMode::RoundRobin, one: String::new() })
    }
    pub fn add_proxy(origin: Option<Rect>) -> Self {
        Dialog::Proxy(ProxyDialog::new(None, origin))
    }
    pub fn edit_proxy(sp: &SavedProxy, origin: Option<Rect>) -> Self {
        Dialog::Proxy(ProxyDialog::new(Some(sp), origin))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BulkProxy {
    None,
    RoundRobin,
    Pasted,
}

pub struct BulkDialog {
    count: String,
    pattern: String,
    group: Option<String>,
    proxies: BulkProxy,
    pasted: String,
    os: OsChoice,
    launch: bool,
    origin: Option<Rect>,
    error: Option<String>,
}

pub struct ImportDialog {
    text: String,
    kind: ProxyKind,
    check: bool,
    origin: Option<Rect>,
}

pub struct ProxyDialog {
    id: Option<String>,
    label: String,
    paste: String,
    paste_error: Option<String>,
    kind: ProxyKind,
    host: String,
    port: String,
    user: String,
    pass: String,
    origin: Option<Rect>,
    check_key: u64,
    error: Option<String>,
}

impl ProxyDialog {
    fn new(sp: Option<&SavedProxy>, origin: Option<Rect>) -> Self {
        let c = sp.map(|s| s.config.clone()).unwrap_or_default();
        ProxyDialog {
            id: sp.map(|s| s.id.clone()),
            label: sp.map(|s| s.label.clone()).unwrap_or_default(),
            paste: String::new(),
            paste_error: None,
            kind: c.kind,
            host: c.host.clone(),
            port: if c.port == 0 { String::new() } else { c.port.to_string() },
            user: c.username.clone(),
            pass: c.password.clone(),
            origin,
            check_key: sp.map(|s| crate::views::proxies::check_key(&s.id)).unwrap_or_else(|| fastrand::u64(..)),
            error: None,
        }
    }
    fn config(&self) -> ProxyConfig {
        ProxyConfig {
            kind: self.kind,
            host: self.host.trim().to_string(),
            port: self.port.trim().parse().unwrap_or(0),
            username: self.user.clone(),
            password: self.pass.clone(),
        }
    }
}

pub struct GroupDialog {
    id: Option<String>,
    name: String,
    color: u8,
    origin: Option<Rect>,
    assign: Vec<String>,
    confirm_delete: bool,
    error: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AssignMode {
    RoundRobin,
    One,
    Remove,
}

pub struct AssignDialog {
    ids: Vec<String>,
    mode: AssignMode,
    one: String,
}

pub struct CloneDialog {
    id: String,
    name: String,
    mode: CloneMode,
    origin: Option<Rect>,
    /// Which proxy the copy uses: `None` none, `Some("")` the original's, or a saved proxy's id.
    proxy: Option<String>,
}

impl CloneDialog {
    pub fn new(p: &Profile, origin: Option<Rect>) -> Self {
        // A copy with a new identity shouldn't share the original's IP address unless asked to.
        CloneDialog { id: p.id.clone(), name: format!("{} copy", p.name), mode: CloneMode::ExtensionsOnly, origin, proxy: None }
    }
}

fn footer(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.add_space(space::S5);
    let width = ui.available_width();
    let h = height::MD;
    // Right under the content, unless the dialog's body scrolls: then the buttons stay in view at
    // the bottom of what can be seen, over the content, instead of scrolling away with it.
    let natural = ui.cursor().top();
    let top = natural.min(ui.clip_rect().bottom() - h);
    let left = ui.cursor().left();
    ui.allocate_space(vec2(width, h));
    let rect = Rect::from_min_size(pos2(left, top), vec2(width, h));
    if top < natural - 0.5 {
        let p = pal();
        let back =
            Rect::from_min_max(pos2(rect.left() - space::S6, rect.top() - space::S3), pos2(rect.right() + space::S6, rect.bottom() + space::S6));
        ui.painter().rect_filled(back, 0.0, p.surface2);
        ui.painter().hline(back.x_range(), back.top(), egui::Stroke::new(1.0, p.line));
        // Nothing underneath can be clicked through the backdrop.
        let _ = ui.interact(back.intersect(ui.clip_rect()), ui.scope_id().with("footer-shield"), Sense::CLICK);
    }
    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(Layout::right_to_left(Align::Center)));
    row.spacing_mut().item_spacing.x = space::S2;
    add(&mut row);
}

fn body_text(ui: &mut Ui, text: &str) {
    let p = pal();
    w::wrapped(ui, text, theme::sans(font_size::MD), p.text2);
}

pub fn show(app: &mut App, ctx: &Context) {
    let Some(mut d) = app.dialog.take() else { return };
    let id = Id::unique("dialog");
    let mut open = app.dialog_closing.is_none();
    let mut done = false;
    match &mut d {
        Dialog::Welcome => {
            let engine = app.default_engine();
            open = overlay::dialog(ctx, id, open, None, "Welcome to Guise", 520.0, |ui| {
                let p = pal();
                body_text(ui, "Run as many browsers as you need, side by side, each one a separate person to the sites it visits.");
                ui.add_space(space::S4);
                for (icon, title, text) in [
                    ("layers", "Isolated", "Every profile has its own cookies, logins, storage and extensions. Tabs can't be dragged between them."),
                    ("save", "Persistent", "Close a profile and open it again: everything is where you left it, like a normal browser."),
                    (
                        "shield",
                        "Unlinkable",
                        "Each profile has its own fingerprint and can use its own proxy, so sites can't tell they belong together.",
                    ),
                ] {
                    ui.horizontal_top(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
                        ui.painter().rect_filled(r, w::cr(10.0), p.accent_soft);
                        icons::paint(ui.painter(), icon, r.shrink(8.0), p.accent_hi);
                        ui.add_space(space::S2);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            w::label(ui, title, theme::medium(font_size::MD), p.text);
                            w::wrapped(ui, text, theme::sans(font_size::SM), p.text2);
                        });
                    });
                    ui.add_space(space::S3);
                }
                match &engine {
                    Some(e) => w::callout(
                        ui,
                        Tone::Ok,
                        "check-circle",
                        &format!("Ready: profiles open in {}", e.label()),
                        "Change the browser any time in Settings.",
                    ),
                    None if !app.engines_loaded => w::callout(ui, Tone::Info, "info", "Looking for installed browsers…", ""),
                    None => {
                        w::callout(ui, Tone::Warn, "alert", "No browser found", "Install Google Chrome, Chromium, Edge or Brave to start profiles.")
                    }
                }
                footer(ui, |ui| {
                    let b = ui.add(Button::primary("Create your first profile").icon("plus"));
                    if b.clicked() {
                        done = true;
                        app.open_new_profile(Some(b.rect));
                    }
                    if ui.add(Button::new("Not now")).clicked() {
                        done = true;
                    }
                });
            });
            if !open || done {
                app.settings.show_onboarding = false;
                app.save_settings();
            }
        }
        Dialog::NoBrowser => {
            open = overlay::dialog(ctx, id, open, None, "No browser found", 460.0, |ui| {
                body_text(
                    ui,
                    "Profiles run in a Chromium-based browser installed on this computer: Google Chrome, Chromium, Microsoft Edge or Brave. None was found in the usual places.",
                );
                footer(ui, |ui| {
                    if ui.add(Button::primary("Get Google Chrome").icon("external")).clicked() {
                        crate::platform::open("https://www.google.com/chrome/");
                        done = true;
                    }
                    if ui.add(Button::new("Choose a browser")).clicked() {
                        app.view = crate::app::View::Settings;
                        app.settings_section = crate::views::settings::Section::Browser;
                        done = true;
                    }
                });
            });
        }
        Dialog::ConfirmDelete { ids, origin } => {
            let n = ids.len();
            let title = if n == 1 {
                format!("Delete {}?", app.profile(&ids[0]).map(|p| p.name.clone()).unwrap_or_else(|| "this profile".into()))
            } else {
                format!("Delete {n} profiles?")
            };
            let ids2 = ids.clone();
            open = overlay::dialog(ctx, id, open, *origin, &title, 460.0, |ui| {
                body_text(ui, "Their cookies, logins, history, extensions and fingerprints are removed from this computer. This can't be undone.");
                let running = ids2.iter().filter(|i| app.is_live(i)).count();
                if running > 0 {
                    ui.add_space(space::S3);
                    w::callout(
                        ui,
                        Tone::Warn,
                        "alert",
                        &format!("{running} of them {} running", if running == 1 { "is" } else { "are" }),
                        "Running profiles are skipped. Stop them first.",
                    );
                }
                footer(ui, |ui| {
                    // The button counts what it will actually delete: running profiles are skipped.
                    let deletable = n - running;
                    let label = match (n, deletable) {
                        (1, _) => "Delete profile".to_string(),
                        (_, 0) => "Delete".to_string(),
                        (_, 1) => "Delete 1 profile".to_string(),
                        (_, d) => format!("Delete {d} profiles"),
                    };
                    if ui.add(Button::new(&label).kind(Kind::DangerSolid).icon("trash").enabled(deletable > 0)).clicked() {
                        app.delete_profiles(ctx, &ids2);
                        done = true;
                    }
                    if ui.add(Button::new("Cancel")).clicked() {
                        done = true;
                    }
                });
            });
        }
        Dialog::ConfirmDeleteProxy { id: sid, origin } => {
            let name = app.proxies.iter().find(|s| &s.id == sid).map(crate::views::proxies::proxy_name).unwrap_or_else(|| "this proxy".into());
            let users: Vec<String> =
                app.profiles.iter().filter(|x| matches!(&x.proxy, ProxySetting::Saved { id } if id == sid)).map(|x| x.name.clone()).collect();
            let sid2 = sid.clone();
            open = overlay::dialog(ctx, id, open, *origin, &format!("Delete {name}?"), 460.0, |ui| {
                if users.is_empty() {
                    body_text(ui, "No profile uses it. Its address and sign-in are removed from Guise.");
                } else {
                    let n = users.len();
                    let names = if n <= 3 { users.join(", ") } else { format!("{}, and {} more", users[..2].join(", "), n - 2) };
                    body_text(
                        ui,
                        &format!(
                            "{n} profile{} use{} it: {names}. {} will connect without a proxy, from this computer's own IP address, the next time {} start{}.",
                            if n == 1 { "" } else { "s" },
                            if n == 1 { "s" } else { "" },
                            if n == 1 { "It" } else { "They" },
                            if n == 1 { "it" } else { "they" },
                            if n == 1 { "s" } else { "" },
                        ),
                    );
                    ui.add_space(space::S3);
                    w::callout(
                        ui,
                        Tone::Warn,
                        "alert",
                        "Their sites will see your real location",
                        "Give them another proxy in their editor first if that matters.",
                    );
                }
                footer(ui, |ui| {
                    if ui.add(Button::new("Delete proxy").kind(Kind::DangerSolid).icon("trash")).clicked() {
                        crate::views::proxies::delete_proxy(app, ctx, &sid2);
                        done = true;
                    }
                    if ui.add(Button::new("Cancel")).clicked() {
                        done = true;
                    }
                });
            });
        }
        Dialog::ConfirmClear { id: pid, kind, origin } => {
            let name = app.profile(pid).map(|p| p.name.clone()).unwrap_or_default();
            let (title, body, action) = match kind {
                ClearKind::Cookies => (
                    format!("Clear cookies and site data of {name}?"),
                    "You'll be signed out of every site in this profile. Extensions, bookmarks and saved passwords stay.",
                    "Clear cookies",
                ),
                ClearKind::History => {
                    (format!("Clear the history of {name}?"), "Visited pages and open tabs from last time are removed. Logins stay.", "Clear history")
                }
                ClearKind::Cache => (format!("Clear the cache of {name}?"), "Pages load a little slower the first time afterwards.", "Clear cache"),
            };
            let (pid2, kind2) = (pid.clone(), *kind);
            open = overlay::dialog(ctx, id, open, *origin, &title, 460.0, |ui| {
                body_text(ui, body);
                footer(ui, |ui| {
                    if ui.add(Button::new(action).kind(Kind::DangerSolid)).clicked() {
                        match app.store.clear_browser_data(&pid2, kind2) {
                            Ok(()) => app.toast(ctx, Tone::Ok, "Cleared", name.clone()),
                            Err(e) => app.toast(ctx, Tone::Danger, "Couldn't clear the data", e.to_string()),
                        }
                        app.bg.send(crate::bg::Cmd::Size { id: pid2.clone() });
                        done = true;
                    }
                    if ui.add(Button::new("Cancel")).clicked() {
                        done = true;
                    }
                });
            });
        }
        Dialog::ConfirmStop { ids } => {
            let ids2 = ids.clone();
            let title = if ids.len() == 1 {
                format!("Stop {}?", app.profile(&ids[0]).map(|p| p.name.clone()).unwrap_or_default())
            } else {
                format!("Stop {} profiles?", ids.len())
            };
            open = overlay::dialog(ctx, id, open, None, &title, 420.0, |ui| {
                body_text(ui, "Their windows close. Tabs and logins are kept and come back next time.");
                footer(ui, |ui| {
                    if ui.add(Button::primary("Stop")).clicked() {
                        for i in &ids2 {
                            app.stop(i);
                        }
                        done = true;
                    }
                    if ui.add(Button::new("Cancel")).clicked() {
                        done = true;
                    }
                });
            });
        }
        Dialog::Bulk(b) => {
            let origin = b.origin;
            open = overlay::dialog(ctx, id, open, origin, "Create several profiles", 540.0, |ui| bulk(app, ui, b, &mut done));
        }
        Dialog::Import(imp) => {
            let origin = imp.origin;
            open = overlay::dialog(ctx, id, open, origin, "Import proxies", 560.0, |ui| import(app, ui, imp, &mut done));
        }
        Dialog::Proxy(pd) => {
            let origin = pd.origin;
            let title = if pd.id.is_some() { "Edit proxy" } else { "Add a proxy" };
            open = overlay::dialog(ctx, id, open, origin, title, 540.0, |ui| proxy_dialog(app, ui, pd, &mut done));
        }
        Dialog::Group(g) => {
            let origin = g.origin;
            let title = if g.id.is_some() { "Edit group" } else { "New group" };
            open = overlay::dialog(ctx, id, open, origin, title, 440.0, |ui| group_dialog(app, ui, g, &mut done));
        }
        Dialog::Assign(a) => {
            open = overlay::dialog(ctx, id, open, None, "Assign proxies", 480.0, |ui| assign(app, ui, a, &mut done));
        }
        Dialog::OpenPage { ids, url } => {
            let n = ids.len();
            let ids2 = ids.clone();
            let title = if n == 1 { "Open a page".to_string() } else { format!("Open a page in {n} profiles") };
            open = overlay::dialog(ctx, id, open, None, &title, 480.0, |ui| {
                body_text(
                    ui,
                    "Opens the page in a new tab of each profile, starting the ones that aren't running. Handy for installing the same extension from the Chrome Web Store everywhere.",
                );
                ui.add_space(space::S3);
                let out = Field::new(url).label("Page").hint("https://chromewebstore.google.com/detail/…").id(Id::unique("open-page-url")).show(ui);
                if url.is_empty() && !out.response.has_focus() && ui.ctx().memory(|m| m.focused().is_none()) {
                    out.response.request_focus();
                }
                let go = out.submitted;
                footer(ui, |ui| {
                    if (ui.add(Button::primary("Open").enabled(!url.trim().is_empty())).clicked() || go) && !url.trim().is_empty() {
                        app.open_url_in(&ids2, url);
                        done = true;
                    }
                    if ui.add(Button::new("Cancel")).clicked() {
                        done = true;
                    }
                });
            });
        }
        Dialog::Clone(c) => {
            let origin = c.origin;
            open = overlay::dialog(ctx, id, open, origin, "Duplicate profile", 480.0, |ui| clone_dialog(app, ui, c, &mut done));
        }
    }
    let now = ctx.input(|i| i.time);
    if app.dialog.is_some() {
        // An action opened another dialog: it replaces this one right away.
        app.dialog_closing = None;
        return;
    }
    if (!open || done) && app.dialog_closing.is_none() {
        app.dialog_closing = Some(now);
    }
    if let Some(t0) = app.dialog_closing {
        if now - t0 > 0.22 || w::reduced_motion() {
            app.dialog_closing = None;
            return;
        }
        ctx.request_repaint();
    }
    app.dialog = Some(d);
}

fn bulk(app: &mut App, ui: &mut Ui, b: &mut BulkDialog, done: &mut bool) {
    let p = pal();
    body_text(ui, "Each profile gets its own storage and its own generated identity.");
    ui.add_space(space::S4);
    let pasted: Vec<ProxyConfig> = if b.proxies == BulkProxy::Pasted {
        proxy::parse_list(&b.pasted, ProxyKind::Http).into_iter().filter_map(|r| r.ok()).collect()
    } else {
        Vec::new()
    };
    let wdt = ui.available_width();
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(130.0);
            if b.proxies == BulkProxy::Pasted {
                w::label(ui, "How many", theme::medium(font_size::SM), p.text2);
                w::label(ui, pasted.len().to_string(), theme::mono(font_size::MD), p.text);
                w::label(ui, "One per proxy", theme::sans(font_size::SM), p.text3);
            } else {
                Field::new(&mut b.count)
                    .label("How many")
                    .hint("10")
                    .mono()
                    .width(130.0)
                    .error(b.error.as_deref().map(|_| "1 to 500"))
                    .reserve()
                    .show(ui);
            }
        });
        Field::new(&mut b.pattern)
            .label("Names")
            .hint("Profile {n}")
            .width(wdt - 130.0 - ui.spacing().item_spacing.x)
            .help("{n} becomes 1, 2, 3…")
            .reserve()
            .show(ui);
    });
    w::label(ui, "Group", theme::medium(font_size::SM), p.text2);
    let mut options: Vec<(Option<String>, String)> = vec![(None, "No group".into())];
    options.extend(app.groups.iter().map(|g| (Some(g.id.clone()), g.name.clone())));
    w::select(ui, "bulk-group", "Group", &mut b.group, &options, ui.available_width());
    ui.add_space(space::S3);
    w::label(ui, "Proxies", theme::medium(font_size::SM), p.text2);
    w::segmented_ex(
        ui,
        "bulk-proxy",
        &mut b.proxies,
        &[(BulkProxy::None, "None"), (BulkProxy::RoundRobin, "Spread saved proxies"), (BulkProxy::Pasted, "Paste a list")],
        None,
        true,
    );
    ui.add_space(space::S1);
    match b.proxies {
        BulkProxy::None => {
            w::wrapped(ui, "Profiles use this computer's connection. You can add proxies later.", theme::sans(font_size::SM), p.text3);
        }
        BulkProxy::RoundRobin => {
            let n = app.proxies.len();
            let msg = if n == 0 {
                "There are no saved proxies yet.".to_string()
            } else {
                format!("Each profile gets the next of your {n} saved proxies, least used first.")
            };
            w::wrapped(ui, &msg, theme::sans(font_size::SM), if n == 0 { p.warn } else { p.text3 });
        }
        BulkProxy::Pasted => {
            Field::new(&mut b.pasted).hint("host:port:user:pass\nsocks5://user:pass@host:1080").multiline(5).mono().show(ui);
            let total = proxy::parse_list(&b.pasted, ProxyKind::Http);
            let bad = total.iter().filter(|r| r.is_err()).count();
            if bad > 0 {
                w::label(
                    ui,
                    format!("{bad} line{} can't be read and will be skipped", if bad == 1 { "" } else { "s" }),
                    theme::sans(font_size::SM),
                    p.warn,
                );
            }
        }
    }
    ui.add_space(space::S3);
    w::label(ui, "Operating system", theme::medium(font_size::SM), p.text2);
    let os_options: Vec<(OsChoice, String)> = OsChoice::ALL.iter().map(|o| (*o, o.label().to_string())).collect();
    w::select(ui, "bulk-os", "Operating system", &mut b.os, &os_options, ui.available_width());
    ui.add_space(space::S3);
    w::switch_row(ui, &mut b.launch, "Launch them when created", "They start a few at a time, as set in Settings.");
    let count: usize = if b.proxies == BulkProxy::Pasted { pasted.len() } else { b.count.trim().parse().unwrap_or(0) };
    footer(ui, |ui| {
        let label = format!("Create {count} profile{}", if count == 1 { "" } else { "s" });
        if ui.add(Button::primary(&label).enabled(count > 0)).clicked() {
            if count == 0 || count > 500 {
                b.error = Some("count".into());
                return;
            }
            let mut created = Vec::new();
            let mut defaults = app.settings.new_profile.clone();
            defaults.os = b.os;
            // Least-used saved proxies first.
            let mut pool: Vec<(usize, String)> = app
                .proxies
                .iter()
                .map(|s| (app.profiles.iter().filter(|x| matches!(&x.proxy, ProxySetting::Saved { id } if id == &s.id)).count(), s.id.clone()))
                .collect();
            pool.sort();
            let mut next = app.profiles.len() + 1;
            for i in 0..count {
                let name = loop {
                    let candidate =
                        if b.pattern.contains("{n}") { b.pattern.replace("{n}", &next.to_string()) } else { format!("{} {next}", b.pattern.trim()) };
                    next += 1;
                    if !app.profiles.iter().any(|x| x.name == candidate) {
                        break candidate;
                    }
                };
                let now = guise_core::util::now();
                let mut prof = Profile {
                    id: store::new_id(),
                    name,
                    created_at: now,
                    updated_at: now,
                    color: fastrand::u8(0..10),
                    group: b.group.clone(),
                    fingerprint: fingerprint::generate(fingerprint::random_seed(), &defaults),
                    startup: defaults.startup.clone(),
                    mark_windows: defaults.mark_windows,
                    ..Default::default()
                };
                match b.proxies {
                    BulkProxy::None => {}
                    BulkProxy::RoundRobin => {
                        if !pool.is_empty() {
                            prof.proxy = ProxySetting::Saved { id: pool[i % pool.len()].1.clone() };
                        }
                    }
                    BulkProxy::Pasted => prof.proxy = ProxySetting::Custom(pasted[i].clone()),
                }
                if app.save_profile(prof.clone()).is_ok() {
                    created.push(prof.id);
                }
            }
            let n = created.len();
            app.toast(ui.ctx(), Tone::Ok, format!("{n} profiles created"), "Each has its own storage and identity.");
            if b.launch {
                app.launch_many(created);
            }
            *done = true;
        }
        if ui.add(Button::new("Cancel")).clicked() {
            *done = true;
        }
    });
}

fn import(app: &mut App, ui: &mut Ui, imp: &mut ImportDialog, done: &mut bool) {
    let p = pal();
    body_text(ui, "Paste one proxy per line, in any common format. Lines starting with # are ignored.");
    ui.add_space(space::S3);
    Field::new(&mut imp.text)
        .hint("1.2.3.4:8080\n5.6.7.8:1080:user:pass\nsocks5://user:pass@host:1080\nhttp://user:pass@gate.example.com:7000")
        .multiline(8)
        .mono()
        .limit(1_000_000)
        .show(ui);
    ui.add_space(space::S2);
    w::label(ui, "Type, for lines that don't say", theme::medium(font_size::SM), p.text2);
    w::segmented_ex(
        ui,
        "import-kind",
        &mut imp.kind,
        &[(ProxyKind::Http, "HTTP"), (ProxyKind::Https, "HTTPS"), (ProxyKind::Socks5, "SOCKS5"), (ProxyKind::Socks4, "SOCKS4")],
        None,
        true,
    );
    let parsed = proxy::parse_list(&imp.text, imp.kind);
    let good: Vec<ProxyConfig> = parsed.iter().filter_map(|r| r.as_ref().ok().cloned()).collect();
    let bad: Vec<(usize, String)> = parsed.iter().filter_map(|r| r.as_ref().err().cloned()).collect();
    let duplicates = good.iter().filter(|c| app.proxies.iter().any(|s| &s.config == *c)).count();
    ui.add_space(space::S3);
    if !imp.text.trim().is_empty() {
        let mut msg = format!("{} ready", good.len() - duplicates);
        if duplicates > 0 {
            msg.push_str(&format!(" · {duplicates} already saved"));
        }
        if !bad.is_empty() {
            msg.push_str(&format!(" · {} skipped (line {}: {})", bad.len(), bad[0].0, bad[0].1));
        }
        w::wrapped(ui, &msg, theme::sans(font_size::SM), if bad.is_empty() { p.text2 } else { p.warn });
    }
    ui.add_space(space::S2);
    w::switch_row(ui, &mut imp.check, "Check them after importing", "Finds each proxy's location and speed in the background.");
    let n = good.len() - duplicates;
    footer(ui, |ui| {
        let label = match n {
            0 => "Import proxies".to_string(),
            1 => "Import 1 proxy".to_string(),
            n => format!("Import {n} proxies"),
        };
        if ui.add(Button::primary(&label).enabled(n > 0)).clicked() {
            let now = guise_core::util::now();
            let mut new_ids = Vec::new();
            for c in good {
                if app.proxies.iter().any(|s| s.config == c) {
                    continue;
                }
                let sp = SavedProxy { id: store::new_id(), label: String::new(), config: c, created_at: now, last_check: None };
                new_ids.push((sp.id.clone(), sp.config.clone()));
                app.proxies.push(sp);
            }
            app.save_proxies();
            if imp.check {
                for (sid, c) in &new_ids {
                    app.check_proxy(crate::views::proxies::check_key(sid), Some(c.clone()));
                }
            }
            app.toast(ui.ctx(), Tone::Ok, format!("{} proxies imported", new_ids.len()), if imp.check { "Checking them now." } else { "" });
            app.view = crate::app::View::Proxies;
            *done = true;
        }
        if ui.add(Button::new("Cancel")).clicked() {
            *done = true;
        }
    });
}

fn proxy_dialog(app: &mut App, ui: &mut Ui, pd: &mut ProxyDialog, done: &mut bool) {
    let p = pal();
    Field::new(&mut pd.label).label("Name").hint("Optional, e.g. Berlin residential").limit(60).show(ui);
    ui.add_space(space::S1);
    let before = pd.paste.clone();
    Field::new(&mut pd.paste)
        .label("Paste a proxy")
        .hint("socks5://user:pass@host:1080 or host:port:user:pass")
        .mono()
        .error(pd.paste_error.as_deref())
        .reserve()
        .show(ui);
    if pd.paste != before && !pd.paste.trim().is_empty() {
        match proxy::parse(&pd.paste, pd.kind) {
            Ok(c) => {
                pd.kind = c.kind;
                pd.host = c.host;
                pd.port = c.port.to_string();
                pd.user = c.username;
                pd.pass = c.password;
                pd.paste_error = None;
            }
            Err(e) => pd.paste_error = Some(e),
        }
    }
    w::label(ui, "Type", theme::medium(font_size::SM), p.text2);
    w::segmented_ex(
        ui,
        "pd-kind",
        &mut pd.kind,
        &[(ProxyKind::Http, "HTTP"), (ProxyKind::Https, "HTTPS"), (ProxyKind::Socks5, "SOCKS5"), (ProxyKind::Socks4, "SOCKS4")],
        None,
        true,
    );
    ui.add_space(space::S3);
    let wdt = ui.available_width();
    let gap = ui.spacing().item_spacing.x;
    ui.horizontal_top(|ui| {
        Field::new(&mut pd.host).label("Host").hint("proxy.example.com").mono().width(wdt - 110.0 - gap).show(ui);
        Field::new(&mut pd.port).label("Port").hint(&pd.kind.default_port().to_string()).mono().width(110.0).show(ui);
    });
    ui.horizontal_top(|ui| {
        let half = (wdt - gap) / 2.0;
        Field::new(&mut pd.user).label("Username").hint("Optional").width(half).show(ui);
        Field::new(&mut pd.pass).label("Password").hint("Optional").password(true).width(half).id(Id::unique("pd-pass")).show(ui);
    });
    if let Some(e) = &pd.error {
        w::label(ui, e, theme::sans(font_size::SM), p.danger);
    }
    ui.add_space(space::S2);
    let cfg = pd.config();
    if ui.add(Button::new("Check proxy").icon("activity").enabled(cfg.is_valid())).clicked() {
        app.check_proxy(pd.check_key, Some(cfg.clone()));
    }
    ui.add_space(space::S2);
    crate::views::editor::check_result(app, ui, pd.check_key);
    footer(ui, |ui| {
        if ui.add(Button::primary("Save proxy")).clicked() {
            if !cfg.is_valid() {
                pd.error = Some("Enter a host and a port from 1 to 65535.".into());
                return;
            }
            match &pd.id {
                Some(sid) => {
                    if let Some(sp) = app.proxies.iter_mut().find(|s| &s.id == sid) {
                        if sp.config != cfg {
                            sp.last_check = None;
                        }
                        sp.config = cfg.clone();
                        sp.label = pd.label.trim().to_string();
                    }
                }
                None => {
                    let sp = SavedProxy {
                        id: store::new_id(),
                        label: pd.label.trim().to_string(),
                        config: cfg.clone(),
                        created_at: guise_core::util::now(),
                        last_check: None,
                    };
                    // Carry over a check already made in this dialog.
                    if let Some(crate::app::Check::Done(r)) = app.checks.get(&pd.check_key).cloned() {
                        let key = crate::views::proxies::check_key(&sp.id);
                        app.checks.insert(key, crate::app::Check::Done(r));
                    }
                    app.proxies.push(sp);
                }
            }
            app.save_proxies();
            *done = true;
        }
        if ui.add(Button::new("Cancel")).clicked() {
            *done = true;
        }
    });
}

fn group_dialog(app: &mut App, ui: &mut Ui, g: &mut GroupDialog, done: &mut bool) {
    let p = pal();
    let out = Field::new(&mut g.name)
        .label("Name")
        .hint("Shopping, Clients, Research…")
        .limit(40)
        .error(g.error.as_deref())
        .reserve()
        .id(Id::unique("group-name"))
        .show(ui);
    if g.name.is_empty() && !out.response.has_focus() && ui.ctx().memory(|m| m.focused().is_none()) {
        out.response.request_focus();
    }
    w::label(ui, "Colour", theme::medium(font_size::SM), p.text2);
    let colors = p.tags();
    w::swatches(ui, &mut g.color, &colors, Some(&["Ember", "Sky", "Lilac", "Mint", "Amber", "Coral", "Teal", "Rose", "Lime", "Stone"]));
    let count = g.id.as_ref().map(|gid| app.profiles.iter().filter(|x| x.group.as_ref() == Some(gid)).count()).unwrap_or(0);
    let submit = out.submitted;
    footer(ui, |ui| {
        let label = if g.id.is_some() {
            "Save group"
        } else if g.assign.is_empty() {
            "Create group"
        } else {
            "Create and move"
        };
        if ui.add(Button::primary(label)).clicked() || submit {
            let name = g.name.trim().to_string();
            if name.is_empty() {
                g.error = Some("Give the group a name.".into());
                return;
            }
            if app.groups.iter().any(|x| x.name.eq_ignore_ascii_case(&name) && Some(&x.id) != g.id.as_ref()) {
                g.error = Some("A group with this name already exists.".into());
                return;
            }
            let gid = match &g.id {
                Some(gid) => {
                    if let Some(x) = app.groups.iter_mut().find(|x| &x.id == gid) {
                        x.name = name;
                        x.color = g.color;
                    }
                    gid.clone()
                }
                None => {
                    let ng = Group { id: store::new_id(), name, color: g.color, created_at: guise_core::util::now() };
                    let gid = ng.id.clone();
                    app.groups.push(ng);
                    gid
                }
            };
            app.save_groups();
            for pid in &g.assign {
                if let Some(mut prof) = app.profile(pid).cloned() {
                    prof.group = Some(gid.clone());
                    let _ = app.save_profile(prof);
                }
            }
            *done = true;
        }
        if ui.add(Button::new("Cancel")).clicked() {
            *done = true;
        }
        if let Some(gid) = g.id.clone() {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let label = if g.confirm_delete { "Click again to delete" } else { "Delete group" };
                if ui.add(Button::ghost(label).icon("trash")).on_hover_text(format!("Its {count} profiles stay, without a group")).clicked() {
                    if g.confirm_delete {
                        app.groups.retain(|x| x.id != gid);
                        app.save_groups();
                        let members: Vec<String> = app.profiles.iter().filter(|x| x.group.as_ref() == Some(&gid)).map(|x| x.id.clone()).collect();
                        for pid in members {
                            if let Some(mut prof) = app.profile(&pid).cloned() {
                                prof.group = None;
                                let _ = app.save_profile(prof);
                            }
                        }
                        if app.group_filter.as_ref() == Some(&gid) {
                            app.group_filter = None;
                        }
                        *done = true;
                    } else {
                        g.confirm_delete = true;
                    }
                }
            });
        }
    });
}

fn assign(app: &mut App, ui: &mut Ui, a: &mut AssignDialog, done: &mut bool) {
    let p = pal();
    let n = a.ids.len();
    body_text(ui, &format!("Choose proxies for the {n} selected profile{}.", if n == 1 { "" } else { "s" }));
    ui.add_space(space::S3);
    w::segmented_ex(
        ui,
        "assign-mode",
        &mut a.mode,
        &[(AssignMode::RoundRobin, "Spread saved proxies"), (AssignMode::One, "One for all"), (AssignMode::Remove, "No proxy")],
        None,
        true,
    );
    ui.add_space(space::S2);
    match a.mode {
        AssignMode::RoundRobin => {
            let msg = if app.proxies.is_empty() {
                "There are no saved proxies yet. Import some on the Proxies page.".to_string()
            } else {
                format!("Each profile gets the next of your {} saved proxies, least used first.", app.proxies.len())
            };
            w::wrapped(ui, &msg, theme::sans(font_size::SM), if app.proxies.is_empty() { p.warn } else { p.text3 });
        }
        AssignMode::One => {
            let options: Vec<(String, String)> = app
                .proxies
                .iter()
                .map(|s| (s.id.clone(), if s.label.is_empty() { s.config.display() } else { format!("{} — {}", s.label, s.config.display()) }))
                .collect();
            if a.one.is_empty() {
                a.one = options.first().map(|o| o.0.clone()).unwrap_or_default();
            }
            w::select(ui, "assign-one", "Proxy", &mut a.one, &options, ui.available_width());
            w::wrapped(ui, "Profiles sharing a proxy share an IP address.", theme::sans(font_size::SM), p.text3);
        }
        AssignMode::Remove => {
            w::wrapped(ui, "The profiles will use this computer's connection.", theme::sans(font_size::SM), p.text3);
        }
    }
    footer(ui, |ui| {
        let enabled = match a.mode {
            AssignMode::RoundRobin | AssignMode::One => !app.proxies.is_empty(),
            AssignMode::Remove => true,
        };
        if ui.add(Button::primary("Assign").enabled(enabled)).clicked() {
            let mut pool: Vec<(usize, String)> = app
                .proxies
                .iter()
                .map(|s| {
                    (
                        app.profiles
                            .iter()
                            .filter(|x| !a.ids.contains(&x.id) && matches!(&x.proxy, ProxySetting::Saved { id } if id == &s.id))
                            .count(),
                        s.id.clone(),
                    )
                })
                .collect();
            pool.sort();
            for (i, pid) in a.ids.iter().enumerate() {
                if let Some(mut prof) = app.profile(pid).cloned() {
                    prof.proxy = match a.mode {
                        AssignMode::RoundRobin => ProxySetting::Saved { id: pool[i % pool.len()].1.clone() },
                        AssignMode::One => ProxySetting::Saved { id: a.one.clone() },
                        AssignMode::Remove => ProxySetting::Direct,
                    };
                    let _ = app.save_profile(prof);
                }
            }
            app.toast(ui.ctx(), Tone::Ok, "Proxies assigned", "Running profiles use them from their next start.");
            *done = true;
        }
        if ui.add(Button::new("Cancel")).clicked() {
            *done = true;
        }
    });
}

fn clone_dialog(app: &mut App, ui: &mut Ui, c: &mut CloneDialog, done: &mut bool) {
    let p = pal();
    Field::new(&mut c.name).label("Name of the copy").limit(80).show(ui);
    ui.add_space(space::S2);
    w::label(ui, "What to copy", theme::medium(font_size::SM), p.text2);
    w::segmented_ex(
        ui,
        "clone-mode",
        &mut c.mode,
        &[(CloneMode::ExtensionsOnly, "Extensions and bookmarks"), (CloneMode::Exact, "Everything")],
        None,
        true,
    );
    ui.add_space(space::S2);
    match c.mode {
        CloneMode::ExtensionsOnly => {
            w::wrapped(
                ui,
                "The copy starts signed out, with a new identity, and keeps the extensions, their settings and bookmarks. Good for templates.",
                theme::sans(font_size::SM),
                p.text3,
            );
        }
        CloneMode::Exact => w::callout(
            ui,
            Tone::Warn,
            "alert",
            "The copy shares cookies and logins",
            "Sites that see both profiles can link them. It still gets a new fingerprint.",
        ),
    }
    let src_proxy = app.profile(&c.id).map(|p| p.proxy.clone()).unwrap_or(ProxySetting::Direct);
    let has_proxy = !matches!(src_proxy, ProxySetting::Direct);
    ui.add_space(space::S3);
    w::label(ui, "Proxy", theme::medium(font_size::SM), p.text2);
    let mut options: Vec<(Option<String>, String)> = vec![(None, "No proxy".into())];
    if has_proxy {
        options.insert(0, (Some(String::new()), "Same as the original".into()));
    }
    options.extend(
        app.proxies
            .iter()
            .map(|s| (Some(s.id.clone()), if s.label.is_empty() { s.config.display() } else { format!("{} · {}", s.label, s.config.display()) })),
    );
    w::select(ui, "clone-proxy", "Proxy", &mut c.proxy, &options, ui.available_width());
    let shares_ip = c.proxy.as_deref() == Some("")
        || (!has_proxy && c.proxy.is_none())
        || matches!(&src_proxy, ProxySetting::Saved { id } if c.proxy.as_deref() == Some(id.as_str()));
    if shares_ip && c.mode == CloneMode::ExtensionsOnly {
        ui.add_space(space::S1);
        w::wrapped(
            ui,
            "The copy will share the original's IP address, which lets sites link the two. Pick another proxy to keep them apart.",
            theme::sans(font_size::SM),
            p.warn,
        );
    }
    let running = app.is_live(&c.id);
    if running {
        ui.add_space(space::S2);
        w::callout(
            ui,
            Tone::Info,
            "info",
            "The profile is running",
            "Copying works, but very recent changes may be missing. Stop it first for a complete copy.",
        );
    }
    footer(ui, |ui| {
        if ui.add(Button::primary("Duplicate")).clicked() {
            let Some(src) = app.profile(&c.id).cloned() else {
                *done = true;
                return;
            };
            let now = guise_core::util::now();
            let mut copy = src.clone();
            copy.id = store::new_id();
            copy.name = if c.name.trim().is_empty() { format!("{} copy", src.name) } else { c.name.trim().to_string() };
            copy.created_at = now;
            copy.updated_at = now;
            copy.pinned = false;
            let d = NewProfileDefaults {
                os: src.fingerprint.os,
                randomize_screen: !matches!(src.fingerprint.screen, ScreenSetting::Real),
                ..app.settings.new_profile.clone()
            };
            let mut fresh = fingerprint::generate(fingerprint::random_seed(), &d);
            fresh.timezone = src.fingerprint.timezone.clone();
            fresh.locale = src.fingerprint.locale.clone();
            fresh.geolocation = src.fingerprint.geolocation.clone();
            fresh.webrtc = src.fingerprint.webrtc;
            fresh.ui_language = src.fingerprint.ui_language;
            copy.fingerprint = fresh;
            copy.proxy = match c.proxy.as_deref() {
                None => ProxySetting::Direct,
                Some("") => src.proxy.clone(),
                Some(id) => ProxySetting::Saved { id: id.to_string() },
            };
            app.toast(ui.ctx(), Tone::Info, format!("Duplicating {}…", src.name), "The copy appears in the list when it's ready.");
            app.bg.send(crate::bg::Cmd::Duplicate { source: src.id.clone(), copy: Box::new(copy), mode: c.mode });
            *done = true;
        }
        if ui.add(Button::new("Cancel")).clicked() {
            *done = true;
        }
    });
}
