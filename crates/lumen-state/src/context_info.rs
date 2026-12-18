//! Context accounting and the Context panel data: tokens used against the model window, the
//! bounded project memory files, retained tool calls and session usage. Pure reads over state.

use std::cell::RefCell;
use std::path::PathBuf;

use lumen_provider::{estimate_tokens, input_budget, model_info, output_reserve};

use crate::State;
use crate::chat_context::{
    MemoryFile, base_system_prompt, estimate_messages_for_model, load_memory_files,
};
use crate::model::{RoleKind, is_compact_summary};
use crate::types::PickerKind;
use crate::util::truncate_output;

/// Fixed allowance for skills and small system sections not loaded here.
const SYSTEM_OVERHEAD_TOKENS: usize = 128;
/// Longest first line preview of a memory file in the Context panel.
const MEMORY_PREVIEW_CHARS: usize = 96;

/// Current context usage for the selected model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ContextUsage {
    /// Estimated input tokens the next turn carries (system, memory, history, draft).
    pub used_tokens: usize,
    /// The selected model's context window in tokens.
    pub window_tokens: usize,
    /// Tokens held back for the model's answer.
    pub output_reserve: usize,
    /// Input tokens available for system, memory, history and the prompt.
    pub input_budget: usize,
    /// Whole percent used, clamped to 0..=100 for bars; `used_tokens > window_tokens` can exceed
    /// the real ratio, which `over_budget` reports.
    pub percent: u8,
    pub over_budget: bool,
}

impl ContextUsage {
    /// Compact label for the composer footer (`12.3k / 128k`).
    pub fn label(&self) -> String {
        format!(
            "{} / {}",
            format_context_tokens(self.used_tokens),
            format_context_tokens(self.window_tokens)
        )
    }
}

/// Memory file facts shown in the Context panel (no file text body).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryFileInfo {
    pub name: String,
    pub display: String,
    pub path: String,
    pub bytes: usize,
    pub chars: usize,
    pub truncated: bool,
    pub preview: String,
}

impl From<&MemoryFile> for MemoryFileInfo {
    fn from(file: &MemoryFile) -> Self {
        let first = file
            .text
            .lines()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("")
            .trim();
        Self {
            name: file.name.clone(),
            display: file.display.clone(),
            path: file.path.clone(),
            bytes: file.bytes,
            chars: file.text.chars().count(),
            truncated: file.truncated,
            preview: truncate_output(first, MEMORY_PREVIEW_CHARS),
        }
    }
}

/// Everything the Context panel lists, computed once per session/model/draft shape.
#[derive(Clone, Debug, PartialEq)]
pub struct ContextSummary {
    pub provider: String,
    pub model: String,
    pub model_label: String,
    pub family: String,
    pub usage: ContextUsage,
    pub system_tokens: usize,
    pub memory_tokens: usize,
    pub history_tokens: usize,
    pub draft_tokens: usize,
    pub messages: usize,
    pub compacted: bool,
    pub omitted: usize,
    pub tool_calls: usize,
    pub memory_files: Vec<MemoryFileInfo>,
    pub session_tokens: u64,
    pub session_cached_tokens: u64,
    pub session_cost: f64,
}

/// One row of the Context panel: a stable key, a label, the value text and whether it should be
/// drawn in the warning color (over budget / truncated).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextPanelRow {
    pub key: String,
    pub label: String,
    pub value: String,
    pub emphasis: bool,
}

/// Compact token count for tight footer labels: `842`, `12.3k`, `128k`.
pub fn format_context_tokens(tokens: usize) -> String {
    if tokens < 1_000 {
        return tokens.to_string();
    }
    if tokens < 100_000 {
        let whole = tokens / 1_000;
        let tenth = (tokens % 1_000) / 100;
        if tenth == 0 {
            format!("{whole}k")
        } else {
            format!("{whole}.{tenth}k")
        }
    } else {
        let rounded = ((tokens + 500) / 1_000) * 1_000;
        format!("{}k", rounded / 1_000)
    }
}

struct CacheKey {
    session_id: String,
    message_count: usize,
    updated: u64,
    last_len: usize,
    provider: String,
    model: String,
    draft_len: usize,
    cwd: PathBuf,
    mode: lumen_provider::HarnessMode,
}

struct UsageCache {
    key: CacheKey,
    summary: ContextSummary,
}

struct MemoryCache {
    cwd: PathBuf,
    files: Vec<MemoryFile>,
}

/// State-private caches plus the manual compaction busy flag.
pub(crate) struct ContextState {
    pub(crate) compacting: bool,
    usage: RefCell<Option<UsageCache>>,
    memory: RefCell<Option<MemoryCache>>,
}

impl Default for ContextState {
    fn default() -> Self {
        Self {
            compacting: false,
            usage: RefCell::new(None),
            memory: RefCell::new(None),
        }
    }
}

impl ContextState {
    pub(crate) fn invalidate(&self) {
        *self.usage.borrow_mut() = None;
        *self.memory.borrow_mut() = None;
    }
}

impl State {
    /// Bounded project memory files for the active workspace (cached per workspace).
    pub(crate) fn memory_files(&self) -> Vec<MemoryFile> {
        let cached = self.context.memory.borrow();
        if let Some(cache) = cached.as_ref()
            && cache.cwd == self.cwd
        {
            return cache.files.clone();
        }
        drop(cached);
        let files = load_memory_files(&self.cwd);
        *self.context.memory.borrow_mut() = Some(MemoryCache {
            cwd: self.cwd.clone(),
            files: files.clone(),
        });
        files
    }

    /// Estimated context usage for the selected model and the active session.
    pub fn context_usage(&self) -> ContextUsage {
        self.context_summary().usage
    }

    /// Open the Context panel (composer footer chip, `/context`).
    pub fn open_context_panel(&mut self) {
        // Reload memory files and usage when the panel opens.
        self.context.invalidate();
        self.set_picker(PickerKind::Context);
    }

    /// Rows shown in the Context panel for the active session and model.
    pub fn context_panel_rows(&self) -> Vec<ContextPanelRow> {
        let summary = self.context_summary();
        let usage = summary.usage;
        let mut rows = vec![
            ContextPanelRow {
                key: "context.used".into(),
                label: "Context used".into(),
                value: format!(
                    "{} / {} tokens · {}%",
                    format_context_tokens(usage.used_tokens),
                    format_context_tokens(usage.window_tokens),
                    usage.percent
                ),
                emphasis: usage.over_budget,
            },
            ContextPanelRow {
                key: "context.budget".into(),
                label: "Input budget".into(),
                value: format!(
                    "{} input · {} reserved for output",
                    format_context_tokens(usage.input_budget),
                    format_context_tokens(usage.output_reserve)
                ),
                emphasis: usage.over_budget,
            },
            ContextPanelRow {
                key: "context.breakdown".into(),
                label: "Breakdown".into(),
                value: format!(
                    "system {} · memory {} · history {} · draft {}",
                    summary.system_tokens,
                    summary.memory_tokens,
                    summary.history_tokens,
                    summary.draft_tokens
                ),
                emphasis: false,
            },
            ContextPanelRow {
                key: "context.session".into(),
                label: "Transcript".into(),
                value: format!(
                    "{} messages · {} tool calls{}{}",
                    summary.messages,
                    summary.tool_calls,
                    if summary.compacted {
                        " · summary pinned"
                    } else {
                        ""
                    },
                    if summary.omitted > 0 {
                        format!(" · {} window notes", summary.omitted)
                    } else {
                        String::new()
                    }
                ),
                emphasis: false,
            },
            ContextPanelRow {
                key: "context.usage".into(),
                label: "Session usage".into(),
                value: format!(
                    "{} tokens ({} cached) · ${:.4}",
                    summary.session_tokens, summary.session_cached_tokens, summary.session_cost
                ),
                emphasis: false,
            },
            ContextPanelRow {
                key: "context.model".into(),
                label: "Model".into(),
                value: format!(
                    "{} · {} family · {} window",
                    summary.model_label,
                    summary.family,
                    format_context_tokens(usage.window_tokens)
                ),
                emphasis: false,
            },
        ];
        if summary.memory_files.is_empty() {
            rows.push(ContextPanelRow {
                key: "context.memory.none".into(),
                label: "Memory files".into(),
                value: "No LUMEN.md, AGENTS.md or CLAUDE.md up to the repo root".into(),
                emphasis: false,
            });
        } else {
            for (index, file) in summary.memory_files.iter().enumerate() {
                let mut value = format!(
                    "{} · {} bytes{}",
                    file.display,
                    file.bytes,
                    if file.truncated { " · truncated" } else { "" }
                );
                if !file.preview.is_empty() {
                    value.push_str(&format!(" — {}", file.preview));
                }
                rows.push(ContextPanelRow {
                    key: format!("context.memory.{index}"),
                    label: "Memory file".into(),
                    value,
                    emphasis: file.truncated,
                });
            }
        }
        rows
    }

    fn context_key_matches(
        &self,
        key: &CacheKey,
        session: Option<&crate::model::Session>,
        message_count: usize,
        updated: u64,
        last_len: usize,
    ) -> bool {
        key.session_id == session.map(|s| s.id.as_str()).unwrap_or("")
            && key.message_count == message_count
            && key.updated == updated
            && key.last_len == last_len
            && key.provider == self.provider
            && key.model == self.model
            && key.draft_len == self.draft.len()
            && key.cwd == self.cwd
            && key.mode == self.mode
    }

    /// Context panel facts for the active session and selected model.
    pub fn context_summary(&self) -> ContextSummary {
        let session = self.active_session();
        let message_count = session.map_or(0, |s| s.messages.len());
        let updated = session.map_or(0, |s| s.updated);
        let last_len = session
            .and_then(|s| s.messages.last())
            .map_or(0, |msg| msg.text.len() + msg.tools.len());
        if let Some(cache) = self.context.usage.borrow().as_ref()
            && self.context_key_matches(&cache.key, session, message_count, updated, last_len)
        {
            return cache.summary.clone();
        }

        let info = model_info(&self.provider, &self.model);
        let window_tokens = info.context_window;
        let reserve = output_reserve(window_tokens);
        let budget = input_budget(window_tokens);
        let estimate = |text: &str| estimate_tokens(&self.provider, &self.model, text);

        let base = base_system_prompt(&self.cwd, self.mode);
        let memory = self.memory_files();
        let memory_tokens: usize = memory
            .iter()
            .map(|file| estimate(&file.text))
            .sum::<usize>()
            .saturating_add(memory.len() * 12);
        let system_tokens = estimate(&base).saturating_add(SYSTEM_OVERHEAD_TOKENS);
        let history_tokens = session.map_or(0, |session| {
            estimate_messages_for_model(&session.messages, &self.provider, &self.model)
        });
        let draft_tokens = estimate(&self.draft);
        let used_tokens = system_tokens
            .saturating_add(memory_tokens)
            .saturating_add(history_tokens)
            .saturating_add(draft_tokens);
        let percent = ((used_tokens.saturating_mul(100)) / window_tokens.max(1)).min(100) as u8;
        let usage = ContextUsage {
            used_tokens,
            window_tokens,
            output_reserve: reserve,
            input_budget: budget,
            percent,
            over_budget: used_tokens > budget,
        };

        let (
            messages,
            compacted,
            omitted,
            tool_calls,
            session_tokens,
            session_cached_tokens,
            session_cost,
        ) = match session {
            Some(session) => {
                let compacted = session
                    .messages
                    .iter()
                    .any(|msg| msg.role == RoleKind::System && is_compact_summary(&msg.text));
                let omitted = session
                    .messages
                    .iter()
                    .filter(|msg| crate::chat_context::is_context_marker(msg))
                    .count();
                let tool_calls = session.messages.iter().map(|msg| msg.tools.len()).sum();
                let tokens = session.messages.iter().map(|msg| msg.tokens).sum();
                let cached = session.messages.iter().map(|msg| msg.cached_tokens).sum();
                let cost = session.messages.iter().map(|msg| msg.cost_usd).sum::<f64>() + 0.0;
                (
                    session.messages.len(),
                    compacted,
                    omitted,
                    tool_calls,
                    tokens,
                    cached,
                    cost,
                )
            }
            None => (0, false, 0, 0, 0, 0, 0.0),
        };
        let summary = ContextSummary {
            provider: self.provider.clone(),
            model: self.model.clone(),
            model_label: self.model_label(),
            family: info.family.name().to_owned(),
            usage,
            system_tokens,
            memory_tokens,
            history_tokens,
            draft_tokens,
            messages,
            compacted,
            omitted,
            tool_calls,
            memory_files: memory.iter().map(MemoryFileInfo::from).collect(),
            session_tokens,
            session_cached_tokens,
            session_cost,
        };
        *self.context.usage.borrow_mut() = Some(UsageCache {
            key: CacheKey {
                session_id: session.map(|s| s.id.clone()).unwrap_or_default(),
                message_count,
                updated,
                last_len,
                provider: self.provider.clone(),
                model: self.model.clone(),
                draft_len: self.draft.len(),
                cwd: self.cwd.clone(),
                mode: self.mode,
            },
            summary: summary.clone(),
        });
        summary
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_labels_are_short_and_stable() {
        assert_eq!(format_context_tokens(0), "0");
        assert_eq!(format_context_tokens(842), "842");
        assert_eq!(format_context_tokens(12_340), "12.3k");
        assert_eq!(format_context_tokens(12_000), "12k");
        assert_eq!(format_context_tokens(128_400), "128k");
    }
}
