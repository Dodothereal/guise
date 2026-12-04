//! Local messaging between the manager, the command line and profile supervisors.
//!
//! Each running profile's supervisor listens on its own endpoint (a Unix socket in a private
//! directory, or a named pipe on Windows). The manager listens on one endpoint too, used to bring
//! an already open window to the front and to hear about profiles started from the command line.
//! Messages are single-line JSON.

use std::io;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};

use crate::model::GeoInfo;
use crate::paths::DataDir;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    Starting,
    Running,
    Stopping,
    Exited,
}

/// What a supervisor reports.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SupEvent {
    State {
        state: RunState,
        pid: u32,
        browser_pid: Option<u32>,
        version: Option<String>,
        started_at: i64,
        /// Why it stopped, when it was not asked to.
        error: Option<String>,
        /// A problem that lasts while it runs, such as a proxy that stopped working.
        #[serde(default)]
        warning: Option<String>,
    },
    Geo {
        geo: GeoInfo,
    },
    Notice {
        warning: bool,
        message: String,
    },
    /// A problem that lasts while the profile runs, such as a proxy that stopped working.
    /// `None` once it is over.
    Warning {
        message: Option<String>,
    },
    Stats {
        pages: u32,
        bytes_up: u64,
        bytes_down: u64,
    },
    /// Open tabs, in answer to `SupCommand::Tabs`.
    Tabs {
        tabs: Vec<TabInfo>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct TabInfo {
    pub title: String,
    pub url: String,
}

/// What a supervisor can be asked.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum SupCommand {
    Stop,
    Focus,
    OpenUrl { url: String },
    Status,
    Tabs,
}

/// Messages to the manager.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum ManagerCommand {
    /// Another copy of the manager was opened: show this one instead.
    Show,
    /// A supervisor started (perhaps from the command line).
    Started { id: String },
}

/// Status file written next to the lock, for tools that don't speak the socket protocol.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct StatusFile {
    pub state: Option<RunState>,
    pub pid: u32,
    pub browser_pid: Option<u32>,
    pub version: Option<String>,
    pub started_at: i64,
    pub error: Option<String>,
    /// A problem that lasts while it runs.
    pub warning: Option<String>,
}

/// A short name for the data folder, the same however its path is spelled (`/tmp/x`,
/// `/private/tmp/x/`, a symlink), so every command finds the same running profiles.
fn scope(data: &DataDir) -> String {
    let root = data.root();
    let canonical = std::fs::canonicalize(root).unwrap_or_else(|_| {
        let s = root.to_string_lossy();
        std::path::PathBuf::from(s.trim_end_matches(['/', '\\']))
    });
    format!("{:08x}", crate::util::hash64(canonical.to_string_lossy().as_bytes()) as u32)
}

/// Endpoint name for a profile's supervisor.
pub fn supervisor_endpoint(data: &DataDir, id: &str) -> String {
    endpoint(&format!("{}-{id}", scope(data)))
}

/// Endpoint name for the manager.
pub fn manager_endpoint(data: &DataDir) -> String {
    endpoint(&format!("{}-manager", scope(data)))
}

#[cfg(unix)]
fn endpoint(name: &str) -> String {
    crate::paths::runtime_dir().join(format!("{name}.sock")).to_string_lossy().into_owned()
}

#[cfg(windows)]
fn endpoint(name: &str) -> String {
    let user = std::env::var("USERNAME").unwrap_or_default();
    format!(r"\\.\pipe\guise-{:08x}-{name}", crate::util::hash64(user.as_bytes()) as u32)
}

pub trait Conn: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Conn for T {}

/// Connect to an endpoint. Fails quickly when nobody listens.
pub async fn connect(endpoint: &str) -> io::Result<Box<dyn Conn>> {
    #[cfg(unix)]
    {
        let s = tokio::net::UnixStream::connect(endpoint).await?;
        Ok(Box::new(s))
    }
    #[cfg(windows)]
    {
        use tokio::net::windows::named_pipe::ClientOptions;
        let mut tries = 0;
        loop {
            match ClientOptions::new().open(endpoint) {
                Ok(c) => return Ok(Box::new(c)),
                // All instances busy: the server is creating the next one.
                Err(e) if e.raw_os_error() == Some(231) && tries < 20 => {
                    tries += 1;
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
                Err(e) => return Err(e),
            }
        }
    }
}

/// A listening endpoint.
pub struct Listener {
    #[cfg(unix)]
    inner: tokio::net::UnixListener,
    #[cfg(unix)]
    path: std::path::PathBuf,
    #[cfg(windows)]
    name: String,
    #[cfg(windows)]
    next: Option<tokio::net::windows::named_pipe::NamedPipeServer>,
}

impl Listener {
    pub fn bind(endpoint: &str) -> io::Result<Listener> {
        #[cfg(unix)]
        {
            let path = std::path::PathBuf::from(endpoint);
            // A stale socket from a crashed process: remove it only if nobody answers.
            if path.exists() && std::os::unix::net::UnixStream::connect(&path).is_err() {
                let _ = std::fs::remove_file(&path);
            }
            let inner = tokio::net::UnixListener::bind(&path)?;
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
            Ok(Listener { inner, path })
        }
        #[cfg(windows)]
        {
            use tokio::net::windows::named_pipe::ServerOptions;
            let first = ServerOptions::new().first_pipe_instance(true).reject_remote_clients(true).create(endpoint)?;
            Ok(Listener { name: endpoint.to_string(), next: Some(first) })
        }
    }

    pub async fn accept(&mut self) -> io::Result<Box<dyn Conn>> {
        #[cfg(unix)]
        {
            let (s, _) = self.inner.accept().await?;
            Ok(Box::new(s))
        }
        #[cfg(windows)]
        {
            use tokio::net::windows::named_pipe::ServerOptions;
            let server = match self.next.take() {
                Some(s) => s,
                None => ServerOptions::new().reject_remote_clients(true).create(&self.name)?,
            };
            server.connect().await?;
            self.next = Some(ServerOptions::new().reject_remote_clients(true).create(&self.name)?);
            Ok(Box::new(server))
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Line-oriented JSON reader and writer over a connection.
pub struct Channel {
    reader: BufReader<tokio::io::ReadHalf<Box<dyn Conn>>>,
    writer: tokio::io::WriteHalf<Box<dyn Conn>>,
    line: String,
}

impl Channel {
    pub fn new(conn: Box<dyn Conn>) -> Self {
        let (r, w) = tokio::io::split(conn);
        Self { reader: BufReader::new(r), writer: w, line: String::new() }
    }

    pub fn split(self) -> (ChannelReader, ChannelWriter) {
        (ChannelReader { reader: self.reader, line: self.line }, ChannelWriter { writer: self.writer })
    }
}

pub struct ChannelReader {
    reader: BufReader<tokio::io::ReadHalf<Box<dyn Conn>>>,
    line: String,
}

impl ChannelReader {
    /// Next message, or `None` when the other side has gone. Malformed lines are skipped.
    pub async fn recv<T: for<'de> Deserialize<'de>>(&mut self) -> Option<T> {
        loop {
            self.line.clear();
            match self.reader.read_line(&mut self.line).await {
                Ok(0) | Err(_) => return None,
                Ok(_) => {
                    if self.line.len() > 1024 * 1024 {
                        return None;
                    }
                    if let Ok(v) = serde_json::from_str(self.line.trim_end()) {
                        return Some(v);
                    }
                }
            }
        }
    }
}

pub struct ChannelWriter {
    writer: tokio::io::WriteHalf<Box<dyn Conn>>,
}

impl ChannelWriter {
    pub async fn send<T: Serialize>(&mut self, msg: &T) -> io::Result<()> {
        let mut line = serde_json::to_vec(msg).map_err(io::Error::other)?;
        line.push(b'\n');
        self.writer.write_all(&line).await?;
        self.writer.flush().await
    }
}

/// Send one command to a supervisor and return its first answer, if any.
pub async fn request(data: &DataDir, id: &str, cmd: &SupCommand) -> io::Result<Option<SupEvent>> {
    let conn = connect(&supervisor_endpoint(data, id)).await?;
    let (mut r, mut w) = Channel::new(conn).split();
    w.send(cmd).await?;
    Ok(tokio::time::timeout(std::time::Duration::from_secs(3), r.recv::<SupEvent>()).await.ok().flatten())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_roundtrip() {
        let e = SupEvent::State {
            state: RunState::Running,
            pid: 1,
            browser_pid: Some(2),
            version: Some("Chrome/158".into()),
            started_at: 3,
            error: None,
            warning: None,
        };
        let s = serde_json::to_string(&e).unwrap();
        assert!(s.contains("\"type\":\"state\"") && s.contains("\"running\""));
        assert_eq!(serde_json::from_str::<SupEvent>(&s).unwrap(), e);
        let c: SupCommand = serde_json::from_str(r#"{"cmd":"open_url","url":"https://example.com"}"#).unwrap();
        assert_eq!(c, SupCommand::OpenUrl { url: "https://example.com".into() });
    }

    #[tokio::test]
    async fn endpoint_roundtrip() {
        let data = DataDir::new(std::env::temp_dir().join(format!("guise-ipc-{}", crate::store::new_id())));
        let ep = supervisor_endpoint(&data, "test1");
        let mut listener = Listener::bind(&ep).unwrap();
        let server = tokio::spawn(async move {
            let conn = listener.accept().await.unwrap();
            let (mut r, mut w) = Channel::new(conn).split();
            let cmd: SupCommand = r.recv().await.unwrap();
            assert_eq!(cmd, SupCommand::Status);
            w.send(&SupEvent::Notice { warning: false, message: "hi".into() }).await.unwrap();
        });
        let answer = request(&data, "test1", &SupCommand::Status).await.unwrap();
        assert_eq!(answer, Some(SupEvent::Notice { warning: false, message: "hi".into() }));
        server.await.unwrap();
        assert!(connect(&supervisor_endpoint(&data, "nobody")).await.is_err());
    }
}
