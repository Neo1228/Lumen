//! Shared fixtures: temp dirs, a raw HTTP client and server startup helpers.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::pwa::{CompanionConfig, CompanionServer, start};

static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

pub(crate) struct TempDir(pub(crate) PathBuf);

impl TempDir {
    pub(crate) fn new(tag: &str) -> Result<Self, String> {
        let counter = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("lumen-pwa-{tag}-{}-{counter}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).map_err(|err| err.to_string())?;
        Ok(Self(path))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(crate) struct TestResponse {
    pub(crate) status: u16,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: String,
}

impl TestResponse {
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    pub(crate) fn json(&self) -> Result<serde_json::Value, String> {
        serde_json::from_str(&self.body).map_err(|err| format!("json parse: {err}: {}", self.body))
    }
}

pub(crate) fn parse_http(buf: &[u8]) -> Result<TestResponse, String> {
    let split = buf
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| {
            format!(
                "missing response header end: {}",
                String::from_utf8_lossy(buf)
            )
        })?;
    let head = std::str::from_utf8(&buf[..split]).map_err(|err| err.to_string())?;
    let mut lines = head.split("\r\n");
    let status_line = lines.next().ok_or("missing status line")?;
    let status = status_line
        .split(' ')
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| format!("bad status line: {status_line}"))?;
    let mut headers = Vec::new();
    for line in lines {
        if let Some((key, value)) = line.split_once(':') {
            headers.push((key.trim().to_ascii_lowercase(), value.trim().to_string()));
        }
    }
    let body = String::from_utf8_lossy(&buf[split + 4..]).to_string();
    Ok(TestResponse {
        status,
        headers,
        body,
    })
}

pub(crate) fn http_raw(addr: SocketAddr, raw: &str) -> Result<TestResponse, String> {
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3))
        .map_err(|err| format!("connect: {err}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|err| err.to_string())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .map_err(|err| err.to_string())?;
    stream
        .write_all(raw.as_bytes())
        .map_err(|err| format!("write: {err}"))?;
    let mut buf = Vec::new();
    stream
        .read_to_end(&mut buf)
        .map_err(|err| format!("read: {err}"))?;
    parse_http(&buf)
}

pub(crate) fn send(
    addr: SocketAddr,
    method: &str,
    path: &str,
    extra_headers: &str,
    body: Option<&str>,
) -> Result<TestResponse, String> {
    let body = body.unwrap_or("");
    let raw = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nContent-Length: {}\r\n{extra_headers}\r\n{body}",
        body.len()
    );
    http_raw(addr, &raw)
}

pub(crate) static TEST_GUARD: Mutex<()> = Mutex::new(());

pub(crate) fn new_server(dir: &TempDir) -> Result<CompanionServer, String> {
    let workspace = dir.0.join("workspace");
    std::fs::create_dir_all(&workspace).map_err(|err| err.to_string())?;
    start(CompanionConfig {
        bind: "127.0.0.1:0".to_string(),
        data_dir: dir.0.clone(),
        workspace,
        insecure_http: false,
        tls_proxy: false,
    })
}

pub(crate) fn cookie_header_from(set_cookie: &str) -> String {
    let pair = set_cookie.split(';').next().unwrap_or("");
    format!("Cookie: {pair}\r\n")
}
pub(crate) fn start_test_server(tag: &str) -> Result<(TempDir, CompanionServer), String> {
    let dir = TempDir::new(tag)?;
    let server = start(CompanionConfig {
        bind: "127.0.0.1:0".to_string(),
        data_dir: dir.0.join("data"),
        workspace: dir.0.clone(),
        insecure_http: false,
        tls_proxy: false,
    })?;
    Ok((dir, server))
}
