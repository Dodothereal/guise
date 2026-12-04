//! The manager's background thread: starting supervisors, following their state, and slow work
//! (proxy checks, update checks, folder sizes) that must never block a frame.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use guise_core::engine::{self, Engine};
use guise_core::ipc::{self, Channel, ManagerCommand, SupCommand, SupEvent};
use guise_core::model::{GeoInfo, GeoProvider, Profile, ProxyConfig};
use guise_core::store::CloneMode;
use guise_core::{DataDir, Store, net, supervisor};
use tokio::sync::mpsc as tmpsc;

pub enum Cmd {
    /// Start a profile; `urls` open once it is up (in the first tab when nothing is restored).
    Launch {
        id: String,
        urls: Vec<String>,
    },
    Stop {
        id: String,
    },
    Focus {
        id: String,
        browser_pid: Option<u32>,
    },
    OpenUrl {
        id: String,
        url: String,
    },
    Watch {
        id: String,
    },
    CheckProxy {
        key: u64,
        config: Option<ProxyConfig>,
        provider: GeoProvider,
    },
    CheckUpdate,
    DetectEngines,
    Size {
        id: String,
    },
    /// Copy `source`'s browser data for `copy` (a new profile, saved once the copy is done).
    Duplicate {
        source: String,
        copy: Box<Profile>,
        mode: CloneMode,
    },
}

pub enum Event {
    Sup {
        id: String,
        event: SupEvent,
    },
    /// The supervisor is gone (normally after the browser closed).
    Gone {
        id: String,
    },
    LaunchFailed {
        id: String,
        error: String,
    },
    ProxyChecked {
        key: u64,
        result: Result<(GeoInfo, u32), String>,
    },
    Engines(Vec<Engine>),
    Update(Result<(String, String), String>),
    Size {
        id: String,
        bytes: u64,
    },
    Duplicated {
        copy: Box<Profile>,
        result: Result<(), String>,
    },
    Manager(ManagerCommand),
}

#[derive(Clone)]
pub struct Handle {
    tx: tmpsc::UnboundedSender<Cmd>,
}

impl Handle {
    pub fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(cmd);
    }
}

/// Start the worker. `listener` is the manager endpoint (single-instance and notifications).
pub fn start(data: DataDir, ctx: egui::Context, endpoint: Option<String>) -> (Handle, mpsc::Receiver<Event>) {
    let (tx, rx) = tmpsc::unbounded_channel::<Cmd>();
    let (etx, erx) = mpsc::channel::<Event>();
    std::thread::Builder::new()
        .name("guise-bg".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
            rt.block_on(async move {
                // The listener must be created inside the runtime.
                let listener = endpoint.and_then(|e| ipc::Listener::bind(&e).map_err(|err| guise_core::log_warn!("manager endpoint: {err}")).ok());
                run(data, ctx, rx, etx, listener).await
            });
        })
        .expect("spawn background thread");
    (Handle { tx }, erx)
}

#[derive(Clone)]
struct Out {
    tx: mpsc::Sender<Event>,
    ctx: egui::Context,
}

impl Out {
    fn send(&self, e: Event) {
        let _ = self.tx.send(e);
        self.ctx.request_repaint();
    }
}

async fn run(data: DataDir, ctx: egui::Context, mut rx: tmpsc::UnboundedReceiver<Cmd>, etx: mpsc::Sender<Event>, listener: Option<ipc::Listener>) {
    let out = Out { tx: etx, ctx };
    let exe: PathBuf = guise_core::launcher::self_exe();
    let watching = std::sync::Arc::new(std::sync::Mutex::new(HashSet::<String>::new()));
    // "Check all" on hundreds of proxies must not open hundreds of connections at once.
    let check_slots = std::sync::Arc::new(tokio::sync::Semaphore::new(12));

    if let Some(mut listener) = listener {
        let out = out.clone();
        tokio::spawn(async move {
            loop {
                let Ok(conn) = listener.accept().await else {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    continue;
                };
                let out = out.clone();
                tokio::spawn(async move {
                    let (mut r, _w) = Channel::new(conn).split();
                    while let Some(cmd) = r.recv::<ManagerCommand>().await {
                        out.send(Event::Manager(cmd));
                    }
                });
            }
        });
    }

    while let Some(cmd) = rx.recv().await {
        match cmd {
            Cmd::Launch { id, urls } => {
                let data = data.clone();
                let out = out.clone();
                let exe = exe.clone();
                let watching = watching.clone();
                tokio::spawn(async move { launch(data, exe, id, urls, out, watching).await });
            }
            Cmd::Watch { id } => {
                let data = data.clone();
                let out = out.clone();
                let watching = watching.clone();
                tokio::spawn(async move {
                    match ipc::connect(&ipc::supervisor_endpoint(&data, &id)).await {
                        Ok(conn) => watch(id, conn, out, watching).await,
                        // It stopped in the meantime.
                        Err(_) => out.send(Event::Gone { id }),
                    }
                });
            }
            Cmd::Stop { id } => {
                let data = data.clone();
                tokio::spawn(async move {
                    let _ = ipc::request(&data, &id, &SupCommand::Stop).await;
                });
            }
            Cmd::Focus { id, browser_pid } => {
                let data = data.clone();
                tokio::spawn(async move {
                    if let Some(pid) = browser_pid {
                        crate::platform::allow_foreground(pid);
                    }
                    let _ = ipc::request(&data, &id, &SupCommand::Focus).await;
                    if let Some(pid) = browser_pid {
                        crate::platform::activate_process(pid);
                    }
                });
            }
            Cmd::OpenUrl { id, url } => {
                let data = data.clone();
                tokio::spawn(async move {
                    let _ = ipc::request(&data, &id, &SupCommand::OpenUrl { url }).await;
                });
            }
            Cmd::CheckProxy { key, config, provider } => {
                let out = out.clone();
                let slots = check_slots.clone();
                tokio::spawn(async move {
                    let _slot = slots.acquire_owned().await;
                    let result = net::lookup_geo(config.as_ref(), provider, Duration::from_secs(12)).await.map_err(|e| e.message);
                    out.send(Event::ProxyChecked { key, result });
                });
            }
            Cmd::CheckUpdate => {
                let out = out.clone();
                tokio::spawn(async move {
                    let r = net::latest_release(guise_core::REPOSITORY).await;
                    out.send(Event::Update(r));
                });
            }
            Cmd::DetectEngines => {
                let out = out.clone();
                let dirs = vec![data.engines_dir()];
                tokio::task::spawn_blocking(move || {
                    out.send(Event::Engines(engine::discover(&dirs)));
                });
            }
            Cmd::Duplicate { source, copy, mode } => {
                let out = out.clone();
                let data = data.clone();
                // Browser data can be gigabytes: never on the interface thread.
                tokio::task::spawn_blocking(move || {
                    let result = Store::open(data)
                        .and_then(|store| {
                            store.clone_browser_data(&source, &copy.id, mode)?;
                            store.save_profile(&copy)
                        })
                        .map_err(|e| e.to_string());
                    out.send(Event::Duplicated { copy, result });
                });
            }
            Cmd::Size { id } => {
                let out = out.clone();
                let dir = data.profile_dir(&id);
                tokio::task::spawn_blocking(move || {
                    let bytes = guise_core::util::dir_size(&dir);
                    out.send(Event::Size { id, bytes });
                });
            }
        }
    }
}

async fn launch(data: DataDir, exe: PathBuf, id: String, urls: Vec<String>, out: Out, watching: std::sync::Arc<std::sync::Mutex<HashSet<String>>>) {
    let mut child = match guise_core::launcher::spawn_supervisor(&exe, &data, &id, &urls) {
        Ok(c) => c,
        Err(e) => {
            out.send(Event::LaunchFailed { id, error: format!("Could not start the profile: {e}") });
            return;
        }
    };
    let endpoint = ipc::supervisor_endpoint(&data, &id);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    let mut delay = 5u64;
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            if status.code() == Some(supervisor::EXIT_ALREADY_RUNNING) {
                // Someone else started it meanwhile; follow that one.
                if let Ok(conn) = ipc::connect(&endpoint).await {
                    watch(id, conn, out, watching).await;
                }
                return;
            }
            let stats = supervisor::read_stats(&data, &id);
            out.send(Event::LaunchFailed { id, error: stats.last_error.unwrap_or_else(|| "The profile stopped while starting.".into()) });
            return;
        }
        if let Ok(conn) = ipc::connect(&endpoint).await {
            // Reap the child in the background when it exits.
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            watch(id, conn, out, watching).await;
            return;
        }
        if tokio::time::Instant::now() > deadline {
            out.send(Event::LaunchFailed { id, error: "The profile did not start in time.".into() });
            return;
        }
        tokio::time::sleep(Duration::from_millis(delay)).await;
        delay = (delay * 2).min(80);
    }
}

async fn watch(id: String, conn: Box<dyn ipc::Conn>, out: Out, watching: std::sync::Arc<std::sync::Mutex<HashSet<String>>>) {
    {
        let mut w = watching.lock().expect("watching");
        if !w.insert(id.clone()) {
            return;
        }
    }
    let (mut r, _w) = Channel::new(conn).split();
    // Only the page count of the stats is shown, so only a change in it wakes the window.
    let mut pages: Option<u32> = None;
    while let Some(ev) = r.recv::<SupEvent>().await {
        if let SupEvent::Stats { pages: n, .. } = &ev {
            if pages == Some(*n) {
                continue;
            }
            pages = Some(*n);
        }
        out.send(Event::Sup { id: id.clone(), event: ev });
    }
    watching.lock().expect("watching").remove(&id);
    out.send(Event::Gone { id });
}
