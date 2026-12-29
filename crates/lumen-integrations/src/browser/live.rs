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
const CURSOR_BINDING: &str = "__lumenCursorBinding";
const TITLE_BINDING: &str = "__lumenTitleBinding";

/// Script installed on every document to report cursor shape and title changes
/// through CDP runtime bindings.
const OBSERVER_JS: &str = r#"(() => {
  if (window.__lumenObserved) return true;
  window.__lumenObserved = true;
  // Memory Saver keeps a tab the user typed into.
  window.addEventListener('input', (event) => {
    if (event.isTrusted) window.__lumenTyped = true;
  }, true);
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
    /// Where the browser saved the file, when it says.
    pub path: Option<PathBuf>,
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
    /// Ask what sits under a page point (link, image, selection) for the page context menu.
    Probe {
        x: f64,
        y: f64,
    },
    ClearData(super::cdp::ClearKind),
    /// Set imported cookies in the browser (`Network.setCookies`).
    ImportCookies(Vec<super::cookies::ImportedCookie>),
    /// Set the stored cookies, unless this browser already got them since it started: setting
    /// them again would undo what the sites changed meanwhile (a rotated session, a sign-out).
    SeedCookies(Vec<super::cookies::ImportedCookie>),
    RefreshTabs,
    /// Open a tab or window through `Target.createTarget`; `background` keeps the browser's focus
    /// on the current tab.
    OpenTab {
        url: String,
        background: bool,
        new_window: bool,
    },
    /// Close a tab through `Target.closeTarget`.
    CloseTab(String),
    /// Identity pages see (Settings > Browser > Browser identity).
    SetUserAgent(UserAgentMode),
    /// Page zoom in percent (50..=300). The page lays out at its zoomed size.
    SetZoom(u16),
    ClearLogs,
    DismissDownloads,
    /// Answer the prompt currently shown (JS dialog, HTTP auth or file chooser).
    PromptReply(PromptReply),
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
    /// Prompt the page waits on (JS dialog, HTTP auth, file chooser).
    pub prompt: Option<PagePrompt>,
    /// Set while the main frame shows a failed navigation.
    pub load_failure: Option<LoadFailure>,
    /// Latest agent cursor position (arrow, label and click pulse) from browser tools.
    pub agent_cursor: Option<super::agent::AgentCursor>,
    /// The newest window the page opened (`window.open`, `target=_blank`).
    pub popup: Option<PopupOpened>,
    /// Answer to the newest [`LiveCommand::Probe`].
    pub probe: Option<PageProbe>,
    /// The newest tab [`LiveCommand::OpenTab`] created.
    pub opened_tab: Option<TabOpened>,
}

/// A tab the browser opened for [`LiveCommand::OpenTab`]. `seq` grows with every tab so the UI
/// reacts to each once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabOpened {
    pub seq: u64,
    /// Target id of the new tab.
    pub id: String,
    pub background: bool,
}

/// What a page point holds: the target of a right click. `seq` grows with every answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageProbe {
    pub seq: u64,
    /// Absolute `href` of the link under the point.
    pub link: Option<String>,
    /// Source of the image under the point.
    pub image: Option<String>,
    /// Text selected in the page.
    pub selection: String,
    /// The point is in a text field or editable region.
    pub editable: bool,
}

/// Page-side probe: runs in the page and returns a JSON string.
const PROBE_JS: &str = r#"(x, y) => {
  const el = document.elementFromPoint(x, y);
  const closest = (sel) => (el && el.closest ? el.closest(sel) : null);
  const link = closest('a[href]');
  const image = closest('img');
  const editable = !!closest('input, textarea, [contenteditable=""], [contenteditable="true"]');
  const selection = String(window.getSelection ? window.getSelection() : '').slice(0, 100000);
  return JSON.stringify({
    link: link ? link.href : null,
    image: image ? (image.currentSrc || image.src || null) : null,
    selection,
    editable,
  });
}"#;

/// The editing command a Cmd/Ctrl chord stands for in a page.
fn editing_command(key: &LiveKey) -> Option<&'static str> {
    let primary_bit = if cfg!(target_os = "macos") { 4 } else { 2 };
    let primary = key.modifiers & primary_bit != 0 && key.modifiers & 1 == 0;
    if !primary {
        return None;
    }
    let shift = key.modifiers & 8 != 0;
    match key.key.to_ascii_lowercase().as_str() {
        "a" => Some("selectAll"),
        "c" => Some("copy"),
        "x" => Some("cut"),
        "v" if shift => Some("pasteAndMatchStyle"),
        "v" => Some("paste"),
        "z" if shift => Some("redo"),
        "z" => Some("undo"),
        _ => None,
    }
}

/// A window the page asked for. `seq` grows with every popup so the UI reacts to each once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PopupOpened {
    pub seq: u64,
    pub url: String,
    pub user_gesture: bool,
}

/// The popup a `Page.windowOpen` event describes, numbered after `previous`.
#[must_use]
pub fn popup_from_event(params: &Value, previous: Option<&PopupOpened>) -> PopupOpened {
    PopupOpened {
        seq: previous.map_or(1, |popup| popup.seq.saturating_add(1)),
        url: params
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .chars()
            .take(2048)
            .collect(),
        user_gesture: params
            .get("userGesture")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    }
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
            prompt: None,
            popup: None,
            load_failure: None,
            agent_cursor: None,
            probe: None,
            opened_tab: None,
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

/// Paces screencast acknowledgements and remembers when something last happened.
#[derive(Default)]
struct FramePacer {
    /// Frame session id still to acknowledge.
    pending: Option<i64>,
    acked: Option<Instant>,
    active: Option<Instant>,
}

impl FramePacer {
    /// The acknowledgement to send now, if one is due.
    fn due(&mut self, now: Instant) -> Option<i64> {
        if self
            .acked
            .is_some_and(|at| now.duration_since(at) < FRAME_INTERVAL)
        {
            return None;
        }
        let id = self.pending.take()?;
        self.acked = Some(now);
        Some(id)
    }

    /// How long one socket read may block.
    fn read_slice(&self, now: Instant) -> Duration {
        if self.pending.is_some() {
            let waited = self
                .acked
                .map_or(FRAME_INTERVAL, |at| now.duration_since(at));
            FRAME_INTERVAL
                .saturating_sub(waited)
                .clamp(Duration::from_millis(1), READ_SLICE)
        } else if self
            .active
            .is_some_and(|at| now.duration_since(at) < ACTIVE_WINDOW)
        {
            READ_SLICE
        } else {
            IDLE_READ_SLICE
        }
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
    // Identity and zoom outlive one connection: the next session starts with them.
    let mut ua_mode = UserAgentMode::default();
    let mut zoom_percent: u16 = 100;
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
                let profile = match endpoint {
                    Endpoint::Launch {
                        workspace,
                        data_dir,
                        ..
                    } => Some(super::launch::profile_dir(workspace, data_dir)),
                    Endpoint::Direct { .. } => None,
                };
                shared.update(|snapshot| {
                    snapshot.status = status.clone();
                    snapshot.fell_back = fell_back;
                    snapshot.tabs = tabs;
                    snapshot.active_tab = active_tab;
                    snapshot.reconnect_count = attempts;
                    snapshot.loading = false;
                    snapshot.notice = None;
                    snapshot.preedit.clear();
                    snapshot.prompt = None;
                    snapshot.load_failure = None;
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
                    profile,
                    buttons_held: 0,
                    press_clicks: 1,
                    viewport,
                    device: None,
                    original_ua: None,
                    ua_mode: ua_mode.clone(),
                    ua_overridden: false,
                    zoom: zoom_factor(zoom_percent),
                    tab_seq: 0,
                    probe_seq: 0,
                    main_frame: None,
                    agent_cursor_seq: 0,
                    frames: FramePacer::default(),
                    prompts: PromptQueue::default(),
                    document_error: None,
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
                ua_mode = session.ua_mode.clone();
                zoom_percent = session.zoom_percent();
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
                    Ok(LiveCommand::SetUserAgent(mode)) => ua_mode = mode,
                    Ok(LiveCommand::SetZoom(percent)) => zoom_percent = percent,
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
    Probe,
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
    /// Profile folder of the browser Lumen launched.
    profile: Option<PathBuf>,
    /// Mouse buttons down in the page, as a CDP `buttons` mask: a move is a drag while set.
    buttons_held: i32,
    /// Click count of the last press; its release must report the same one.
    press_clicks: u32,
    viewport: (f32, f32),
    device: Option<&'static str>,
    original_ua: Option<String>,
    /// Identity requested by the settings; applied once `original_ua` is known.
    ua_mode: UserAgentMode,
    /// A user agent override is active on the page (identity or device preset).
    ua_overridden: bool,
    /// Page zoom factor (1.0 = 100%).
    zoom: f64,
    tab_seq: u64,
    probe_seq: u64,
    main_frame: Option<String>,
    frames: FramePacer,
    agent_cursor_seq: u64,
    prompts: PromptQueue,
    /// Last failed document request, used to explain the next error page.
    document_error: Option<String>,
}

/// Zoom factor of a percentage, kept in the range the browser panel offers.
fn zoom_factor(percent: u16) -> f64 {
    f64::from(percent.clamp(50, 300)) / 100.0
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
        // Without these the page parks forever on HTTP auth and file inputs.
        self.fire(
            "Fetch.enable",
            json!({
                "handleAuthRequests": true,
                "patterns": [{"urlPattern": "*", "requestStage": "Request"}],
            }),
        )?;
        self.fire(
            "Page.setInterceptFileChooserDialog",
            json!({"enabled": true}),
        )?;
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
                // Zoom shrinks the CSS viewport and raises the pixel ratio by the same factor,
                // so the screencast keeps the pane's size while the page lays out zoomed.
                let zoom = self.zoom;
                self.fire(
                    "Emulation.setDeviceMetricsOverride",
                    json!({
                        "width": (f64::from(width) / zoom).round().max(1.0) as u32,
                        "height": (f64::from(height) / zoom).round().max(1.0) as u32,
                        "deviceScaleFactor": zoom,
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
                        self.frames.active = Some(Instant::now());
                        drained += 1;
                        if drained >= 64 {
                            break;
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return Ok(()),
                }
            }
            let slice = self.frames.read_slice(Instant::now());
            match ws::read_message_timeout(&mut self.stream, slice) {
                Ok(Some(data)) => {
                    self.frames.active = Some(Instant::now());
                    self.handle_message(&data)?;
                }
                Ok(None) => {}
                Err(err) => return Err(err),
            }
            let now = Instant::now();
            self.ack_frame(now)?;
            self.pending
                .retain(|_, (_, at)| now.duration_since(*at) < PENDING_TTL);
        }
    }

    fn ack_frame(&mut self, now: Instant) -> Result<(), IntegrationsError> {
        if let Some(session_id) = self.frames.due(now) {
            self.fire("Page.screencastFrameAck", json!({"sessionId": session_id}))?;
        }
        Ok(())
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
                let (x, y) = self.page_point(x, y);
                let held = self.buttons_held;
                let button = [LiveButton::Left, LiveButton::Middle, LiveButton::Right]
                    .into_iter()
                    .find(|button| held & button.mask() != 0)
                    .map_or("none", LiveButton::cdp);
                self.fire(
                    "Input.dispatchMouseEvent",
                    json!({"type": "mouseMoved", "x": x, "y": y, "button": button, "buttons": held}),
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
                if down {
                    self.buttons_held |= button.mask();
                    self.press_clicks = click_count.max(1);
                } else {
                    self.buttons_held &= !button.mask();
                }
                let (x, y) = self.page_point(x, y);
                self.fire(
                    "Input.dispatchMouseEvent",
                    json!({
                        "type": if down { "mousePressed" } else { "mouseReleased" },
                        "x": x,
                        "y": y,
                        "button": button.cdp(),
                        "buttons": self.buttons_held,
                        "clickCount": self.press_clicks,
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
                let (x, y) = self.page_point(x, y);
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
                // The page only runs Cmd/Ctrl+A/C/X/V/Z as editing when the event names the command.
                if let Some(command) = editing_command(&key) {
                    down["commands"] = json!([command]);
                }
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
            LiveCommand::Probe { x, y } => {
                let (x, y) = self.page_point(x, y);
                let expression = format!("({PROBE_JS})({x}, {y})");
                self.send_pending(
                    "Runtime.evaluate",
                    json!({"expression": expression, "returnByValue": true}),
                    PendingCall::Probe,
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
            LiveCommand::SeedCookies(cookies) => {
                let due = self
                    .profile
                    .as_deref()
                    .is_none_or(|profile| super::cookies::claim_seed(profile, &cookies));
                if due && !cookies.is_empty() {
                    self.fire(
                        "Network.setCookies",
                        super::cookies::set_cookies_params(&cookies),
                    )?;
                }
            }
            LiveCommand::RefreshTabs => self.refresh_tabs(),
            LiveCommand::OpenTab {
                url,
                background,
                new_window,
            } => self.open_tab(&url, background, new_window),
            LiveCommand::CloseTab(id) => self.close_tab(&id),
            LiveCommand::SetUserAgent(mode) => {
                self.ua_mode = mode;
                self.apply_user_agent()?;
            }
            LiveCommand::SetZoom(percent) => {
                let zoom = zoom_factor(percent);
                if (zoom - self.zoom).abs() > f64::EPSILON {
                    self.zoom = zoom;
                    if self.device.is_none() {
                        self.apply_viewport()?;
                    }
                }
            }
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
            LiveCommand::PromptReply(reply) => self.answer_prompt(&reply)?,
            LiveCommand::Shutdown => {}
        }
        Ok(())
    }

    /// Mirror the queue head into the snapshot.
    fn publish_prompt(&mut self) {
        let head = self.prompts.head().map(|queued| queued.prompt.clone());
        self.shared.update(|snapshot| snapshot.prompt = head);
    }

    fn enqueue_prompt(&mut self, queued: QueuedPrompt) -> Result<(), IntegrationsError> {
        if let Some(dropped) = self.prompts.push(queued) {
            // Refuse the overflow so its page does not stay parked.
            self.send_prompt_reply(&dropped, &PromptReply::default())?;
        }
        self.publish_prompt();
        Ok(())
    }

    fn send_prompt_reply(
        &mut self,
        queued: &QueuedPrompt,
        reply: &PromptReply,
    ) -> Result<(), IntegrationsError> {
        let home = lumen_common::proc::home_dir().map(|home| home.to_string_lossy().into_owned());
        if let Some((method, params)) = prompts::reply_call(queued, reply, home.as_deref()) {
            self.fire(method, params)?;
        }
        Ok(())
    }

    fn answer_prompt(&mut self, reply: &PromptReply) -> Result<(), IntegrationsError> {
        if let Some(queued) = self.prompts.pop_answered(reply) {
            self.send_prompt_reply(&queued, reply)?;
        }
        self.publish_prompt();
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
                self.ua_overridden = false;
                self.device = None;
                self.apply_user_agent()?;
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
                self.ua_overridden = true;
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

    /// Send the identity of [`Self::ua_mode`] to the page. A device preset owns the user agent
    /// while it is on; the identity returns when the preset is cleared.
    fn apply_user_agent(&mut self) -> Result<(), IntegrationsError> {
        if self.device.is_some() {
            return Ok(());
        }
        let Some(original) = self.original_ua.clone() else {
            // The page's own user agent is still being read; its answer applies the mode.
            return Ok(());
        };
        match self.ua_mode.override_for(&original) {
            Some(over) => {
                self.fire("Emulation.setUserAgentOverride", over.params())?;
                self.ua_overridden = true;
            }
            None if self.ua_overridden => {
                self.fire(
                    "Emulation.setUserAgentOverride",
                    json!({"userAgent": original}),
                )?;
                self.ua_overridden = false;
            }
            None => {}
        }
        Ok(())
    }

    /// Page point in CSS pixels for a pane point: undo the zoom.
    fn page_point(&self, x: f64, y: f64) -> (f64, f64) {
        (x / self.zoom, y / self.zoom)
    }

    fn zoom_percent(&self) -> u16 {
        (self.zoom * 100.0).round().clamp(50.0, 300.0) as u16
    }

    fn open_tab(&mut self, url: &str, background: bool, new_window: bool) {
        if self.direct || self.port == 0 {
            self.shared.update(|snapshot| {
                snapshot.notice = Some("Tabs need the browser Lumen launched".to_owned());
            });
            return;
        }
        match target::create_tab(self.port, url, background, new_window) {
            Ok(id) => {
                self.tab_seq += 1;
                let seq = self.tab_seq;
                self.refresh_tabs();
                self.shared.update(|snapshot| {
                    snapshot.opened_tab = Some(TabOpened {
                        seq,
                        id,
                        background,
                    });
                });
            }
            Err(err) => self.shared.update(|snapshot| {
                snapshot.notice = Some(format!("Could not open a tab: {err}"));
            }),
        }
    }

    fn close_tab(&mut self, id: &str) {
        if self.direct || self.port == 0 {
            return;
        }
        match target::close_tab(self.port, id) {
            Ok(_) => self.refresh_tabs(),
            Err(err) => self.shared.update(|snapshot| {
                snapshot.notice = Some(format!("Could not close the tab: {err}"));
            }),
        }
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
                    self.document_error = Some(detail.to_owned());
                    let detail = detail.to_owned();
                    self.shared.update(|snapshot| {
                        snapshot.loading = false;
                        snapshot.progress = 0.0;
                        // A download or a cancelled load is not a failed page.
                        if detail != "net::ERR_ABORTED" && snapshot.load_failure.is_none() {
                            snapshot.load_failure = Some(LoadFailure {
                                url: snapshot.url.clone(),
                                kind: LoadFailureKind::from_error(&detail),
                                error: detail,
                            });
                        }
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
                        if !entry.url.is_empty()
                            && !(snapshot.load_failure.is_some()
                                && entry.url.starts_with("chrome-error://"))
                        {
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
            PendingCall::Probe => {
                #[derive(Deserialize)]
                struct Raw {
                    link: Option<String>,
                    image: Option<String>,
                    #[serde(default)]
                    selection: String,
                    #[serde(default)]
                    editable: bool,
                }
                let raw = result
                    .get("result")
                    .and_then(|remote| remote.get("value"))
                    .and_then(Value::as_str)
                    .and_then(|text| serde_json::from_str::<Raw>(text).ok());
                self.probe_seq += 1;
                let seq = self.probe_seq;
                self.shared.update(|snapshot| {
                    snapshot.probe = Some(raw.map_or_else(
                        || PageProbe {
                            seq,
                            ..PageProbe::default()
                        },
                        |raw| PageProbe {
                            seq,
                            link: raw.link.filter(|link| !link.is_empty()),
                            image: raw.image.filter(|image| !image.is_empty()),
                            selection: raw.selection,
                            editable: raw.editable,
                        },
                    ));
                });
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
                    self.apply_user_agent()?;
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
            "Network.loadingFailed" => {
                if params.get("type").and_then(Value::as_str) == Some("Document")
                    && let Some(text) = params.get("errorText").and_then(Value::as_str)
                {
                    self.document_error = Some(text.to_owned());
                }
            }
            "Page.javascriptDialogOpening" => {
                self.enqueue_prompt(prompts::dialog_from_event(&params))?;
            }
            "Page.javascriptDialogClosed" => {
                self.prompts.close_dialog();
                self.publish_prompt();
            }
            "Page.fileChooserOpened" => {
                if let Some(queued) = prompts::file_chooser_from_event(&params) {
                    self.enqueue_prompt(queued)?;
                }
            }
            "Fetch.requestPaused" => {
                if let Some(request_id) = params.get("requestId").and_then(Value::as_str) {
                    self.fire("Fetch.continueRequest", json!({"requestId": request_id}))?;
                }
            }
            "Fetch.authRequired" => {
                let request_id = params
                    .get("requestId")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let retry = self.prompts.auth_is_retry(&request_id);
                if let Some(queued) = prompts::auth_from_event(&params, retry) {
                    self.enqueue_prompt(queued)?;
                } else if !request_id.is_empty() {
                    self.fire(
                        "Fetch.continueWithAuth",
                        json!({
                            "requestId": request_id,
                            "authChallengeResponse": {"response": "CancelAuth"},
                        }),
                    )?;
                }
            }
            "Page.screencastFrame" => {
                let session_id = params.get("sessionId").and_then(Value::as_i64);
                if session_id.is_some() {
                    self.frames.pending = session_id;
                    self.ack_frame(Instant::now())?;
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
                    let unreachable = frame
                        .get("unreachableUrl")
                        .and_then(Value::as_str)
                        .filter(|url| !url.is_empty())
                        .map(str::to_owned);
                    let failure = unreachable.as_ref().map(|url| {
                        let error = self
                            .document_error
                            .take()
                            .unwrap_or_else(|| "net::ERR_FAILED".to_owned());
                        LoadFailure {
                            url: url.clone(),
                            kind: LoadFailureKind::from_error(&error),
                            error,
                        }
                    });
                    let url = unreachable
                        .or_else(|| frame.get("url").and_then(Value::as_str).map(str::to_owned));
                    self.main_frame = frame.get("id").and_then(Value::as_str).map(str::to_owned);
                    self.shared.update(|snapshot| {
                        if let Some(url) = url
                            && !url.is_empty()
                        {
                            snapshot.url = url;
                        }
                        snapshot.load_failure = failure;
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
            "Page.windowOpen" => {
                self.shared.update(|snapshot| {
                    snapshot.popup = Some(popup_from_event(&params, snapshot.popup.as_ref()));
                });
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
                    path: None,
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
                let saved = params
                    .get("filePath")
                    .and_then(Value::as_str)
                    .filter(|path| !path.is_empty())
                    .map(PathBuf::from);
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
                        if saved.is_some() {
                            entry.path.clone_from(&saved);
                        }
                        entry.label()
                    } else {
                        let entry = DownloadNotice {
                            guid: guid.to_owned(),
                            filename: "download".to_owned(),
                            state,
                            received_bytes: received.unwrap_or(0),
                            total_bytes: total,
                            path: saved,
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
