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
use super::live::{BrowserLive, LiveButton, LiveCommand, LiveKey, PageCursor};
use super::session::BrowserStatus;
use super::target::list_pages;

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
                    let mut bytes = Vec::new();
                    let mut chunk = [0u8; 2048];
                    loop {
                        match stream.read(&mut chunk) {
                            Ok(0) => break,
                            Ok(n) => {
                                bytes.extend_from_slice(&chunk[..n]);
                                if bytes.windows(4).any(|window| window == b"\r\n\r\n")
                                    || bytes.len() >= 8192
                                {
                                    break;
                                }
                            }
                            Err(_) => break,
                        }
                    }
                    if bytes.is_empty() {
                        // A preconnect socket with no request: close it without a
                        // response so the browser opens a fresh one.
                        continue;
                    }
                    let request = String::from_utf8_lossy(&bytes);
                    let (status, body) = if request.starts_with("GET /api/data") {
                        ("200 OK", "{\"ok\":true}".to_owned())
                    } else if request.starts_with("GET /live") {
                        (
                            "200 OK",
                            "<!doctype html><html><head><title>Live Start</title></head>\
                             <body style=\"margin:0;height:3000px;font:16px sans-serif\">\
                             <h1 id=\"hero\" style=\"margin:20px\">Hello live</h1>\
                             <input id=\"field\" style=\"cursor:text;margin:20px;width:240px\">\
                             <button id=\"btn\" style=\"cursor:pointer;margin:20px;width:120px;height:40px\" onclick=\"document.title='Clicked'\">Click</button>\
                             <script>\
                             document.getElementById('field').addEventListener('input', function(e){ document.title = 'Text:' + e.target.value; });\
                             window.addEventListener('resize', function(){ document.title = 'Width:' + window.innerWidth; });\
                             </script></body></html>"
                                .to_owned(),
                        )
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

fn wait_live(
    label: &str,
    timeout: Duration,
    mut condition: impl FnMut() -> bool,
) -> Result<(), IntegrationsError> {
    let deadline = Instant::now() + timeout;
    loop {
        if condition() {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(format!("timed out waiting for {label}").into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
#[ignore = "requires a real Chrome/Chromium and LUMEN_CHROME_E2E=1"]
fn real_headless_chrome_live_e2e() -> Result<(), IntegrationsError> {
    let Some((mut guard, port)) = start_headless()? else {
        return Ok(());
    };
    let stop = Arc::new(AtomicBool::new(false));
    let (page_port, server_handle) = start_page_server(Arc::clone(&stop))?;
    let url = format!("http://127.0.0.1:{page_port}/live");
    let result = (|| -> Result<(), IntegrationsError> {
        let page = list_pages(port)?
            .into_iter()
            .next()
            .ok_or("no page target in headless browser")?;
        let live = BrowserLive::start_direct(&page.ws_url, port, 640.0, 480.0);
        let shared = Arc::clone(live.shared());
        wait_live("connected", Duration::from_secs(10), || {
            shared.snapshot().status.is_connected()
        })?;
        wait_live("first screencast frame", Duration::from_secs(10), || {
            shared.pending_frame_len().is_some()
        })?;
        let (first_seq, _) = shared.live_frame().ok_or("missing frame")?;

        live.send(LiveCommand::Navigate(url.clone()));
        if let Err(err) = wait_live("page title", Duration::from_secs(10), || {
            shared.snapshot().title == "Live Start"
        }) {
            let snapshot = shared.snapshot();
            let probe = CdpClient::connect(port, Some("127.0.0.1"));
            let debug = match probe {
                Ok(mut client) => (
                    client.evaluate("location.href").ok(),
                    client.evaluate("document.title").ok(),
                    client.page_state().ok(),
                ),
                Err(_connect_err) => (None, None, None),
            };
            return Err(format!(
                "{err}; snapshot status={:?} url={} title={:?} loading={} notice={:?}; probe={debug:?}",
                snapshot.status, snapshot.url, snapshot.title, snapshot.loading, snapshot.notice
            ).into());
        }
        wait_live("frame after navigation", Duration::from_secs(10), || {
            shared.live_frame().is_some_and(|(seq, bytes)| {
                seq > first_seq && bytes.starts_with(&[0x89, b'P', b'N', b'G'])
            })
        })?;
        let _ = shared.live_frame();

        // Second client reads layout geometry from the same page.
        let mut probe = CdpClient::connect(port, Some("127.0.0.1"))?;
        let button_rect = probe.evaluate(
            "(() => { const r = document.getElementById('btn').getBoundingClientRect(); return JSON.stringify({x: r.x + r.width/2, y: r.y + r.height/2}); })()",
        )?;
        let rect: serde_json::Value =
            serde_json::from_str(button_rect.as_str().ok_or("button rect is not a string")?)
                .map_err(|err| format!("invalid button rect JSON: {err}"))?;
        let bx = rect["x"].as_f64().unwrap_or(80.0);
        let by = rect["y"].as_f64().unwrap_or(80.0);
        live.send(LiveCommand::MouseMove { x: bx, y: by });
        wait_live("pointer cursor", Duration::from_secs(5), || {
            shared.snapshot().cursor == PageCursor::Pointer
        })?;
        live.send(LiveCommand::MouseButton {
            x: bx,
            y: by,
            button: LiveButton::Left,
            down: true,
            click_count: 1,
            modifiers: 0,
        });
        live.send(LiveCommand::MouseButton {
            x: bx,
            y: by,
            button: LiveButton::Left,
            down: false,
            click_count: 1,
            modifiers: 0,
        });
        wait_live("click title", Duration::from_secs(5), || {
            shared.snapshot().title == "Clicked"
        })?;

        let input_rect = probe.evaluate(
            "(() => { const r = document.getElementById('field').getBoundingClientRect(); return JSON.stringify({x: r.x + r.width/2, y: r.y + r.height/2}); })()",
        )?;
        let rect: serde_json::Value =
            serde_json::from_str(input_rect.as_str().ok_or("input rect is not a string")?)
                .map_err(|err| format!("invalid input rect JSON: {err}"))?;
        let ix = rect["x"].as_f64().unwrap_or(100.0);
        let iy = rect["y"].as_f64().unwrap_or(120.0);
        live.send(LiveCommand::MouseButton {
            x: ix,
            y: iy,
            button: LiveButton::Left,
            down: true,
            click_count: 1,
            modifiers: 0,
        });
        live.send(LiveCommand::MouseButton {
            x: ix,
            y: iy,
            button: LiveButton::Left,
            down: false,
            click_count: 1,
            modifiers: 0,
        });
        live.send(LiveCommand::InsertText("한글".into()));
        live.send(LiveCommand::Key(LiveKey {
            key: "a".into(),
            code: "KeyA".into(),
            key_code: 65,
            text: Some("a".into()),
            modifiers: 0,
        }));
        wait_live("input value in title", Duration::from_secs(5), || {
            shared.snapshot().title == "Text:한글a"
        })?;

        live.send(LiveCommand::MouseWheel {
            x: 300.0,
            y: 300.0,
            delta_x: 0.0,
            delta_y: 240.0,
            modifiers: 0,
        });
        wait_live("page scrolled", Duration::from_secs(5), || {
            probe
                .evaluate("window.scrollY")
                .ok()
                .and_then(|value| value.as_f64())
                .is_some_and(|offset| offset > 0.0)
        })?;

        live.send(LiveCommand::Find {
            query: "Hello live".into(),
            direction: FindDirection::Initial,
            case_sensitive: false,
        });
        wait_live("find result", Duration::from_secs(5), || {
            shared
                .snapshot()
                .find
                .is_some_and(|found| found.matches >= 1)
        })?;
        live.send(LiveCommand::ClearFind);

        live.send(LiveCommand::Resize {
            width: 700.0,
            height: 500.0,
        });
        wait_live("resize reached page", Duration::from_secs(5), || {
            shared.snapshot().title == "Width:700"
        })?;
        let width = probe.evaluate("window.innerWidth")?;
        assert_eq!(width.as_f64(), Some(700.0));
        assert!(shared.snapshot().progress >= 0.0, "progress stays in range");
        assert!(matches!(
            shared.snapshot().status,
            BrowserStatus::Connected { .. } | BrowserStatus::Recovered { .. }
        ));
        live.shutdown();
        Ok(())
    })();
    stop.store(true, Ordering::Relaxed);
    let _ = server_handle.join();
    guard.stop();
    result
}
