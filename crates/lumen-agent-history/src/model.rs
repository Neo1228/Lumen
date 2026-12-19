//! Shared data types for external agent session history.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// External CLI agent whose local store Lumen can read.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    #[default]
    Claude,
    Codex,
    OpenCode,
    Gemini,
    Copilot,
    Cursor,
}

impl Source {
    /// Every supported source in display order.
    pub const ALL: [Self; 6] = [
        Self::Claude,
        Self::Codex,
        Self::OpenCode,
        Self::Gemini,
        Self::Copilot,
        Self::Cursor,
    ];

    /// Stable identifier used in settings, cache files and CLI filters.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::OpenCode => "opencode",
            Self::Gemini => "gemini",
            Self::Copilot => "copilot",
            Self::Cursor => "cursor",
        }
    }

    /// Human-readable agent name.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
            Self::OpenCode => "OpenCode",
            Self::Gemini => "Gemini CLI",
            Self::Copilot => "GitHub Copilot CLI",
            Self::Cursor => "Cursor Agent",
        }
    }

    /// Parse the stable identifier.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|source| source.as_str().eq_ignore_ascii_case(text.trim()))
    }

    /// CLI binary that resumes a session of this agent.
    pub const fn program(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::OpenCode => "opencode",
            Self::Gemini => "gemini",
            Self::Copilot => "copilot",
            Self::Cursor => "cursor-agent",
        }
    }
}

/// Where a session's records live.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StoreKind {
    /// JSON or JSONL transcript file.
    File,
    /// Row in a SQLite database.
    Sqlite,
}

/// One external agent session discovered on disk.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionMeta {
    pub source: Source,
    /// Provider session id passed to the CLI's resume command.
    pub id: String,
    /// Title: provider custom title, generated summary, or first user prompt.
    pub title: String,
    /// Working directory recorded by the agent, when present.
    pub cwd: Option<PathBuf>,
    /// Transcript file, or the SQLite database holding the session.
    pub path: PathBuf,
    /// Table key when [`StoreKind::Sqlite`] (session id or row id).
    pub sqlite_key: Option<String>,
    pub store: StoreKind,
    /// Git branch recorded with the session, when present.
    pub branch: Option<String>,
    /// Last model seen in the transcript or metadata row.
    pub model: String,
    /// Unix seconds; `0` when unknown.
    pub created: u64,
    /// Unix seconds of last update.
    pub updated: u64,
    pub message_count: usize,
    /// Total tokens recorded by the session (input + output + cache).
    pub tokens: u64,
}

impl SessionMeta {
    /// Normalised lowercase cwd for workspace comparisons.
    pub fn cwd_text(&self) -> String {
        self.cwd
            .as_ref()
            .map(|path| path.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    }

    /// Whether the session belongs to `workspace` (exact directory or a child of it).
    pub fn in_workspace(&self, workspace: &std::path::Path) -> bool {
        let Some(cwd) = &self.cwd else {
            return false;
        };
        let ws = workspace.to_string_lossy();
        let cwd = cwd.to_string_lossy();
        let ws = ws.trim_end_matches(['/', '\\']);
        let cwd_trimmed = cwd.trim_end_matches(['/', '\\']);
        cwd_trimmed == ws
            || cwd_trimmed
                .strip_prefix(ws)
                .is_some_and(|rest| rest.starts_with('/') || rest.starts_with('\\'))
    }
}

/// Bounds applied to every scan and transcript read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScanLimits {
    /// Sessions returned per source, newest first.
    pub max_sessions: usize,
    /// Bytes read from one transcript file.
    pub max_file_bytes: u64,
    /// Files examined per source while discovering sessions.
    pub max_files: usize,
    /// Directory entries visited per source.
    pub max_entries: usize,
    /// Longest title kept on a session row.
    pub max_title_chars: usize,
}

impl Default for ScanLimits {
    fn default() -> Self {
        Self {
            max_sessions: 200,
            max_file_bytes: 32 * 1024 * 1024,
            max_files: 2_000,
            max_entries: 12_000,
            max_title_chars: 120,
        }
    }
}

/// Which sources the user allows reading and whether background polling is on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourcePrefs {
    /// Sources enabled for session list, search, usage and import. Opt-in per source.
    pub enabled: Vec<Source>,
    /// Allow session titles and prompts to be sent to no one (always true; present for the UI).
    pub local_only: bool,
    /// Poll provider rate-limit endpoints with the CLI's own credentials.
    pub rate_limit_polling: bool,
}

impl Default for SourcePrefs {
    fn default() -> Self {
        Self {
            enabled: Vec::new(),
            local_only: true,
            rate_limit_polling: false,
        }
    }
}

impl SourcePrefs {
    /// Whether `source` is opted in.
    pub fn allows(&self, source: Source) -> bool {
        self.enabled.contains(&source)
    }

    /// Add or remove one source.
    pub fn set_enabled(&mut self, source: Source, on: bool) {
        self.enabled.retain(|item| *item != source);
        if on {
            self.enabled.push(source);
            self.enabled.sort();
        }
    }
}
