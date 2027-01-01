//! Persistent live page bridge over a CDP websocket.
//!
//! One worker thread owns the websocket and alternates between reading events
//! and draining input/navigation commands. Page frames (`Page.startScreencast`,
//! JPEG while the page moves, one PNG once it rests) go into a single pending
//! slot; a new frame replaces an unconsumed
//! one and is counted as dropped. Console/network logs reuse [`EventLog`] so
//! memory stays bounded. When the socket drops the worker retries with bounded
//! backoff, relaunching the browser through [`super::launch`] when the
//! DevTools port stopped answering.

mod connect;
mod events;
mod model;
mod observer_js;
mod session;
mod shared;
mod worker;
use self::connect::{Endpoint, connect_endpoint};
pub use self::model::{
    DownloadNotice, DownloadState, LiveButton, LiveCommand, LiveKey, LiveSnapshot, PageCursor,
    TabOpened,
};
use self::observer_js::{CURSOR_BINDING, OBSERVER_JS, PROBE_JS, TITLE_BINDING, editing_command};
pub use self::observer_js::{PageProbe, PopupOpened, popup_from_event};
use self::session::{Incoming, PendingCall, ProtocolError, Session, cap_title, zoom_factor};

pub use self::shared::LiveShared;
use self::worker::{FramePacer, worker_loop};

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};

use super::cdp::{
    CLEAR_FIND_JS, FIND_JS, FindDirection, FindResult, HistoryEntry, NavigationHistory,
};
use super::emulation::{device_preset, find_device_preset};
use super::events::{ConsoleEntry, EventLog, NetworkEntry};
use super::identity::UserAgentMode;
use super::launch::endpoint_alive;
use super::launch::launch as launch_browser;
use super::prompts::{
    self, LoadFailure, LoadFailureKind, PagePrompt, PromptQueue, PromptReply, QueuedPrompt,
};
use super::session::BrowserStatus;
use super::target::{self, PageTarget, list_pages};
use super::ws;
use crate::codec::base64_decode;
use crate::error::IntegrationsError;

/// Format requested from `Page.startScreencast`: a moving page sends JPEG, which is smaller and
/// decodes several times faster than PNG.
pub const SCREENCAST_FORMAT: &str = "jpeg";
/// How long the page has to be still before one lossless PNG replaces the last JPEG frame, so
/// that resting text is sharp.
const REST_AFTER: Duration = Duration::from_millis(250);
/// For this long after a screenshot, a screencast frame is taken to be its echo.
const ECHO: Duration = Duration::from_millis(200);
const JPEG_MAGIC: [u8; 3] = [0xff, 0xd8, 0xff];
const SCREENCAST_QUALITY: u8 = 80;
/// Largest single frame accepted from the browser (decoded bytes).
pub const MAX_LIVE_FRAME_BYTES: usize = 8 * 1024 * 1024;
/// Longest title kept from page/title events (characters).
const MAX_LIVE_TITLE_CHARS: usize = 300;
/// Most download notices kept in the snapshot.
const MAX_DOWNLOAD_NOTICES: usize = 8;
/// Longest websocket read slice before draining commands.
const READ_SLICE: Duration = Duration::from_millis(8);
/// Read slice once the page and the pane have been quiet for [`ACTIVE_WINDOW`].
const IDLE_READ_SLICE: Duration = Duration::from_millis(25);
const ACTIVE_WINDOW: Duration = Duration::from_millis(500);
/// The browser sends the next screencast frame only after an acknowledgement, so this caps the
/// frame rate near 30 per second and halves the decode work of an animating page.
const FRAME_INTERVAL: Duration = Duration::from_millis(33);
/// Backoff between reconnect attempts.
const RECONNECT_MIN: Duration = Duration::from_millis(120);
const RECONNECT_MAX: Duration = Duration::from_secs(2);
/// A pending command response older than this is discarded.
const PENDING_TTL: Duration = Duration::from_secs(15);
/// Bound on awaiting-response bookkeeping.
const MAX_PENDING: usize = 64;
/// Loading progress marks driven by page lifecycle events.
const PROGRESS_STARTED: f32 = 0.08;
const PROGRESS_NAVIGATED: f32 = 0.35;
const PROGRESS_DOM_CONTENT: f32 = 0.7;
const PROGRESS_COMPLETE: f32 = 1.0;

const PNG_MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

/// Handle to the live browser worker.
pub struct BrowserLive {
    shared: Arc<LiveShared>,
    commands: Sender<LiveCommand>,
    stopped: Arc<AtomicBool>,
    join: Mutex<Option<JoinHandle<()>>>,
}

impl std::fmt::Debug for BrowserLive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BrowserLive")
            .field("shared", &self.shared)
            .finish_non_exhaustive()
    }
}

impl BrowserLive {
    /// Start the live bridge for a workspace browser (launch or reuse, attach
    /// to `target_id` / the best page target).
    pub fn start_launch(
        workspace: &Path,
        data_dir: &Path,
        previous_port: Option<u16>,
        target_id: Option<&str>,
        url_hint: Option<&str>,
        width: f32,
        height: f32,
    ) -> Arc<Self> {
        let endpoint = Endpoint::Launch {
            workspace: workspace.to_path_buf(),
            data_dir: data_dir.to_path_buf(),
            previous_port,
            target_id: target_id.map(str::to_owned),
            url_hint: url_hint.map(str::to_owned),
        };
        Self::start(endpoint, width, height)
    }

    /// Start the live bridge against an explicit `ws://` page target URL.
    /// Used by tests with a fake CDP server or a known headless target.
    pub fn start_direct(ws_url: &str, port: u16, width: f32, height: f32) -> Arc<Self> {
        let endpoint = Endpoint::Direct {
            ws_url: ws_url.to_owned(),
            port,
        };
        Self::start(endpoint, width, height)
    }

    fn start(endpoint: Endpoint, width: f32, height: f32) -> Arc<Self> {
        let shared = Arc::new(LiveShared::new());
        let (commands, receiver) = mpsc::channel();
        let stopped = Arc::new(AtomicBool::new(false));
        let worker_shared = Arc::clone(&shared);
        let worker_stopped = Arc::clone(&stopped);
        let viewport = (width.max(80.0), height.max(80.0));
        shared.update(|snapshot| {
            snapshot.status = BrowserStatus::Unavailable {
                reason: "connecting".to_owned(),
            };
        });
        let join = std::thread::Builder::new()
            .name("lumen-browser-live".to_owned())
            .spawn(move || {
                worker_loop(&endpoint, viewport, worker_shared, receiver, worker_stopped);
            });
        let join = match join {
            Ok(handle) => Some(handle),
            Err(err) => {
                shared.update(|snapshot| {
                    snapshot.status = BrowserStatus::Unavailable {
                        reason: format!("could not start live browser worker: {err}"),
                    };
                    snapshot.notice = Some("Live browser worker failed to start".to_owned());
                });
                None
            }
        };
        Arc::new(Self {
            shared,
            commands,
            stopped,
            join: Mutex::new(join),
        })
    }

    /// Shared snapshot and frame slot.
    pub fn shared(&self) -> &Arc<LiveShared> {
        &self.shared
    }

    /// Queue a command for the worker. False once the worker exited.
    pub fn send(&self, command: LiveCommand) -> bool {
        !self.stopped.load(Ordering::Relaxed) && self.commands.send(command).is_ok()
    }

    /// Signal the worker to stop and wait for it to exit.
    pub fn shutdown(&self) {
        self.stopped.store(true, Ordering::Relaxed);
        let _ = self.commands.send(LiveCommand::Shutdown);
        let handle = self
            .join
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }
}

impl Drop for BrowserLive {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);
        let _ = self.commands.send(LiveCommand::Shutdown);
        // Detach: a worker blocked in a connect attempt exits on its own once
        // the socket timeout or the stop flag ends it; the UI thread never
        // blocks on a closing panel.
        let _ = self
            .join
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }
}

#[cfg(test)]
use self::session::origin_of;

#[cfg(test)]
mod frame_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popup_events_are_numbered_and_bounded() {
        let first = popup_from_event(
            &json!({"url": "https://a.test/", "userGesture": true}),
            None,
        );
        assert_eq!(
            (first.seq, first.url.as_str(), first.user_gesture),
            (1, "https://a.test/", true)
        );
        let second = popup_from_event(&json!({}), Some(&first));
        assert_eq!(
            (second.seq, second.url.as_str(), second.user_gesture),
            (2, "", false)
        );
        let long = popup_from_event(&json!({"url": "x".repeat(5000)}), None);
        assert_eq!(long.url.len(), 2048);
    }

    /// Against a real headless browser: the identity and zoom commands reach the page. Run with
    /// `LUMEN_CHROME_E2E=1 cargo test -- --ignored real_browser_applies_identity_and_zoom`.
    #[test]
    #[ignore = "needs an installed Chrome and LUMEN_CHROME_E2E=1"]
    fn real_browser_applies_identity_and_zoom() {
        if lumen_common::proc::login_env::var("LUMEN_CHROME_E2E").as_deref() != Ok("1") {
            return;
        }
        let browser = super::super::discover::find_browser().expect("a Chrome-family browser");
        let dir = std::env::temp_dir().join(format!("lumen-live-e2e-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut child = lumen_common::proc::command(browser)
            .arg(format!("--user-data-dir={}", dir.display()))
            .args([
                "--headless=new",
                "--remote-debugging-port=0",
                "--no-first-run",
                "about:blank",
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("start browser");
        let mut port = None;
        for _ in 0..100 {
            if let Ok(text) = std::fs::read_to_string(dir.join("DevToolsActivePort"))
                && let Some(found) = text
                    .lines()
                    .next()
                    .and_then(|l| l.trim().parse::<u16>().ok())
            {
                port = Some(found);
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let result = std::panic::catch_unwind(|| {
            let port = port.expect("DevToolsActivePort");
            let page = list_pages(port).expect("pages").remove(0);
            let live = BrowserLive::start_direct(&page.ws_url, port, 800.0, 600.0);
            let mut probe = super::super::cdp::CdpClient::connect_url(&page.ws_url, port)
                .expect("probe connection");
            let read = |probe: &mut super::super::cdp::CdpClient, expression: &str| {
                let value = probe
                    .call(
                        "Runtime.evaluate",
                        json!({"expression": expression, "returnByValue": true}),
                    )
                    .expect("evaluate");
                value["result"]["value"].clone()
            };
            let wait_for =
                |probe: &mut super::super::cdp::CdpClient, expression: &str, want: Value| {
                    for _ in 0..50 {
                        if read(probe, expression) == want {
                            return true;
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    false
                };
            let original = read(&mut probe, "navigator.userAgent");
            // Zoom 200%: the CSS viewport halves and the pixel ratio doubles.
            assert!(live.send(LiveCommand::SetZoom(200)));
            assert!(wait_for(&mut probe, "window.innerWidth", json!(400)));
            assert_eq!(read(&mut probe, "window.devicePixelRatio"), json!(2));
            // Custom identity.
            assert!(live.send(LiveCommand::SetUserAgent(UserAgentMode::Custom(
                "LumenProbe/1.0".to_owned()
            ))));
            assert!(wait_for(
                &mut probe,
                "navigator.userAgent",
                json!("LumenProbe/1.0")
            ));
            // Clean identity drops the full version and Headless marker.
            assert!(live.send(LiveCommand::SetUserAgent(UserAgentMode::Clean)));
            assert!(wait_for(
                &mut probe,
                "/Chrome\\/\\d+\\.0\\.0\\.0 /.test(navigator.userAgent) && !/Headless/.test(navigator.userAgent)",
                json!(true)
            ));
            // Native restores the browser's own string.
            assert!(live.send(LiveCommand::SetUserAgent(UserAgentMode::Native)));
            assert!(wait_for(&mut probe, "navigator.userAgent", original));
            live.shutdown();
        });
        let _ = child.kill();
        let _ = child.wait();
        let _ = std::fs::remove_dir_all(&dir);
        if let Err(panic) = result {
            std::panic::resume_unwind(panic);
        }
    }

    #[test]
    fn a_held_button_makes_moves_a_drag_and_the_release_keeps_the_click_count() {
        use crate::browser::ws::test_support::read_client_frame;
        use std::io::Write;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let Ok(head) = ws::read_http_head(&mut stream, 16 * 1024) else {
                return;
            };
            let key = head
                .split("\r\n")
                .filter_map(|line| line.split_once(':'))
                .find(|(name, _)| name.eq_ignore_ascii_case("sec-websocket-key"))
                .map(|(_, value)| value.trim().to_owned())
                .unwrap_or_default();
            let _ = write!(
                stream,
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
                ws::accept_key(&key)
            );
            while let Ok((0x1, payload)) = read_client_frame(&mut stream) {
                let Ok(message) = serde_json::from_slice::<Value>(&payload) else {
                    return;
                };
                if message["method"] == "Input.dispatchMouseEvent"
                    && tx.send(message["params"].clone()).is_err()
                {
                    return;
                }
            }
        });
        let url = format!("ws://127.0.0.1:{port}/devtools/page/T1");
        let live = BrowserLive::start_direct(&url, port, 800.0, 600.0);
        let button = |down| LiveCommand::MouseButton {
            x: 1.0,
            y: 1.0,
            button: LiveButton::Left,
            down,
            click_count: if down { 2 } else { 1 },
            modifiers: 0,
        };
        for command in [
            button(true),
            LiveCommand::MouseMove { x: 9.0, y: 1.0 },
            button(false),
            LiveCommand::MouseMove { x: 12.0, y: 1.0 },
        ] {
            assert!(live.send(command));
        }
        let events: Vec<Value> = (0..4)
            .map(|_| rx.recv_timeout(Duration::from_secs(10)).expect("event"))
            .collect();
        live.shutdown();
        assert_eq!(events[1]["button"], "left");
        assert_eq!(events[1]["buttons"], 1);
        assert_eq!(events[2]["clickCount"], 2);
        assert_eq!(events[2]["buttons"], 0);
        assert_eq!(events[3]["button"], "none");
        assert_eq!(events[3]["buttons"], 0);
    }

    #[test]
    fn origin_of_handles_schemes_hosts_and_ports() {
        assert_eq!(
            origin_of("https://app.test:8443/a?b=1").as_deref(),
            Some("https://app.test:8443")
        );
        assert_eq!(origin_of("about:blank"), None);
        assert_eq!(origin_of("http://"), None);
    }
}
