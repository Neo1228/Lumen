//! Browser panel state and command/result models.

use std::path::PathBuf;

use lumen_integrations::browser::{
    BrowserStatus, ClearKind, ConsoleEntry, FindDirection, FindResult, NetworkEntry, PageState,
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

/// State shown by the browser panel and driven by browser worker tasks.
#[derive(Clone, Debug)]
pub struct BrowserUi {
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
}

impl Default for BrowserUi {
    fn default() -> Self {
        Self {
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
        return Err("address is empty".to_owned());
    }
    if trimmed
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err("URL must not contain spaces or control characters".to_owned());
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
        return Err("only http:// and https:// URLs are supported".to_owned());
    } else if trimmed.contains('.') {
        format!("https://{trimmed}")
    } else {
        return Err("enter an http:// or https:// URL".to_owned());
    };
    if candidate != "about:blank" {
        let rest = candidate
            .split_once("://")
            .map(|(_, rest)| rest)
            .unwrap_or_default();
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        if host.is_empty() || host.starts_with(':') || candidate.contains(char::is_whitespace) {
            return Err("URL has no host".to_owned());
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
