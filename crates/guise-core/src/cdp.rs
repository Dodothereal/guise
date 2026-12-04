//! A minimal Chrome DevTools Protocol client over `--remote-debugging-pipe`.
//!
//! The pipe is two anonymous pipes (file descriptors 3 and 4 in the browser). Unlike a debugging
//! port, nothing listens on the network, so neither websites nor other local programs can find or
//! connect to it. Messages are JSON, each terminated by a NUL byte.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};

use crate::launch::LaunchSpec;

#[derive(Debug, Clone)]
pub struct CdpError(pub String);

impl std::fmt::Display for CdpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for CdpError {}

#[derive(Debug, Clone)]
pub struct Event {
    pub method: String,
    pub params: Value,
    pub session_id: Option<String>,
}

type Pending = Mutex<HashMap<u64, Waiter>>;

enum Waiter {
    Reply(oneshot::Sender<Result<Value, CdpError>>),
    /// Fire-and-forget: only log failures.
    Log(&'static str),
}

struct Inner {
    tx: mpsc::UnboundedSender<Vec<u8>>,
    next_id: AtomicU64,
    pending: Pending,
}

#[derive(Clone)]
pub struct Cdp {
    inner: Arc<Inner>,
}

impl Cdp {
    /// Start the reader and writer threads on the two pipe ends.
    pub fn start(read: File, write: File) -> (Cdp, mpsc::UnboundedReceiver<Event>) {
        let (tx, mut rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let (ev_tx, ev_rx) = mpsc::unbounded_channel::<Event>();
        let inner = Arc::new(Inner { tx, next_id: AtomicU64::new(1), pending: Mutex::new(HashMap::new()) });

        let mut write = write;
        std::thread::Builder::new()
            .name("cdp-writer".into())
            .spawn(move || {
                while let Some(mut msg) = rx.blocking_recv() {
                    msg.push(0);
                    if write.write_all(&msg).is_err() {
                        break;
                    }
                }
            })
            .expect("spawn cdp writer");

        let reader_inner = inner.clone();
        std::thread::Builder::new().name("cdp-reader".into()).spawn(move || read_loop(read, reader_inner, ev_tx)).expect("spawn cdp reader");

        (Cdp { inner }, ev_rx)
    }

    fn encode(&self, method: &str, params: Value, session: Option<&str>, waiter: Waiter) -> u64 {
        let id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let mut msg = json!({ "id": id, "method": method, "params": params });
        if let Some(s) = session {
            msg["sessionId"] = Value::String(s.to_string());
        }
        self.inner.pending.lock().expect("pending").insert(id, waiter);
        let bytes = serde_json::to_vec(&msg).unwrap_or_default();
        if self.inner.tx.send(bytes).is_err()
            && let Some(Waiter::Reply(tx)) = self.inner.pending.lock().expect("pending").remove(&id)
        {
            let _ = tx.send(Err(CdpError("browser connection closed".into())));
        }
        id
    }

    /// Send a command and wait for its result.
    pub async fn call(&self, method: &'static str, params: Value, session: Option<&str>) -> Result<Value, CdpError> {
        let (tx, rx) = oneshot::channel();
        self.encode(method, params, session, Waiter::Reply(tx));
        rx.await.map_err(|_| CdpError("browser connection closed".into()))?
    }

    /// Send a command now and collect its result later. The command is written immediately, so
    /// several can be in flight on one session at once, in the order they were made.
    pub fn request(&self, method: &'static str, params: Value, session: Option<&str>) -> oneshot::Receiver<Result<Value, CdpError>> {
        let (tx, rx) = oneshot::channel();
        self.encode(method, params, session, Waiter::Reply(tx));
        rx
    }

    /// Send a command without waiting. Commands on one session run in the order they were sent,
    /// so a later command always sees the effect of earlier ones.
    pub fn send(&self, method: &'static str, params: Value, session: Option<&str>) {
        self.encode(method, params, session, Waiter::Log(method));
    }
}

fn read_loop(mut read: File, inner: Arc<Inner>, events: mpsc::UnboundedSender<Event>) {
    let mut buf: Vec<u8> = Vec::with_capacity(64 * 1024);
    let mut chunk = vec![0u8; 64 * 1024];
    let mut scan_from = 0usize;
    loop {
        let n = match read.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        buf.extend_from_slice(&chunk[..n]);
        let mut start = 0usize;
        let mut i = scan_from;
        while i < buf.len() {
            if buf[i] == 0 {
                dispatch(&buf[start..i], &inner, &events);
                start = i + 1;
            }
            i += 1;
        }
        buf.drain(..start);
        scan_from = buf.len();
    }
    // The browser is gone: fail everything still waiting.
    let mut pending = inner.pending.lock().expect("pending");
    for (_, w) in pending.drain() {
        if let Waiter::Reply(tx) = w {
            let _ = tx.send(Err(CdpError("browser connection closed".into())));
        }
    }
}

fn dispatch(raw: &[u8], inner: &Inner, events: &mpsc::UnboundedSender<Event>) {
    let Ok(mut v) = serde_json::from_slice::<Value>(raw) else { return };
    if let Some(id) = v.get("id").and_then(|i| i.as_u64()) {
        let waiter = inner.pending.lock().expect("pending").remove(&id);
        let result = match v.get_mut("error") {
            Some(err) => Err(CdpError(err.get("message").and_then(|m| m.as_str()).unwrap_or("CDP error").to_string())),
            None => Ok(v.get_mut("result").map(Value::take).unwrap_or(Value::Null)),
        };
        match waiter {
            Some(Waiter::Reply(tx)) => {
                let _ = tx.send(result);
            }
            Some(Waiter::Log(method)) => {
                if let Err(e) = result {
                    // Commands sent to targets that closed in the meantime fail harmlessly.
                    if !e.0.contains("No session") && !e.0.contains("not found") {
                        crate::log_warn!("{method}: {e}");
                    }
                }
            }
            None => {}
        }
        return;
    }
    if let Some(method) = v.get("method").and_then(|m| m.as_str()).map(|s| s.to_string()) {
        let session_id = v.get("sessionId").and_then(|s| s.as_str()).map(|s| s.to_string());
        let params = v.get_mut("params").map(Value::take).unwrap_or(Value::Null);
        let _ = events.send(Event { method, params, session_id });
    }
}

// ---------------------------------------------------------------------------------------------
// Starting the browser with the pipe attached
// ---------------------------------------------------------------------------------------------

/// A running browser process.
pub struct BrowserProcess {
    pub pid: u32,
    #[cfg(windows)]
    handle: isize,
}

impl BrowserProcess {
    /// Ask the browser to quit (SIGTERM on Unix, which Chromium handles like a normal quit).
    pub fn terminate(&self) {
        #[cfg(unix)]
        unsafe {
            libc::kill(self.pid as libc::pid_t, libc::SIGTERM);
        }
        #[cfg(windows)]
        self.kill();
    }

    pub fn kill(&self) {
        #[cfg(unix)]
        unsafe {
            libc::kill(self.pid as libc::pid_t, libc::SIGKILL);
        }
        #[cfg(windows)]
        unsafe {
            windows_sys::Win32::System::Threading::TerminateProcess(self.handle as _, 1);
        }
    }
}

/// Spawn the browser. Returns the process, the DevTools client and its event stream, and a
/// receiver that resolves with the exit code when the process ends.
/// A started browser: the process, its DevTools client, the event stream and the exit code.
/// How the browser process ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Exit {
    /// The exit code, when the process exited by itself.
    pub code: Option<i32>,
    /// The signal that ended it (Unix only).
    pub signal: Option<i32>,
}

pub type Spawned = (BrowserProcess, Cdp, mpsc::UnboundedReceiver<Event>, oneshot::Receiver<Exit>);

pub fn spawn(spec: &LaunchSpec) -> io::Result<Spawned> {
    let (process, read, write, exit) = platform::spawn(spec)?;
    let (cdp, events) = Cdp::start(read, write);
    Ok((process, cdp, events, exit))
}

#[cfg(unix)]
mod platform {
    use super::*;
    use std::os::fd::{FromRawFd, RawFd};
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};

    fn pipe_cloexec() -> io::Result<(RawFd, RawFd)> {
        let mut fds = [0 as RawFd; 2];
        if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        for fd in fds {
            unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
        }
        Ok((fds[0], fds[1]))
    }

    pub fn spawn(spec: &LaunchSpec) -> io::Result<(BrowserProcess, File, File, oneshot::Receiver<Exit>)> {
        let (child_read, parent_write) = pipe_cloexec()?;
        let (parent_read, child_write) = pipe_cloexec()?;
        let mut cmd = Command::new(&spec.program);
        cmd.args(&spec.args)
            .envs(spec.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        unsafe {
            cmd.pre_exec(move || {
                // Move both ends above 4 first so placing one cannot overwrite the other.
                let a = libc::fcntl(child_read, libc::F_DUPFD, 10);
                let b = libc::fcntl(child_write, libc::F_DUPFD, 10);
                if a < 0 || b < 0 || libc::dup2(a, 3) < 0 || libc::dup2(b, 4) < 0 {
                    return Err(io::Error::last_os_error());
                }
                libc::close(a);
                libc::close(b);
                Ok(())
            });
        }
        let spawned = cmd.spawn();
        unsafe {
            libc::close(child_read);
            libc::close(child_write);
        }
        let mut child = match spawned {
            Ok(c) => c,
            Err(e) => {
                unsafe {
                    libc::close(parent_read);
                    libc::close(parent_write);
                }
                return Err(e);
            }
        };
        let pid = child.id();
        let (tx, rx) = oneshot::channel();
        std::thread::Builder::new().name("browser-wait".into()).spawn(move || {
            use std::os::unix::process::ExitStatusExt;
            let exit = child.wait().map(|s| Exit { code: s.code(), signal: s.signal() }).unwrap_or_default();
            let _ = tx.send(exit);
        })?;
        let read = unsafe { File::from_raw_fd(parent_read) };
        let write = unsafe { File::from_raw_fd(parent_write) };
        Ok((BrowserProcess { pid }, read, write, rx))
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::os::windows::io::FromRawHandle;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, SetHandleInformation, TRUE};
    use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
    use windows_sys::Win32::System::Pipes::CreatePipe;
    use windows_sys::Win32::System::Threading::{
        CREATE_UNICODE_ENVIRONMENT, CreateProcessW, GetExitCodeProcess, INFINITE, PROCESS_INFORMATION, STARTUPINFOW, WaitForSingleObject,
    };

    /// Quote one argument the way the Microsoft C runtime parses it.
    fn quote(arg: &str) -> String {
        if !arg.is_empty() && !arg.contains([' ', '\t', '"', '\n']) {
            return arg.to_string();
        }
        let mut out = String::from("\"");
        let mut backslashes = 0usize;
        for c in arg.chars() {
            match c {
                '\\' => backslashes += 1,
                '"' => {
                    out.push_str(&"\\".repeat(backslashes * 2 + 1));
                    out.push('"');
                    backslashes = 0;
                }
                _ => {
                    out.push_str(&"\\".repeat(backslashes));
                    out.push(c);
                    backslashes = 0;
                }
            }
        }
        out.push_str(&"\\".repeat(backslashes * 2));
        out.push('"');
        out
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn pipe() -> io::Result<(HANDLE, HANDLE)> {
        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: std::ptr::null_mut(),
            bInheritHandle: TRUE,
        };
        let mut r: HANDLE = std::ptr::null_mut();
        let mut w: HANDLE = std::ptr::null_mut();
        if unsafe { CreatePipe(&mut r, &mut w, &sa, 0) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok((r, w))
    }

    pub fn spawn(spec: &LaunchSpec) -> io::Result<(BrowserProcess, File, File, oneshot::Receiver<Exit>)> {
        let (child_read, parent_write) = pipe()?;
        let (parent_read, child_write) = pipe()?;
        unsafe {
            SetHandleInformation(parent_write, HANDLE_FLAG_INHERIT, 0);
            SetHandleInformation(parent_read, HANDLE_FLAG_INHERIT, 0);
        }
        // The C runtime's inherited file table: an int count, a flag byte per fd, then a HANDLE
        // per fd. Chromium reads fds 3 and 4 through _get_osfhandle.
        const FOPEN: u8 = 0x01;
        const FPIPE: u8 = 0x08;
        let count: u32 = 5;
        let handles: [HANDLE; 5] = [INVALID_HANDLE_VALUE, INVALID_HANDLE_VALUE, INVALID_HANDLE_VALUE, child_read, child_write];
        let flags: [u8; 5] = [0, 0, 0, FOPEN | FPIPE, FOPEN | FPIPE];
        let mut block: Vec<u8> = Vec::new();
        block.extend_from_slice(&count.to_le_bytes());
        block.extend_from_slice(&flags);
        for h in handles {
            block.extend_from_slice(&(h as usize).to_le_bytes());
        }

        let mut cmdline = quote(&spec.program.to_string_lossy());
        for a in &spec.args {
            cmdline.push(' ');
            cmdline.push_str(&quote(a));
        }
        let mut cmdline_w = wide(&cmdline);

        let env_block: Option<Vec<u16>> = if spec.env.is_empty() {
            None
        } else {
            let mut vars: Vec<(String, String)> =
                std::env::vars().filter(|(k, _)| !spec.env.iter().any(|(o, _)| o.eq_ignore_ascii_case(k))).collect();
            vars.extend(spec.env.iter().cloned());
            vars.sort_by(|a, b| a.0.to_uppercase().cmp(&b.0.to_uppercase()));
            let mut w: Vec<u16> = Vec::new();
            for (k, v) in vars {
                w.extend(format!("{k}={v}").encode_utf16());
                w.push(0);
            }
            w.push(0);
            Some(w)
        };

        let mut si: STARTUPINFOW = unsafe { std::mem::zeroed() };
        si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
        si.cbReserved2 = block.len() as u16;
        si.lpReserved2 = block.as_mut_ptr();
        let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
        let ok = unsafe {
            CreateProcessW(
                std::ptr::null(),
                cmdline_w.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                TRUE,
                CREATE_UNICODE_ENVIRONMENT,
                env_block.as_ref().map(|b| b.as_ptr() as *const core::ffi::c_void).unwrap_or(std::ptr::null()),
                std::ptr::null(),
                &si,
                &mut pi,
            )
        };
        let err = io::Error::last_os_error();
        unsafe {
            CloseHandle(child_read);
            CloseHandle(child_write);
        }
        if ok == 0 {
            unsafe {
                CloseHandle(parent_read);
                CloseHandle(parent_write);
            }
            return Err(err);
        }
        unsafe { CloseHandle(pi.hThread) };
        let handle = pi.hProcess as isize;
        let (tx, rx) = oneshot::channel();
        std::thread::Builder::new().name("browser-wait".into()).spawn(move || {
            let h = handle as HANDLE;
            unsafe { WaitForSingleObject(h, INFINITE) };
            let mut code: u32 = 0;
            let got = unsafe { GetExitCodeProcess(h, &mut code) } != 0;
            let _ = tx.send(Exit { code: if got { Some(code as i32) } else { None }, signal: None });
        })?;
        let read = unsafe { File::from_raw_handle(parent_read as _) };
        let write = unsafe { File::from_raw_handle(parent_write as _) };
        Ok((BrowserProcess { pid: pi.dwProcessId, handle }, read, write, rx))
    }

    #[cfg(test)]
    mod tests {
        use super::quote;
        #[test]
        fn quoting() {
            assert_eq!(quote("plain"), "plain");
            assert_eq!(quote("with space"), "\"with space\"");
            assert_eq!(quote(r#"a"b"#), r#""a\"b""#);
            assert_eq!(quote(r"C:\path with\"), r#""C:\path with\\""#);
        }
    }
}
