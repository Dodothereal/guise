//! Proxies: parsing every common notation, connecting through HTTP, HTTPS, SOCKS4a and SOCKS5
//! proxies (with credentials), and a local bridge for the browser.
//!
//! Chromium cannot send proxy credentials on its own (it asks the user in a dialog) and does not
//! support SOCKS authentication at all. For such proxies the supervisor starts a bridge: a SOCKS5
//! server on 127.0.0.1 that forwards every connection through the real proxy, adding the
//! credentials. Host names are always resolved by the remote proxy, never locally.

use std::io;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use base64::Engine as _;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::model::{ProxyConfig, ProxyKind};

// ---------------------------------------------------------------------------------------------
// Parsing
// ---------------------------------------------------------------------------------------------

/// Parse a proxy written in any of the usual ways:
///
/// `socks5://user:pass@host:1080`, `http://host:8080`, `host:port`, `host:port:user:pass`,
/// `user:pass@host:port`, `user:pass:host:port`, `[2001:db8::1]:8080`.
/// Without a scheme, `default_kind` is used.
pub fn parse(input: &str, default_kind: ProxyKind) -> Result<ProxyConfig, String> {
    let s = input.trim();
    if s.is_empty() {
        return Err("Enter a proxy address".into());
    }
    let (kind, rest) = match s.split_once("://") {
        Some((scheme, rest)) => {
            let kind = match scheme.to_ascii_lowercase().as_str() {
                "http" => ProxyKind::Http,
                "https" => ProxyKind::Https,
                "socks" | "socks5" | "socks5h" => ProxyKind::Socks5,
                "socks4" | "socks4a" => ProxyKind::Socks4,
                other => return Err(format!("Unknown proxy type \"{other}\"")),
            };
            (kind, rest)
        }
        None => (default_kind, s),
    };
    let rest = rest.trim_end_matches('/');
    let (user, pass, hostport) = if let Some((cred, hp)) = rest.rsplit_once('@') {
        let (u, p) = cred.split_once(':').unwrap_or((cred, ""));
        (percent_decode(u), percent_decode(p), hp.to_string())
    } else {
        // Colon forms: host:port, host:port:user:pass or user:pass:host:port.
        if rest.starts_with('[') {
            (String::new(), String::new(), rest.to_string())
        } else {
            let parts: Vec<&str> = rest.split(':').collect();
            match parts.len() {
                1 | 2 => (String::new(), String::new(), rest.to_string()),
                4 => {
                    if parts[1].parse::<u16>().is_ok() {
                        (parts[2].to_string(), parts[3].to_string(), format!("{}:{}", parts[0], parts[1]))
                    } else if parts[3].parse::<u16>().is_ok() {
                        (parts[0].to_string(), parts[1].to_string(), format!("{}:{}", parts[2], parts[3]))
                    } else {
                        return Err("Could not find the port in this proxy".into());
                    }
                }
                n if n > 4 && parts[1].parse::<u16>().is_ok() => {
                    // host:port:user:pass where the password contains colons.
                    (parts[2].to_string(), parts[3..].join(":"), format!("{}:{}", parts[0], parts[1]))
                }
                _ => return Err("This doesn't look like a proxy address".into()),
            }
        }
    };
    let (host, port) = split_host_port(&hostport, kind.default_port())?;
    if host.is_empty() {
        return Err("The proxy host is missing".into());
    }
    if host.chars().any(|c| c.is_whitespace() || c == '/' || c == '@') {
        return Err("The proxy host contains characters that are not allowed".into());
    }
    Ok(ProxyConfig { kind, host, port, username: user, password: pass })
}

/// Parse many proxies, one per line. Blank lines and `#` comments are skipped.
pub fn parse_list(text: &str, default_kind: ProxyKind) -> Vec<Result<ProxyConfig, (usize, String)>> {
    text.lines()
        .enumerate()
        .filter(|(_, l)| {
            let t = l.trim();
            !t.is_empty() && !t.starts_with('#')
        })
        .map(|(i, l)| parse(l, default_kind).map_err(|e| (i + 1, e)))
        .collect()
}

fn split_host_port(s: &str, default_port: u16) -> Result<(String, u16), String> {
    if let Some(rest) = s.strip_prefix('[') {
        let (host, after) = rest.split_once(']').ok_or("Missing ] in IPv6 address")?;
        let port = match after.strip_prefix(':') {
            Some(p) => p.parse::<u16>().map_err(|_| format!("\"{p}\" is not a valid port"))?,
            None => default_port,
        };
        return Ok((host.to_string(), port));
    }
    match s.rsplit_once(':') {
        Some((h, p)) if !h.contains(':') => {
            let port = p.parse::<u16>().map_err(|_| format!("\"{p}\" is not a valid port"))?;
            if port == 0 {
                return Err("The port can't be 0".into());
            }
            Ok((h.to_string(), port))
        }
        Some(_) => Ok((s.to_string(), default_port)), // bare IPv6
        None => Ok((s.to_string(), default_port)),
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push(hi * 16 + lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Serialise back to the `scheme://user:pass@host:port` form (with credentials).
pub fn to_url(c: &ProxyConfig) -> String {
    let host = if c.host.contains(':') { format!("[{}]", c.host) } else { c.host.clone() };
    if c.has_auth() {
        format!("{}://{}:{}@{}:{}", c.kind.scheme(), percent_encode(&c.username), percent_encode(&c.password), host, c.port)
    } else {
        format!("{}://{}:{}", c.kind.scheme(), host, c.port)
    }
}

fn percent_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Whether the browser needs the local bridge for this proxy.
pub fn needs_bridge(c: &ProxyConfig) -> bool {
    // Credentials can't be given to Chromium, and Chromium's SOCKS4 resolves names locally (a DNS leak).
    c.has_auth() || c.kind == ProxyKind::Socks4
}

/// The value for Chromium's `--proxy-server` when no bridge is needed.
pub fn chromium_proxy_arg(c: &ProxyConfig) -> String {
    c.display()
}

// ---------------------------------------------------------------------------------------------
// Connecting through a proxy
// ---------------------------------------------------------------------------------------------

pub trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}
pub type BoxStream = Pin<Box<dyn Stream>>;

#[derive(Debug)]
pub struct ProxyError {
    pub kind: ProxyErrorKind,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProxyErrorKind {
    /// The proxy itself could not be reached.
    Unreachable,
    /// The proxy refused the credentials.
    Auth,
    /// The proxy was reached but refused or failed the connection to the destination.
    Refused,
    Timeout,
    Protocol,
}

impl std::fmt::Display for ProxyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for ProxyError {}

fn perr(kind: ProxyErrorKind, message: impl Into<String>) -> ProxyError {
    ProxyError { kind, message: message.into() }
}

/// Open a TCP tunnel to `host:port` through `proxy` (or directly when `proxy` is `None`).
pub async fn connect(proxy: Option<&ProxyConfig>, host: &str, port: u16, timeout: Duration) -> Result<BoxStream, ProxyError> {
    match tokio::time::timeout(timeout, connect_inner(proxy, host, port)).await {
        Ok(r) => r,
        Err(_) => Err(perr(ProxyErrorKind::Timeout, "The connection timed out")),
    }
}

async fn connect_inner(proxy: Option<&ProxyConfig>, host: &str, port: u16) -> Result<BoxStream, ProxyError> {
    let Some(p) = proxy else {
        let s = TcpStream::connect((host, port)).await.map_err(|e| perr(ProxyErrorKind::Unreachable, format!("Could not reach {host}: {e}")))?;
        let _ = s.set_nodelay(true);
        return Ok(Box::pin(s));
    };
    let tcp = TcpStream::connect((p.host.as_str(), p.port))
        .await
        .map_err(|e| perr(ProxyErrorKind::Unreachable, format!("Could not reach the proxy at {}:{}: {e}", p.host, p.port)))?;
    let _ = tcp.set_nodelay(true);
    match p.kind {
        ProxyKind::Http => {
            let mut s: BoxStream = Box::pin(tcp);
            http_connect(&mut s, p, host, port).await?;
            Ok(s)
        }
        ProxyKind::Https => {
            let tls = crate::net::tls_connect(tcp, &p.host)
                .await
                .map_err(|e| perr(ProxyErrorKind::Unreachable, format!("TLS with the proxy failed: {e}")))?;
            let mut s: BoxStream = Box::pin(tls);
            http_connect(&mut s, p, host, port).await?;
            Ok(s)
        }
        ProxyKind::Socks5 => {
            let mut s: BoxStream = Box::pin(tcp);
            socks5_connect(&mut s, p, host, port).await?;
            Ok(s)
        }
        ProxyKind::Socks4 => {
            let mut s: BoxStream = Box::pin(tcp);
            socks4_connect(&mut s, p, host, port).await?;
            Ok(s)
        }
    }
}

async fn http_connect(s: &mut BoxStream, p: &ProxyConfig, host: &str, port: u16) -> Result<(), ProxyError> {
    let target = if host.contains(':') { format!("[{host}]:{port}") } else { format!("{host}:{port}") };
    let mut req = format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\nProxy-Connection: Keep-Alive\r\n");
    if p.has_auth() {
        let token = base64::engine::general_purpose::STANDARD.encode(format!("{}:{}", p.username, p.password));
        req.push_str(&format!("Proxy-Authorization: Basic {token}\r\n"));
    }
    req.push_str("\r\n");
    s.write_all(req.as_bytes()).await.map_err(|e| perr(ProxyErrorKind::Unreachable, format!("The proxy closed the connection: {e}")))?;
    // Read the response head byte by byte so no tunnel data is consumed.
    let mut head = Vec::with_capacity(256);
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        let n = s.read(&mut byte).await.map_err(|e| perr(ProxyErrorKind::Protocol, format!("The proxy closed the connection: {e}")))?;
        if n == 0 {
            return Err(perr(ProxyErrorKind::Protocol, "The proxy closed the connection without answering"));
        }
        head.push(byte[0]);
        if head.len() > 16 * 1024 {
            return Err(perr(ProxyErrorKind::Protocol, "The proxy sent an oversized answer"));
        }
    }
    let text = String::from_utf8_lossy(&head);
    let status: u16 = text.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    match status {
        200..=299 => Ok(()),
        407 => Err(perr(ProxyErrorKind::Auth, "The proxy rejected the username or password")),
        0 => Err(perr(ProxyErrorKind::Protocol, "The proxy did not answer like an HTTP proxy")),
        code => Err(perr(ProxyErrorKind::Refused, format!("The proxy refused the connection (HTTP {code})"))),
    }
}

async fn socks5_connect(s: &mut BoxStream, p: &ProxyConfig, host: &str, port: u16) -> Result<(), ProxyError> {
    let io = |e: io::Error| perr(ProxyErrorKind::Protocol, format!("SOCKS5 handshake failed: {e}"));
    let methods: &[u8] = if p.has_auth() { &[0x00, 0x02] } else { &[0x00] };
    let mut hello = vec![0x05, methods.len() as u8];
    hello.extend_from_slice(methods);
    s.write_all(&hello).await.map_err(io)?;
    let mut reply = [0u8; 2];
    s.read_exact(&mut reply).await.map_err(io)?;
    if reply[0] != 0x05 {
        return Err(perr(ProxyErrorKind::Protocol, "The proxy is not a SOCKS5 proxy"));
    }
    match reply[1] {
        0x00 => {}
        0x02 => {
            let (u, pw) = (p.username.as_bytes(), p.password.as_bytes());
            if u.len() > 255 || pw.len() > 255 {
                return Err(perr(ProxyErrorKind::Auth, "Username or password is too long for SOCKS5"));
            }
            let mut auth = vec![0x01, u.len() as u8];
            auth.extend_from_slice(u);
            auth.push(pw.len() as u8);
            auth.extend_from_slice(pw);
            s.write_all(&auth).await.map_err(io)?;
            let mut r = [0u8; 2];
            s.read_exact(&mut r).await.map_err(io)?;
            if r[1] != 0x00 {
                return Err(perr(ProxyErrorKind::Auth, "The proxy rejected the username or password"));
            }
        }
        0xFF => {
            return Err(perr(
                ProxyErrorKind::Auth,
                if p.has_auth() { "The proxy accepts none of the offered sign-in methods" } else { "The proxy requires a username and password" },
            ));
        }
        _ => return Err(perr(ProxyErrorKind::Protocol, "The proxy chose an unsupported sign-in method")),
    }
    let mut req = vec![0x05, 0x01, 0x00];
    push_socks5_addr(&mut req, host)?;
    req.extend_from_slice(&port.to_be_bytes());
    s.write_all(&req).await.map_err(io)?;
    let mut head = [0u8; 4];
    s.read_exact(&mut head).await.map_err(io)?;
    if head[1] != 0x00 {
        let why = match head[1] {
            0x01 => "general failure",
            0x02 => "not allowed by its rules",
            0x03 => "network unreachable",
            0x04 => "host unreachable",
            0x05 => "connection refused",
            0x06 => "timed out",
            0x07 => "command not supported",
            0x08 => "address type not supported",
            _ => "unknown error",
        };
        return Err(perr(ProxyErrorKind::Refused, format!("The proxy could not connect to {host}: {why}")));
    }
    let skip = match head[3] {
        0x01 => 4 + 2,
        0x04 => 16 + 2,
        0x03 => {
            let mut l = [0u8; 1];
            s.read_exact(&mut l).await.map_err(io)?;
            l[0] as usize + 2
        }
        _ => return Err(perr(ProxyErrorKind::Protocol, "The proxy sent a malformed answer")),
    };
    let mut rest = vec![0u8; skip];
    s.read_exact(&mut rest).await.map_err(io)?;
    Ok(())
}

fn push_socks5_addr(buf: &mut Vec<u8>, host: &str) -> Result<(), ProxyError> {
    if let Ok(v4) = host.parse::<std::net::Ipv4Addr>() {
        buf.push(0x01);
        buf.extend_from_slice(&v4.octets());
    } else if let Ok(v6) = host.trim_matches(['[', ']']).parse::<std::net::Ipv6Addr>() {
        buf.push(0x04);
        buf.extend_from_slice(&v6.octets());
    } else {
        if host.len() > 255 {
            return Err(perr(ProxyErrorKind::Protocol, "Host name too long"));
        }
        buf.push(0x03);
        buf.push(host.len() as u8);
        buf.extend_from_slice(host.as_bytes());
    }
    Ok(())
}

async fn socks4_connect(s: &mut BoxStream, p: &ProxyConfig, host: &str, port: u16) -> Result<(), ProxyError> {
    let io = |e: io::Error| perr(ProxyErrorKind::Protocol, format!("SOCKS4 handshake failed: {e}"));
    let mut req = vec![0x04, 0x01];
    req.extend_from_slice(&port.to_be_bytes());
    let v4 = host.parse::<std::net::Ipv4Addr>().ok();
    match v4 {
        Some(ip) => req.extend_from_slice(&ip.octets()),
        None => req.extend_from_slice(&[0, 0, 0, 1]), // SOCKS4a: let the proxy resolve the name
    }
    req.extend_from_slice(p.username.as_bytes());
    req.push(0);
    if v4.is_none() {
        req.extend_from_slice(host.as_bytes());
        req.push(0);
    }
    s.write_all(&req).await.map_err(io)?;
    let mut r = [0u8; 8];
    s.read_exact(&mut r).await.map_err(io)?;
    match r[1] {
        0x5A => Ok(()),
        0x5D | 0x5E => Err(perr(ProxyErrorKind::Auth, "The proxy rejected the user id")),
        _ => Err(perr(ProxyErrorKind::Refused, format!("The proxy could not connect to {host}"))),
    }
}

// ---------------------------------------------------------------------------------------------
// The local bridge
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Default)]
pub struct BridgeStats {
    pub connections: AtomicU64,
    /// Connections made through the proxy.
    pub successes: AtomicU64,
    /// Connections the proxy itself failed (unreachable, wrong password, no answer).
    pub failures: AtomicU64,
    /// Failures since the last connection that worked: above zero while the proxy is failing.
    pub streak: AtomicU64,
    pub bytes_up: AtomicU64,
    pub bytes_down: AtomicU64,
    /// What the proxy said the last time it failed.
    pub last_error: std::sync::Mutex<String>,
}

impl BridgeStats {
    pub fn last_error(&self) -> String {
        self.last_error.lock().map(|e| e.clone()).unwrap_or_default()
    }
}

pub struct Bridge {
    pub addr: SocketAddr,
    pub stats: Arc<BridgeStats>,
    task: tokio::task::JoinHandle<()>,
}

impl Bridge {
    /// `socks5://127.0.0.1:<port>` for Chromium's `--proxy-server`.
    pub fn proxy_arg(&self) -> String {
        format!("socks5://{}", self.addr)
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Start a SOCKS5 server on 127.0.0.1 that tunnels every connection through `upstream`.
pub async fn start_bridge(upstream: ProxyConfig) -> io::Result<Bridge> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let addr = listener.local_addr()?;
    let stats = Arc::new(BridgeStats::default());
    let st = stats.clone();
    let upstream = Arc::new(upstream);
    let task = tokio::spawn(async move {
        loop {
            let Ok((client, peer)) = listener.accept().await else { continue };
            if !peer.ip().is_loopback() {
                continue;
            }
            let up = upstream.clone();
            let st = st.clone();
            tokio::spawn(async move {
                st.connections.fetch_add(1, Ordering::Relaxed);
                // Browsers open speculative connections and close them unused: not a failure.
                let _ = serve_client(client, &up, &st).await;
            });
        }
    });
    Ok(Bridge { addr, stats, task })
}

async fn serve_client(mut client: TcpStream, upstream: &ProxyConfig, stats: &BridgeStats) -> io::Result<()> {
    let _ = client.set_nodelay(true);
    // The browser sends its request right away; anything slower is not the browser.
    let (host, port) = match tokio::time::timeout(Duration::from_secs(10), read_request(&mut client)).await {
        Ok(r) => r?,
        Err(_) => return Err(io::Error::new(io::ErrorKind::TimedOut, "SOCKS handshake timed out")),
    };
    match connect(Some(upstream), &host, port, Duration::from_secs(20)).await {
        Ok(mut remote) => {
            stats.successes.fetch_add(1, Ordering::Relaxed);
            stats.streak.store(0, Ordering::Relaxed);
            client.write_all(&[0x05, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0]).await?;
            let (up, down) = tokio::io::copy_bidirectional(&mut client, &mut remote).await.unwrap_or((0, 0));
            stats.bytes_up.fetch_add(up, Ordering::Relaxed);
            stats.bytes_down.fetch_add(down, Ordering::Relaxed);
            Ok(())
        }
        Err(e) => {
            let code = match e.kind {
                ProxyErrorKind::Refused => 0x05,
                ProxyErrorKind::Timeout => 0x06,
                ProxyErrorKind::Unreachable => 0x04,
                _ => 0x01,
            };
            let _ = client.write_all(&[0x05, code, 0x00, 0x01, 0, 0, 0, 0, 0, 0]).await;
            if e.kind == ProxyErrorKind::Refused {
                // One site the proxy couldn't reach. Its name stays out of the log: that would be
                // browsing history.
                crate::log_info!("bridge: the proxy could not reach a site");
            } else {
                stats.failures.fetch_add(1, Ordering::Relaxed);
                stats.streak.fetch_add(1, Ordering::Relaxed);
                if let Ok(mut last) = stats.last_error.lock() {
                    last.clone_from(&e.message);
                }
                // While a proxy is down every connection fails: log the first, then a summary at
                // most every 30 seconds.
                static LOGGED_AT: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
                static QUIET: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                let now = crate::util::now();
                if stats.streak.load(Ordering::Relaxed) == 1 || now - LOGGED_AT.load(Ordering::Relaxed) >= 30 {
                    LOGGED_AT.store(now, Ordering::Relaxed);
                    match QUIET.swap(0, Ordering::Relaxed) {
                        0 => crate::log_warn!("bridge: {}", e.message),
                        n => crate::log_warn!("bridge: {} ({n} more failed connections since the last note)", e.message),
                    }
                } else {
                    QUIET.fetch_add(1, Ordering::Relaxed);
                }
            }
            Err(io::Error::other(e.message))
        }
    }
}

/// Read a SOCKS5 greeting and CONNECT request; answer the greeting. Returns the destination.
async fn read_request(client: &mut TcpStream) -> io::Result<(String, u16)> {
    // Greeting: offer "no authentication" (the bridge only listens on loopback).
    let mut head = [0u8; 2];
    client.read_exact(&mut head).await?;
    if head[0] != 0x05 {
        return Err(io::Error::other("not a SOCKS5 client"));
    }
    let mut methods = vec![0u8; head[1] as usize];
    client.read_exact(&mut methods).await?;
    client.write_all(&[0x05, 0x00]).await?;
    // Request.
    let mut req = [0u8; 4];
    client.read_exact(&mut req).await?;
    let host = match req[3] {
        0x01 => {
            let mut a = [0u8; 4];
            client.read_exact(&mut a).await?;
            std::net::Ipv4Addr::from(a).to_string()
        }
        0x04 => {
            let mut a = [0u8; 16];
            client.read_exact(&mut a).await?;
            std::net::Ipv6Addr::from(a).to_string()
        }
        0x03 => {
            let mut l = [0u8; 1];
            client.read_exact(&mut l).await?;
            let mut name = vec![0u8; l[0] as usize];
            client.read_exact(&mut name).await?;
            String::from_utf8_lossy(&name).into_owned()
        }
        _ => {
            client.write_all(&[0x05, 0x08, 0x00, 0x01, 0, 0, 0, 0, 0, 0]).await?;
            return Err(io::Error::other("unsupported address type"));
        }
    };
    let mut port = [0u8; 2];
    client.read_exact(&mut port).await?;
    if req[1] != 0x01 {
        client.write_all(&[0x05, 0x07, 0x00, 0x01, 0, 0, 0, 0, 0, 0]).await?;
        return Err(io::Error::other("only CONNECT is supported"));
    }
    Ok((host, u16::from_be_bytes(port)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_notations() {
        let k = ProxyKind::Http;
        let a = parse("socks5://alice:s%40cret@10.0.0.1:1080", k).unwrap();
        assert_eq!(
            (a.kind, a.host.as_str(), a.port, a.username.as_str(), a.password.as_str()),
            (ProxyKind::Socks5, "10.0.0.1", 1080, "alice", "s@cret")
        );
        let b = parse("proxy.example.com:3128", k).unwrap();
        assert_eq!((b.kind, b.host.as_str(), b.port, b.has_auth()), (ProxyKind::Http, "proxy.example.com", 3128, false));
        let c = parse("1.2.3.4:8000:user:pass", k).unwrap();
        assert_eq!((c.host.as_str(), c.port, c.username.as_str(), c.password.as_str()), ("1.2.3.4", 8000, "user", "pass"));
        let d = parse("user:pass@1.2.3.4:8000", ProxyKind::Socks5).unwrap();
        assert_eq!((d.kind, d.username.as_str()), (ProxyKind::Socks5, "user"));
        let e = parse("user:pass:gate.example.net:7000", k).unwrap();
        assert_eq!((e.host.as_str(), e.port, e.username.as_str()), ("gate.example.net", 7000, "user"));
        let f = parse("http://[2001:db8::1]:8080", k).unwrap();
        assert_eq!((f.host.as_str(), f.port), ("2001:db8::1", 8080));
        let g = parse("h:1:u:pa:ss", k).unwrap();
        assert_eq!(g.password, "pa:ss");
        assert_eq!(parse("socks5h://h", k).unwrap().port, 1080);
        assert!(parse("ftp://x:1", k).is_err());
        assert!(parse("host:notaport", k).is_err());
        assert!(parse("", k).is_err());
        assert!(parse("a b:80", k).is_err());
    }

    #[test]
    fn list_and_url_roundtrip() {
        let list = parse_list("# comment\n1.1.1.1:80\n\nbad entry here:x\nsocks5://u:p@h:9", ProxyKind::Http);
        assert_eq!(list.len(), 3);
        assert!(list[0].is_ok() && list[1].is_err() && list[2].is_ok());
        let c = parse("socks5://us er:p@ss@h:9", ProxyKind::Http).unwrap();
        let back = parse(&to_url(&c), ProxyKind::Http).unwrap();
        assert_eq!(back, c);
    }

    #[test]
    fn bridge_rules() {
        let mut c = parse("1.2.3.4:8080", ProxyKind::Http).unwrap();
        assert!(!needs_bridge(&c));
        c.username = "u".into();
        assert!(needs_bridge(&c));
        assert!(needs_bridge(&parse("socks4://1.2.3.4:1080", ProxyKind::Http).unwrap()));
    }

    /// A tiny upstream HTTP proxy that requires Basic auth, plus an echo server behind it.
    async fn spawn_upstream(user: &'static str, pass: &'static str) -> (SocketAddr, SocketAddr) {
        let echo = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let echo_addr = echo.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let (mut s, _) = echo.accept().await.unwrap();
                tokio::spawn(async move {
                    let mut buf = [0u8; 1024];
                    loop {
                        let n = s.read(&mut buf).await.unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        s.write_all(&buf[..n]).await.unwrap();
                    }
                });
            }
        });
        let proxy = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy_addr = proxy.local_addr().unwrap();
        let expected = format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}")));
        tokio::spawn(async move {
            loop {
                let (mut s, _) = proxy.accept().await.unwrap();
                let expected = expected.clone();
                tokio::spawn(async move {
                    let mut head = Vec::new();
                    let mut b = [0u8; 1];
                    while !head.ends_with(b"\r\n\r\n") {
                        if s.read(&mut b).await.unwrap_or(0) == 0 {
                            return;
                        }
                        head.push(b[0]);
                    }
                    let text = String::from_utf8_lossy(&head).to_string();
                    if !text.contains(&expected) {
                        let _ = s.write_all(b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n").await;
                        return;
                    }
                    let target = text.split_whitespace().nth(1).unwrap().to_string();
                    let mut up = TcpStream::connect(target).await.unwrap();
                    s.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n").await.unwrap();
                    let _ = tokio::io::copy_bidirectional(&mut s, &mut up).await;
                });
            }
        });
        (proxy_addr, echo_addr)
    }

    #[tokio::test]
    async fn bridge_tunnels_through_authenticated_http_proxy() {
        let (proxy_addr, echo_addr) = spawn_upstream("alice", "wonder").await;
        let upstream = ProxyConfig {
            kind: ProxyKind::Http,
            host: "127.0.0.1".into(),
            port: proxy_addr.port(),
            username: "alice".into(),
            password: "wonder".into(),
        };
        let bridge = start_bridge(upstream.clone()).await.unwrap();
        // Speak SOCKS5 to the bridge like Chromium does.
        let local = ProxyConfig { kind: ProxyKind::Socks5, host: "127.0.0.1".into(), port: bridge.addr.port(), ..Default::default() };
        let mut s = connect(Some(&local), "127.0.0.1", echo_addr.port(), Duration::from_secs(5)).await.unwrap();
        s.write_all(b"ping").await.unwrap();
        let mut buf = [0u8; 4];
        s.read_exact(&mut buf).await.unwrap();
        assert_eq!(&buf, b"ping");

        // Wrong password: the error says so.
        let bad = ProxyConfig { password: "nope".into(), ..upstream };
        let err = connect(Some(&bad), "127.0.0.1", echo_addr.port(), Duration::from_secs(5)).await.err().unwrap();
        assert_eq!(err.kind, ProxyErrorKind::Auth);
    }

    #[tokio::test]
    async fn unreachable_proxy_is_reported() {
        let dead = ProxyConfig { kind: ProxyKind::Socks5, host: "127.0.0.1".into(), port: 1, ..Default::default() };
        let err = connect(Some(&dead), "example.com", 443, Duration::from_secs(3)).await.err().unwrap();
        assert!(matches!(err.kind, ProxyErrorKind::Unreachable | ProxyErrorKind::Timeout));
    }
}
