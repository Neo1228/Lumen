//! Persistent live page bridge over a CDP websocket.
//!
//! One worker thread owns the websocket and alternates between reading events
//! and draining input/navigation commands. Page frames (`Page.startScreencast`,
//! PNG only) go into a single pending slot; a new frame replaces an unconsumed
//! one and is counted as dropped. Console/network logs reuse [`EventLog`] so
//! memory stays bounded. When the socket drops the worker retries with bounded
//! backoff, relaunching the browser through [`super::launch`] when the
//! DevTools port stopped answering.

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
use super::launch::endpoint_alive;
use super::launch::launch as launch_browser;
use super::session::BrowserStatus;
use super::target::{self, PageTarget, list_pages};
use super::ws;
use crate::codec::base64_decode;
use crate::error::IntegrationsError;

/// Format requested from `Page.startScreencast`. There is no JPEG decoder in
/// the tree, so JPEG frames are rejected rather than displayed.
pub const SCREENCAST_FORMAT: &str = "png";
/// JPEG quality sent with the PNG request (ignored for PNG by CDP).
const SCREENCAST_QUALITY: u8 = 80;
/// Largest single frame accepted from the browser (decoded bytes).
pub const MAX_LIVE_FRAME_BYTES: usize = 8 * 1024 * 1024;
/// Longest title kept from page/title events (characters).
const MAX_LIVE_TITLE_CHARS: usize = 300;
/// Most download notices kept in the snapshot.
const MAX_DOWNLOAD_NOTICES: usize = 8;
/// Longest websocket read slice before draining commands.
const READ_SLICE: Duration = Duration::from_millis(8);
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
const CURSOR_BINDING: &str = "__lumenCursorBinding";
const TITLE_BINDING: &str = "__lumenTitleBinding";

/// Script installed on every document to report cursor shape and title changes
/// through CDP runtime bindings.
const OBSERVER_JS: &str = r#"(() => {
  if (window.__lumenObserved) return true;
  window.__lumenObserved = true;
  let lastCursor = '';
  window.addEventListener('mousemove', (event) => {
    let el = null;
    try { el = document.elementFromPoint(event.clientX, event.clientY); } catch (e) {}
    if (!el) return;
    let cursor = '';
    try { cursor = getComputedStyle(el).cursor || 'default'; } catch (e) {}
    if (cursor && cursor !== lastCursor) {
      lastCursor = cursor;
      try { if (window.__lumenCursorBinding) window.__lumenCursorBinding(cursor); } catch (e) {}
    }
  }, true);
  let lastTitle = document.title;
  const reportTitle = () => {
    if (document.title !== lastTitle) {
      lastTitle = document.title;
      try { if (window.__lumenTitleBinding) window.__lumenTitleBinding(document.title); } catch (e) {}
    }
  };
  const attachTitleObserver = () => {
    const root = document.querySelector('head') || document.documentElement;
    if (!root) return false;
    try {
      new MutationObserver(reportTitle).observe(root, {
        childList: true, characterData: true, subtree: true
      });
      reportTitle();
      return true;
    } catch (e) { return false; }
  };
  if (!attachTitleObserver()) {
    try {
      window.addEventListener('DOMContentLoaded', attachTitleObserver, { once: true });
    } catch (e) {}
  }
  return true;
})()"#;

/// Cursor shape reported by the page's computed CSS `cursor`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PageCursor {
    #[default]
    Default,
    Pointer,
    Text,
    Crosshair,
    Move,
    ResizeHorizontal,
    ResizeVertical,
    Wait,
    NotAllowed,
}

impl PageCursor {
    /// Map a CSS `cursor` value to the closest host cursor.
    pub fn from_css(css: &str) -> Self {
        let value = css.trim().to_ascii_lowercase();
        let first = value.split(',').next().unwrap_or_default().trim();
        match first {
            "pointer" | "grab" | "grabbing" => Self::Pointer,
            "text" | "vertical-text" => Self::Text,
            "crosshair" => Self::Crosshair,
            "move" | "all-scroll" => Self::Move,
            "ew-resize" | "col-resize" | "e-resize" | "w-resize" | "nesw-resize" => {
                Self::ResizeHorizontal
            }
            "row-resize" | "ns-resize" | "n-resize" | "s-resize" | "nwse-resize" => {
                Self::ResizeVertical
            }
            "wait" | "progress" => Self::Wait,
            "not-allowed" | "no-drop" => Self::NotAllowed,
            _ => Self::Default,
        }
    }

    /// Accessibility role the viewport exposes so the host paints this cursor.
    pub fn role(self) -> &'static str {
        match self {
            Self::Pointer => "link",
            Self::Text => "text",
            Self::Crosshair => "canvas",
            Self::ResizeHorizontal => "resize-horizontal",
            Self::ResizeVertical => "resize-vertical",
            Self::Default | Self::Move | Self::Wait | Self::NotAllowed => "group",
        }
    }

    /// Human label for status lines and tests.
    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Pointer => "pointer",
            Self::Text => "text",
            Self::Crosshair => "crosshair",
            Self::Move => "move",
            Self::ResizeHorizontal => "ew-resize",
            Self::ResizeVertical => "ns-resize",
            Self::Wait => "wait",
            Self::NotAllowed => "not-allowed",
        }
    }
}

/// State of one download reported by `Page.downloadProgress`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadState {
    InProgress,
    Completed,
    Canceled,
}

impl DownloadState {
    fn from_cdp(value: &str) -> Self {
        match value {
            "completed" => Self::Completed,
            "canceled" => Self::Canceled,
            _ => Self::InProgress,
        }
    }
}

/// One download shown in the panel notice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadNotice {
    pub guid: String,
    pub filename: String,
    pub state: DownloadState,
    pub received_bytes: u64,
    pub total_bytes: Option<u64>,
}

impl DownloadNotice {
    /// One-line text for the viewport banner.
    pub fn label(&self) -> String {
        match self.state {
            DownloadState::InProgress => match self.total_bytes.filter(|total| *total > 0) {
                Some(total) => {
                    let percent = self
                        .received_bytes
                        .saturating_mul(100)
                        .checked_div(total)
                        .unwrap_or(0)
                        .min(100);
                    format!("Downloading {} · {percent}%", self.filename)
                }
                None => format!("Downloading {}", self.filename),
            },
            DownloadState::Completed => format!("Downloaded {}", self.filename),
            DownloadState::Canceled => format!("Download canceled: {}", self.filename),
        }
    }
}

/// Mouse button forwarded to `Input.dispatchMouseEvent`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveButton {
    Left,
    Middle,
    Right,
}

impl LiveButton {
    fn cdp(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Middle => "middle",
            Self::Right => "right",
        }
    }

    fn mask(self) -> i32 {
        match self {
            Self::Left => 1,
            Self::Middle => 4,
            Self::Right => 2,
        }
    }
}

/// One key press forwarded as a `keyDown` + `keyUp` pair.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveKey {
    pub key: String,
    pub code: String,
    pub key_code: u32,
    /// Text produced by the key, when it is a character key.
    pub text: Option<String>,
    /// CDP modifier bitmask (alt 1, ctrl 2, meta 4, shift 8).
    pub modifiers: u32,
}

/// Commands accepted by the live worker.
#[derive(Clone, Debug, PartialEq)]
pub enum LiveCommand {
    Navigate(String),
    Back,
    Forward,
    Reload {
        ignore_cache: bool,
    },
    Stop,
    Resize {
        width: f32,
        height: f32,
    },
    MouseMove {
        x: f64,
        y: f64,
    },
    MouseButton {
        x: f64,
        y: f64,
        button: LiveButton,
        down: bool,
        click_count: u32,
        modifiers: u32,
    },
    MouseWheel {
        x: f64,
        y: f64,
        delta_x: f64,
        delta_y: f64,
        modifiers: u32,
    },
    Key(LiveKey),
    InsertText(String),
    ImeComposition(String),
    Find {
        query: String,
        direction: FindDirection,
        case_sensitive: bool,
    },
    ClearFind,
    Emulate(Option<String>),
    ClearData(super::cdp::ClearKind),
    /// Set imported cookies in the browser (`Network.setCookies`).
    ImportCookies(Vec<super::cookies::ImportedCookie>),
    RefreshTabs,
    ClearLogs,
    DismissDownloads,
    Shutdown,
}

/// Latest page snapshot produced by the live worker. Cloned only when its
/// revision changes, not per frame.
#[derive(Clone, Debug)]
pub struct LiveSnapshot {
    pub revision: u64,
    pub status: BrowserStatus,
    pub url: String,
    pub title: String,
    pub loading: bool,
    pub progress: f32,
    pub can_back: bool,
    pub can_forward: bool,
    pub console: Vec<ConsoleEntry>,
    pub network: Vec<NetworkEntry>,
    pub downloads: Vec<DownloadNotice>,
    pub cursor: PageCursor,
    pub find: Option<FindResult>,
    pub notice: Option<String>,
    pub tabs: Vec<PageTarget>,
    pub active_tab: Option<String>,
    pub device: Option<String>,
    pub fell_back: bool,
    pub reconnect_count: u32,
    pub dropped_frames: u64,
    pub preedit: String,
    /// Latest agent cursor position (arrow, label and click pulse) from browser tools.
    pub agent_cursor: Option<super::agent::AgentCursor>,
}

impl Default for LiveSnapshot {
    fn default() -> Self {
        Self {
            revision: 0,
            status: BrowserStatus::Unavailable {
                reason: "not connected".to_owned(),
            },
            url: String::new(),
            title: String::new(),
            loading: false,
            progress: 0.0,
            can_back: false,
            can_forward: false,
            console: Vec::new(),
            network: Vec::new(),
            downloads: Vec::new(),
            cursor: PageCursor::Default,
            find: None,
            notice: None,
            tabs: Vec::new(),
            active_tab: None,
            device: None,
            fell_back: false,
            reconnect_count: 0,
            dropped_frames: 0,
            preedit: String::new(),
            agent_cursor: None,
        }
    }
}

struct PendingFrame {
    seq: u64,
    bytes: Arc<[u8]>,
    consumed: bool,
}

struct SharedInner {
    snapshot: LiveSnapshot,
    frame: Option<PendingFrame>,
    next_frame_seq: u64,
}

/// Shared snapshot + single pending frame slot read by the UI thread.
#[derive(Debug)]
pub struct LiveShared {
    inner: Mutex<SharedInner>,
}

impl std::fmt::Debug for SharedInner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharedInner")
            .field("snapshot", &self.snapshot)
            .field(
                "frame",
                &self
                    .frame
                    .as_ref()
                    .map(|frame| (frame.seq, frame.bytes.len())),
            )
            .field("next_frame_seq", &self.next_frame_seq)
            .finish()
    }
}

impl LiveShared {
    fn new() -> Self {
        Self {
            inner: Mutex::new(SharedInner {
                snapshot: LiveSnapshot::default(),
                frame: None,
                next_frame_seq: 1,
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, SharedInner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Clone of the latest snapshot.
    pub fn snapshot(&self) -> LiveSnapshot {
        self.lock().snapshot.clone()
    }

    /// Revision number of the latest snapshot.
    pub fn revision(&self) -> u64 {
        self.lock().snapshot.revision
    }

    /// Whether the bridge currently holds a live page connection.
    pub fn status_connected(&self) -> bool {
        self.lock().snapshot.status.is_connected()
    }

    /// Sequence number of the pending frame slot, without consuming it.
    pub fn frame_seq(&self) -> Option<u64> {
        self.lock().frame.as_ref().map(|frame| frame.seq)
    }

    /// Latest pending frame bytes, marking the slot consumed. The view decodes
    /// it into its single `Image` cache entry and drops the previous decode.
    pub fn live_frame(&self) -> Option<(u64, Arc<[u8]>)> {
        let mut inner = self.lock();
        let frame = inner.frame.as_mut()?;
        frame.consumed = true;
        Some((frame.seq, Arc::clone(&frame.bytes)))
    }

    fn update<R>(&self, edit: impl FnOnce(&mut LiveSnapshot) -> R) -> R {
        let mut inner = self.lock();
        let result = edit(&mut inner.snapshot);
        inner.snapshot.revision = inner.snapshot.revision.wrapping_add(1);
        result
    }

    fn set_frame(&self, bytes: Vec<u8>) {
        let bytes: Arc<[u8]> = Arc::from(bytes);
        let mut inner = self.lock();
        let mut dropped = false;
        if let Some(previous) = &inner.frame
            && !previous.consumed
        {
            dropped = true;
        }
        let seq = inner.next_frame_seq;
        inner.next_frame_seq = seq.wrapping_add(1);
        inner.frame = Some(PendingFrame {
            seq,
            bytes,
            consumed: false,
        });
        if dropped {
            inner.snapshot.dropped_frames = inner.snapshot.dropped_frames.saturating_add(1);
            inner.snapshot.revision = inner.snapshot.revision.wrapping_add(1);
        }
    }

    fn note_dropped_frame(&self) {
        let mut inner = self.lock();
        inner.snapshot.dropped_frames = inner.snapshot.dropped_frames.saturating_add(1);
        inner.snapshot.revision = inner.snapshot.revision.wrapping_add(1);
    }

    /// Bytes size of the pending frame slot, for memory-bound tests.
    pub fn pending_frame_len(&self) -> Option<usize> {
        self.lock().frame.as_ref().map(|frame| frame.bytes.len())
    }
}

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

enum Endpoint {
    Launch {
        workspace: PathBuf,
        data_dir: PathBuf,
        previous_port: Option<u16>,
        target_id: Option<String>,
        url_hint: Option<String>,
    },
    Direct {
        ws_url: String,
        port: u16,
    },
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

struct Connection {
    stream: ws::WsStream,
    port: u16,
    direct: bool,
    tabs: Vec<PageTarget>,
    active_tab: Option<String>,
    fell_back: bool,
    recover_reason: Option<String>,
}

fn resolve_launch_target(
    port: u16,
    target_id: Option<&str>,
    url_hint: Option<&str>,
) -> Result<(String, Option<String>, bool), IntegrationsError> {
    if let Some(id) = target_id {
        match target::page_ws_url(port, id) {
            Ok(ws_url) => return Ok((ws_url, Some(id.to_owned()), false)),
            Err(target_err) => {
                if let Ok(ws_url) = target::find_page_ws_url(port, url_hint) {
                    let active = list_pages(port)
                        .ok()
                        .and_then(|pages| pages.into_iter().find(|page| page.ws_url == ws_url))
                        .map(|page| page.id);
                    return Ok((ws_url, active, true));
                }
                return Err(format!("page target {id} unavailable: {target_err}").into());
            }
        }
    }
    let ws_url = target::find_page_ws_url(port, url_hint)?;
    let active = list_pages(port)
        .ok()
        .and_then(|pages| pages.into_iter().find(|page| page.ws_url == ws_url))
        .map(|page| page.id);
    Ok((ws_url, active, false))
}

fn connect_endpoint(endpoint: &Endpoint, reconnect: bool) -> Result<Connection, IntegrationsError> {
    match endpoint {
        Endpoint::Direct { ws_url, port } => {
            let stream = ws::connect(ws_url, (*port).max(1))?;
            Ok(Connection {
                stream,
                port: *port,
                direct: true,
                tabs: Vec::new(),
                active_tab: None,
                fell_back: false,
                recover_reason: reconnect.then(|| "connection restored".to_owned()),
            })
        }
        Endpoint::Launch {
            workspace,
            data_dir,
            previous_port,
            target_id,
            url_hint,
        } => {
            let profile = launch_browser(workspace, data_dir, url_hint.as_deref())?;
            let mut port = profile.port;
            let (ws_url, active_tab, fell_back) =
                match resolve_launch_target(port, target_id.as_deref(), url_hint.as_deref()) {
                    Ok(resolved) => resolved,
                    Err(err) => {
                        if endpoint_alive(port) {
                            return Err(err);
                        }
                        let relaunched = launch_browser(workspace, data_dir, url_hint.as_deref())?;
                        port = relaunched.port;
                        resolve_launch_target(port, target_id.as_deref(), url_hint.as_deref())
                            .map_err(|retry_err| {
                                format!("browser connection failed after restart: {retry_err}")
                            })?
                    }
                };
            let stream = ws::connect(&ws_url, port)?;
            let tabs = list_pages(port).unwrap_or_default();
            let recover_reason = if reconnect {
                Some("connection restored".to_owned())
            } else {
                previous_port
                    .filter(|previous| *previous != port)
                    .map(|previous| format!("port {previous} stopped answering"))
            };
            Ok(Connection {
                stream,
                port,
                direct: false,
                tabs,
                active_tab,
                fell_back,
                recover_reason,
            })
        }
    }
}

fn worker_loop(
    endpoint: &Endpoint,
    initial_viewport: (f32, f32),
    shared: Arc<LiveShared>,
    commands: Receiver<LiveCommand>,
    stopped: Arc<AtomicBool>,
) {
    let mut viewport = initial_viewport;
    let mut pending_navigate: Option<String> = None;
    let mut attempts: u32 = 0;
    let mut backoff = RECONNECT_MIN;
    while !stopped.load(Ordering::Relaxed) {
        match connect_endpoint(endpoint, attempts > 0) {
            Ok(mut connection) => {
                let status = match &connection.recover_reason {
                    Some(reason) => BrowserStatus::Recovered {
                        port: connection.port,
                        reason: reason.clone(),
                    },
                    None => BrowserStatus::Connected {
                        port: connection.port,
                    },
                };
                let port = connection.port;
                let fell_back = connection.fell_back;
                let tabs = std::mem::take(&mut connection.tabs);
                let active_tab = connection.active_tab.take();
                let direct = connection.direct;
                shared.update(|snapshot| {
                    snapshot.status = status.clone();
                    snapshot.fell_back = fell_back;
                    snapshot.tabs = tabs;
                    snapshot.active_tab = active_tab;
                    snapshot.reconnect_count = attempts;
                    snapshot.loading = false;
                    snapshot.notice = None;
                    snapshot.preedit.clear();
                    snapshot.device = None;
                });
                let mut session = Session {
                    stream: connection.stream,
                    next_id: 1,
                    pending: HashMap::new(),
                    log: EventLog::default(),
                    shared: Arc::clone(&shared),
                    stopped: Arc::clone(&stopped),
                    port,
                    direct,
                    viewport,
                    device: None,
                    original_ua: None,
                    main_frame: None,
                    agent_cursor_seq: 0,
                };
                let bootstrap = session
                    .bootstrap()
                    .and_then(|()| {
                        if let Some(url) = pending_navigate.take() {
                            session.command(LiveCommand::Navigate(url))?;
                        }
                        Ok(())
                    })
                    .and_then(|()| session.run(&commands));
                let reason = match bootstrap {
                    Ok(()) => None,
                    Err(err) => Some(err.to_string()),
                };
                if stopped.load(Ordering::Relaxed) {
                    break;
                }
                attempts = attempts.saturating_add(1);
                let reason = reason.unwrap_or_else(|| "connection closed".to_owned());
                shared.update(|snapshot| {
                    snapshot.status = BrowserStatus::Disconnected {
                        port: Some(port),
                        reason: reason.clone(),
                    };
                    snapshot.loading = false;
                    snapshot.progress = 0.0;
                    snapshot.notice =
                        Some(format!("Browser disconnected ({reason}); reconnecting"));
                });
            }
            Err(err) => {
                attempts = attempts.saturating_add(1);
                let reason = err.to_string();
                shared.update(|snapshot| {
                    snapshot.status = match &endpoint {
                        Endpoint::Launch { previous_port, .. } => match previous_port {
                            Some(port) => BrowserStatus::Disconnected {
                                port: Some(*port),
                                reason: reason.clone(),
                            },
                            None => BrowserStatus::Unavailable {
                                reason: reason.clone(),
                            },
                        },
                        Endpoint::Direct { port, .. } => BrowserStatus::Disconnected {
                            port: Some(*port),
                            reason: reason.clone(),
                        },
                    };
                    snapshot.loading = false;
                    snapshot.progress = 0.0;
                    snapshot.notice = Some(format!("Browser unavailable ({reason}); retrying"));
                });
            }
        }
        // Wait out the backoff while still accepting resize/shutdown commands.
        let deadline = Instant::now() + backoff;
        while Instant::now() < deadline && !stopped.load(Ordering::Relaxed) {
            let slice = deadline
                .saturating_duration_since(Instant::now())
                .min(Duration::from_millis(20));
            std::thread::sleep(slice);
            loop {
                match commands.try_recv() {
                    Ok(LiveCommand::Shutdown) => return,
                    Ok(LiveCommand::Resize { width, height }) => {
                        viewport = (width.max(80.0), height.max(80.0));
                    }
                    Ok(LiveCommand::Navigate(url)) => pending_navigate = Some(url),
                    Ok(_) => {}
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return,
                }
            }
        }
        backoff = (backoff * 2).min(RECONNECT_MAX);
    }
}

enum PendingCall {
    Navigate,
    BackHistory,
    ForwardHistory,
    StateQuery,
    Find,
    Title,
    UserAgent,
}

#[derive(Deserialize)]
struct Incoming {
    id: Option<u64>,
    error: Option<ProtocolError>,
    result: Option<Value>,
    method: Option<String>,
    params: Option<Value>,
}

#[derive(Deserialize)]
struct ProtocolError {
    message: Option<String>,
}

struct Session {
    stream: ws::WsStream,
    next_id: u64,
    pending: HashMap<u64, (PendingCall, Instant)>,
    log: EventLog,
    shared: Arc<LiveShared>,
    stopped: Arc<AtomicBool>,
    port: u16,
    direct: bool,
    viewport: (f32, f32),
    device: Option<&'static str>,
    original_ua: Option<String>,
    main_frame: Option<String>,
    agent_cursor_seq: u64,
}

fn cap_title(title: &str) -> String {
    if title.chars().count() <= MAX_LIVE_TITLE_CHARS {
        return title.to_owned();
    }
    let mut out: String = title.chars().take(MAX_LIVE_TITLE_CHARS).collect();
    out.push('…');
    out
}

fn origin_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    (!authority.is_empty()).then(|| format!("{scheme}://{authority}"))
}

fn css_modifiers(modifiers: u32) -> u32 {
    modifiers & 0x0f
}

impl Session {
    fn send(&mut self, method: &str, params: Value) -> Result<u64, IntegrationsError> {
        let id = self.next_id;
        self.next_id = id.wrapping_add(1);
        let request = json!({"id": id, "method": method, "params": params}).to_string();
        ws::send_text(&mut self.stream, &request)
            .map_err(|err| format!("CDP send failed for {method}: {err}"))?;
        Ok(id)
    }

    fn send_pending(
        &mut self,
        method: &str,
        params: Value,
        call: PendingCall,
    ) -> Result<(), IntegrationsError> {
        if self.pending.len() >= MAX_PENDING
            && let Some(oldest) = self
                .pending
                .iter()
                .min_by_key(|(_, (_, at))| *at)
                .map(|(id, _)| *id)
        {
            self.pending.remove(&oldest);
        }
        let id = self.send(method, params)?;
        self.pending.insert(id, (call, Instant::now()));
        Ok(())
    }

    fn fire(&mut self, method: &str, params: Value) -> Result<(), IntegrationsError> {
        let _ = self.send(method, params)?;
        Ok(())
    }

    fn bootstrap(&mut self) -> Result<(), IntegrationsError> {
        for domain in ["Page", "Runtime", "Log", "Network"] {
            self.fire(&format!("{domain}.enable"), json!({}))?;
        }
        self.fire("Runtime.addBinding", json!({"name": CURSOR_BINDING}))?;
        self.fire("Runtime.addBinding", json!({"name": TITLE_BINDING}))?;
        self.fire(
            "Page.addScriptToEvaluateOnNewDocument",
            json!({"source": OBSERVER_JS}),
        )?;
        self.fire(
            "Runtime.evaluate",
            json!({"expression": OBSERVER_JS, "returnByValue": true}),
        )?;
        self.send_pending(
            "Runtime.evaluate",
            json!({"expression": "navigator.userAgent", "returnByValue": true}),
            PendingCall::UserAgent,
        )?;
        self.fire("Page.setDownloadBehavior", json!({"behavior": "default"}))?;
        self.apply_viewport()?;
        self.query_state()?;
        Ok(())
    }

    fn query_state(&mut self) -> Result<(), IntegrationsError> {
        self.send_pending(
            "Page.getNavigationHistory",
            json!({}),
            PendingCall::StateQuery,
        )?;
        self.send_pending(
            "Runtime.evaluate",
            json!({"expression": "document.title", "returnByValue": true}),
            PendingCall::Title,
        )
    }

    fn apply_viewport(&mut self) -> Result<(), IntegrationsError> {
        let (width, height) = (
            self.viewport.0.max(80.0).round(),
            self.viewport.1.max(80.0).round(),
        );
        let (frame_w, frame_h) = match self.device {
            Some(id) => match device_preset(id) {
                Some(preset) => (preset.width as f32, preset.height as f32),
                None => (width, height),
            },
            None => {
                self.fire(
                    "Emulation.setDeviceMetricsOverride",
                    json!({
                        "width": width as u32,
                        "height": height as u32,
                        "deviceScaleFactor": 1.0,
                        "mobile": false,
                        "screenWidth": width as u32,
                        "screenHeight": height as u32,
                    }),
                )?;
                (width, height)
            }
        };
        self.start_screencast(frame_w, frame_h)
    }

    fn start_screencast(&mut self, frame_w: f32, frame_h: f32) -> Result<(), IntegrationsError> {
        self.fire(
            "Page.startScreencast",
            json!({
                "format": SCREENCAST_FORMAT,
                "quality": SCREENCAST_QUALITY,
                "maxWidth": frame_w.max(80.0) as u32,
                "maxHeight": frame_h.max(80.0) as u32,
                "everyNthFrame": 1,
            }),
        )
    }

    fn run(&mut self, commands: &Receiver<LiveCommand>) -> Result<(), IntegrationsError> {
        loop {
            self.sync_agent_cursor();
            if self.stopped.load(Ordering::Relaxed) {
                let _ = self.fire("Page.stopScreencast", json!({}));
                return Ok(());
            }
            let mut drained = 0usize;
            loop {
                match commands.try_recv() {
                    Ok(LiveCommand::Shutdown) => {
                        let _ = self.fire("Page.stopScreencast", json!({}));
                        return Ok(());
                    }
                    Ok(command) => {
                        self.command(command)?;
                        drained += 1;
                        if drained >= 64 {
                            break;
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return Ok(()),
                }
            }
            match ws::read_message_timeout(&mut self.stream, READ_SLICE) {
                Ok(Some(data)) => self.handle_message(&data)?,
                Ok(None) => {}
                Err(err) => return Err(err),
            }
            let now = Instant::now();
            self.pending
                .retain(|_, (_, at)| now.duration_since(*at) < PENDING_TTL);
        }
    }

    /// Copy a changed agent cursor position into the shared snapshot for the pane overlay.
    fn sync_agent_cursor(&mut self) {
        let Some(cursor) = super::agent::current_agent_cursor() else {
            return;
        };
        if cursor.seq == self.agent_cursor_seq {
            return;
        }
        self.agent_cursor_seq = cursor.seq;
        self.shared.update(|snapshot| {
            snapshot.agent_cursor = Some(cursor);
        });
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one flat dispatch over the small CDP command set reads clearly"
    )]
    fn command(&mut self, command: LiveCommand) -> Result<(), IntegrationsError> {
        match command {
            LiveCommand::Navigate(url) => {
                self.send_pending("Page.navigate", json!({"url": url}), PendingCall::Navigate)?;
                self.shared.update(|snapshot| {
                    snapshot.url.clone_from(&url);
                    snapshot.loading = true;
                    snapshot.progress = PROGRESS_STARTED;
                    snapshot.notice = Some(format!("Loading {url}"));
                });
            }
            LiveCommand::Back => {
                self.send_pending(
                    "Page.getNavigationHistory",
                    json!({}),
                    PendingCall::BackHistory,
                )?;
            }
            LiveCommand::Forward => {
                self.send_pending(
                    "Page.getNavigationHistory",
                    json!({}),
                    PendingCall::ForwardHistory,
                )?;
            }
            LiveCommand::Reload { ignore_cache } => {
                self.fire("Page.reload", json!({"ignoreCache": ignore_cache}))?;
                self.shared.update(|snapshot| {
                    snapshot.loading = true;
                    snapshot.progress = PROGRESS_STARTED;
                });
            }
            LiveCommand::Stop => {
                self.fire("Page.stopLoading", json!({}))?;
                self.shared.update(|snapshot| {
                    snapshot.loading = false;
                    snapshot.progress = PROGRESS_COMPLETE;
                });
            }
            LiveCommand::Resize { width, height } => {
                let next = (width.max(80.0), height.max(80.0));
                let changed = (next.0 - self.viewport.0).abs() >= 0.5
                    || (next.1 - self.viewport.1).abs() >= 0.5;
                self.viewport = next;
                if changed {
                    self.apply_viewport()?;
                }
            }
            LiveCommand::MouseMove { x, y } => {
                self.fire(
                    "Input.dispatchMouseEvent",
                    json!({"type": "mouseMoved", "x": x, "y": y, "button": "none", "buttons": 0}),
                )?;
            }
            LiveCommand::MouseButton {
                x,
                y,
                button,
                down,
                click_count,
                modifiers,
            } => {
                let buttons = if down { button.mask() } else { 0 };
                self.fire(
                    "Input.dispatchMouseEvent",
                    json!({
                        "type": if down { "mousePressed" } else { "mouseReleased" },
                        "x": x,
                        "y": y,
                        "button": button.cdp(),
                        "buttons": buttons,
                        "clickCount": click_count.max(1),
                        "modifiers": css_modifiers(modifiers),
                    }),
                )?;
            }
            LiveCommand::MouseWheel {
                x,
                y,
                delta_x,
                delta_y,
                modifiers,
            } => {
                self.fire(
                    "Input.dispatchMouseEvent",
                    json!({
                        "type": "mouseWheel",
                        "x": x,
                        "y": y,
                        "deltaX": delta_x,
                        "deltaY": delta_y,
                        "modifiers": css_modifiers(modifiers),
                    }),
                )?;
            }
            LiveCommand::Key(key) => {
                let base = json!({
                    "key": key.key,
                    "code": key.code,
                    "windowsVirtualKeyCode": key.key_code,
                    "nativeVirtualKeyCode": key.key_code,
                    "modifiers": css_modifiers(key.modifiers),
                });
                let mut down = base.clone();
                down["type"] = json!("keyDown");
                if let Some(text) = &key.text {
                    down["text"] = json!(text);
                    down["unmodifiedText"] = json!(text);
                }
                self.fire("Input.dispatchKeyEvent", down)?;
                let mut up = base;
                up["type"] = json!("keyUp");
                self.fire("Input.dispatchKeyEvent", up)?;
            }
            LiveCommand::InsertText(text) => {
                let had_preedit = self.shared.update(|snapshot| {
                    let had = !snapshot.preedit.is_empty();
                    snapshot.preedit.clear();
                    had
                });
                if had_preedit {
                    self.fire(
                        "Input.imeSetComposition",
                        json!({"text": "", "selectionStart": 0, "selectionEnd": 0}),
                    )?;
                }
                self.fire("Input.insertText", json!({"text": text}))?;
            }
            LiveCommand::ImeComposition(text) => {
                let len = text.encode_utf16().count();
                self.shared.update(|snapshot| {
                    snapshot.preedit.clone_from(&text);
                });
                self.fire(
                    "Input.imeSetComposition",
                    json!({
                        "text": text,
                        "selectionStart": len,
                        "selectionEnd": len,
                    }),
                )?;
            }
            LiveCommand::Find {
                query,
                direction,
                case_sensitive,
            } => {
                if query.is_empty() {
                    self.shared.update(|snapshot| {
                        snapshot.find = Some(FindResult {
                            matches: 0,
                            index: None,
                        });
                    });
                    return Ok(());
                }
                let options = json!({
                    "query": query,
                    "direction": direction.as_str(),
                    "caseSensitive": case_sensitive,
                });
                let expression = format!("({FIND_JS})({options})");
                self.send_pending(
                    "Runtime.evaluate",
                    json!({"expression": expression, "returnByValue": true, "awaitPromise": true}),
                    PendingCall::Find,
                )?;
            }
            LiveCommand::ClearFind => {
                let expression = format!("({CLEAR_FIND_JS})()");
                self.fire(
                    "Runtime.evaluate",
                    json!({"expression": expression, "returnByValue": true}),
                )?;
            }
            LiveCommand::Emulate(requested) => self.emulate(requested.as_deref())?,
            LiveCommand::ClearData(kind) => self.clear_data(kind)?,
            LiveCommand::ImportCookies(cookies) => {
                if !cookies.is_empty() {
                    self.fire(
                        "Network.setCookies",
                        super::cookies::set_cookies_params(&cookies),
                    )?;
                }
            }
            LiveCommand::RefreshTabs => self.refresh_tabs(),
            LiveCommand::ClearLogs => {
                self.log.clear();
                self.shared.update(|snapshot| {
                    snapshot.console.clear();
                    snapshot.network.clear();
                });
            }
            LiveCommand::DismissDownloads => {
                self.shared.update(|snapshot| {
                    snapshot.downloads.clear();
                    if snapshot
                        .notice
                        .as_deref()
                        .is_some_and(|notice| notice.starts_with("Download"))
                    {
                        snapshot.notice = None;
                    }
                });
            }
            LiveCommand::Shutdown => {}
        }
        Ok(())
    }

    fn emulate(&mut self, requested: Option<&str>) -> Result<(), IntegrationsError> {
        match requested {
            None | Some("") | Some("off") | Some("none") => {
                self.fire("Emulation.clearDeviceMetricsOverride", json!({}))?;
                self.fire(
                    "Emulation.setTouchEmulationEnabled",
                    json!({"enabled": false}),
                )?;
                if let Some(ua) = self.original_ua.clone() {
                    self.fire("Emulation.setUserAgentOverride", json!({"userAgent": ua}))?;
                }
                self.device = None;
                self.shared.update(|snapshot| {
                    snapshot.device = None;
                });
                self.apply_viewport()?;
            }
            Some(id) => {
                let Some(preset) = find_device_preset(id) else {
                    return Ok(());
                };
                if self.original_ua.is_none() {
                    self.send_pending(
                        "Runtime.evaluate",
                        json!({"expression": "navigator.userAgent", "returnByValue": true}),
                        PendingCall::UserAgent,
                    )?;
                }
                self.fire(
                    "Emulation.setDeviceMetricsOverride",
                    json!({
                        "width": preset.width,
                        "height": preset.height,
                        "deviceScaleFactor": preset.device_scale_factor,
                        "mobile": preset.mobile,
                        "screenWidth": preset.width,
                        "screenHeight": preset.height,
                    }),
                )?;
                self.fire(
                    "Emulation.setTouchEmulationEnabled",
                    json!({"enabled": preset.mobile}),
                )?;
                self.fire(
                    "Emulation.setUserAgentOverride",
                    json!({"userAgent": preset.user_agent, "acceptLanguage": "en-US,en;q=0.9"}),
                )?;
                self.device = Some(preset.id);
                self.shared.update(|snapshot| {
                    snapshot.device = Some(preset.id.to_owned());
                });
                self.start_screencast(preset.width as f32, preset.height as f32)?;
            }
        }
        Ok(())
    }

    fn clear_data(&mut self, kind: super::cdp::ClearKind) -> Result<(), IntegrationsError> {
        use super::cdp::ClearKind;
        if matches!(kind, ClearKind::Cookies | ClearKind::All) {
            self.fire("Network.clearBrowserCookies", json!({}))?;
        }
        if matches!(kind, ClearKind::Cache | ClearKind::All) {
            self.fire("Network.clearBrowserCache", json!({}))?;
        }
        if matches!(kind, ClearKind::Storage | ClearKind::All) {
            self.fire(
                "Runtime.evaluate",
                json!({
                    "expression": "(() => { try { localStorage.clear(); sessionStorage.clear(); } catch (e) {} return true; })()",
                    "returnByValue": true,
                }),
            )?;
            let url = self.shared.snapshot().url;
            if let Some(origin) = origin_of(&url) {
                self.fire(
                    "Storage.clearDataForOrigin",
                    json!({"origin": origin, "storageTypes": "all"}),
                )?;
            }
        }
        Ok(())
    }

    fn refresh_tabs(&mut self) {
        if self.direct || self.port == 0 {
            return;
        }
        let Ok(tabs) = list_pages(self.port) else {
            return;
        };
        self.shared.update(|snapshot| {
            let keep = snapshot
                .active_tab
                .as_deref()
                .filter(|id| tabs.iter().any(|tab| tab.id == *id))
                .map(str::to_owned);
            snapshot.active_tab = keep.or_else(|| {
                tabs.iter()
                    .find(|tab| !tab.url.starts_with("devtools://"))
                    .or_else(|| tabs.first())
                    .map(|tab| tab.id.clone())
            });
            snapshot.tabs = tabs;
        });
    }

    fn handle_message(&mut self, data: &[u8]) -> Result<(), IntegrationsError> {
        let message: Incoming = match serde_json::from_slice(data) {
            Ok(message) => message,
            Err(err) => return Err(format!("invalid CDP JSON response: {err}").into()),
        };
        if let Some(id) = message.id {
            if let Some((call, _)) = self.pending.remove(&id) {
                self.handle_response(call, message.error, message.result.unwrap_or(Value::Null))?;
            }
            return Ok(());
        }
        if let Some(method) = message.method {
            self.handle_event(&method, message.params.unwrap_or(Value::Null))?;
        }
        Ok(())
    }

    fn handle_response(
        &mut self,
        call: PendingCall,
        error: Option<ProtocolError>,
        result: Value,
    ) -> Result<(), IntegrationsError> {
        let error_text = error.and_then(|err| err.message);
        match call {
            PendingCall::Navigate => {
                if let Some(detail) = error_text {
                    self.shared.update(|snapshot| {
                        snapshot.loading = false;
                        snapshot.progress = 0.0;
                        snapshot.notice = Some(format!("Navigation failed: {detail}"));
                    });
                } else if let Some(detail) = result.get("errorText").and_then(Value::as_str)
                    && !detail.is_empty()
                {
                    self.shared.update(|snapshot| {
                        snapshot.loading = false;
                        snapshot.progress = 0.0;
                        snapshot.notice = Some(format!("Navigation failed: {detail}"));
                    });
                }
            }
            PendingCall::StateQuery | PendingCall::BackHistory | PendingCall::ForwardHistory => {
                if error_text.is_some() {
                    return Ok(());
                }
                let Ok(history) = serde_json::from_value::<NavigationHistory>(result) else {
                    return Ok(());
                };
                let current = usize::try_from(history.current_index)
                    .ok()
                    .and_then(|index| history.entries.get(index))
                    .cloned();
                let can_back = history.current_index > 0
                    && !history.entries.is_empty()
                    && usize::try_from(history.current_index - 1)
                        .is_ok_and(|i| i < history.entries.len());
                let can_forward = usize::try_from(history.current_index)
                    .ok()
                    .is_some_and(|index| index + 1 < history.entries.len());
                match call {
                    PendingCall::BackHistory => {
                        let target: Option<&HistoryEntry> = history
                            .current_index
                            .checked_sub(1)
                            .and_then(|index| usize::try_from(index).ok())
                            .and_then(|index| history.entries.get(index));
                        match target {
                            Some(entry) => {
                                let id = entry.id;
                                self.fire("Page.navigateToHistoryEntry", json!({"entryId": id}))?;
                                self.shared.update(|snapshot| {
                                    snapshot.loading = true;
                                    snapshot.progress = PROGRESS_STARTED;
                                    snapshot.notice = Some("Went back".to_owned());
                                });
                            }
                            None => {
                                self.shared.update(|snapshot| {
                                    snapshot.notice =
                                        Some("Already at first history entry".to_owned());
                                });
                            }
                        }
                    }
                    PendingCall::ForwardHistory => {
                        let next_index = history.current_index.saturating_add(1);
                        let target = usize::try_from(next_index)
                            .ok()
                            .and_then(|index| history.entries.get(index));
                        match target {
                            Some(entry) => {
                                let id = entry.id;
                                self.fire("Page.navigateToHistoryEntry", json!({"entryId": id}))?;
                                self.shared.update(|snapshot| {
                                    snapshot.loading = true;
                                    snapshot.progress = PROGRESS_STARTED;
                                    snapshot.notice = Some("Went forward".to_owned());
                                });
                            }
                            None => {
                                self.shared.update(|snapshot| {
                                    snapshot.notice =
                                        Some("Already at latest history entry".to_owned());
                                });
                            }
                        }
                    }
                    _ => {}
                }
                self.shared.update(|snapshot| {
                    snapshot.can_back = can_back;
                    snapshot.can_forward = can_forward;
                    if let Some(entry) = current {
                        if !entry.url.is_empty() {
                            snapshot.url = entry.url;
                        }
                        if !entry.title.trim().is_empty() && snapshot.title.trim().is_empty() {
                            snapshot.title = cap_title(&entry.title);
                        }
                    }
                });
            }
            PendingCall::Find => {
                if let Some(detail) = error_text {
                    self.shared.update(|snapshot| {
                        snapshot.notice = Some(format!("Find failed: {detail}"));
                    });
                    return Ok(());
                }
                let text = result
                    .get("result")
                    .and_then(|remote| remote.get("value"))
                    .and_then(Value::as_str);
                if let Some(text) = text
                    && let Ok(found) = serde_json::from_str::<FindResult>(text)
                {
                    self.shared.update(|snapshot| {
                        snapshot.find = Some(found.clone());
                        snapshot.notice = Some(format!("Find: {} match(es)", found.matches));
                    });
                }
            }
            PendingCall::Title => {
                if let Some(value) = result
                    .get("result")
                    .and_then(|remote| remote.get("value"))
                    .and_then(Value::as_str)
                {
                    let value = value.trim();
                    if !value.is_empty() {
                        let value = cap_title(value);
                        self.shared.update(|snapshot| snapshot.title = value);
                    }
                }
            }
            PendingCall::UserAgent => {
                if self.original_ua.is_none()
                    && let Some(value) = result
                        .get("result")
                        .and_then(|remote| remote.get("value"))
                        .and_then(Value::as_str)
                {
                    self.original_ua = Some(value.to_owned());
                }
            }
        }
        Ok(())
    }

    fn apply_logs(&mut self) {
        let console: Vec<ConsoleEntry> = self.log.console().iter().cloned().collect();
        let network: Vec<NetworkEntry> = self.log.network().iter().cloned().collect();
        self.shared.update(|snapshot| {
            snapshot.console = console;
            snapshot.network = network;
        });
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one flat match over CDP page events, grouped by concern"
    )]
    fn handle_event(&mut self, method: &str, params: Value) -> Result<(), IntegrationsError> {
        let log_event = matches!(
            method,
            "Runtime.consoleAPICalled"
                | "Runtime.exceptionThrown"
                | "Log.entryAdded"
                | "Network.requestWillBeSent"
                | "Network.responseReceived"
                | "Network.loadingFailed"
        );
        if log_event {
            self.log.apply(method, &params);
            self.apply_logs();
        }
        match method {
            "Page.screencastFrame" => {
                let session_id = params.get("sessionId").and_then(Value::as_i64);
                if let Some(session_id) = session_id {
                    self.fire("Page.screencastFrameAck", json!({"sessionId": session_id}))?;
                }
                let Some(data) = params.get("data").and_then(Value::as_str) else {
                    self.shared.note_dropped_frame();
                    return Ok(());
                };
                let max_b64 = MAX_LIVE_FRAME_BYTES / 3 * 4 + 16;
                if data.len() > max_b64 {
                    self.shared.note_dropped_frame();
                    return Ok(());
                }
                match base64_decode(data) {
                    Ok(bytes)
                        if bytes.len() <= MAX_LIVE_FRAME_BYTES && bytes.starts_with(&PNG_MAGIC) =>
                    {
                        self.shared.set_frame(bytes);
                    }
                    _ => self.shared.note_dropped_frame(),
                }
            }
            "Page.frameStartedLoading" => {
                let frame_id = params.get("frameId").and_then(Value::as_str);
                if self.main_frame.is_none() || frame_id == self.main_frame.as_deref() {
                    self.shared.update(|snapshot| {
                        snapshot.loading = true;
                        snapshot.progress = snapshot.progress.max(PROGRESS_STARTED);
                    });
                }
            }
            "Page.frameNavigated" => {
                if let Some(frame) = params.get("frame")
                    && frame.get("parentId").is_none()
                {
                    let url = frame.get("url").and_then(Value::as_str).map(str::to_owned);
                    self.main_frame = frame.get("id").and_then(Value::as_str).map(str::to_owned);
                    self.shared.update(|snapshot| {
                        if let Some(url) = url
                            && !url.is_empty()
                        {
                            snapshot.url = url;
                        }
                        snapshot.loading = true;
                        snapshot.progress = snapshot.progress.max(PROGRESS_NAVIGATED);
                        snapshot.downloads.clear();
                    });
                }
            }
            "Page.navigatedWithinDocument" => {
                if let Some(url) = params.get("url").and_then(Value::as_str) {
                    let url = url.to_owned();
                    self.shared.update(|snapshot| snapshot.url = url);
                }
            }
            "Page.domContentEventFired" => {
                self.shared.update(|snapshot| {
                    snapshot.progress = snapshot.progress.max(PROGRESS_DOM_CONTENT);
                });
            }
            "Page.loadEventFired" | "Page.frameStoppedLoading" => {
                let main_stopped = match method {
                    "Page.loadEventFired" => true,
                    _ => {
                        let frame_id = params.get("frameId").and_then(Value::as_str);
                        self.main_frame.is_none() || frame_id == self.main_frame.as_deref()
                    }
                };
                if main_stopped {
                    self.shared.update(|snapshot| {
                        snapshot.loading = false;
                        snapshot.progress = PROGRESS_COMPLETE;
                    });
                    self.query_state()?;
                }
            }
            "Runtime.bindingCalled" => {
                let name = params
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let payload = params
                    .get("payload")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if name == CURSOR_BINDING {
                    let cursor = PageCursor::from_css(payload);
                    self.shared.update(|snapshot| {
                        if snapshot.cursor != cursor {
                            snapshot.cursor = cursor;
                        }
                    });
                } else if name == TITLE_BINDING {
                    let title = cap_title(payload);
                    self.shared.update(|snapshot| {
                        if snapshot.title != title {
                            snapshot.title = title;
                        }
                    });
                }
            }
            "Page.downloadWillBegin" | "Browser.downloadWillBegin" => {
                let guid = params
                    .get("guid")
                    .and_then(Value::as_str)
                    .unwrap_or("download")
                    .to_owned();
                let filename = params
                    .get("suggestedFilename")
                    .and_then(Value::as_str)
                    .filter(|name| !name.is_empty())
                    .unwrap_or("download")
                    .to_owned();
                let notice = DownloadNotice {
                    guid,
                    filename: filename.clone(),
                    state: DownloadState::InProgress,
                    received_bytes: 0,
                    total_bytes: params.get("totalBytes").and_then(Value::as_u64),
                };
                self.shared.update(|snapshot| {
                    snapshot.downloads.retain(|entry| entry.guid != notice.guid);
                    snapshot.downloads.push(notice);
                    let overflow = snapshot
                        .downloads
                        .len()
                        .saturating_sub(MAX_DOWNLOAD_NOTICES);
                    if overflow > 0 {
                        snapshot.downloads.drain(..overflow);
                    }
                    snapshot.notice = Some(format!("Download started: {filename}"));
                });
            }
            "Page.downloadProgress" | "Browser.downloadProgress" => {
                let guid = params
                    .get("guid")
                    .and_then(Value::as_str)
                    .unwrap_or("download");
                let state = DownloadState::from_cdp(
                    params
                        .get("state")
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                );
                let received = params.get("receivedBytes").and_then(Value::as_u64);
                let total = params
                    .get("totalBytes")
                    .and_then(Value::as_u64)
                    .filter(|total| *total > 0);
                self.shared.update(|snapshot| {
                    let label = if let Some(entry) =
                        snapshot.downloads.iter_mut().find(|e| e.guid == guid)
                    {
                        entry.state = state;
                        if let Some(received) = received {
                            entry.received_bytes = received;
                        }
                        if total.is_some() {
                            entry.total_bytes = total;
                        }
                        entry.label()
                    } else {
                        let entry = DownloadNotice {
                            guid: guid.to_owned(),
                            filename: "download".to_owned(),
                            state,
                            received_bytes: received.unwrap_or(0),
                            total_bytes: total,
                        };
                        let label = entry.label();
                        snapshot.downloads.push(entry);
                        label
                    };
                    snapshot.notice = Some(label);
                });
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_cursors_map_to_host_kinds() {
        assert_eq!(PageCursor::from_css("pointer"), PageCursor::Pointer);
        assert_eq!(PageCursor::from_css(" text "), PageCursor::Text);
        assert_eq!(PageCursor::from_css("crosshair"), PageCursor::Crosshair);
        assert_eq!(
            PageCursor::from_css("ew-resize"),
            PageCursor::ResizeHorizontal
        );
        assert_eq!(
            PageCursor::from_css("ns-resize"),
            PageCursor::ResizeVertical
        );
        assert_eq!(PageCursor::from_css("not-allowed"), PageCursor::NotAllowed);
        assert_eq!(PageCursor::from_css("auto, pointer"), PageCursor::Default);
        assert_eq!(PageCursor::from_css("weird"), PageCursor::Default);
        assert_eq!(PageCursor::Pointer.role(), "link");
        assert_eq!(PageCursor::Text.role(), "text");
    }

    #[test]
    fn snapshot_revision_bumps_only_on_state_edits() {
        let shared = LiveShared::new();
        assert_eq!(shared.revision(), 0);
        shared.update(|snapshot| {
            snapshot.title = "A".to_owned();
        });
        assert_eq!(shared.revision(), 1);
        shared.set_frame(vec![0x89, b'P', b'N', b'G']);
        assert_eq!(shared.frame_seq(), Some(1));
        assert_eq!(shared.revision(), 1, "frames do not bump snapshot revision");
        let (seq, bytes) = shared.live_frame().expect("frame");
        assert_eq!(seq, 1);
        assert_eq!(bytes.as_ref(), &[0x89, b'P', b'N', b'G']);
        // A consumed frame may be replaced without counting a drop.
        shared.set_frame(vec![1, 2, 3]);
        assert_eq!(shared.snapshot().dropped_frames, 0);
        // Replacing an unconsumed frame counts one drop.
        shared.set_frame(vec![4, 5, 6]);
        assert_eq!(shared.snapshot().dropped_frames, 1);
        assert_eq!(shared.pending_frame_len(), Some(3));
    }

    #[test]
    fn download_notice_labels_cover_states() {
        let mut notice = DownloadNotice {
            guid: "g".into(),
            filename: "report.pdf".into(),
            state: DownloadState::InProgress,
            received_bytes: 25,
            total_bytes: Some(100),
        };
        assert_eq!(notice.label(), "Downloading report.pdf · 25%");
        notice.total_bytes = None;
        assert_eq!(notice.label(), "Downloading report.pdf");
        notice.state = DownloadState::Completed;
        assert_eq!(notice.label(), "Downloaded report.pdf");
        notice.state = DownloadState::Canceled;
        assert_eq!(notice.label(), "Download canceled: report.pdf");
    }

    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};

    use crate::codec::base64_encode;

    fn wait_until(label: &str, timeout: Duration, mut condition: impl FnMut() -> bool) {
        let deadline = Instant::now() + timeout;
        loop {
            if condition() {
                return;
            }
            assert!(Instant::now() < deadline, "timed out waiting for {label}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn handshake(stream: &mut TcpStream) -> Result<(), String> {
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            match stream.read(&mut byte) {
                Ok(1) => head.push(byte[0]),
                _ => return Err("handshake read failed".to_owned()),
            }
        }
        let text = String::from_utf8_lossy(&head);
        let key = text
            .split("\r\n")
            .find_map(|line| line.strip_prefix("Sec-WebSocket-Key: "))
            .unwrap_or_default()
            .trim();
        let accept = ws::accept_key(key);
        let response = format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
        );
        stream
            .write_all(response.as_bytes())
            .map_err(|err| err.to_string())?;
        stream.flush().map_err(|err| err.to_string())
    }

    fn send_json(stream: &mut TcpStream, value: &Value) -> Result<(), String> {
        let payload = value.to_string();
        stream
            .write_all(&ws::test_support::server_text_frame(payload.as_bytes()))
            .map_err(|err| err.to_string())
    }

    fn event(stream: &mut TcpStream, method: &str, params: Value) -> Result<(), String> {
        send_json(stream, &json!({"method": method, "params": params}))
    }

    /// Fake CDP page target: answers commands, sends page events after
    /// `Page.startScreencast`, and can drop its first socket to test reconnect.
    struct FakeCdp {
        port: u16,
        received: Arc<Mutex<Vec<(String, Value)>>>,
        stop: Arc<AtomicBool>,
        join: Option<JoinHandle<()>>,
    }

    impl FakeCdp {
        fn start(drop_first: bool) -> Result<Self, String> {
            let listener = TcpListener::bind("127.0.0.1:0").map_err(|err| err.to_string())?;
            let port = listener.local_addr().map_err(|err| err.to_string())?.port();
            let _ = listener.set_nonblocking(true);
            let received = Arc::new(Mutex::new(Vec::new()));
            let stop = Arc::new(AtomicBool::new(false));
            let received_thread = Arc::clone(&received);
            let stop_thread = Arc::clone(&stop);
            let join = std::thread::spawn(move || {
                let mut first_dropped = false;
                let mut streams: Vec<TcpStream> = Vec::new();
                while !stop_thread.load(Ordering::Relaxed) {
                    if let Ok((stream, _)) = listener.accept() {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_millis(40)));
                        let mut stream = stream;
                        if handshake(&mut stream).is_ok() {
                            streams.push(stream);
                        }
                        continue;
                    }
                    let mut alive = Vec::new();
                    for mut stream in streams {
                        if matches!(
                            Self::pump(
                                &mut stream,
                                &received_thread,
                                drop_first,
                                &mut first_dropped,
                            ),
                            Ok(true)
                        ) {
                            alive.push(stream);
                        }
                    }
                    streams = alive;
                    std::thread::sleep(Duration::from_millis(4));
                }
            });
            Ok(Self {
                port,
                received,
                stop,
                join: Some(join),
            })
        }

        fn pump(
            stream: &mut TcpStream,
            received: &Arc<Mutex<Vec<(String, Value)>>>,
            drop_first: bool,
            first_dropped: &mut bool,
        ) -> Result<bool, String> {
            let frame = ws::test_support::read_client_frame(stream);
            let (_, payload) = match frame {
                Ok(frame) => frame,
                Err(err) => {
                    if err.contains("timed out")
                        || err.contains("WouldBlock")
                        || err.contains("Resource temporarily unavailable")
                    {
                        return Ok(true);
                    }
                    return Ok(false);
                }
            };
            let Ok(message) = serde_json::from_slice::<Value>(&payload) else {
                return Ok(true);
            };
            let Some(method) = message.get("method").and_then(Value::as_str) else {
                return Ok(true);
            };
            let params = message.get("params").cloned().unwrap_or(Value::Null);
            received
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push((method.to_owned(), params));
            if let Some(id) = message.get("id").and_then(Value::as_u64) {
                let result = match method {
                    "Page.getNavigationHistory" => json!({
                        "currentIndex": 1,
                        "entries": [
                            {"id": 1, "url": "about:blank", "title": "Blank"},
                            {"id": 2, "url": "http://127.0.0.1/fake", "title": "Fake Page"}
                        ]
                    }),
                    "Runtime.evaluate" => {
                        let expression = message
                            .pointer("/params/expression")
                            .and_then(Value::as_str)
                            .unwrap_or_default();
                        let value = if expression.contains("navigator.userAgent") {
                            json!("FakeAgent/1.0")
                        } else if expression.contains("document.title") {
                            json!("Fake Live Title")
                        } else if expression.contains("\"direction\"") {
                            json!("{\"matches\":2,\"index\":0}")
                        } else {
                            json!("")
                        };
                        json!({"result": {"type": "string", "value": value}})
                    }
                    _ => json!({}),
                };
                let _ = send_json(stream, &json!({"id": id, "result": result}));
            }
            if method == "Page.startScreencast" {
                if drop_first && !*first_dropped {
                    *first_dropped = true;
                    // Close the socket to force one reconnect.
                    return Ok(false);
                }
                let frame_bytes = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3, 4];
                let encoded = base64_encode(&frame_bytes);
                event(
                    stream,
                    "Page.screencastFrame",
                    json!({"data": encoded, "sessionId": 10, "metadata": {}}),
                )?;
                event(
                    stream,
                    "Page.screencastFrame",
                    json!({"data": encoded, "sessionId": 11, "metadata": {}}),
                )?;
                event(stream, "Page.frameStartedLoading", json!({"frameId": "F1"}))?;
                event(
                    stream,
                    "Page.frameNavigated",
                    json!({"frame": {"id": "F1", "url": "http://127.0.0.1/fake"}}),
                )?;
                event(stream, "Page.domContentEventFired", json!({"timestamp": 1}))?;
                event(stream, "Page.loadEventFired", json!({"timestamp": 2}))?;
                event(stream, "Page.frameStoppedLoading", json!({"frameId": "F1"}))?;
                event(
                    stream,
                    "Runtime.consoleAPICalled",
                    json!({"type": "log", "args": [{"type": "string", "value": "fake-console"}]}),
                )?;
                event(
                    stream,
                    "Network.requestWillBeSent",
                    json!({"requestId": "r1", "type": "Document", "request": {"method": "GET", "url": "http://127.0.0.1/fake"}}),
                )?;
                event(
                    stream,
                    "Runtime.bindingCalled",
                    json!({"name": CURSOR_BINDING, "payload": "pointer"}),
                )?;
                event(
                    stream,
                    "Runtime.bindingCalled",
                    json!({"name": TITLE_BINDING, "payload": "Fake Live Title"}),
                )?;
                event(
                    stream,
                    "Page.downloadWillBegin",
                    json!({"guid": "d1", "suggestedFilename": "report.pdf"}),
                )?;
                event(
                    stream,
                    "Page.downloadProgress",
                    json!({"guid": "d1", "state": "completed", "receivedBytes": 42, "totalBytes": 42}),
                )?;
            }
            Ok(true)
        }

        fn ws_url(&self) -> String {
            format!("ws://127.0.0.1:{}/devtools/page/T1", self.port)
        }

        fn params(&self, method: &str) -> Vec<Value> {
            self.received
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .iter()
                .filter(|(name, _)| name == method)
                .map(|(_, params)| params.clone())
                .collect()
        }

        fn wait_method(&self, method: &str) -> Value {
            wait_until(method, Duration::from_secs(5), || {
                self.received
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .iter()
                    .any(|(name, _)| name == method)
            });
            self.params(method)
                .into_iter()
                .next()
                .unwrap_or(Value::Null)
        }
    }

    impl Drop for FakeCdp {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(join) = self.join.take() {
                let _ = join.join();
            }
        }
    }

    #[test]
    fn live_bridge_streams_frames_events_and_forwards_input() -> Result<(), String> {
        let server = FakeCdp::start(false)?;
        let live = BrowserLive::start_direct(&server.ws_url(), server.port, 640.0, 480.0);
        let shared = Arc::clone(live.shared());
        wait_until("connected", Duration::from_secs(5), || {
            shared.snapshot().status.port() == Some(server.port)
        });
        let start = server.wait_method("Page.startScreencast");
        assert_eq!(start["format"], "png", "{start}");
        assert_eq!(start["maxWidth"], 640, "{start}");
        assert_eq!(start["maxHeight"], 480, "{start}");

        // Two frames arrived back to back: one pending slot holds the latest,
        // and one unconsumed frame was dropped.
        wait_until("pending frame", Duration::from_secs(5), || {
            shared.pending_frame_len() == Some(12)
        });
        wait_until("frame drop counted", Duration::from_secs(5), || {
            shared.snapshot().dropped_frames >= 1
        });
        let (seq, bytes) = shared.live_frame().ok_or("missing frame")?;
        assert!(seq >= 2, "latest frame seq {seq}");
        assert_eq!(
            bytes.as_ref(),
            &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3, 4]
        );
        wait_until("frame acked", Duration::from_secs(5), || {
            server
                .params("Page.screencastFrameAck")
                .iter()
                .any(|ack| ack["sessionId"] == 10)
        });
        wait_until("second frame acked", Duration::from_secs(5), || {
            server
                .params("Page.screencastFrameAck")
                .iter()
                .any(|ack| ack["sessionId"] == 11)
        });

        wait_until("live snapshot", Duration::from_secs(5), || {
            let snapshot = shared.snapshot();
            snapshot.title == "Fake Live Title"
                && snapshot.cursor == PageCursor::Pointer
                && !snapshot.loading
                && snapshot.progress == 1.0
                && snapshot
                    .console
                    .iter()
                    .any(|entry| entry.text == "fake-console")
                && snapshot
                    .network
                    .iter()
                    .any(|entry| entry.url == "http://127.0.0.1/fake")
                && snapshot.downloads.iter().any(|download| {
                    download.filename == "report.pdf"
                        && download.state == DownloadState::Completed
                        && download.received_bytes == 42
                })
        });

        // Navigation, resize and input commands reach the fake page.
        assert!(live.send(LiveCommand::Navigate("http://127.0.0.1/next".into())));
        assert!(live.send(LiveCommand::Resize {
            width: 800.0,
            height: 600.0
        }));
        assert!(live.send(LiveCommand::MouseMove { x: 12.0, y: 34.0 }));
        assert!(live.send(LiveCommand::MouseButton {
            x: 12.0,
            y: 34.0,
            button: LiveButton::Left,
            down: true,
            click_count: 2,
            modifiers: 8,
        }));
        assert!(live.send(LiveCommand::MouseWheel {
            x: 12.0,
            y: 34.0,
            delta_x: 0.0,
            delta_y: 60.0,
            modifiers: 0,
        }));
        assert!(live.send(LiveCommand::Key(LiveKey {
            key: "a".into(),
            code: "KeyA".into(),
            key_code: 65,
            text: Some("a".into()),
            modifiers: 0,
        })));
        assert!(live.send(LiveCommand::InsertText("한글".into())));
        assert!(live.send(LiveCommand::ImeComposition("ㅎ".into())));
        assert!(live.send(LiveCommand::InsertText("ㅎ".into())));
        assert!(live.send(LiveCommand::Find {
            query: "needle".into(),
            direction: FindDirection::Next,
            case_sensitive: false,
        }));
        assert!(live.send(LiveCommand::ClearFind));

        let navigate = server.wait_method("Page.navigate");
        assert_eq!(navigate["url"], "http://127.0.0.1/next");
        wait_until("resized metrics", Duration::from_secs(5), || {
            server
                .params("Emulation.setDeviceMetricsOverride")
                .iter()
                .any(|metrics| metrics["width"] == 800 && metrics["height"] == 600)
        });
        wait_until("screencast resized", Duration::from_secs(5), || {
            server
                .params("Page.startScreencast")
                .iter()
                .any(|params| params["maxWidth"] == 800 && params["maxHeight"] == 600)
        });
        let moves = server.params("Input.dispatchMouseEvent");
        wait_until("mouse commands", Duration::from_secs(5), || {
            server.params("Input.dispatchMouseEvent").len() >= 3
        });
        let _ = moves;
        let mouse = server.params("Input.dispatchMouseEvent");
        assert!(mouse.iter().any(|event| event["type"] == "mouseMoved"
            && event["x"] == 12.0
            && event["y"] == 34.0));
        assert!(mouse.iter().any(|event| event["type"] == "mousePressed"
            && event["button"] == "left"
            && event["clickCount"] == 2
            && event["modifiers"] == 8));
        assert!(
            mouse
                .iter()
                .any(|event| event["type"] == "mouseWheel" && event["deltaY"] == 60.0)
        );
        wait_until("key events", Duration::from_secs(5), || {
            server.params("Input.dispatchKeyEvent").len() >= 2
        });
        let keys = server.params("Input.dispatchKeyEvent");
        assert!(keys.iter().any(|event| event["type"] == "keyDown"
            && event["key"] == "a"
            && event["text"] == "a"));
        assert!(
            keys.iter()
                .any(|event| event["type"] == "keyUp" && event["key"] == "a")
        );
        let inserted = server.wait_method("Input.insertText");
        assert_eq!(inserted["text"], "한글");
        let ime = server.wait_method("Input.imeSetComposition");
        assert_eq!(ime["text"], "ㅎ");
        wait_until("composition commit", Duration::from_secs(5), || {
            shared.snapshot().preedit.is_empty()
                && server.params("Input.insertText").len() >= 2
                && server
                    .params("Input.imeSetComposition")
                    .iter()
                    .any(|params| params["text"] == "")
        });
        wait_until("find response", Duration::from_secs(5), || {
            shared.snapshot().find
                == Some(FindResult {
                    matches: 2,
                    index: Some(0),
                })
        });
        assert!(
            server
                .params("Runtime.evaluate")
                .iter()
                .any(|params| params["expression"]
                    .as_str()
                    .is_some_and(|expr| expr.contains("lumen-find"))),
            "clear find evaluated"
        );

        live.shutdown();
        Ok(())
    }

    #[test]
    fn live_bridge_reconnects_after_socket_close() -> Result<(), String> {
        let server = FakeCdp::start(true)?;
        let live = BrowserLive::start_direct(&server.ws_url(), server.port, 640.0, 480.0);
        let shared = Arc::clone(live.shared());
        wait_until("recovered", Duration::from_secs(5), || {
            let snapshot = shared.snapshot();
            matches!(snapshot.status, BrowserStatus::Recovered { .. })
                && snapshot.reconnect_count >= 1
        });
        wait_until("second screencast", Duration::from_secs(5), || {
            server.params("Page.startScreencast").len() >= 2
        });
        wait_until("frame after reconnect", Duration::from_secs(5), || {
            shared.snapshot().title == "Fake Live Title"
        });
        live.shutdown();
        Ok(())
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
