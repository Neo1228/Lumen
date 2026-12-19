//! Opt-in headless Chrome check (`LUMEN_CHROME_E2E=1`): loads the companion over HTTPS with the
//! leaf SPKI pinned, confirms the service worker registers, the pair page accepts the pinned
//! fingerprint and rejects a wrong one, and Chrome reports no installability errors.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use sha2::{Digest, Sha256};

use super::harness::TempDir;
use crate::pwa::tls::{base64_encode, pem_to_der, spki_sha256_base64, tls_dir};
use crate::pwa::{CompanionConfig, start};

const IO_TIMEOUT: Duration = Duration::from_secs(10);

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn chrome_binary() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("LUMEN_CHROME") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    let fixed = [
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        "/usr/bin/google-chrome",
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
    ];
    for path in fixed {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        for name in ["google-chrome", "chromium", "chromium-browser", "chrome"] {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn free_port() -> Result<u16, String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|err| err.to_string())?;
    listener
        .local_addr()
        .map(|addr| addr.port())
        .map_err(|err| err.to_string())
}

fn http_get(port: u16, path: &str) -> Result<String, String> {
    let mut stream = TcpStream::connect_timeout(
        &SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
        Duration::from_secs(2),
    )
    .map_err(|err| err.to_string())?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let request =
        format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    stream
        .write_all(request.as_bytes())
        .map_err(|err| err.to_string())?;
    let mut response = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let read = stream.read(&mut chunk).map_err(|err| err.to_string())?;
        if read == 0 {
            break;
        }
        response.extend_from_slice(&chunk[..read]);
        if let Some(split) = response.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&response[..split]).to_ascii_lowercase();
            if let Some(length) = head
                .lines()
                .find_map(|line| line.strip_prefix("content-length:"))
                .and_then(|value| value.trim().parse::<usize>().ok())
                && response.len() >= split + 4 + length
            {
                break;
            }
        }
    }
    let text = String::from_utf8_lossy(&response).into_owned();
    let body = text
        .split_once("\r\n\r\n")
        .map(|(_, body)| body.to_owned())
        .unwrap_or_default();
    Ok(body)
}

fn random_bytes() -> Vec<u8> {
    use std::time::{SystemTime, UNIX_EPOCH};
    let mut hasher = Sha256::new();
    hasher.update(std::process::id().to_be_bytes());
    hasher.update(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
            .to_be_bytes(),
    );
    hasher.update(format!("{:?}", std::thread::current().id()).as_bytes());
    hasher.finalize().to_vec()
}

/// Minimal RFC 6455 client for Chrome's loopback DevTools endpoint.
struct WsClient {
    stream: TcpStream,
    buffer: Vec<u8>,
    next_id: u64,
}

impl WsClient {
    fn connect(ws_url: &str) -> Result<Self, String> {
        let rest = ws_url
            .strip_prefix("ws://")
            .ok_or_else(|| format!("unsupported devtools url: {ws_url}"))?;
        let (authority, path) = rest.split_once('/').map_or((rest, ""), |(a, p)| (a, p));
        let path = format!("/{path}");
        let mut stream = TcpStream::connect_timeout(
            &authority
                .parse()
                .map_err(|err| format!("ws address: {err}"))?,
            IO_TIMEOUT,
        )
        .map_err(|err| format!("ws connect: {err}"))?;
        stream
            .set_read_timeout(Some(IO_TIMEOUT))
            .map_err(|err| err.to_string())?;
        stream
            .set_write_timeout(Some(IO_TIMEOUT))
            .map_err(|err| err.to_string())?;
        let key = base64_encode(&random_bytes()[..16]);
        let handshake = format!(
            "GET {path} HTTP/1.1\r\nHost: {authority}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
        );
        stream
            .write_all(handshake.as_bytes())
            .map_err(|err| err.to_string())?;
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            stream
                .read_exact(&mut byte)
                .map_err(|err| format!("ws handshake: {err}"))?;
            head.push(byte[0]);
            if head.len() > 8192 {
                return Err("ws handshake too large".into());
            }
        }
        let head = String::from_utf8_lossy(&head);
        if !head.starts_with("HTTP/1.1 101") {
            return Err(format!("ws handshake rejected: {head}"));
        }
        Ok(Self {
            stream,
            buffer: Vec::new(),
            next_id: 0,
        })
    }

    fn send_frame(&mut self, opcode: u8, payload: &[u8]) -> Result<(), String> {
        let mask = random_bytes();
        let mask = [mask[0], mask[1], mask[2], mask[3]];
        let mut frame = Vec::with_capacity(14 + payload.len());
        frame.push(0x80 | opcode);
        if payload.len() < 126 {
            frame.push(0x80 | payload.len() as u8);
        } else if let Ok(len) = u16::try_from(payload.len()) {
            frame.push(0x80 | 126);
            frame.extend_from_slice(&len.to_be_bytes());
        } else {
            frame.push(0x80 | 127);
            frame.extend_from_slice(&(payload.len() as u64).to_be_bytes());
        }
        frame.extend_from_slice(&mask);
        let start = frame.len();
        frame.extend_from_slice(payload);
        for (index, byte) in frame[start..].iter_mut().enumerate() {
            *byte ^= mask[index % 4];
        }
        self.stream
            .write_all(&frame)
            .map_err(|err| format!("ws write: {err}"))
    }

    fn read_exact(&mut self, out: &mut [u8]) -> Result<(), String> {
        if self.buffer.len() < out.len() {
            let mut chunk = [0u8; 4096];
            while self.buffer.len() < out.len() {
                let read = self
                    .stream
                    .read(&mut chunk)
                    .map_err(|err| format!("ws read: {err}"))?;
                if read == 0 {
                    return Err("ws closed".into());
                }
                self.buffer.extend_from_slice(&chunk[..read]);
            }
        }
        out.copy_from_slice(&self.buffer[..out.len()]);
        self.buffer.drain(..out.len());
        Ok(())
    }

    fn read_frame(&mut self) -> Result<(u8, Vec<u8>), String> {
        let mut head = [0u8; 2];
        self.read_exact(&mut head)?;
        let opcode = head[0] & 0x0f;
        let masked = head[1] & 0x80 != 0;
        let len = match head[1] & 0x7f {
            126 => {
                let mut buf = [0u8; 2];
                self.read_exact(&mut buf)?;
                u64::from(u16::from_be_bytes(buf))
            }
            127 => {
                let mut buf = [0u8; 8];
                self.read_exact(&mut buf)?;
                u64::from_be_bytes(buf)
            }
            short => u64::from(short),
        };
        if len > 16 * 1024 * 1024 {
            return Err(format!("ws frame too large: {len}"));
        }
        let mut mask = [0u8; 4];
        if masked {
            self.read_exact(&mut mask)?;
        }
        let mut payload = vec![0u8; len as usize];
        self.read_exact(&mut payload)?;
        if masked {
            for (index, byte) in payload.iter_mut().enumerate() {
                *byte ^= mask[index % 4];
            }
        }
        Ok((opcode, payload))
    }

    fn send_text(&mut self, text: &str) -> Result<(), String> {
        self.send_frame(0x1, text.as_bytes())
    }

    fn wait_json(
        &mut self,
        mut accept: impl FnMut(&serde_json::Value) -> bool,
    ) -> Result<serde_json::Value, String> {
        for _ in 0..10_000 {
            let (opcode, payload) = self.read_frame()?;
            match opcode {
                0x1 => {
                    let value: serde_json::Value =
                        serde_json::from_slice(&payload).map_err(|err| err.to_string())?;
                    if accept(&value) {
                        return Ok(value);
                    }
                }
                0x9 => {
                    let pong = payload;
                    self.send_frame(0xA, &pong)?;
                }
                0x8 => return Err("ws closed by Chrome".into()),
                _ => {}
            }
        }
        Err("no matching CDP response".into())
    }

    fn call(
        &mut self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        self.next_id += 1;
        let id = self.next_id;
        let message = serde_json::json!({"id": id, "method": method, "params": params});
        self.send_text(&message.to_string())?;
        let response = self.wait_json(|value| value["id"].as_u64() == Some(id))?;
        if let Some(error) = response.get("error") {
            return Err(format!("CDP {method}: {error}"));
        }
        Ok(response
            .get("result")
            .cloned()
            .unwrap_or(serde_json::Value::Null))
    }

    fn evaluate(&mut self, expression: &str) -> Result<serde_json::Value, String> {
        let result = self.call(
            "Runtime.evaluate",
            serde_json::json!({
                "expression": expression,
                "awaitPromise": true,
                "returnByValue": true,
            }),
        )?;
        if let Some(exception) = result.get("exceptionDetails") {
            return Err(format!("page exception: {exception}"));
        }
        Ok(result
            .get("result")
            .and_then(|value| value.get("value"))
            .cloned()
            .unwrap_or(serde_json::Value::Null))
    }

    fn wait_condition(
        &mut self,
        what: &str,
        expression: &str,
    ) -> Result<serde_json::Value, String> {
        let deadline = std::time::Instant::now() + lumen_core::testutil::CEILING;
        let mut last = serde_json::Value::Null;
        while std::time::Instant::now() < deadline {
            match self.evaluate(expression) {
                Ok(value) if value.as_bool() == Some(true) => return Ok(value),
                Ok(value) => last = value,
                Err(err) => last = serde_json::Value::String(err),
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Err(format!("timed out waiting for {what}; last={last}"))
    }
}

#[test]
fn chrome_https_pwa_is_installable_and_verifies_the_pinned_fingerprint() -> Result<(), String> {
    if std::env::var("LUMEN_CHROME_E2E").ok().as_deref() != Some("1") {
        return Ok(());
    }
    let Some(chrome) = chrome_binary() else {
        return Ok(());
    };
    let dir = TempDir::new("chrome-e2e")?;
    let workspace = dir.0.join("workspace");
    std::fs::create_dir_all(&workspace).map_err(|err| err.to_string())?;
    let server = start(CompanionConfig {
        bind: "0.0.0.0:0".to_owned(),
        data_dir: dir.0.clone(),
        workspace,
        insecure_http: false,
        tls_proxy: false,
    })?;
    let port = server.addr().port();
    let fingerprint = server
        .tls_fingerprint()
        .ok_or("tls fingerprint")?
        .to_owned();
    let leaf_pem =
        std::fs::read_to_string(tls_dir(&dir.0).join("cert.pem")).map_err(|err| err.to_string())?;
    let leaf_der = pem_to_der(&leaf_pem, "CERTIFICATE")?;
    let spki = spki_sha256_base64(&leaf_der).ok_or("spki hash")?;

    let profile = TempDir::new("chrome-profile")?;
    let debug_port = free_port()?;
    let page_url = format!("https://127.0.0.1:{port}/");
    let child = Command::new(&chrome)
        .arg("--headless=new")
        .arg("--no-first-run")
        .arg("--no-default-browser-check")
        .arg("--disable-gpu")
        .arg("--disable-dev-shm-usage")
        .arg("--disable-background-networking")
        .arg("--disable-features=Translate,MediaRouter")
        .arg(format!("--user-data-dir={}", profile.0.display()))
        .arg(format!("--remote-debugging-port={debug_port}"))
        .arg(format!("--ignore-certificate-errors-spki-list={spki}"))
        .arg(&page_url)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| format!("spawn chrome: {err}"))?;
    let _guard = ChildGuard(child);

    let mut ws_url = String::new();
    lumen_core::testutil::wait_for("chrome devtools page", || {
        let Ok(body) = http_get(debug_port, "/json/list") else {
            return false;
        };
        let Ok(pages) = serde_json::from_str::<serde_json::Value>(&body) else {
            return false;
        };
        let Some(items) = pages.as_array() else {
            return false;
        };
        for item in items {
            if item["type"] == "page"
                && let Some(url) = item["webSocketDebuggerUrl"].as_str()
            {
                let current = item["url"].as_str().unwrap_or("");
                if current.starts_with("https://127.0.0.1") || current.starts_with("about:blank") {
                    ws_url = url.to_owned();
                    return true;
                }
            }
        }
        false
    });

    let mut ws = WsClient::connect(&ws_url)?;
    ws.call("Page.enable", serde_json::json!({}))?;
    ws.call("Runtime.enable", serde_json::json!({}))?;

    // The page must be a secure context and register its service worker on HTTPS.
    ws.wait_condition(
        "secure context and document ready",
        "location.protocol === 'https:' && window.isSecureContext === true && document.readyState === 'complete'",
    )?;
    ws.wait_condition(
        "service worker registration",
        "navigator.serviceWorker.ready.then((registration) => !!(registration && registration.active))",
    )?;
    let registrations =
        ws.evaluate("navigator.serviceWorker.getRegistrations().then((items) => items.length)")?;
    if registrations.as_u64().unwrap_or(0) == 0 {
        return Err("no service worker registration".into());
    }

    // Chrome's installability criteria (manifest name, 192/512 icons, start_url, display, HTTPS).
    let deadline = std::time::Instant::now() + lumen_core::testutil::CEILING;
    loop {
        let result = ws.call("Page.getInstallabilityErrors", serde_json::json!({}))?;
        let errors = result
            .get("installabilityErrors")
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        if errors.as_array().is_some_and(Vec::is_empty) {
            break;
        }
        if std::time::Instant::now() >= deadline {
            return Err(format!("installability errors: {errors}"));
        }
        std::thread::sleep(Duration::from_millis(100));
    }

    // Pair page: the pinned fingerprint from the QR verifies, a wrong one blocks pairing.
    let good = format!("https://127.0.0.1:{port}/pair?fp={fingerprint}");
    ws.call("Page.navigate", serde_json::json!({"url": good}))?;
    ws.wait_condition(
        "pair page verified",
        "document.getElementById('tls') && !document.getElementById('tls').hidden && document.getElementById('tls').textContent.includes('Certificate verified') && document.getElementById('submit').disabled === false",
    )?;
    let wrong = format!("https://127.0.0.1:{port}/pair?fp={}", "0".repeat(64));
    ws.call("Page.navigate", serde_json::json!({"url": wrong}))?;
    ws.wait_condition(
        "pair page mismatch blocked",
        "document.getElementById('tls') && document.getElementById('tls').className.includes('error') && document.getElementById('submit').disabled === true",
    )?;

    // Without a pinned fingerprint the pair page shows the CA download link over HTTPS.
    let plain = format!("https://127.0.0.1:{port}/pair");
    ws.call("Page.navigate", serde_json::json!({"url": plain}))?;
    ws.wait_condition(
        "pair page CA link",
        "document.querySelector('#tls a') && document.querySelector('#tls a').getAttribute('href') === '/tls/ca.pem' && document.getElementById('tls').textContent.includes('SHA-256')",
    )?;
    Ok(())
}
