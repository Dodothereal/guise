// No console window on Windows; the command line attaches to the parent console when needed.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod bg;
mod cli;
mod platform;
mod shot;
mod ui;
#[cfg(test)]
mod ui_tests;
mod views;

use guise_core::ipc::{self, Channel, ManagerCommand};
use guise_core::{DataDir, Store, store};

/// When the process started, for the time-to-first-frame log line.
pub static STARTED: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

fn main() {
    STARTED.get_or_init(std::time::Instant::now);
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let args = cli::parse_global(argv);
    let cmd = args.rest.first().cloned().unwrap_or_default();
    let code = match cmd.as_str() {
        "" | "gui" => run_gui(args.data.clone()),
        "supervise" => match args.rest.get(1) {
            Some(id) => {
                let urls: Vec<String> = args.rest.windows(2).filter(|w| w[0] == "--url").map(|w| w[1].clone()).collect();
                guise_core::supervisor::run(args.data.clone(), id.clone(), urls)
            }
            None => 1,
        },
        "--version" | "-V" | "version" => {
            attach_console();
            println!("guise {}", guise_core::VERSION);
            0
        }
        "help" | "--help" | "-h" => {
            attach_console();
            print!("{}", cli::HELP);
            0
        }
        // macOS passes -psn_… when started from Finder on some versions.
        other if other.starts_with("-psn") => run_gui(args.data.clone()),
        other => {
            attach_console();
            cli::run(other, args)
        }
    };
    std::process::exit(code);
}

/// A GUI-subsystem program has no console; borrow the terminal's when run from one.
fn attach_console() {
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::System::Console::AttachConsole(windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS);
    }
}

fn run_gui(data: DataDir) -> i32 {
    let store = match Store::open(data.clone()) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Could not open the data folder {}: {e}", data.root().display());
            return 1;
        }
    };
    guise_core::util::init_log(&data.logs_dir().join("guise.log"));
    // One manager per data folder: a second start brings the first window forward.
    let _lock = match store::try_lock_file(&data.gui_lock_file()) {
        Ok(Some(f)) => Some(f),
        Ok(None) => {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
            rt.block_on(async {
                if let Ok(conn) = ipc::connect(&ipc::manager_endpoint(&data)).await {
                    let (_, mut w) = Channel::new(conn).split();
                    let _ = w.send(&ManagerCommand::Show).await;
                }
            });
            return 0;
        }
        Err(e) => {
            guise_core::log_warn!("manager lock: {e}");
            None
        }
    };
    let settings = store.load_settings();
    let mut size = settings.window_size.unwrap_or((1240.0, 780.0));
    // Screenshot reviews can ask for a window size: GUISE_SIZE=1024x680.
    if let Some((a, b)) = std::env::var("GUISE_SIZE").ok().as_deref().and_then(|s| s.split_once('x'))
        && let (Ok(a), Ok(b)) = (a.parse::<f32>(), b.parse::<f32>())
    {
        size = (a, b);
    }
    let (w, h) = size;
    let mut viewport =
        egui::ViewportBuilder::default().with_title("Guise").with_app_id("guise").with_inner_size([w, h]).with_min_inner_size([720.0, 520.0]);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/icon/icon-256.png")) {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }
    #[cfg(target_os = "macos")]
    {
        viewport = viewport.with_fullsize_content_view(true).with_titlebar_shown(false).with_title_shown(false);
    }
    // OpenGL is the lightest renderer; wgpu (Metal, DirectX 12 with a software fallback, Vulkan)
    // takes over where OpenGL is missing, such as Windows machines without graphics drivers.
    let renderers = if cfg!(windows) { [eframe::Renderer::Wgpu, eframe::Renderer::Glow] } else { [eframe::Renderer::Glow, eframe::Renderer::Wgpu] };
    let mut last_error = String::new();
    for renderer in renderers {
        let options = eframe::NativeOptions {
            viewport: viewport.clone(),
            renderer,
            multisampling: 0,
            depth_buffer: 0,
            stencil_buffer: 0,
            centered: true,
            persist_window: false,
            system_font_fallback: true,
            ..Default::default()
        };
        let endpoint = Some(ipc::manager_endpoint(&data));
        let store = store.clone();
        match eframe::run_native("Guise", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, store, endpoint))))) {
            Ok(()) => return 0,
            Err(e) => {
                guise_core::log_error!("window ({renderer:?}): {e}");
                last_error = e.to_string();
            }
        }
    }
    eprintln!("Guise could not open its window: {last_error}");
    1
}
