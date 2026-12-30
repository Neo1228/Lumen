//! What a turn sends to the model besides the user's words: the context window, the workspace
//! instructions file and `@file` attachments. Everything here is plain functions over text and
//! paths, so a turn can run it on its worker thread instead of the UI thread.

use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use lumen_core::shake::{self, ShakeMark};
use lumen_provider::{ChatMessage, HarnessMode, ImageAttachment, Role};
#[cfg(test)]
use lumen_provider::{ModelFamily, estimate_for_family};

use crate::model::{Msg, RoleKind, ToolNote, is_compact_summary};
use crate::util::truncate_output;
use lumen_common::secret_paths::{is_secret_component, is_secret_path};
use lumen_workspace::content_pins::{self, ContentPins, Listing, Snapshot, Verdict};

mod attachments;
mod commands;
mod instructions;
mod mentions;
mod replay;
pub(crate) use attachments::over_attach_cap;
use attachments::*;
use commands::*;
pub(crate) use commands::{
    PluginSkill, expand_custom_command, in_skills_index, load_custom_commands,
    plugin_skill_entries, set_plugin_skills, skill_index_line, skills_index_estimate,
};
#[cfg(test)]
use instructions::*;
pub(crate) use instructions::{
    InstructionFile, MemoryFile, base_system_prompt, compose_system_prompt, held_content,
    instruction_files, pinned_memory_files,
};
pub(crate) use mentions::expand_mentions;
pub(crate) use replay::Context;
#[cfg(test)]
use replay::*;
pub(crate) use replay::{
    ShakenRow, applies_shake, build_context_for_model_with_images, cut_prompt,
    estimate_messages_for_model, is_context_marker, is_live_summary, live_start, marker_message,
    reasoning_tokens, replay_content, replayed_images, shaken_rows, tool_activity_block,
};

// ---- context window ----

/// Fallback budget for callers without a model (legacy tests and unknown models). Requests use
/// the selected model's context window minus the output reserve ([`lumen_provider::input_budget`]).
#[cfg(test)]
pub(crate) const CONTEXT_TOKEN_BUDGET: usize = 24_000;

/// Most tool calls replayed from one assistant turn.
const TOOL_REPLAY_MAX_TOOLS: usize = 8;
/// Characters of one tool result replayed across turns.
const TOOL_REPLAY_RESULT_CHARS: usize = 800;
/// Characters of the whole replayed tool block for one turn.
const TOOL_REPLAY_BLOCK_CHARS: usize = 4_000;

/// Prefix of the transcript note that names how many earlier messages were left out.
const LEGACY_MARKER_PREFIX: &str = "Earlier messages not sent: ";

/// Generic token estimate (no model known), see [`lumen_provider::estimate_tokens`].
#[cfg(test)]
pub(crate) fn estimate_tokens(text: &str) -> usize {
    estimate_for_family(ModelFamily::Generic, text)
}

/// Model-family token estimate for `(provider, id)`.
pub(crate) fn estimate_tokens_for_model(provider: &str, model: &str, text: &str) -> usize {
    lumen_provider::estimate_tokens(provider, model, text)
}

/// Pick what to send of `messages`: compaction summaries always, then the newest messages that
/// fit `budget_tokens`. The newest message is always kept, however long.
#[cfg(test)]
pub(crate) fn build_context(messages: &[Msg], budget_tokens: usize) -> Context {
    build_context_with(messages, budget_tokens, true, &estimate_tokens, &|_| {
        Vec::new()
    })
}

/// [`build_context`] using the selected model family's token estimator.
#[cfg(test)]
pub(crate) fn build_context_for_model(
    messages: &[Msg],
    budget_tokens: usize,
    provider: &str,
    model: &str,
) -> Context {
    build_context_for_model_with_images(messages, budget_tokens, provider, model, &|_| Vec::new())
}

/// The instructions files as they are on disk, approved or not.
#[cfg(test)]
pub(crate) fn load_memory_files(cwd: &Path) -> Vec<MemoryFile> {
    bounded_memory_files(instruction_files(cwd).into_iter().map(|file| {
        let text = file.text.clone();
        (file, text, false)
    }))
}

#[cfg(test)]
mod tests;
