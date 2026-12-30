//! Commands, snapshot and notice types of a live page.

use super::*;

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
    pub(super) fn from_cdp(value: &str) -> Self {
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
    pub(super) fn cdp(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Middle => "middle",
            Self::Right => "right",
        }
    }

    pub(super) fn mask(self) -> i32 {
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
    ClearData(crate::browser::cdp::ClearKind),
    /// Set imported cookies in the browser (`Network.setCookies`).
    ImportCookies(Vec<crate::browser::cookies::ImportedCookie>),
    /// Set the stored cookies, unless this browser already got them since it started: setting
    /// them again would undo what the sites changed meanwhile (a rotated session, a sign-out).
    SeedCookies(Vec<crate::browser::cookies::ImportedCookie>),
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
    pub agent_cursor: Option<crate::browser::agent::AgentCursor>,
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
