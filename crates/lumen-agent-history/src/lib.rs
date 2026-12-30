//! Read-only external agent session history, usage rollups, search index and rate-limit readers.
//!
//! Supported stores: Claude Code (`~/.claude/projects`), Codex (`~/.codex/sessions`,
//! `archived_sessions`, `state_*.sqlite`), OpenCode (`~/.local/share/opencode/opencode*.db`),
//! Gemini CLI (`~/.gemini/tmp`), GitHub Copilot CLI (`~/.copilot/session-state`) and Cursor Agent
//! (`~/.cursor/projects`).
//!
//! Privacy: every scanner takes an explicit home directory and only reads sources enabled in
//! [`SourcePrefs`]; nothing leaves the machine. Credentials used by rate-limit readers are read
//! from the CLIs' own files, never modified and never logged.

#![warn(unreachable_pub)]

pub mod index;
pub mod model;
pub mod pricing;
pub mod privacy;
pub mod ratelimit;
pub mod resume;
pub mod scanners;
pub mod transcript;
pub mod usage;
pub mod util;
pub mod workspace_sessions;

pub use index::{
    SearchHit, SearchIndex, build_index, index_path, load_index, refresh_index, save_index,
};
pub use model::{ScanLimits, SessionMeta, Source, SourcePrefs, StoreKind};
pub use privacy::{PREFS_FILE, load_prefs, prefs_path, save_prefs};
pub use ratelimit::{
    CLAUDE_USAGE_URL, CODEX_USAGE_URL, HttpGet, HttpResponse, OAuthCredentials, ProductionHttp,
    ProviderLimits, RateChip, RateWindow, claude_keychain_service, fetch_claude_limits,
    fetch_codex_limits, keychain_password, read_claude_credentials, read_claude_login,
    read_codex_credentials, read_codex_login,
};
pub use resume::{ResumeRecipe, fork_recipe, resume_recipe};
pub use scanners::{scan, scan_source};
pub use transcript::{ImportedSession, load_transcript, transcript_text};
pub use usage::{
    DayUsage, ModelUsage, ProviderUsage, SessionUsage, UsageEvent, UsageReport, rollup,
    scan_source_usage, scan_usage_cached,
};
