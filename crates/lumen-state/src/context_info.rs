//! Context accounting and the Context panel data: tokens used against the model window, the
//! bounded project memory files, retained tool calls and session usage. Pure reads over state.

use std::cell::RefCell;
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use lumen_provider::{
    Role, TokenCounter, TokenEncoding, input_budget, model_info, output_reserve,
    provider_count_available,
};

use crate::State;
use crate::chat_context::{
    MemoryFile, applies_shake, base_system_prompt, is_live_summary, live_start,
    pinned_memory_files, replay_content, replayed_images,
};
use crate::model::RoleKind;
use crate::types::PickerKind;
use crate::util::truncate_output;

mod panel_rows;
mod state;
mod token_counts;
use panel_rows::*;
pub(crate) use state::ContextState;
use state::*;
pub(crate) use token_counts::MessageCounts;
use token_counts::*;

/// Fixed allowance for skills and small system sections not loaded here.
const SYSTEM_OVERHEAD_TOKENS: usize = 128;
/// Longest first line preview of a memory file in the Context panel.
const MEMORY_PREVIEW_CHARS: usize = 96;
/// Bounded number of cached remote count results.
const REMOTE_CACHE_CAP: usize = 32;
/// How long a prompt rests unchanged before a provider is asked to count it: not once per
/// keystroke or streamed token.
const REMOTE_IDLE: Duration = Duration::from_millis(800);
/// Newest messages whose content is hashed on every pass: a stream rewrites its reply in place.
const REHASHED_TAIL: usize = 4;
/// A failed remote count for an unchanged prompt is not retried for this long.
const REMOTE_RETRY_AFTER: Duration = Duration::from_secs(60);
/// A failed vocabulary download is not retried for this long.
const VOCAB_RETRY_AFTER: Duration = Duration::from_secs(600);
/// Fixed per-image allowance used alongside text token counts.
const IMAGE_TOKENS: usize = 1_024;

/// Current context usage for the selected model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ContextUsage {
    /// Input tokens the next turn carries (system, memory, history, draft).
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
    /// True when the text count came from a tokenizer or a provider count endpoint.
    pub exact: bool,
}

impl ContextUsage {
    /// Localized `exact` / `estimated` quality word for the context indicator.
    pub fn quality(&self) -> String {
        lumen_i18n::tr(if self.exact {
            "context.kind.exact"
        } else {
            "context.kind.estimated"
        })
    }

    /// Compact label for the composer footer (`12.3k / 128k · exact`).
    pub fn label(&self) -> String {
        format!(
            "{} / {} · {}",
            format_context_tokens(self.used_tokens),
            format_context_tokens(self.window_tokens),
            self.quality()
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
    /// Estimated tokens it adds to every request.
    pub tokens: usize,
    /// Changed since it was approved; the approved version is sent.
    pub changed: bool,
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
            tokens: 0,
            changed: file.changed,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> lumen_common::testutil::TestDir {
        lumen_common::testutil::TestDir::with_prefix("lumen-context", tag)
    }

    fn plant_o200k(dir: &Path) {
        let mut text = String::new();
        for b in 0..=255u16 {
            text.push_str(&format!(
                "{} {}\n",
                lumen_common::testutil::base64(&[b as u8]),
                b
            ));
        }
        text.push_str(&format!("{} 256\n", lumen_common::testutil::base64(b"hi")));
        let path = lumen_provider::vocab_path(TokenEncoding::O200k, dir);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn indicator_is_exact_when_the_vocabulary_is_installed_and_estimated_otherwise() {
        let dir = temp_dir("indicator-exact");
        plant_o200k(&dir);
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.models.provider = "opengateway".into();
        state.models.model = "gpt-5".into();
        state.composer.draft = "hi there".into();
        let summary = state.context_summary();
        assert!(
            summary.usage.exact,
            "installed o200k vocab gives exact count"
        );
        assert!(
            summary.usage.label().contains("exact"),
            "{}",
            summary.usage.label()
        );
        let rows = state.context_panel_rows();
        let used = rows
            .iter()
            .find(|row| row.key == "context.used")
            .expect("context.used row");
        assert!(used.value.contains("exact"), "{}", used.value);

        let other = temp_dir("indicator-estimated");
        let mut state = State::new_with_data_dir(other.to_path_buf());
        state.models.provider = "opengateway".into();
        state.models.model = "gpt-5".into();
        state.composer.draft = "hi there".into();
        let summary = state.context_summary();
        assert!(
            !summary.usage.exact,
            "missing vocab falls back to estimated"
        );
        assert!(
            summary.usage.label().contains("estimated"),
            "{}",
            summary.usage.label()
        );
    }

    #[test]
    fn remote_key_changes_with_model_text_and_history() {
        let dir = temp_dir("remote-key");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.models.provider = "anthropic".into();
        state.models.model = "claude-sonnet-5-6".into();
        let base = state.remote_key("sys", &[], 1);
        assert_eq!(base, state.remote_key("sys", &[], 1));
        assert_ne!(base, state.remote_key("other", &[], 1));
        assert_ne!(base, state.remote_key("sys", &[], 2), "history changed");
        state.composer.draft = "hello".into();
        assert_ne!(base, state.remote_key("sys", &[], 1));
        state.composer.draft.clear();
        state.models.model = "claude-opus-5-6".into();
        assert_ne!(base, state.remote_key("sys", &[], 1));
    }

    #[test]
    fn a_remote_count_waits_until_the_prompt_rests_or_is_sent() {
        let context = ContextState::default();
        assert!(!context.remote_due(1, false), "typing has not paused");
        assert!(context.has_inflight(), "the host keeps ticking until then");
        assert!(!context.remote_rested());
        // Another key: the wait starts over.
        assert!(!context.remote_due(2, false));
        let past = Instant::now().checked_sub(REMOTE_IDLE).unwrap();
        context.remote.borrow_mut().waiting = Some((2, past));
        assert!(context.remote_due(2, false));
        assert!(!context.has_inflight());
        // A sent prompt is counted at once, and a rested one leaves nothing waiting.
        assert!(context.remote_due(3, true));
        context.remote.borrow_mut().waiting = Some((4, past));
        assert!(context.remote_rested());
        assert!(!context.has_inflight());
        context.remote.borrow_mut().failed = Some((5, Instant::now()));
        assert!(
            !context.remote_due(5, true),
            "a failed prompt is left alone"
        );
        assert!(!context.has_inflight());
    }

    #[test]
    fn a_remote_count_leaves_compacted_rows_out() {
        let dir = temp_dir("remote-compacted");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.new_session();
        state.active_session_mut().unwrap().messages = vec![
            crate::model::Msg::user("summarized away"),
            crate::model::Msg::system(crate::chat_compact::pinned_summary("the summary")),
            crate::model::Msg::user("still sent"),
        ];
        let (_, messages, _) = state.remote_prompt("base", &[]);
        let prompt: String = messages.iter().map(|(_, text)| text.as_str()).collect();
        assert!(prompt.contains("the summary") && prompt.contains("still sent"));
        assert!(!prompt.contains("summarized away"), "{prompt}");
    }

    #[test]
    fn a_failed_count_endpoint_is_left_alone_for_every_prompt() {
        let context = ContextState::default();
        let (tx, rx) = mpsc::channel();
        tx.send(Err("offline".to_owned())).unwrap();
        context.remote.borrow_mut().inflight = Some(RemoteJob {
            key: 1,
            endpoint: endpoint_of("anthropic", "a"),
            image_tokens: 0,
            rx,
        });
        context.poll_background();
        context.remote.borrow_mut().waiting = Some((2, Instant::now()));
        assert!(context.remote_down("anthropic", "a"), "the next prompt too");
        assert!(!context.has_inflight(), "nothing stays waiting for it");
        assert!(
            !context.remote_down("anthropic", "b"),
            "another model is asked"
        );
    }

    /// The counts after any edit equal those of a state that never cached anything.
    #[test]
    fn cached_message_counts_match_a_fresh_count_after_edits() {
        let dir = temp_dir("counts-identical");
        let history: Vec<crate::model::Msg> = (0..12)
            .map(|i| {
                let mut msg = crate::model::Msg::assistant(format!("turn {i} reads a file"));
                msg.tools.push(lumen_core::session::ToolNote {
                    name: "read".into(),
                    detail: "read notes".into(),
                    status: "completed".into(),
                    result: "alpha beta ".repeat(40),
                    id: String::new(),
                    parent: String::new(),
                });
                msg
            })
            .collect();
        let count = |state: &State| {
            *state.chat.context.usage.borrow_mut() = None;
            state.context_summary().history_tokens
        };
        let state_with = |messages: &[crate::model::Msg]| {
            let mut state = State::new_with_data_dir(dir.to_path_buf());
            state.models.provider = "opengateway".into();
            state.models.model = "deepseek/deepseek-v4.1-flash-eco".into();
            state.chats.sessions[0].messages = messages.to_vec();
            state
        };
        let mut state = state_with(&history);
        let first = count(&state);
        // Early messages (outside the rehashed tail), edited without the chat saying so.
        state.chats.sessions[0].messages[1]
            .text
            .push_str(" and more words than before");
        state.chats.sessions[0].messages[2].tools[0].result = "gamma delta epsilon ".repeat(90);
        state.chats.sessions[0].messages[3].shake.tools = true;
        let edited = count(&state);
        assert_ne!(edited, first);
        assert_eq!(
            edited,
            count(&state_with(&state.chats.sessions[0].messages))
        );
        // The newest reply rewritten in place at the same length.
        let last = &mut state.chats.sessions[0].messages[11].tools[0].result;
        let len = last.len();
        last.clear();
        last.push_str(&"x".repeat(len));
        assert_eq!(
            count(&state),
            count(&state_with(&state.chats.sessions[0].messages))
        );
    }

    #[test]
    fn measured_usage_calibrates_the_heuristic_and_stays_estimated() {
        let dir = temp_dir("calibrate");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.models.provider = "opengateway".into();
        state.models.model = "deepseek/deepseek-v4.1-flash-eco".into();
        state.composer.draft = "word ".repeat(300);
        let before = state.context_summary();
        assert!(!before.usage.exact);
        let heuristic = before.usage.used_tokens;
        assert!(heuristic >= 200, "heuristic {heuristic}");
        state.record_token_calibration((heuristic * 2) as u64);
        let after = state.context_summary();
        assert!(!after.usage.exact);
        assert!(after.usage.used_tokens > before.usage.used_tokens);
        assert!(lumen_provider::TokenCalibration::path(&dir).exists());
    }
}
