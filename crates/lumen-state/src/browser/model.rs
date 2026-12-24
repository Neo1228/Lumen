//! Browser panel state and command/result models.

use std::path::PathBuf;
use std::sync::Arc;

use lumen_integrations::browser::{
    AgentCursor, BrowserLive, BrowserStatus, ClearKind, ConsoleEntry, DownloadNotice,
    FindDirection, FindResult, LoadFailure, NetworkEntry, PageCursor, PagePrompt, PageState,
    PageTarget,
};

/// Default screenshot file name under the workspace directory.
pub(super) const DEFAULT_SCREENSHOT_FILE: &str = "lumen-browser.png";
/// Browser history entries shown by `/browser history`.
pub(super) const HISTORY_SHOWN: usize = 30;
/// Annotation rows listed by `/browser annotations`.
pub(super) const ANNOTATIONS_SHOWN: usize = 20;
/// Longest browser failure reason shown in the status line, in characters.
pub(super) const REASON_SHOWN_CHARS: usize = 80;

pub(super) const BROWSER_USAGE: &str = "Usage: /browser panel | open <url> | state | tabs | back | forward | reload | stop | find <query> | next | prev | console | network | emulate <preset|off> | clear [cookies|storage|cache] | shot [path] [--clip] | history | design <selector> [-- note] | annotations [remove <id>] | close";

/// Which log tab the browser panel shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BrowserLogTab {
    #[default]
    Console,
    Network,
}

/// Library drawer shown over the page viewport: history, bookmarks or downloads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BrowserOverlay {
    #[default]
    None,
    History,
    Bookmarks,
    Downloads,
}

/// One saved page, persisted in `browser-bookmarks.json`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BrowserBookmark {
    pub url: String,
    pub title: String,
}

/// A tab Memory Saver unloaded: the page is closed in the browser and comes back from its URL
/// when selected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrozenTab {
    /// Synthetic id shown in the tab list (`frozen:<n>`).
    pub id: String,
    pub url: String,
    pub title: String,
}

/// A web link waiting for the "Ask each time" answer.
#[derive(Clone, Debug)]
pub struct LinkAsk {
    pub url: String,
    /// Opens `url` in the system browser.
    pub opener: fn(&str) -> bool,
    /// Keep the answer as the link routing setting.
    pub remember: bool,
}

/// State shown by the browser panel and driven by browser worker tasks.
#[derive(Clone, Debug)]
pub struct BrowserUi {
    /// The element Design Mode picked, while its note is being typed.
    pub design: Option<super::DesignPick>,
    /// Data deletion waiting for the user's confirmation.
    pub clear_confirm: Option<BrowserClearKind>,
    pub open: bool,
    pub status: BrowserStatus,
    pub page: PageState,
    pub tabs: Vec<PageTarget>,
    pub active_tab: Option<String>,
    pub address: String,
    pub find_open: bool,
    pub find_query: String,
    pub find_case_sensitive: bool,
    pub find_result: FindResult,
    pub log_tab: BrowserLogTab,
    pub console: Vec<ConsoleEntry>,
    pub network: Vec<NetworkEntry>,
    pub device: Option<&'static str>,
    pub screenshot_png: Option<Vec<u8>>,
    pub screenshot_path: Option<PathBuf>,
    pub notice: Option<String>,
    /// Live CDP bridge when the panel is attached for streaming and input.
    pub live: Option<Arc<BrowserLive>>,
    /// Last live snapshot revision copied into this state.
    pub live_revision: u64,
    /// Last snapshot notice applied, so repeated revisions do not overwrite local notices.
    pub live_notice: Option<String>,
    /// Last viewport size sent to the live page.
    pub live_viewport: (f32, f32),
    /// Current page load progress (0.0..=1.0).
    pub load_progress: f32,
    /// Recent download notices from the page.
    pub downloads: Vec<DownloadNotice>,
    /// Cursor shape under the last pointer move (CSS cursor mapped).
    pub cursor: PageCursor,
    /// IME composition text shown while composing in the page.
    pub preedit: String,
    /// Whether the page viewport owns keyboard input.
    pub page_focused: bool,
    /// Primary mouse button currently held on the page.
    pub mouse_down: bool,
    /// Frames replaced before the UI consumed them.
    pub dropped_frames: u64,
    /// Last live frame sequence the view was told about.
    pub visible_frame_seq: u64,
    /// Library drawer over the viewport (history, bookmarks, downloads).
    pub overlay: BrowserOverlay,
    /// Case-insensitive filter typed in the history drawer.
    pub history_query: String,
    /// Recent visits loaded from the workspace history file while the drawer is open.
    pub history: Vec<lumen_integrations::browser::BrowserHistoryEntry>,
    /// Saved bookmarks, loaded from `browser-bookmarks.json`.
    pub bookmarks: Vec<BrowserBookmark>,
    /// The local New Tab page is showing instead of the page frame.
    pub new_tab: bool,
    /// Tab id being dragged along the tab strip, with the row it started on and the row it is over.
    pub tab_drag: Option<(String, usize, usize)>,
    /// The toolbar overflow menu is open.
    pub menu_open: bool,
    /// Page zoom percentage shown by the toolbar menu (50..=300).
    pub zoom: u16,
    /// Agent cursor overlay (arrow, label and click pulse) driven by browser tools.
    pub agent_cursor: Option<AgentCursor>,
    /// Prompt the page waits on (JS dialog, HTTP auth, file chooser).
    pub prompt: Option<PagePrompt>,
    /// Id of the last prompt answered, so a stale snapshot cannot show it again.
    pub prompt_answered: Option<u64>,
    /// Text typed in the prompt (`prompt()` answer or file paths).
    pub prompt_input: String,
    /// The upload prompt on screen can open a native file dialog (set when it arrives).
    pub file_chooser: bool,
    pub prompt_user: String,
    /// Real password behind the masked field.
    pub prompt_pass: String,
    /// Failed main-frame load shown instead of the page.
    pub load_failure: Option<LoadFailure>,
    /// The next press on the page picks an element for Grab or Annotate instead of clicking.
    pub pick: Option<PickMode>,
    /// Sequence number of the last popup this panel reacted to.
    pub popup_seen: u64,
    /// A popup the panel is waiting to see as a tab.
    pub popup_wait: Option<PopupWait>,
    /// Sequence number of the last page probe this panel reacted to.
    pub probe_seen: u64,
    /// Window point of a right click whose page probe has not come back yet.
    pub probe_wait: Option<(f32, f32)>,
    /// What the open page context menu was opened on.
    pub page_menu: Option<lumen_integrations::browser::PageProbe>,
    /// Zoom the user chose per origin; other sites use the default zoom setting.
    pub zoom_sites: std::collections::BTreeMap<String, u16>,
    /// Origin the current zoom was resolved for.
    pub zoom_origin: String,
    /// When each tab was last the page in view (Memory Saver).
    pub tab_viewed: std::collections::BTreeMap<String, std::time::Instant>,
    /// Tabs Memory Saver unloaded, newest last.
    pub frozen_tabs: Vec<FrozenTab>,
    pub frozen_seq: u32,
    /// Last Memory Saver pass.
    pub memory_checked: Option<std::time::Instant>,
    /// Link waiting for the "Ask each time" answer.
    pub link_ask: Option<LinkAsk>,
    /// Sequence number of the last opened tab this panel reacted to.
    pub tab_opened_seen: u64,
    /// The next tab the browser opens is for the user: select it once it is listed.
    pub tab_open_follow: bool,
    /// A tab opened for the user that is not in the list yet.
    pub tab_open_wait: Option<String>,
}

/// A window the page opened, until its tab shows up in the browser's tab list.
#[derive(Clone, Debug)]
pub struct PopupWait {
    /// Tab ids that existed when the popup was requested.
    pub known: Vec<String>,
    pub url: String,
    /// Switch to the new tab (the page asked for it with a user gesture).
    pub follow: bool,
    pub started: std::time::Instant,
}

/// What a page press does while the element picker is armed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickMode {
    /// Copy the element's markup and styles.
    Grab,
    /// Store a design annotation for the element and put it in the chat.
    Annotate,
}

impl Default for BrowserUi {
    fn default() -> Self {
        Self {
            design: None,
            clear_confirm: None,
            open: false,
            status: BrowserStatus::Unavailable {
                reason: "not connected".to_owned(),
            },
            page: PageState {
                url: String::new(),
                title: String::new(),
                can_back: false,
                can_forward: false,
                loading: false,
            },
            tabs: Vec::new(),
            active_tab: None,
            address: String::new(),
            find_open: false,
            find_query: String::new(),
            find_case_sensitive: false,
            find_result: FindResult {
                matches: 0,
                index: None,
            },
            log_tab: BrowserLogTab::Console,
            console: Vec::new(),
            network: Vec::new(),
            device: None,
            screenshot_png: None,
            screenshot_path: None,
            notice: None,
            live: None,
            live_revision: 0,
            live_notice: None,
            live_viewport: (0.0, 0.0),
            load_progress: 0.0,
            downloads: Vec::new(),
            cursor: PageCursor::Default,
            preedit: String::new(),
            page_focused: false,
            mouse_down: false,
            dropped_frames: 0,
            visible_frame_seq: 0,
            overlay: BrowserOverlay::None,
            history_query: String::new(),
            history: Vec::new(),
            bookmarks: Vec::new(),
            new_tab: false,
            tab_drag: None,
            menu_open: false,
            zoom: 100,
            agent_cursor: None,
            prompt: None,
            prompt_answered: None,
            prompt_input: String::new(),
            file_chooser: false,
            prompt_user: String::new(),
            prompt_pass: String::new(),
            load_failure: None,
            pick: None,
            popup_seen: 0,
            popup_wait: None,
            probe_seen: 0,
            probe_wait: None,
            page_menu: None,
            zoom_sites: std::collections::BTreeMap::new(),
            zoom_origin: String::new(),
            tab_viewed: std::collections::BTreeMap::new(),
            frozen_tabs: Vec::new(),
            frozen_seq: 0,
            memory_checked: None,
            link_ask: None,
            tab_opened_seen: 0,
            tab_open_follow: false,
            tab_open_wait: None,
        }
    }
}

impl BrowserUi {
    /// Find summary for the panel (`3/12`, `No matches`, or empty).
    pub fn find_summary(&self) -> String {
        if !self.find_open {
            return String::new();
        }
        if self.find_query.is_empty() {
            return String::new();
        }
        if self.find_result.matches == 0 {
            return "No matches".to_owned();
        }
        let active = self.find_result.index.map_or(1, |index| index + 1);
        format!("{active}/{}", self.find_result.matches)
    }

    /// Title of the active page target, else the page title, else its URL.
    pub fn page_label(&self) -> String {
        if let Some(active) = self
            .active_tab
            .as_deref()
            .and_then(|id| self.tabs.iter().find(|target| target.id == id))
            .filter(|target| !target.title.trim().is_empty())
        {
            return active.title.clone();
        }
        if !self.page.title.trim().is_empty() {
            return self.page.title.clone();
        }
        if !self.page.url.trim().is_empty() {
            return self.page.url.clone();
        }
        "Browser".to_owned()
    }

    /// The `reload` button turns into `stop` while a load is in flight.
    pub fn primary_load_label(&self) -> &'static str {
        if self.page.loading { "Stop" } else { "Reload" }
    }

    /// Letter shown in a page's favicon tile: first alphanumeric of the
    /// title, else of the host, else `W`.
    pub fn favicon_letter_for(&self, title: &str, url: &str) -> String {
        if let Some(letter) = title
            .trim()
            .chars()
            .find(|ch| ch.is_alphanumeric())
            .and_then(|ch| ch.to_uppercase().next())
        {
            return letter.to_string();
        }
        let host = url
            .split_once("://")
            .map(|(_, rest)| rest)
            .unwrap_or(url)
            .split(['/', '?', '#'])
            .next()
            .unwrap_or_default();
        let host = host.strip_prefix("www.").unwrap_or(host);
        host.chars()
            .find(|ch| ch.is_alphanumeric())
            .and_then(|ch| ch.to_uppercase().next())
            .unwrap_or('W')
            .to_string()
    }

    /// Letter shown in the panel header's favicon tile.
    pub fn favicon_letter(&self) -> String {
        let (title, url) = if !self.page.title.trim().is_empty() {
            (self.page.title.as_str(), self.page.url.as_str())
        } else if let Some(active) = self
            .active_tab
            .as_deref()
            .and_then(|id| self.tabs.iter().find(|target| target.id == id))
        {
            (active.title.as_str(), active.url.as_str())
        } else {
            ("", self.page.url.as_str())
        };
        self.favicon_letter_for(title, url)
    }

    /// Latest live page frame (marking the pending slot consumed).
    pub fn live_frame(&self) -> Option<(u64, Arc<[u8]>)> {
        self.live.as_ref()?.shared().live_frame()
    }

    /// Most recent download notice, if any.
    pub fn download_notice(&self) -> Option<&DownloadNotice> {
        self.downloads.last()
    }

    /// Load progress as whole percent for the status text.
    pub fn load_percent(&self) -> u32 {
        (self.load_progress.clamp(0.0, 1.0) * 100.0).round() as u32
    }

    /// URL of the page a bookmark would save or open.
    pub fn current_url(&self) -> Option<&str> {
        let url = if !self.page.url.trim().is_empty() {
            self.page.url.as_str()
        } else {
            self.address.as_str()
        };
        (!url.trim().is_empty()).then_some(url.trim())
    }

    /// True when `url` is saved in the bookmark list.
    pub fn is_bookmarked(&self, url: &str) -> bool {
        self.bookmarks.iter().any(|bookmark| bookmark.url == url)
    }

    /// History entries matching `history_query`, newest first.
    pub fn filtered_history(&self) -> Vec<&lumen_integrations::browser::BrowserHistoryEntry> {
        let query = self.history_query.trim().to_lowercase();
        self.history
            .iter()
            .filter(|entry| {
                query.is_empty()
                    || entry.url.to_lowercase().contains(&query)
                    || entry.title.to_lowercase().contains(&query)
            })
            .collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserClearKind {
    Cookies,
    Storage,
    Cache,
    All,
}

impl From<BrowserClearKind> for ClearKind {
    fn from(kind: BrowserClearKind) -> Self {
        match kind {
            BrowserClearKind::Cookies => ClearKind::Cookies,
            BrowserClearKind::Storage => ClearKind::Storage,
            BrowserClearKind::Cache => ClearKind::Cache,
            BrowserClearKind::All => ClearKind::All,
        }
    }
}

#[derive(Clone, Debug)]
pub(super) enum BrowserOp {
    Refresh,
    Navigate(String),
    Back,
    Forward,
    Reload(bool),
    Stop,
    Find {
        query: String,
        direction: FindDirection,
        case_sensitive: bool,
    },
    ClearFind,
    Logs,
    Emulate(Option<String>),
    ClearData(BrowserClearKind),
    Screenshot {
        path: Option<PathBuf>,
        clipboard: bool,
    },
}

impl BrowserOp {
    /// Logs are captured when an action starts or changes the page; other
    /// actions keep whatever the panel already showed.
    pub(super) fn captures_logs(&self) -> bool {
        matches!(
            self,
            Self::Refresh
                | Self::Logs
                | Self::Navigate(_)
                | Self::Back
                | Self::Forward
                | Self::Reload(_)
                | Self::Stop
        )
    }

    pub(super) fn label(&self) -> &'static str {
        match self {
            Self::Refresh => "browser refresh",
            Self::Navigate(_) => "browser navigate",
            Self::Back => "browser back",
            Self::Forward => "browser forward",
            Self::Reload(_) => "browser reload",
            Self::Stop => "browser stop",
            Self::Find { .. } => "browser find",
            Self::ClearFind => "browser find clear",
            Self::Logs => "browser logs",
            Self::Emulate(_) => "browser device",
            Self::ClearData(_) => "browser clear data",
            Self::Screenshot { .. } => "browser screenshot",
        }
    }
}

/// Device emulation change a browser operation reports: cleared, or a preset turned on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DeviceChange {
    Off,
    Preset(&'static str),
}

#[derive(Default)]
pub(super) struct OpOutcome {
    pub(super) message: Option<String>,
    pub(super) find: Option<FindResult>,
    pub(super) device: Option<DeviceChange>,
    pub(super) screenshot: Option<(Vec<u8>, PathBuf)>,
}

pub(super) struct BrowserResult {
    pub(super) port: u16,
    pub(super) status: BrowserStatus,
    pub(super) fell_back: bool,
    pub(super) page: Option<PageState>,
    pub(super) tabs: Vec<PageTarget>,
    pub(super) logs: Option<(Vec<ConsoleEntry>, Vec<NetworkEntry>)>,
    pub(super) find: Option<FindResult>,
    pub(super) device: Option<DeviceChange>,
    pub(super) screenshot: Option<(Vec<u8>, PathBuf)>,
    pub(super) message: Option<String>,
}

pub(super) enum BrowserFailure {
    Connect {
        reason: String,
    },
    Operation {
        port: u16,
        status: BrowserStatus,
        fell_back: bool,
        tabs: Vec<PageTarget>,
        reason: String,
    },
}

/// Normalise what the user typed in the address bar to an http(s) URL.
/// Refuses control characters and non-web schemes rather than handing them to
/// the browser command line.
pub(crate) fn normalize_address(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(crate::i18n::tr("state.msg.address_is_empty"));
    }
    if trimmed
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err(crate::i18n::tr(
            "state.msg.url_must_not_contain_spaces_or_control_characters",
        ));
    }
    let lower = trimmed.to_ascii_lowercase();
    let candidate = if lower.starts_with("http://") || lower.starts_with("https://") {
        trimmed.to_owned()
    } else if lower == "about:blank" {
        "about:blank".to_owned()
    } else if lower.starts_with("localhost")
        || lower.starts_with("127.0.0.1")
        || lower.starts_with("[::1]")
    {
        format!("http://{trimmed}")
    } else if lower.contains("://") {
        return Err(crate::i18n::tr(
            "state.msg.only_http_and_https_urls_are_supported",
        ));
    } else if trimmed.contains('.') {
        format!("https://{trimmed}")
    } else {
        return Err(crate::i18n::tr("state.msg.enter_an_http_or_https_url"));
    };
    if candidate != "about:blank" {
        let rest = candidate
            .split_once("://")
            .map(|(_, rest)| rest)
            .unwrap_or_default();
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        if host.is_empty() || host.starts_with(':') || candidate.contains(char::is_whitespace) {
            return Err(crate::i18n::tr("state.msg.url_has_no_host"));
        }
    }
    Ok(candidate)
}

/// Split `/design` / `/browser design` arguments into selector and note.
/// `selector -- note` allows selectors with spaces; `"selector" note` and the
/// historic single-token `selector note` are accepted too.
pub(crate) fn parse_design_args(args: &str) -> (String, String) {
    let trimmed = args.trim();
    if trimmed.is_empty() {
        return (String::new(), String::new());
    }
    if let Some((selector, note)) = trimmed.split_once(" -- ") {
        return (selector.trim().to_owned(), note.trim().to_owned());
    }
    if let Some(rest) = trimmed.strip_prefix(['"', '\'']) {
        let quote = trimmed.chars().next().unwrap_or('"');
        if let Some(end) = rest.find(quote) {
            let selector = rest[..end].trim();
            let note = rest[end + 1..].trim();
            return (selector.to_owned(), note.to_owned());
        }
    }
    match trimmed.split_once(char::is_whitespace) {
        Some((selector, note)) => (selector.trim().to_owned(), note.trim().to_owned()),
        None => (trimmed.to_owned(), String::new()),
    }
}
