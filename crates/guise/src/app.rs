//! The manager window: state, background events and the overall layout.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::sync::{Arc, mpsc};

use egui::{Context, Key, KeyboardShortcut, Modifiers, Rect};
use fluid::Theme;
use guise_core::engine::Engine;
use guise_core::fingerprint::HostFacts;
use guise_core::ipc::{ManagerCommand, RunState, SupEvent};
use guise_core::model::*;
use guise_core::supervisor::{self, RunStats};
use guise_core::{Store, fingerprint, store};

use crate::bg::{self, Cmd};
use crate::ui::overlay::Toasts;
use crate::ui::theme::{self, Metrics, Palette, Tone};
use crate::ui::widgets;
use crate::views;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Profiles,
    Proxies,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusFilter {
    All,
    Running,
    Stopped,
}

/// What the manager knows about a running (or recently running) profile.
#[derive(Clone, Debug)]
pub struct Run {
    pub state: RunState,
    pub browser_pid: Option<u32>,
    pub version: Option<String>,
    pub started_at: i64,
    pub error: Option<String>,
    /// A problem that lasts while it runs, like a proxy that stopped working.
    pub warning: Option<String>,
    pub geo: Option<GeoInfo>,
    pub pages: u32,
}

impl Run {
    pub fn starting(now: f64) -> Self {
        let _ = now;
        Run { state: RunState::Starting, browser_pid: None, version: None, started_at: 0, error: None, warning: None, geo: None, pages: 0 }
    }
    pub fn is_live(&self) -> bool {
        matches!(self.state, RunState::Starting | RunState::Running | RunState::Stopping)
    }
}

/// Result of a proxy test, keyed by what was tested.
#[derive(Clone, Debug)]
pub enum Check {
    Running,
    Done(Result<(GeoInfo, u32), String>),
}

pub struct App {
    pub store: Store,
    pub settings: Settings,
    pub profiles: Vec<Profile>,
    pub stats: HashMap<String, RunStats>,
    pub groups: Vec<Group>,
    pub proxies: Vec<SavedProxy>,
    pub host: Option<HostInfo>,
    /// What automatic hardware choices depend on (see `fingerprint::resolve_hardware`).
    pub facts: HostFacts,
    pub engines: Vec<Engine>,
    pub engines_loaded: bool,
    pub runs: HashMap<String, Run>,
    pub bg: bg::Handle,
    events: mpsc::Receiver<bg::Event>,

    pub view: View,
    pub search: String,
    pub status_filter: StatusFilter,
    pub group_filter: Option<String>,
    pub selection: BTreeSet<String>,
    pub anchor: Option<String>,
    pub editor: Option<views::editor::Editor>,
    pub dialog: Option<views::dialogs::Dialog>,
    pub dialog_closing: Option<f64>,
    pub palette: views::palette::PaletteState,
    pub toasts: Toasts,
    pub pal: Arc<Palette>,
    pal_key: Option<(Theme, AccentPref)>,
    pub metrics: Metrics,
    pub system_reduced_motion: Arc<std::sync::atomic::AtomicBool>,
    pub checks: HashMap<u64, Check>,
    pub update: Option<(String, String)>,
    pub update_status: Option<String>,
    pub sizes: HashMap<String, u64>,
    pub settings_section: views::settings::Section,
    pub saved_at: f64,
    pub focus_search: bool,
    pub launch_queue: VecDeque<String>,
    /// Pages to open in profiles once they are running.
    pub pending_urls: HashMap<String, Vec<String>>,
    pub list_cache: Option<(u64, Vec<usize>)>,
    pub list_gen: u64,
    pub now: f64,
    pub first_frame: bool,
    pub shot: Option<crate::shot::Plan>,
    pub damaged: Vec<String>,
    /// Problems with the data that stay on the Profiles page until dismissed: (title, details).
    pub notices: Vec<(String, String)>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, store: Store, endpoint: Option<String>) -> Self {
        let ctx = cc.egui_ctx.clone();
        ctx.set_fonts(theme::fonts());
        let settings = store.load_settings();
        let (profiles, damaged) = store.load_profiles_report();
        let stats: HashMap<String, RunStats> = profiles.iter().map(|p| (p.id.clone(), supervisor::read_stats(&store.dir, &p.id))).collect();
        let groups = store.load_groups();
        let proxies = store.load_proxies();
        let host = store.load_host();
        let (bg, events) = bg::start(store.dir.clone(), ctx.clone(), endpoint);
        bg.send(Cmd::DetectEngines);
        // Follow profiles that were left running.
        let mut runs = HashMap::new();
        for p in &profiles {
            if store.is_running(&p.id) {
                bg.send(Cmd::Watch { id: p.id.clone() });
                runs.insert(p.id.clone(), Run::starting(0.0));
            }
        }
        if settings.check_updates && guise_core::util::now() - settings.last_update_check > 20 * 3600 {
            bg.send(Cmd::CheckUpdate);
        }
        let reduced = Arc::new(std::sync::atomic::AtomicBool::new(false));
        {
            let reduced = reduced.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                if crate::platform::system_reduced_motion() {
                    reduced.store(true, std::sync::atomic::Ordering::Relaxed);
                    ctx.request_repaint();
                }
            });
        }
        let metrics = Metrics::new(settings.density);
        ctx.set_zoom_factor(settings.ui_scale.clamp(0.8, 1.6));
        let mut app = App {
            store,
            settings,
            profiles,
            stats,
            groups,
            proxies,
            facts: host.as_ref().map(|h| HostFacts::from_host(h, None)).unwrap_or_else(|| HostFacts::new(None, None)),
            host,
            engines: Vec::new(),
            engines_loaded: false,
            runs,
            bg,
            events,
            view: View::Profiles,
            search: String::new(),
            status_filter: StatusFilter::All,
            group_filter: None,
            selection: BTreeSet::new(),
            anchor: None,
            editor: None,
            dialog: None,
            dialog_closing: None,
            palette: Default::default(),
            toasts: Toasts::default(),
            pal: Arc::new(Palette::new(Theme::Dark, AccentPref::Ember)),
            pal_key: None,
            metrics,
            system_reduced_motion: reduced,
            checks: HashMap::new(),
            update: None,
            update_status: None,
            sizes: HashMap::new(),
            settings_section: views::settings::Section::Appearance,
            saved_at: -10.0,
            focus_search: false,
            launch_queue: VecDeque::new(),
            pending_urls: HashMap::new(),
            list_cache: None,
            list_gen: 0,
            now: 0.0,
            first_frame: true,
            shot: crate::shot::Plan::from_env(),
            damaged,
            notices: Vec::new(),
        };
        if let Some(plan) = app.shot.take() {
            plan.setup(&mut app, &ctx);
            app.shot = Some(plan);
        }
        app.ensure_theme(&ctx);
        app
    }

    // -- state helpers ---------------------------------------------------------------------------

    pub fn touch(&mut self) {
        self.list_gen = self.list_gen.wrapping_add(1);
    }

    pub fn profile(&self, id: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    pub fn run(&self, id: &str) -> Option<&Run> {
        self.runs.get(id)
    }

    pub fn is_live(&self, id: &str) -> bool {
        self.runs.get(id).is_some_and(|r| r.is_live())
    }

    pub fn running_count(&self) -> usize {
        self.runs.values().filter(|r| r.is_live()).count()
    }

    pub fn group_name(&self, id: &Option<String>) -> Option<&str> {
        id.as_ref().and_then(|g| self.groups.iter().find(|x| &x.id == g)).map(|g| g.name.as_str())
    }

    pub fn default_engine(&self) -> Option<Engine> {
        guise_core::engine::choose(self.settings.default_engine.as_deref(), &self.engines)
    }

    /// Re-read what this computer's graphics and browser are, after a profile has run or the
    /// browsers were looked for again.
    pub fn refresh_facts(&mut self) {
        if let Some(h) = self.store.load_host() {
            self.host = Some(h);
        }
        let renderer = self.host.as_ref().map(|h| h.gpu_renderer.clone()).filter(|r| !r.is_empty());
        let version = self.default_engine().and_then(|e| e.version).or_else(|| self.host.as_ref().map(|h| h.engine_version.clone()));
        if let Some(v) = &version {
            guise_core::net::set_browser_version(v);
        }
        let (sw, sh, scale) = self.host.as_ref().map(|h| (h.screen_width, h.screen_height, h.device_pixel_ratio)).unwrap_or((0, 0, 0.0));
        self.facts = HostFacts::new(renderer.as_deref(), version.as_deref()).with_screen(sw, sh).with_scale(scale);
        self.touch();
    }

    /// Location of a profile's proxy: live, then saved check, then last known.
    pub fn profile_geo(&self, p: &Profile) -> Option<GeoInfo> {
        if let Some(g) = self.runs.get(&p.id).and_then(|r| r.geo.clone()) {
            return Some(g);
        }
        if let ProxySetting::Saved { id } = &p.proxy
            && let Some(g) = self.proxies.iter().find(|s| &s.id == id).and_then(|s| s.last_check.as_ref()).and_then(|c| c.geo.clone())
        {
            return Some(g);
        }
        if matches!(p.proxy, ProxySetting::Direct) {
            return None;
        }
        self.stats.get(&p.id).and_then(|s| s.last_geo.clone())
    }

    pub fn toast(&mut self, ctx: &Context, tone: Tone, title: impl Into<String>, body: impl Into<String>) {
        self.toasts.push(ctx, tone, title, body);
    }

    pub fn save_settings(&mut self) {
        if let Err(e) = self.store.save_settings(&self.settings) {
            guise_core::log_error!("save settings: {e}");
        }
        self.saved_at = self.now;
        self.metrics = Metrics::new(self.settings.density);
        self.touch();
    }

    pub fn save_groups(&mut self) {
        let _ = self.store.save_groups(&self.groups);
        self.touch();
    }

    pub fn save_proxies(&mut self) {
        let _ = self.store.save_proxies(&self.proxies);
        self.touch();
    }

    /// Save a profile (new or edited) and update the list.
    pub fn save_profile(&mut self, mut p: Profile) -> Result<(), String> {
        p.updated_at = guise_core::util::now();
        p.name = p.name.trim().to_string();
        self.store.save_profile(&p).map_err(|e| format!("Could not save: {e}"))?;
        match self.profiles.iter_mut().find(|x| x.id == p.id) {
            Some(slot) => *slot = p,
            None => self.profiles.push(p),
        }
        self.touch();
        Ok(())
    }

    /// A new profile from the defaults in Settings (not yet saved).
    pub fn new_profile(&self, name: String) -> Profile {
        let d = &self.settings.new_profile;
        let now = guise_core::util::now();
        Profile {
            id: store::new_id(),
            name,
            created_at: now,
            updated_at: now,
            color: fastrand::u8(0..10),
            group: self.group_filter.clone(),
            fingerprint: fingerprint::generate(fingerprint::random_seed(), d),
            startup: d.startup.clone(),
            mark_windows: d.mark_windows,
            ..Default::default()
        }
    }

    pub fn next_name(&self, base: &str) -> String {
        let mut n = self.profiles.len() + 1;
        loop {
            let name = format!("{base} {n}");
            if !self.profiles.iter().any(|p| p.name == name) {
                return name;
            }
            n += 1;
        }
    }

    pub fn delete_profiles(&mut self, ctx: &Context, ids: &[String]) {
        let mut deleted = 0;
        let mut failed = Vec::new();
        for id in ids {
            if self.is_live(id) {
                failed.push(format!("{} is running", self.profile(id).map(|p| p.name.as_str()).unwrap_or(id)));
                continue;
            }
            match self.store.delete_profile(id) {
                Ok(()) => {
                    deleted += 1;
                    self.profiles.retain(|p| &p.id != id);
                    self.selection.remove(id);
                    self.runs.remove(id);
                }
                Err(e) => failed.push(e.to_string()),
            }
        }
        self.touch();
        if deleted > 0 {
            let title = if deleted == 1 { "Profile deleted".to_string() } else { format!("{deleted} profiles deleted") };
            self.toast(ctx, Tone::Ok, title, "Their browser data is gone too.");
        }
        if !failed.is_empty() {
            self.toast(ctx, Tone::Warn, "Some profiles were not deleted", failed.join(" · "));
        }
    }

    // -- running -----------------------------------------------------------------------------------

    pub fn launch(&mut self, id: &str) {
        if let Some(r) = self.runs.get(id)
            && r.is_live()
        {
            if r.state == RunState::Running {
                self.focus(id);
            }
            return;
        }
        if self.engines_loaded && self.default_engine().is_none() && self.profile(id).is_some_and(|p| p.engine.is_none()) {
            self.dialog = Some(views::dialogs::Dialog::NoBrowser);
            return;
        }
        self.runs.insert(id.to_string(), Run::starting(self.now));
        let s = self.stats.entry(id.to_string()).or_default();
        s.last_opened_at = guise_core::util::now();
        s.open_count += 1;
        s.last_error = None;
        // Pages waiting for this profile go along with the start, so no extra tab opens.
        let urls = self.pending_urls.remove(id).unwrap_or_default();
        self.bg.send(Cmd::Launch { id: id.to_string(), urls });
        self.touch();
    }

    /// Start several profiles, at most `bulk_concurrency` at a time.
    pub fn launch_many(&mut self, ids: Vec<String>) {
        for id in ids {
            if !self.is_live(&id) && !self.launch_queue.contains(&id) {
                self.launch_queue.push_back(id);
            }
        }
    }

    fn pump_launch_queue(&mut self) {
        let limit = self.settings.bulk_concurrency.max(1) as usize;
        while !self.launch_queue.is_empty() {
            let starting = self.runs.values().filter(|r| r.state == RunState::Starting).count();
            if starting >= limit {
                break;
            }
            if let Some(id) = self.launch_queue.pop_front()
                && self.profile(&id).is_some()
            {
                self.launch(&id);
            }
        }
    }

    pub fn stop(&mut self, id: &str) {
        self.launch_queue.retain(|x| x != id);
        if let Some(r) = self.runs.get_mut(id)
            && (r.state == RunState::Running || r.state == RunState::Starting)
        {
            r.state = RunState::Stopping;
            self.bg.send(Cmd::Stop { id: id.to_string() });
        }
        self.touch();
    }

    pub fn focus(&mut self, id: &str) {
        let pid = self.runs.get(id).and_then(|r| r.browser_pid);
        self.bg.send(Cmd::Focus { id: id.to_string(), browser_pid: pid });
    }

    /// Open `url` in each profile, starting the ones that aren't running.
    pub fn open_url_in(&mut self, ids: &[String], url: &str) {
        let url = guise_core::supervisor::normalize_url(url);
        if url.is_empty() {
            return;
        }
        let mut to_launch = Vec::new();
        for id in ids {
            match self.runs.get(id).map(|r| r.state) {
                Some(RunState::Running) => self.bg.send(Cmd::OpenUrl { id: id.clone(), url: url.clone() }),
                _ => {
                    self.pending_urls.entry(id.clone()).or_default().push(url.clone());
                    if !self.is_live(id) {
                        to_launch.push(id.clone());
                    }
                }
            }
        }
        self.launch_many(to_launch);
    }

    pub fn check_proxy(&mut self, key: u64, config: Option<ProxyConfig>) {
        self.checks.insert(key, Check::Running);
        self.bg.send(Cmd::CheckProxy { key, config, provider: self.settings.geo_provider });
    }

    // -- events ----------------------------------------------------------------------------------

    fn poll_events(&mut self, ctx: &Context) {
        while let Ok(ev) = self.events.try_recv() {
            match ev {
                bg::Event::Sup { id, event } => self.on_sup(ctx, id, event),
                bg::Event::Gone { id } => {
                    if let Some(r) = self.runs.get_mut(&id)
                        && r.state != RunState::Exited
                    {
                        r.state = RunState::Exited;
                    }
                    self.stats.insert(id.clone(), supervisor::read_stats(&self.store.dir, &id));
                    self.touch();
                }
                bg::Event::LaunchFailed { id, error } => {
                    let name = self.profile(&id).map(|p| p.name.clone()).unwrap_or_default();
                    if let Some(r) = self.runs.get_mut(&id) {
                        r.state = RunState::Exited;
                        r.error = Some(error.clone());
                    }
                    self.stats.entry(id.clone()).or_default().last_error = Some(error.clone());
                    self.toast(ctx, Tone::Danger, format!("{name} didn't start"), error);
                    self.touch();
                }
                bg::Event::ProxyChecked { key, result } => {
                    // Saved proxies remember their last check.
                    if let Some(sp) = self.proxies.iter_mut().find(|s| views::proxies::check_key(&s.id) == key) {
                        sp.last_check = Some(match &result {
                            Ok((g, ms)) => ProxyCheck { ok: true, at: guise_core::util::now(), error: None, latency_ms: *ms, geo: Some(g.clone()) },
                            Err(e) => ProxyCheck { ok: false, at: guise_core::util::now(), error: Some(e.clone()), latency_ms: 0, geo: None },
                        });
                        let _ = self.store.save_proxies(&self.proxies);
                    }
                    self.checks.insert(key, Check::Done(result));
                    self.touch();
                }
                bg::Event::Duplicated { copy, result } => match result {
                    Ok(()) => {
                        let name = copy.name.clone();
                        self.profiles.push(*copy);
                        self.touch();
                        self.toast(ctx, Tone::Ok, "Profile duplicated", name);
                    }
                    Err(e) => self.toast(ctx, Tone::Danger, format!("Couldn't duplicate {}", copy.name), e),
                },
                bg::Event::Engines(list) => {
                    self.engines = list;
                    self.engines_loaded = true;
                    self.refresh_facts();
                }
                bg::Event::Update(r) => {
                    self.settings.last_update_check = guise_core::util::now();
                    let _ = self.store.save_settings(&self.settings);
                    match r {
                        Ok((tag, url)) => {
                            if guise_core::net::is_newer(&tag, guise_core::VERSION) {
                                self.update_status = Some(format!("Version {} is available.", tag.trim_start_matches('v')));
                                self.update = Some((tag, url));
                            } else {
                                self.update_status = Some(format!("You have the latest version ({}).", guise_core::VERSION));
                            }
                        }
                        Err(e) => self.update_status = Some(format!("Couldn't check for updates: {e}")),
                    }
                }
                bg::Event::Size { id, bytes } => {
                    self.sizes.insert(id, bytes);
                }
                bg::Event::Manager(cmd) => match cmd {
                    ManagerCommand::Show => {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                    ManagerCommand::Started { id } => {
                        if !self.profiles.iter().any(|p| p.id == id) {
                            // Created from the command line: load it.
                            if let Ok(p) = self.store.load_profile(&id) {
                                self.profiles.push(p);
                            }
                        }
                        self.runs.entry(id.clone()).or_insert_with(|| Run::starting(self.now));
                        self.bg.send(Cmd::Watch { id });
                        self.touch();
                    }
                },
            }
        }
    }

    fn on_sup(&mut self, ctx: &Context, id: String, event: SupEvent) {
        let name = self.profile(&id).map(|p| p.name.clone()).unwrap_or_default();
        let now = self.now;
        match event {
            SupEvent::State { state, browser_pid, version, started_at, error, warning, .. } => {
                let run = self.runs.entry(id.clone()).or_insert_with(|| Run::starting(now));
                let was = run.state;
                // A lasting problem is part of the state, so a manager opened later sees it too.
                run.warning = warning;
                // A stop requested here stays "stopping" until the browser is really gone.
                if !(was == RunState::Stopping && state == RunState::Running) {
                    run.state = state;
                }
                run.browser_pid = browser_pid.or(run.browser_pid);
                run.version = version.or(run.version.take());
                run.started_at = started_at;
                if let Some(e) = &error {
                    run.error = Some(e.clone());
                }
                if state == RunState::Exited {
                    run.warning = None;
                    if let Some(e) = error {
                        self.toast(ctx, Tone::Danger, format!("{name} stopped"), e);
                    }
                    self.stats.insert(id.clone(), supervisor::read_stats(&self.store.dir, &id));
                }
                if state == RunState::Running
                    && let Some(urls) = self.pending_urls.remove(&id)
                {
                    for url in urls {
                        self.bg.send(Cmd::OpenUrl { id: id.clone(), url });
                    }
                }
                if state == RunState::Exited {
                    self.pending_urls.remove(&id);
                }
                if state == RunState::Running && self.facts.renderer.is_none() {
                    // The first profile to run on this computer has just learned its graphics.
                    self.refresh_facts();
                }
                if state == RunState::Running && was == RunState::Starting && self.settings.minimize_on_launch {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }
                self.touch();
            }
            SupEvent::Geo { geo } => {
                if let Some(r) = self.runs.get_mut(&id) {
                    r.geo = Some(geo.clone());
                }
                self.stats.entry(id).or_default().last_geo = Some(geo);
                self.touch();
            }
            SupEvent::Notice { warning, message } => {
                self.toast(ctx, if warning { Tone::Warn } else { Tone::Info }, name, message);
            }
            SupEvent::Warning { message } => {
                if let Some(m) = &message {
                    self.toast(ctx, Tone::Warn, name, m.clone());
                }
                if let Some(r) = self.runs.get_mut(&id) {
                    r.warning = message;
                }
                self.touch();
            }
            SupEvent::Tabs { .. } => {}
            SupEvent::Stats { pages, .. } => {
                if let Some(r) = self.runs.get_mut(&id) {
                    r.pages = pages;
                }
            }
        }
    }

    // -- appearance -------------------------------------------------------------------------------

    pub fn theme(&self, ctx: &Context) -> Theme {
        match self.settings.theme {
            ThemePref::Dark => Theme::Dark,
            ThemePref::Light => Theme::Light,
            ThemePref::System => match ctx.system_theme() {
                Some(egui::Theme::Light) => Theme::Light,
                _ => Theme::Dark,
            },
        }
    }

    /// The interface size in use: the chosen one, unless the window is too small for it. Layouts
    /// need at least 720 x 520 points, so a large size waits for a larger window.
    pub fn effective_zoom(&self, ctx: &Context) -> f32 {
        let wanted = self.settings.ui_scale.clamp(0.8, 1.6);
        let window = ctx.content_rect().size() * ctx.zoom_factor();
        let fit = (window.x / 720.0).min(window.y / 520.0);
        wanted.min(fit.max(1.0))
    }

    fn fit_zoom(&self, ctx: &Context) {
        let z = self.effective_zoom(ctx);
        if (ctx.zoom_factor() - z).abs() > 0.001 {
            ctx.set_zoom_factor(z);
        }
    }

    pub fn reduced_motion(&self) -> bool {
        match self.settings.motion {
            MotionPref::Full => false,
            MotionPref::Reduced => true,
            MotionPref::System => self.system_reduced_motion.load(std::sync::atomic::Ordering::Relaxed),
        }
    }

    pub fn ensure_theme(&mut self, ctx: &Context) {
        let key = (self.theme(ctx), self.settings.accent);
        if self.pal_key != Some(key) {
            self.pal = Arc::new(Palette::new(key.0, key.1));
            theme::apply_style(ctx, &self.pal);
            ctx.set_theme(if key.0 == Theme::Dark { egui::Theme::Dark } else { egui::Theme::Light });
            theme::apply_style(ctx, &self.pal);
            self.pal_key = Some(key);
        }
        widgets::set_palette(self.pal.clone());
        widgets::set_reduced_motion(self.reduced_motion());
    }

    // -- keyboard ---------------------------------------------------------------------------------

    fn shortcuts(&mut self, ctx: &Context) {
        let cmd = |key: Key| KeyboardShortcut::new(Modifiers::COMMAND, key);
        let cmd_shift = |key: Key| KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, key);
        let overlay = self.editor.is_some() || self.dialog.is_some() || self.palette.open;
        // The palette opens over the page only: over the editor or a dialog it would replace
        // them and lose what was typed there.
        if (self.palette.open || (self.editor.is_none() && self.dialog.is_none())) && ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::K))) {
            self.palette.toggle();
        }
        if overlay {
            return;
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd_shift(Key::N))) {
            self.dialog = Some(views::dialogs::Dialog::bulk(self, None));
        } else if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::N))) {
            self.open_new_profile(None);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::F))) {
            self.view = View::Profiles;
            self.focus_search = true;
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::Comma))) {
            self.view = View::Settings;
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::Num1))) {
            self.view = View::Profiles;
            self.group_filter = None;
            self.touch();
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::Num2))) {
            self.view = View::Proxies;
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::Num3))) {
            self.view = View::Settings;
        }
        if self.view == View::Profiles && !ctx.egui_wants_keyboard_input() {
            if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::A))) {
                let ids: Vec<String> = self.visible_ids();
                self.selection = ids.into_iter().collect();
            }
            if ctx.input(|i| i.key_pressed(Key::Escape)) && !self.selection.is_empty() && !widgets::any_popup_open(ctx) {
                self.selection.clear();
            }
            if ctx.input(|i| i.key_pressed(Key::Enter)) && !self.selection.is_empty() {
                let ids: Vec<String> = self.selection.iter().cloned().collect();
                self.launch_many(ids);
            }
            if ctx.input(|i| i.key_pressed(Key::Delete) || (i.key_pressed(Key::Backspace) && i.modifiers.command)) && !self.selection.is_empty() {
                let ids: Vec<String> = self.selection.iter().cloned().collect();
                self.dialog = Some(views::dialogs::Dialog::ConfirmDelete { ids, origin: None });
            }
        }
    }

    pub fn open_new_profile(&mut self, origin: Option<Rect>) {
        let name = self.next_name("Profile");
        let p = self.new_profile(name);
        self.editor = Some(views::editor::Editor::new(p, true, origin, self));
    }

    pub fn open_editor(&mut self, id: &str, origin: Option<Rect>) {
        if let Some(p) = self.profile(id).cloned() {
            self.editor = Some(views::editor::Editor::new(p, false, origin, self));
            self.bg.send(Cmd::Size { id: id.to_string() });
        }
    }

    /// Ids of the profiles currently listed (after search and filters), in display order.
    pub fn visible_ids(&mut self) -> Vec<String> {
        let idx = self.visible_indices();
        idx.iter().map(|i| self.profiles[*i].id.clone()).collect()
    }

    pub fn visible_indices(&mut self) -> Vec<usize> {
        if let Some((g, v)) = &self.list_cache
            && *g == self.list_gen
        {
            return v.clone();
        }
        let q = self.search.trim().to_lowercase();
        let mut idx: Vec<usize> = (0..self.profiles.len())
            .filter(|i| {
                let p = &self.profiles[*i];
                if let Some(g) = &self.group_filter
                    && p.group.as_ref() != Some(g)
                {
                    return false;
                }
                let live = self.runs.get(&p.id).is_some_and(|r| r.is_live());
                match self.status_filter {
                    StatusFilter::Running if !live => return false,
                    StatusFilter::Stopped if live => return false,
                    _ => {}
                }
                if q.is_empty() {
                    return true;
                }
                let mut hay = p.search_haystack();
                if let Some(g) = self.group_name(&p.group) {
                    hay.push(' ');
                    hay.push_str(&g.to_lowercase());
                }
                if let ProxySetting::Custom(c) = &p.proxy {
                    hay.push(' ');
                    hay.push_str(&c.host.to_lowercase());
                }
                hay.push(' ');
                hay.push_str(&p.id);
                q.split_whitespace().all(|w| hay.contains(w))
            })
            .collect();
        let key = self.settings.sort;
        let desc = self.settings.sort_desc;
        let profiles = &self.profiles;
        let stats = &self.stats;
        let runs = &self.runs;
        idx.sort_by(|a, b| {
            let (pa, pb) = (&profiles[*a], &profiles[*b]);
            let ord = match key {
                SortKey::Name => pa.name.to_lowercase().cmp(&pb.name.to_lowercase()),
                SortKey::Created => pa.created_at.cmp(&pb.created_at),
                SortKey::LastOpened => {
                    let la = stats.get(&pa.id).map(|s| s.last_opened_at).unwrap_or(0);
                    let lb = stats.get(&pb.id).map(|s| s.last_opened_at).unwrap_or(0);
                    la.cmp(&lb).then(pa.created_at.cmp(&pb.created_at))
                }
                SortKey::Status => {
                    let la = runs.get(&pa.id).is_some_and(|r| r.is_live());
                    let lb = runs.get(&pb.id).is_some_and(|r| r.is_live());
                    la.cmp(&lb).then(pa.name.to_lowercase().cmp(&pb.name.to_lowercase()).reverse())
                }
            };
            let ord = if desc { ord.reverse() } else { ord };
            // Pinned profiles stay on top.
            pb.pinned.cmp(&pa.pinned).then(ord)
        });
        self.list_cache = Some((self.list_gen, idx.clone()));
        idx
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.now = ctx.input(|i| i.time);
        self.poll_events(&ctx);
        self.ensure_theme(&ctx);
        self.fit_zoom(&ctx);
        self.pump_launch_queue();
        self.shortcuts(&ctx);
        let p = self.pal.clone();

        if cfg!(target_os = "macos") {
            // The title bar is transparent and the content runs under it: keep it draggable.
            let strip = egui::Rect::from_min_size(ctx.content_rect().min, egui::vec2(ctx.content_rect().width(), 30.0));
            // Not focusable: it is not a control, and Tab should never land on it.
            let drag = ui.interact(strip, egui::Id::unique("titlebar-drag"), egui::Sense::CLICK | egui::Sense::DRAG);
            if drag.drag_started() {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            if drag.double_clicked() {
                let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
            }
        }
        let collapsed = self.settings.sidebar_collapsed || ctx.content_rect().width() < 820.0;
        let target = if collapsed { 68.0 } else { 236.0 };
        let width = widgets::sprung(&ctx, egui::Id::unique("sidebar-w"), target, fluid::spring::SMOOTH);
        egui::Panel::left("sidebar")
            .exact_size(width)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(p.bg_sunken))
            .show(ui, |ui| views::sidebar::show(self, ui, collapsed));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(p.bg)).show(ui, |ui| {
            // Hairline between the sidebar and the page.
            let r = ui.max_rect();
            ui.painter().vline(r.left(), r.y_range(), egui::Stroke::new(1.0, p.line));
            match self.view {
                View::Profiles => views::profiles::show(self, ui),
                View::Proxies => views::proxies::show(self, ui),
                View::Settings => views::settings::show(self, ui),
            }
        });
        views::editor::show(self, &ctx);
        views::dialogs::show(self, &ctx);
        views::palette::show(self, &ctx);
        let mut toasts = std::mem::take(&mut self.toasts);
        toasts.show(&ctx);
        self.toasts = toasts;

        if self.first_frame {
            self.first_frame = false;
            if let Some(t) = crate::STARTED.get() {
                let ms = t.elapsed().as_secs_f64() * 1000.0;
                guise_core::log_info!("first frame {ms:.0} ms after start ({} profiles)", self.profiles.len());
                if std::env::var_os("GUISE_TIMING").is_some() {
                    eprintln!("first frame {ms:.1} ms after start ({} profiles)", self.profiles.len());
                }
            }
            if !self.damaged.is_empty() {
                let n = self.damaged.len();
                let folders: Vec<String> = self.damaged.iter().map(|id| self.store.dir.profile_dir(id).display().to_string()).collect();
                self.notices.push((
                    if n == 1 { "A profile couldn't be read".to_string() } else { format!("{n} profiles couldn't be read") },
                    format!(
                        "{} damaged and had no usable backup, so {} not listed. The browser data is untouched in {}.",
                        if n == 1 { "Its profile.json is" } else { "Their profile.json files are" },
                        if n == 1 { "it is" } else { "they are" },
                        folders.join(", ")
                    ),
                ));
            }
            // Profiles with a screen of their own pick one at least as large as this computer's.
            if let Some(size) = ctx.input(|i| i.viewport().monitor_size) {
                let (w, h) = (size.x.round() as u32, size.y.round() as u32);
                let scale = ctx.input(|i| i.viewport().native_pixels_per_point).unwrap_or(0.0);
                let mut host = self.store.load_host().unwrap_or_default();
                if w > 0 && h > 0 && ((host.screen_width, host.screen_height) != (w, h) || (scale > 0.0 && host.device_pixel_ratio != scale)) {
                    host.screen_width = w;
                    host.screen_height = h;
                    if scale > 0.0 {
                        host.device_pixel_ratio = scale;
                    }
                    let _ = self.store.save_host(&host);
                    self.host = Some(host);
                    self.refresh_facts();
                }
            }
            for problem in self.store.take_problems() {
                self.notices.push(("A data file was damaged".to_string(), problem));
            }
            if self.settings.show_onboarding && self.profiles.is_empty() {
                self.dialog = Some(views::dialogs::Dialog::Welcome);
            }
        }
        // Keep the "starting" spinners and uptime clocks fresh without busy looping.
        if let Some(plan) = self.shot.as_mut() {
            if plan.tick(&ctx) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            return;
        }
        if self.runs.values().any(|r| r.state == RunState::Starting || r.state == RunState::Stopping) {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        } else if self.running_count() > 0 {
            ctx.request_repaint_after(std::time::Duration::from_secs(30));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.shot.is_some() {
            return;
        }
        let _ = self.store.save_settings(&self.settings);
    }
}
