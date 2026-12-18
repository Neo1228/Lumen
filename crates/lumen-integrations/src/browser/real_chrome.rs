//! Optional end-to-end check against a real headless Chrome/Chromium.
//! Ignored by default; run with `LUMEN_CHROME_E2E=1 cargo nextest run --run-ignored ignored-only -E 'test(real_headless_chrome_e2e)'`.
//! The test owns the process it starts and always kills it before returning.

#![cfg(test)]

use crate::error::IntegrationsError;

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::cdp::{CdpClient, FindDirection};
use super::discover::find_browser;
use super::launch::discover_port;

struct ChromeGuard {
    child: Child,
    dir: PathBuf,
}

impl ChromeGuard {
    fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for ChromeGuard {
    fn drop(&mut self) {
        self.stop();
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn start_page_server(stop: Arc<AtomicBool>) -> Result<(u16, JoinHandle<()>), IntegrationsError> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|err| err.to_string())?;
    let port = listener.local_addr().map_err(|err| err.to_string())?.port();
    let _ = listener.set_nonblocking(true);
    let handle = std::thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                    let mut buf = [0u8; 4096];
                    let read = stream.read(&mut buf).unwrap_or(0);
                    let request = String::from_utf8_lossy(&buf[..read]);
                    let (status, body) = if request.starts_with("GET /api/data") {
                        ("200 OK", "{\"ok\":true}".to_owned())
                    } else {
                        (
                            "200 OK",
                            "<!doctype html><html><head><title>Headless E2E</title><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"></head><body>\
                             <h1 id=\"hero\">Hello from headless Chrome</h1>\
                             <button class=\"primary\">Go</button>\
                             <script>console.log('e2e-console'); fetch('/api/data');</script>\
                             </body></html>"
                                .to_owned(),
                        )
                    };
                    let response = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(response.as_bytes());
                    let _ = stream.flush();
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    });
    Ok((port, handle))
}

fn start_headless() -> Result<Option<(ChromeGuard, u16)>, IntegrationsError> {
    if std::env::var("LUMEN_CHROME_E2E").ok().as_deref() != Some("1") {
        return Ok(None);
    }
    let Some(browser) = find_browser() else {
        return Err(IntegrationsError::Message(
            "no Chrome/Chromium browser found for E2E".to_owned(),
        ));
    };
    let dir = std::env::temp_dir().join(format!(
        "lumen-browser-e2e-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0)
    ));
    fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
    let profile = dir.join("profile");
    fs::create_dir_all(&profile).map_err(|err| err.to_string())?;
    let child = Command::new(&browser)
        .arg("--headless=new")
        .arg("--remote-debugging-port=0")
        .arg(format!("--user-data-dir={}", profile.display()))
        .args([
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-session-crashed-bubble",
            "--disable-features=TranslateUI",
            "--disable-gpu",
            "about:blank",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| format!("spawn headless browser: {err}"))?;
    let mut guard = ChromeGuard { child, dir };
    let deadline = Instant::now() + Duration::from_secs(20);
    let port = loop {
        match discover_port(&profile) {
            Ok(port) => break port,
            Err(_) if Instant::now() < deadline => {
                if let Ok(Some(status)) = guard.child.try_wait() {
                    return Err(format!("headless browser exited early: {status}").into());
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(err) => {
                guard.stop();
                return Err(err);
            }
        }
    };
    Ok(Some((guard, port)))
}

#[test]
#[ignore = "requires a real Chrome/Chromium and LUMEN_CHROME_E2E=1"]
fn real_headless_chrome_e2e() -> Result<(), IntegrationsError> {
    let Some((mut guard, port)) = start_headless()? else {
        return Ok(());
    };
    let stop = Arc::new(AtomicBool::new(false));
    let (page_port, server_handle) = start_page_server(Arc::clone(&stop))?;
    let url = format!("http://127.0.0.1:{page_port}/");

    let result = (|| -> Result<(), IntegrationsError> {
        let mut client = CdpClient::connect(port, Some("127.0.0.1"))?;
        client.enable_observability()?;
        client.navigate(&url)?;
        client.wait_until_idle(Duration::from_secs(10))?;
        let _ = client.poll_events(Duration::from_millis(300));

        let state = client.page_state()?;
        assert_eq!(state.title, "Headless E2E", "page state: {state:?}");
        assert!(state.url.starts_with(&url), "page url: {}", state.url);
        assert!(state.can_back, "navigated from about:blank so back exists");

        let found = client.find_in_page("Hello", FindDirection::Initial, false)?;
        assert_eq!(found.matches, 1, "find result: {found:?}");
        let found = client.find_in_page("HELLO", FindDirection::Initial, false)?;
        assert_eq!(found.matches, 1);
        let found = client.find_in_page("HELLO", FindDirection::Initial, true)?;
        assert_eq!(found.matches, 0);
        client.clear_find()?;

        let (html, css, selector) = client.capture_element("#hero")?;
        assert_eq!(selector, "#hero");
        assert!(html.contains("Hello from headless Chrome"), "{html}");
        assert!(css.contains("display:"), "{css}");

        let png = client.screenshot_png()?;
        assert!(png.starts_with(&[0x89, b'P', b'N', b'G']), "PNG signature");

        let preset = super::emulation::device_preset("iphone-15").ok_or("missing preset")?;
        client.emulate_device(preset)?;
        assert_eq!(client.evaluate("window.innerWidth")?.as_f64(), Some(393.0));
        client.clear_emulation()?;
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let width = client.evaluate("window.innerWidth")?.as_f64();
            if width != Some(393.0) {
                break;
            }
            if Instant::now() >= deadline {
                return Err(format!("emulation did not clear: width {width:?}").into());
            }
            let _ = client.poll_events(Duration::from_millis(60));
        }

        assert!(
            client
                .console_log()
                .iter()
                .any(|entry| entry.text.contains("e2e-console")),
            "console log: {:?}",
            client.console_log()
        );
        assert!(
            client
                .network_log()
                .iter()
                .any(|entry| entry.url.contains("/api/data")),
            "network log: {:?}",
            client.network_log()
        );
        let _ = client.evaluate(
            "localStorage.setItem('e2e','1'); sessionStorage.setItem('e2e','1'); document.cookie='e2e=1; path=/'; true",
        );
        assert_eq!(client.clear_cookies(), Ok(()));
        assert_eq!(client.clear_storage(), Ok(()));
        assert_eq!(
            client.evaluate("localStorage.getItem('e2e')")?,
            serde_json::Value::Null
        );
        assert_eq!(
            client.evaluate("sessionStorage.getItem('e2e')")?,
            serde_json::Value::Null
        );
        assert_eq!(client.evaluate("document.cookie")?, serde_json::json!(""));

        assert!(client.back()?);
        client.wait_until_idle(Duration::from_secs(5))?;
        assert!(client.forward()?);
        client.wait_until_idle(Duration::from_secs(10))?;
        client.reload(true)?;
        client.wait_until_idle(Duration::from_secs(10))?;
        client.stop_loading()?;
        let state = client.page_state()?;
        assert_eq!(state.title, "Headless E2E");
        Ok(())
    })();
    stop.store(true, Ordering::Relaxed);
    let _ = server_handle.join();
    guard.stop();
    result
}
