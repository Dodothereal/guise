//! A small HTTPS client (TLS via rustls with the Mozilla root store) that can run through any
//! proxy. Used for location look-ups and release checks; nothing else talks to the network.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;

use crate::model::{GeoInfo, GeoProvider, ProxyConfig};
use crate::proxy::{self, BoxStream, ProxyErrorKind};

/// A failed request, and whether the proxy itself was the problem.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetError {
    pub message: String,
    /// Set when the proxy could not be used at all: unreachable, wrong password, not a proxy of
    /// the chosen kind, or no answer. A proxy that is fine but can't reach one site is not this.
    pub proxy: Option<ProxyErrorKind>,
}

impl std::fmt::Display for NetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl From<String> for NetError {
    fn from(message: String) -> Self {
        NetError { message, proxy: None }
    }
}

impl From<&str> for NetError {
    fn from(message: &str) -> Self {
        NetError { message: message.to_string(), proxy: None }
    }
}

static BROWSER_MAJOR: AtomicU32 = AtomicU32::new(0);

/// Remember the installed browser's version, so look-ups look like that browser.
pub fn set_browser_version(version: &str) {
    if let Some(major) = version.split('.').next().and_then(|m| m.trim().parse::<u32>().ok()).filter(|m| *m > 0) {
        BROWSER_MAJOR.store(major, Ordering::Relaxed);
    }
}

/// An ordinary desktop Chrome user agent. Location services see thousands of these, rather than
/// one rare client name that would let them group a user's proxy addresses together.
fn user_agent() -> String {
    let major = match BROWSER_MAJOR.load(Ordering::Relaxed) {
        0 => 140,
        m => m,
    };
    let platform = if cfg!(target_os = "macos") {
        "Macintosh; Intel Mac OS X 10_15_7"
    } else if cfg!(windows) {
        "Windows NT 10.0; Win64; x64"
    } else {
        "X11; Linux x86_64"
    };
    format!("Mozilla/5.0 ({platform}) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{major}.0.0.0 Safari/537.36")
}

fn tls_config() -> Arc<rustls::ClientConfig> {
    static CONFIG: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let mut roots = rustls::RootCertStore::empty();
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            // ring keeps the build free of C toolchains; these look-ups don't need post-quantum key exchange.
            #[allow(deprecated)]
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            let cfg = rustls::ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .expect("TLS versions")
                .with_root_certificates(roots)
                .with_no_client_auth();
            Arc::new(cfg)
        })
        .clone()
}

/// TLS over an established TCP connection, verifying `server_name`.
pub async fn tls_connect(tcp: TcpStream, server_name: &str) -> std::io::Result<TlsStream<TcpStream>> {
    tls_wrap(tcp, server_name).await
}

async fn tls_wrap<S>(stream: S, server_name: &str) -> std::io::Result<TlsStream<S>>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let name = rustls::pki_types::ServerName::try_from(server_name.to_string())
        .map_err(|_| std::io::Error::other(format!("invalid server name {server_name}")))?;
    TlsConnector::from(tls_config()).connect(name, stream).await
}

#[derive(Debug, Clone)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

/// `GET https://host/path` through `proxy` (or directly). Returns the response and the time it took.
pub async fn https_get(proxy: Option<&ProxyConfig>, host: &str, path: &str, timeout: Duration) -> Result<(Response, Duration), NetError> {
    let started = Instant::now();
    let tunnel: BoxStream = proxy::connect(proxy, host, 443, timeout).await.map_err(|e| NetError {
        message: e.message.clone(),
        proxy: if proxy.is_some() && e.kind != ProxyErrorKind::Refused { Some(e.kind) } else { None },
    })?;
    // The proxy works from here on: anything else is the service's problem.
    let left = timeout.saturating_sub(started.elapsed()).max(Duration::from_secs(2));
    let fut = async {
        let mut tls = tls_wrap(tunnel, host).await.map_err(|e| format!("TLS failed: {e}"))?;
        let req = format!(
            "GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: {}\r\nAccept: application/json, text/plain, */*\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n",
            user_agent()
        );
        tls.write_all(req.as_bytes()).await.map_err(|e| e.to_string())?;
        let mut raw = Vec::new();
        // Servers often close without TLS close_notify; treat that as end of stream.
        let mut buf = [0u8; 16 * 1024];
        loop {
            match tls.read(&mut buf).await {
                Ok(0) => break,
                Ok(n) => {
                    raw.extend_from_slice(&buf[..n]);
                    if raw.len() > 8 * 1024 * 1024 {
                        return Err("response too large".to_string());
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
                Err(e) => {
                    if raw.is_empty() {
                        return Err(e.to_string());
                    }
                    break;
                }
            }
        }
        parse_response(&raw)
    };
    match tokio::time::timeout(left, fut).await {
        Ok(Ok(r)) => Ok((r, started.elapsed())),
        Ok(Err(e)) => Err(e.into()),
        Err(_) => Err(format!("{host} did not answer in time").into()),
    }
}

pub fn parse_response(raw: &[u8]) -> Result<Response, String> {
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").ok_or("malformed HTTP response")?;
    let head = String::from_utf8_lossy(&raw[..split]).to_string();
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or_default();
    let status: u16 = status_line.split_whitespace().nth(1).and_then(|s| s.parse().ok()).ok_or("malformed status line")?;
    let headers: Vec<(String, String)> = lines.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).collect();
    let mut body = raw[split + 4..].to_vec();
    let chunked = headers.iter().any(|(k, v)| k.eq_ignore_ascii_case("transfer-encoding") && v.to_ascii_lowercase().contains("chunked"));
    if chunked {
        body = dechunk(&body)?;
    } else if let Some(len) = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.parse::<usize>().ok()) {
        body.truncate(len);
    }
    Ok(Response { status, headers, body })
}

fn dechunk(mut data: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    loop {
        let line_end = data.windows(2).position(|w| w == b"\r\n").ok_or("bad chunk")?;
        let size_str = String::from_utf8_lossy(&data[..line_end]);
        let size = usize::from_str_radix(size_str.split(';').next().unwrap_or("").trim(), 16).map_err(|_| "bad chunk size")?;
        data = &data[line_end + 2..];
        if size == 0 {
            return Ok(out);
        }
        if data.len() < size {
            // Truncated stream: keep what arrived.
            out.extend_from_slice(data);
            return Ok(out);
        }
        out.extend_from_slice(&data[..size]);
        data = &data[size..];
        if data.starts_with(b"\r\n") {
            data = &data[2..];
        }
    }
}

/// Where traffic through `proxy` (or this computer's connection) leaves to the internet.
pub async fn lookup_geo(proxy: Option<&ProxyConfig>, provider: GeoProvider, timeout: Duration) -> Result<(GeoInfo, u32), NetError> {
    let order: &[GeoProvider] = match provider {
        GeoProvider::Off => return Err("Location look-up is turned off in Settings".into()),
        GeoProvider::Auto => &[GeoProvider::IpWhoIs, GeoProvider::IpInfo, GeoProvider::IpApiCo],
        GeoProvider::IpWhoIs => &[GeoProvider::IpWhoIs],
        GeoProvider::IpInfo => &[GeoProvider::IpInfo],
        GeoProvider::IpApiCo => &[GeoProvider::IpApiCo],
    };
    let mut last_err = NetError::from("no provider answered");
    for p in order {
        let (host, path) = match p {
            GeoProvider::IpWhoIs => ("ipwho.is", "/"),
            GeoProvider::IpInfo => ("ipinfo.io", "/json"),
            GeoProvider::IpApiCo => ("ipapi.co", "/json/"),
            _ => continue,
        };
        match https_get(proxy, host, path, timeout).await {
            Ok((resp, took)) if resp.status == 200 => match parse_geo(*p, &resp.body) {
                Some(g) => return Ok((g, took.as_millis().min(u32::MAX as u128) as u32)),
                None => last_err = format!("{host} sent an answer Guise could not read").into(),
            },
            Ok((resp, _)) => last_err = format!("{host} answered HTTP {}", resp.status).into(),
            Err(e) => {
                // A proxy failure won't get better with another provider.
                let stop = e.proxy.is_some();
                last_err = e;
                if stop {
                    break;
                }
            }
        }
    }
    Err(last_err)
}

fn parse_geo(provider: GeoProvider, body: &[u8]) -> Option<GeoInfo> {
    let v: serde_json::Value = serde_json::from_slice(body).ok()?;
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let f = |k: &str| v.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0);
    let g = match provider {
        GeoProvider::IpWhoIs => {
            if v.get("success").and_then(|x| x.as_bool()) == Some(false) {
                return None;
            }
            GeoInfo {
                ip: s("ip"),
                country_code: s("country_code"),
                country: s("country"),
                region: s("region"),
                city: s("city"),
                timezone: v.pointer("/timezone/id").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                latitude: f("latitude"),
                longitude: f("longitude"),
                org: v.pointer("/connection/isp").or_else(|| v.pointer("/connection/org")).and_then(|x| x.as_str()).unwrap_or("").to_string(),
            }
        }
        GeoProvider::IpInfo => {
            let (lat, lon) = s("loc").split_once(',').map(|(a, b)| (a.parse().unwrap_or(0.0), b.parse().unwrap_or(0.0))).unwrap_or((0.0, 0.0));
            GeoInfo {
                ip: s("ip"),
                country_code: s("country"),
                country: s("country"),
                region: s("region"),
                city: s("city"),
                timezone: s("timezone"),
                latitude: lat,
                longitude: lon,
                org: s("org"),
            }
        }
        GeoProvider::IpApiCo => {
            if v.get("error").and_then(|x| x.as_bool()) == Some(true) {
                return None;
            }
            GeoInfo {
                ip: s("ip"),
                country_code: s("country_code"),
                country: s("country_name"),
                region: s("region"),
                city: s("city"),
                timezone: s("timezone"),
                latitude: f("latitude"),
                longitude: f("longitude"),
                org: s("org"),
            }
        }
        _ => return None,
    };
    if g.ip.is_empty() { None } else { Some(g) }
}

/// The newest published release tag (`v0.2.0`) and its page, from the GitHub API.
pub async fn latest_release(repo: &str) -> Result<(String, String), String> {
    let (resp, _) =
        https_get(None, "api.github.com", &format!("/repos/{repo}/releases/latest"), Duration::from_secs(10)).await.map_err(|e| e.message)?;
    if resp.status != 200 {
        return Err(format!("GitHub answered HTTP {}", resp.status));
    }
    let v: serde_json::Value = serde_json::from_slice(&resp.body).map_err(|e| e.to_string())?;
    let tag = v.get("tag_name").and_then(|x| x.as_str()).ok_or("no tag in release")?.to_string();
    let url = v.get("html_url").and_then(|x| x.as_str()).unwrap_or("").to_string();
    Ok((tag, url))
}

/// `true` if version `a` (like `0.2.1` or `v0.2.1`) is newer than `b`.
pub fn is_newer(a: &str, b: &str) -> bool {
    let parse = |s: &str| -> Vec<u64> { s.trim_start_matches('v').split(['.', '-']).map_while(|p| p.parse().ok()).collect() };
    parse(a) > parse(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_and_chunked_responses() {
        let r = parse_response(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhi there").unwrap();
        assert_eq!((r.status, r.body.as_slice()), (200, &b"hi"[..]));
        let r = parse_response(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nWiki\r\n5;x=1\r\npedia\r\n0\r\n\r\n").unwrap();
        assert_eq!(r.body, b"Wikipedia");
        assert_eq!(r.header("transfer-encoding"), Some("chunked"));
    }

    #[test]
    fn reads_each_geo_provider() {
        let who = br#"{"ip":"1.2.3.4","success":true,"country":"Germany","country_code":"DE","region":"Berlin","city":"Berlin","latitude":52.5,"longitude":13.4,"timezone":{"id":"Europe/Berlin"},"connection":{"isp":"ISP"}}"#;
        let g = parse_geo(GeoProvider::IpWhoIs, who).unwrap();
        assert_eq!((g.country_code.as_str(), g.timezone.as_str(), g.org.as_str()), ("DE", "Europe/Berlin", "ISP"));
        let info = br#"{"ip":"5.6.7.8","city":"Paris","region":"IDF","country":"FR","loc":"48.85,2.35","org":"AS1 X","timezone":"Europe/Paris"}"#;
        let g = parse_geo(GeoProvider::IpInfo, info).unwrap();
        assert_eq!((g.country_code.as_str(), g.latitude), ("FR", 48.85));
        assert!(parse_geo(GeoProvider::IpWhoIs, br#"{"success":false}"#).is_none());
    }

    #[test]
    fn versions() {
        assert!(is_newer("v0.2.0", "0.1.9"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(is_newer("1.0.0", "v0.9.12"));
    }
}
