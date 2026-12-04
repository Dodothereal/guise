//! Screenshot mode, for reviewing every screen without clicking through it.
//!
//! `GUISE_SCREENSHOT=out.png GUISE_SCREEN=editor:identity GUISE_THEME=light guise`
//! opens the manager on that screen, waits for animations to settle, saves a PNG and quits.
//! Screens: profiles, grid, selection, proxies, settings[:section], editor[:tab], new, palette,
//! bulk, import, welcome, delete, menu. `GUISE_RUNNING=n` shows the first n profiles as running;
//! `GUISE_GROUP=<name>` opens a group's page.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::Context;
use guise_core::ipc::RunState;

use crate::app::{App, Run, View};
use crate::views;

pub struct Plan {
    path: String,
    screen: String,
    frames: u32,
    requested: bool,
    at_frame: u32,
    done: Arc<AtomicBool>,
}

impl Plan {
    pub fn from_env() -> Option<Plan> {
        let path = std::env::var("GUISE_SCREENSHOT").ok().filter(|p| !p.is_empty())?;
        let at_frame = std::env::var("GUISE_SHOT_FRAMES").ok().and_then(|n| n.parse().ok()).unwrap_or(50);
        Some(Plan {
            path,
            screen: std::env::var("GUISE_SCREEN").unwrap_or_else(|_| "profiles".into()),
            frames: 0,
            requested: false,
            at_frame,
            done: Arc::new(AtomicBool::new(false)),
        })
    }

    /// Put the app into the requested state (called once, after loading).
    pub fn setup(&self, app: &mut App, ctx: &Context) {
        if let Ok(t) = std::env::var("GUISE_THEME") {
            app.settings.theme = match t.as_str() {
                "light" => guise_core::model::ThemePref::Light,
                _ => guise_core::model::ThemePref::Dark,
            };
        }
        if let Ok(a) = std::env::var("GUISE_ACCENT")
            && let Some(acc) = guise_core::model::AccentPref::ALL.iter().find(|x| x.label().eq_ignore_ascii_case(&a))
        {
            app.settings.accent = *acc;
        }
        if let Ok(d) = std::env::var("GUISE_DENSITY") {
            app.settings.density = if d == "compact" { guise_core::model::Density::Compact } else { guise_core::model::Density::Comfortable };
            app.metrics = crate::ui::theme::Metrics::new(app.settings.density);
        }
        app.settings.show_onboarding = false;
        app.first_frame = false;
        let running: usize = std::env::var("GUISE_RUNNING").ok().and_then(|n| n.parse().ok()).unwrap_or(0);
        let ids: Vec<String> = app.profiles.iter().map(|p| p.id.clone()).collect();
        for (i, id) in ids.iter().take(running).enumerate() {
            let mut r = Run::starting(0.0);
            r.state = if i == 1 { RunState::Starting } else { RunState::Running };
            r.started_at = guise_core::util::now() - 60 * (17 + 41 * i as i64);
            r.browser_pid = Some(1);
            r.version = Some("Chrome/158.0.8127.108".into());
            app.runs.insert(id.clone(), r);
        }
        let (screen, detail) =
            self.screen.split_once(':').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or((self.screen.clone(), String::new()));
        match screen.as_str() {
            "grid" => app.settings.layout = guise_core::model::ProfilesLayout::Grid,
            "selection" => {
                for id in ids.iter().skip(2).take(3) {
                    app.selection.insert(id.clone());
                }
            }
            "proxies" => app.view = View::Proxies,
            "settings" => {
                app.view = View::Settings;
                app.settings_section = match detail.as_str() {
                    "browser" => views::settings::Section::Browser,
                    "new" => views::settings::Section::NewProfiles,
                    "behaviour" | "behavior" => views::settings::Section::Behavior,
                    "network" => views::settings::Section::Network,
                    "data" => views::settings::Section::Data,
                    "shortcuts" => views::settings::Section::Shortcuts,
                    "about" => views::settings::Section::About,
                    _ => views::settings::Section::Appearance,
                };
            }
            "editor" => {
                if let Some(id) = ids.first() {
                    app.open_editor(id, None);
                    if let Some(ed) = app.editor.as_mut() {
                        ed.tab = match detail.as_str() {
                            "proxy" => views::editor::Tab::Proxy,
                            "identity" => views::editor::Tab::Identity,
                            "location" => views::editor::Tab::Location,
                            "advanced" => views::editor::Tab::Advanced,
                            _ => views::editor::Tab::Overview,
                        };
                    }
                }
            }
            "new" => app.open_new_profile(None),
            "palette" => app.palette.toggle(),
            "bulk" => app.dialog = Some(views::dialogs::Dialog::bulk(app, None)),
            "import" => app.dialog = Some(views::dialogs::Dialog::import_proxies(None)),
            "welcome" => app.dialog = Some(views::dialogs::Dialog::Welcome),
            "delete" => app.dialog = Some(views::dialogs::Dialog::ConfirmDelete { ids: ids.iter().take(2).cloned().collect(), origin: None }),
            "menu" => {
                if let Some(id) = ids.get(1) {
                    let mid = egui::Id::unique(("row-menu", id.as_str()));
                    let anchor = egui::Rect::from_min_size(egui::pos2(900.0, 210.0), egui::vec2(1.0, 1.0));
                    ctx.data_mut(|d| d.insert_temp(mid.with("anchor"), anchor));
                    crate::ui::widgets::popup_set(ctx, mid, true);
                }
            }
            _ => {}
        }
        // A group's page: GUISE_GROUP=<group name>.
        if let Ok(name) = std::env::var("GUISE_GROUP")
            && let Some(g) = app.groups.iter().find(|g| g.name == name)
        {
            app.group_filter = Some(g.id.clone());
        }
        // Exercise the real launch path: GUISE_LAUNCH=<profile name>.
        if let Ok(name) = std::env::var("GUISE_LAUNCH")
            && let Some(id) = app.profiles.iter().find(|p| p.name == name).map(|p| p.id.clone())
        {
            app.runs.remove(&id);
            app.launch(&id);
        }
        app.touch();
    }

    /// Called every frame. Returns true when the app should close.
    pub fn tick(&mut self, ctx: &Context) -> bool {
        self.frames += 1;
        ctx.request_repaint();
        if self.frames == self.at_frame && !self.requested {
            self.requested = true;
            let path = self.path.clone();
            let done = self.done.clone();
            let ctx2 = ctx.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                let [w, h] = img.resolution();
                let mut rgba = Vec::with_capacity(w * h * 4);
                for px in img.pixels() {
                    rgba.extend_from_slice(&px.to_srgba_unmultiplied());
                }
                if let Err(e) = std::fs::write(&path, encode_png(w as u32, h as u32, &rgba)) {
                    eprintln!("could not write screenshot: {e}");
                }
                done.store(true, Ordering::SeqCst);
                ctx2.request_repaint();
            })));
        }
        self.done.load(Ordering::SeqCst) || self.frames > self.at_frame + 600
    }
}

/// A small PNG encoder (RGBA, stored deflate blocks): no dependency for a debug feature.
pub fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    fn crc32(data: &[u8]) -> u32 {
        let mut table = [0u32; 256];
        for (i, slot) in table.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
            *slot = c;
        }
        let mut c = 0xFFFF_FFFFu32;
        for b in data {
            c = table[((c ^ *b as u32) & 0xFF) as usize] ^ (c >> 8);
        }
        c ^ 0xFFFF_FFFF
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut body = Vec::with_capacity(4 + data.len());
        body.extend_from_slice(kind);
        body.extend_from_slice(data);
        out.extend_from_slice(&body);
        out.extend_from_slice(&crc32(&body).to_be_bytes());
    }
    let row = width as usize * 4;
    let mut raw = Vec::with_capacity((row + 1) * height as usize);
    for y in 0..height as usize {
        raw.push(0);
        raw.extend_from_slice(&rgba[y * row..(y + 1) * row]);
    }
    let mut z = vec![0x78, 0x01];
    let mut chunks = raw.chunks(65_535).peekable();
    while let Some(c) = chunks.next() {
        z.push(if chunks.peek().is_none() { 1 } else { 0 });
        z.extend_from_slice(&(c.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(c.len() as u16)).to_le_bytes());
        z.extend_from_slice(c);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for x in &raw {
        a = (a + *x as u32) % 65_521;
        b = (b + a) % 65_521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn png_header() {
        let png = super::encode_png(2, 1, &[255, 0, 0, 255, 0, 255, 0, 255]);
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        assert!(png.len() > 40);
    }
}
