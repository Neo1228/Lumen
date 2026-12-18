//! Launch (or reuse) a detached, workspace-scoped browser with CDP enabled.

use crate::error::IntegrationsError;
use std::fs;
use std::io::Read;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::cdp::CdpClient;
use super::discover::find_browser;
use super::history::append_visit;
use super::target::page_title;
use super::workspace::{canonical_workspace, profile_dir_for};
use crate::error::ResultExt;

const DEVTOOLS_PORT_FILE: &str = "DevToolsActivePort";
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(15);
/// The port file appears when the browser is ready, which only polling can
/// observe; the child's exit is checked on the same tick.
const LAUNCH_POLL: Duration = Duration::from_millis(100);
/// DevToolsActivePort lines are tiny; this bounds the read of a corrupt file.
const PORT_FILE_READ_CHARS: usize = 4096;
/// Loopback TCP connect budget when probing a DevTools port.
const PORT_PROBE_TIMEOUT: Duration = Duration::from_millis(300);

/// The profile directory a workspace's browser uses.
pub fn profile_dir(workspace: &Path, data_dir: &Path) -> PathBuf {
    profile_dir_for(&canonical_workspace(workspace), data_dir)
}

#[derive(Clone, Debug)]
pub struct BrowserProfile {
    pub port: u16,
}

/// Read `DevToolsActivePort` from `profile_dir` and return the port.
pub fn discover_port(profile_dir: &Path) -> Result<u16, IntegrationsError> {
    let path = profile_dir.join(DEVTOOLS_PORT_FILE);
    let file = fs::File::open(&path).ctx(format_args!("failed to read {}", path.display()))?;
    let mut text = String::new();
    file.take(PORT_FILE_READ_CHARS as u64)
        .read_to_string(&mut text)
        .ctx(format_args!("failed to read {}", path.display()))?;
    let first = text
        .lines()
        .next()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .ok_or_else(|| format!("{} is empty", path.display()))?;
    let port: u16 = first
        .parse()
        .map_err(|_| format!("invalid DevTools port in {}: {first:?}", path.display()))?;
    if port == 0 {
        return Err(format!("invalid DevTools port 0 in {}", path.display()).into());
    }
    Ok(port)
}

fn port_is_live(port: u16) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    TcpStream::connect_timeout(&addr, PORT_PROBE_TIMEOUT).is_ok()
}

/// Whether something still accepts connections on the loopback DevTools port.
pub fn endpoint_alive(port: u16) -> bool {
    port != 0 && port_is_live(port)
}

/// The profile's DevTools port when a browser still answers on it.
fn live_port(profile_dir: &Path) -> Option<u16> {
    discover_port(profile_dir)
        .ok()
        .filter(|&port| port_is_live(port))
}

/// How long [`launch`] waits for the opened page to get a title before it records the visit
/// under its URL.
const TITLE_WAIT: Duration = Duration::from_secs(3);

/// Launch (or reuse) a detached workspace-scoped browser with CDP enabled. When `url` is given
/// the visit is recorded in the workspace's browser history under the page's real title.
/// Flags every launch passes. Notably absent: `--remote-allow-origins=*`. DevTools refuses a WebSocket
/// whose `Origin` header is not allowed, and a web page in that same browser always sends one, so with `*`
/// any site the user visits could connect to the debugging port and drive the browser (read cookies,
/// open `file://`). Lumen's own client sends no `Origin`, which DevTools accepts without any flag.
const BROWSER_FLAGS: [&str; 5] = [
    "--remote-debugging-port=0",
    "--no-first-run",
    "--no-default-browser-check",
    "--disable-session-crashed-bubble",
    "--disable-features=TranslateUI",
];

pub fn launch(
    workspace: &Path,
    data_dir: &Path,
    url: Option<&str>,
) -> Result<BrowserProfile, IntegrationsError> {
    let profile = launch_inner(workspace, data_dir, url, find_browser())?;
    if let Some(target) = url.map(str::trim).filter(|value| !value.is_empty()) {
        let title = wait_for_title(profile.port, target).unwrap_or_else(|| target.to_owned());
        let _ = append_visit(workspace, data_dir, target, &title);
    }
    Ok(profile)
}

/// The title of the page showing `url`, polled until the document has loaded or [`TITLE_WAIT`].
fn wait_for_title(port: u16, url: &str) -> Option<String> {
    let deadline = Instant::now() + TITLE_WAIT;
    loop {
        if let Some(title) = page_title(port, Some(url)) {
            return Some(title);
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(LAUNCH_POLL);
    }
}

fn launch_inner(
    workspace: &Path,
    data_dir: &Path,
    url: Option<&str>,
    browser: Option<PathBuf>,
) -> Result<BrowserProfile, IntegrationsError> {
    let profile_dir = profile_dir_for(&canonical_workspace(workspace), data_dir);
    let initial_url = url.map(str::trim).filter(|value| !value.is_empty());
    if let Some(target) = initial_url
        && (target.starts_with('-') || target.chars().any(char::is_control))
    {
        return Err(format!("invalid browser URL: {target}").into());
    }

    if let Some(port) = live_port(&profile_dir) {
        if let Some(target) = initial_url {
            CdpClient::connect(port, None)
                .map_err(|err| format!("existing browser CDP connection failed: {err}"))?
                .navigate(target)?;
        }
        return Ok(BrowserProfile { port });
    }

    let Some(browser_path) = browser else {
        return Err(
            "no supported Chrome/Chromium browser found; install Google Chrome, Chromium, Brave, or Edge"
                .to_owned().into(),
        );
    };
    if !browser_path.is_file() {
        return Err(format!("browser executable not found: {}", browser_path.display()).into());
    }
    lumen_core::fsutil::ensure_private_dir(&profile_dir).ctx(format_args!(
        "failed to create browser profile dir {}",
        profile_dir.display()
    ))?;
    // Remove a stale port file left by a previous browser process.
    let _ = fs::remove_file(profile_dir.join(DEVTOOLS_PORT_FILE));

    let mut command = Command::new(&browser_path);
    command
        .arg(format!("--user-data-dir={}", profile_dir.display()))
        .args(BROWSER_FLAGS);
    if let Some(target) = initial_url {
        command.arg(target);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        command.creation_flags(CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS);
    }
    let mut child = lumen_core::proc::spawn_group(&mut command).ctx(format_args!(
        "failed to launch browser {}",
        browser_path.display()
    ))?;

    let deadline = Instant::now() + LAUNCH_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return Err(
                    format!("browser exited before DevTools became ready ({status})").into(),
                );
            }
            Ok(None) => {}
            Err(err) => {
                lumen_core::proc::kill_tree(&mut child);
                let _ = child.wait();
                return Err(format!("failed to poll browser process: {err}").into());
            }
        }
        if let Some(port) = live_port(&profile_dir) {
            // The browser outlives this call; reap it whenever it exits.
            let child = std::sync::Arc::new(std::sync::Mutex::new(child));
            let reaper = std::sync::Arc::clone(&child);
            let spawned = std::thread::Builder::new()
                .name("lumen-browser-reap".into())
                .spawn(move || {
                    if let Ok(mut child) = reaper.lock() {
                        let _ = child.wait();
                    }
                });
            if let Err(err) = spawned {
                // Without a reaper the child would turn into a zombie; stop the browser we just
                // started and report the failure instead.
                if let Ok(mut child) = child.lock() {
                    lumen_core::proc::kill_tree(&mut child);
                    let _ = child.wait();
                }
                return Err(format!("failed to start browser reaper thread: {err}").into());
            }
            return Ok(BrowserProfile { port });
        }
        if Instant::now() >= deadline {
            lumen_core::proc::kill_tree(&mut child);
            let _ = child.wait();
            return Err(format!(
                "timed out waiting for DevTools port in {}",
                profile_dir.display()
            )
            .into());
        }
        std::thread::sleep(LAUNCH_POLL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::tests::temp_dir;

    #[test]
    fn launch_with_missing_browser_returns_err() -> Result<(), String> {
        let tmp = temp_dir("missing-browser")?;
        let workspace = tmp.join("workspace");
        fs::create_dir_all(&workspace).map_err(|err| err.to_string())?;
        let data = tmp.join("data");
        let result = launch_inner(&workspace, &data, Some("https://example.test"), None);
        assert!(result.is_err(), "missing browser must error");
        let nonexistent = Some(tmp.join("no-such-browser"));
        let err = launch_inner(&workspace, &data, None, nonexistent)
            .err()
            .map(|err| err.to_string())
            .unwrap_or_default();
        assert!(err.starts_with("browser executable not found: "), "{err}");
        let _ = fs::remove_dir_all(&tmp);
        Ok(())
    }

    #[test]
    fn devtools_never_accepts_websocket_origins_from_web_pages() {
        assert!(
            BROWSER_FLAGS
                .iter()
                .all(|flag| !flag.contains("allow-origins"))
        );
        assert!(
            BROWSER_FLAGS.contains(&"--remote-debugging-port=0"),
            "an ephemeral loopback port"
        );
        // Our own CDP handshake must keep working without an Origin header.
        let request =
            "GET /x HTTP/1.1\r\nHost: 127.0.0.1:1\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n";
        assert!(!request.to_ascii_lowercase().contains("origin:"));
        let source = include_str!("ws.rs");
        let handshake = source.split("fn handshake(").nth(1).unwrap_or_default();
        let head = handshake
            .split("read_http_head")
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        assert!(
            !head.contains("origin:"),
            "the CDP client must not send an Origin header"
        );
    }

    #[test]
    fn launch_rejects_option_like_and_control_urls() -> Result<(), String> {
        let tmp = temp_dir("bad-url")?;
        for bad in ["--remote-debugging-pipe", "http://x\n--evil"] {
            let err = launch_inner(&tmp, &tmp.join("data"), Some(bad), None)
                .err()
                .map(|err| err.to_string())
                .unwrap_or_default();
            assert!(err.starts_with("invalid browser URL"), "{bad:?}: {err}");
        }
        let _ = fs::remove_dir_all(&tmp);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn launch_reports_a_browser_that_exits_immediately() -> Result<(), String> {
        let tmp = temp_dir("exits")?;
        let err = launch_inner(
            &tmp,
            &tmp.join("data"),
            None,
            Some(PathBuf::from("/bin/sh")),
        )
        .err()
        .map(|err| err.to_string())
        .unwrap_or_default();
        assert!(
            err.starts_with("browser exited before DevTools became ready"),
            "{err}"
        );
        {
            use std::os::unix::fs::PermissionsExt;
            let data = tmp.join("data");
            let profile = profile_dir(&tmp, &data);
            let mode = fs::metadata(&profile)
                .map(|meta| meta.permissions().mode() & 0o777)
                .unwrap_or(0);
            assert_eq!(mode, 0o700, "browser profile is owner-only");
        }
        let _ = fs::remove_dir_all(&tmp);
        Ok(())
    }

    #[test]
    fn endpoint_alive_tracks_a_listening_port() -> Result<(), String> {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|err| err.to_string())?;
        let port = listener.local_addr().map_err(|err| err.to_string())?.port();
        assert!(endpoint_alive(port));
        drop(listener);
        assert!(!endpoint_alive(port));
        assert!(!endpoint_alive(0));
        Ok(())
    }

    #[test]
    fn discover_port_reads_first_line() -> Result<(), String> {
        let tmp = temp_dir("devtools-port")?;
        assert!(discover_port(&tmp).is_err());
        fs::write(
            tmp.join("DevToolsActivePort"),
            "9333\n/devtools/browser/abc\n",
        )
        .map_err(|err| err.to_string())?;
        assert_eq!(discover_port(&tmp)?, 9333);
        fs::write(tmp.join("DevToolsActivePort"), "0\n/devtools/browser/abc\n")
            .map_err(|err| err.to_string())?;
        assert!(discover_port(&tmp).is_err());
        fs::write(tmp.join("DevToolsActivePort"), "not-a-port\n").map_err(|err| err.to_string())?;
        assert!(discover_port(&tmp).is_err());
        fs::write(tmp.join("DevToolsActivePort"), "\n").map_err(|err| err.to_string())?;
        assert!(discover_port(&tmp).is_err());
        let _ = fs::remove_dir_all(&tmp);
        Ok(())
    }
}
