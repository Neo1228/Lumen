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

use crate::content_pins::{self, ContentPins, Listing, Snapshot, Verdict};
use crate::model::{Msg, RoleKind, ToolNote, is_compact_summary};
use crate::util::truncate_output;
use lumen_common::secret_paths::{is_secret_component, is_secret_path};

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

/// The earlier conversation a request carries.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Context {
    pub(crate) history: Vec<ChatMessage>,
    /// Messages that did not fit the budget (oldest first); never counts a compaction summary,
    /// which is always kept.
    pub(crate) omitted: usize,
    /// Index in `messages` of the oldest kept message after the summaries (where the transcript
    /// note goes); `messages.len()` when nothing is kept.
    pub(crate) first_kept: usize,
    /// Estimated tokens of `history` (tool activity included).
    pub(crate) used_tokens: usize,
}

/// Truncate `text` to `max_chars` characters, appending the omitted count so the model knows a
/// result was cut.
fn truncate_with_note(text: &str, max_chars: usize) -> String {
    let total = text.chars().count();
    if total <= max_chars {
        return text.to_owned();
    }
    let head: String = text.chars().take(max_chars).collect();
    format!("{head} … [{} characters truncated]", total - max_chars)
}

/// Characters of the tool names listed for the calls a replayed block leaves out.
const TOOL_REPLAY_OMITTED_CHARS: usize = 200;

/// One replayed line of a tool call.
fn tool_activity_line(tool: &ToolNote) -> String {
    let result = if tool.result.trim().is_empty() {
        "(no result recorded)".to_string()
    } else {
        lumen_provider::head_tail(tool.result.trim(), TOOL_REPLAY_RESULT_CHARS)
    };
    let detail = if tool.detail.trim().is_empty() {
        String::new()
    } else {
        format!(" {}", truncate_with_note(tool.detail.trim(), 160))
    };
    format!(
        "- {}{} [{}]: {}\n",
        tool.name,
        detail,
        tool.status,
        result.replace('\n', " "),
    )
}

/// Bounded transcript of the tool calls and results of one assistant message, replayed in later
/// turns so the model can see what it already ran. The newest calls are kept, printed in call
/// order; older ones that do not fit are named in one leading line.
pub(crate) fn tool_activity_block(tools: &[ToolNote]) -> String {
    // A subagent's own steps are not the model's: its report is the call's result.
    let calls: Vec<&ToolNote> = tools.iter().filter(|tool| tool.parent.is_empty()).collect();
    let mut lines: Vec<String> = Vec::new();
    let mut used = 0usize;
    for tool in calls.iter().rev().take(TOOL_REPLAY_MAX_TOOLS) {
        let mut line = tool_activity_line(tool);
        if used + line.len() > TOOL_REPLAY_BLOCK_CHARS {
            if !lines.is_empty() {
                break;
            }
            // The newest call is always shown, cut to the block's size.
            line = truncate_with_note(&line, TOOL_REPLAY_BLOCK_CHARS / 4);
            line.push('\n');
        }
        used += line.len();
        lines.push(line);
    }
    if lines.is_empty() {
        return String::new();
    }
    let omitted = calls.len() - lines.len();
    let mut out = String::new();
    if omitted > 0 {
        let names: Vec<&str> = calls[..omitted]
            .iter()
            .map(|tool| tool.name.as_str())
            .collect();
        out.push_str(&format!(
            "- {omitted} earlier calls omitted: {}\n",
            truncate_with_note(&names.join(", "), TOOL_REPLAY_OMITTED_CHARS)
        ));
    }
    out.extend(lines.into_iter().rev());
    format!("\n\n[Tool activity from this turn (results may be truncated)]\n{out}[/Tool activity]")
}

/// The rolling transcript note for `omitted` messages. [`Msg::omitted`] marks it, so nothing
/// reads its wording.
pub(crate) fn marker_message(omitted: usize) -> Msg {
    let mut msg = Msg::system(lumen_i18n::tr_with(
        "korean.msg.earlier_do_not_fit_the_context_window_an",
        &[("omitted", &omitted)],
    ));
    msg.omitted = u64::try_from(omitted).unwrap_or(u64::MAX);
    msg
}

/// True for the rolling note, including one saved before it carried [`Msg::omitted`].
pub(crate) fn is_context_marker(msg: &Msg) -> bool {
    msg.role == RoleKind::System && (msg.omitted > 0 || msg.text.starts_with(LEGACY_MARKER_PREFIX))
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

/// [`build_context_for_model`] that also replays each message's stored images through `images_of`.
pub(crate) fn build_context_for_model_with_images(
    messages: &[Msg],
    budget_tokens: usize,
    provider: &str,
    model: &str,
    images_of: &dyn Fn(&Msg) -> Vec<ImageAttachment>,
) -> Context {
    build_context_with(
        messages,
        budget_tokens,
        applies_shake(provider),
        &|text| estimate_tokens_for_model(provider, model, text),
        images_of,
    )
}

/// Where the part of a transcript that is still sent begins: the newest compaction summary.
/// Earlier rows stay in the chat for reading only.
pub(crate) fn live_start(messages: &[Msg]) -> usize {
    messages.iter().rposition(is_live_summary).unwrap_or(0)
}

/// A compaction summary that stands for the rows before it. The placeholder of one still running
/// does not: until it is filled, everything before it is still sent. So a compaction that is
/// stopped, killed or copied by a fork never hides history.
pub(crate) fn is_live_summary(msg: &Msg) -> bool {
    msg.role == RoleKind::System
        && is_compact_summary(&msg.text)
        && !crate::chat_compact::is_pending_summary(msg)
}

/// Providers whose requests leave out what a message's [`ShakeMark`] names: the ones Lumen
/// builds every request of, with a `read_file` to get it back. Elsewhere marks are ignored.
pub(crate) fn applies_shake(provider: &str) -> bool {
    matches!(provider, "lumen-native" | "openai" | "anthropic" | "gemini")
}

/// The text a non-error transcript message contributes when replayed to the model (attachments
/// and tool activity included), cut as its mark says when `shake` is set.
pub(crate) fn replay_content(msg: &Msg, shake: bool) -> String {
    let mark = if shake {
        msg.shake
    } else {
        ShakeMark::default()
    };
    let mut content = if mark.blocks_over > 0 {
        cut_prompt(msg, mark.blocks_over as usize).0
    } else {
        msg.attached.as_deref().unwrap_or(&msg.text).to_owned()
    };
    if !msg.tools.is_empty() {
        let full = tool_activity_block(&msg.tools);
        let short = mark.tools.then(|| {
            let id = lumen_provider::spill::id_of(&shake::tool_spill_text(&msg.tools));
            shake::tool_placeholder(&msg.tools, &id)
        });
        match short {
            // A block of one short call is smaller than its stand-in.
            Some(short) if short.len() < full.len() => content.push_str(&short),
            _ => content.push_str(&full),
        }
    }
    if mark.images {
        for image in &msg.images {
            if !content.is_empty() {
                content.push('\n');
            }
            content.push_str(&shake::image_note(image));
        }
    }
    content
}

/// The prompt of `msg` with its blocks of at least `min_bytes` cut, and the texts replaced.
/// Attached files keep no line, so a request reads the same before and after they leave the
/// session.
pub(crate) fn cut_prompt(msg: &Msg, min_bytes: usize) -> (String, Vec<String>) {
    let id = &lumen_provider::spill::id_of;
    match &msg.attached {
        Some(sent) => shake::detach_attachments(sent, &msg.text, min_bytes, min_bytes, id),
        None => shake::shake_blocks(&msg.text, min_bytes, id),
    }
}

/// Images of `msg` a request still carries.
pub(crate) fn replayed_images(msg: &Msg, shake: bool) -> usize {
    if shake && msg.shake.images {
        0
    } else {
        msg.images.len()
    }
}

/// One message a request sends shaken: the texts it names by `shake:` id, what it sends, and
/// what it sends instead when one of those texts cannot be stored.
pub(crate) struct ShakenRow {
    pub(crate) texts: Vec<String>,
    /// Ids of texts stored when attached files left the session; only the store holds them.
    pub(crate) refs: Vec<String>,
    pub(crate) sent: String,
    pub(crate) whole: String,
}

/// The texts a request built from `messages` names by `shake:` id, so they can be stored before
/// it is sent. Stored texts are collected after a while: each turn writes the ones it names.
pub(crate) fn shaken_rows(messages: &[Msg]) -> Vec<ShakenRow> {
    let mut rows = Vec::new();
    for msg in messages.iter().skip(live_start(messages)) {
        if msg.error || (msg.shake.is_none() && msg.attached_ref.is_none()) {
            continue;
        }
        let mut refs = Vec::new();
        if let Some(id) = &msg.attached_ref {
            refs.push(id.clone());
            refs.extend(shake::stored_ids(
                msg.attached.as_deref().unwrap_or_default(),
            ));
        }
        let mut texts = Vec::new();
        if msg.shake.blocks_over > 0 {
            texts.extend(cut_prompt(msg, msg.shake.blocks_over as usize).1);
        }
        if msg.shake.tools && !msg.tools.is_empty() {
            texts.push(shake::tool_spill_text(&msg.tools));
        }
        if texts.is_empty() && refs.is_empty() {
            continue;
        }
        // Images stay left out either way: their note names no stored text.
        let mut unshaken = msg.clone();
        unshaken.shake = ShakeMark {
            images: msg.shake.images,
            ..ShakeMark::default()
        };
        rows.push(ShakenRow {
            texts,
            refs,
            sent: replay_content(msg, true),
            whole: replay_content(&unshaken, true),
        });
    }
    rows
}

/// Estimated tokens of all replayable history for `(provider, model)`.
pub(crate) fn estimate_messages_for_model(messages: &[Msg], provider: &str, model: &str) -> usize {
    let shake = applies_shake(provider);
    messages
        .iter()
        .skip(live_start(messages))
        .filter(|msg| !msg.error)
        .filter(|msg| match msg.role {
            RoleKind::User => true,
            RoleKind::Assistant => !msg.text.trim().is_empty() || !msg.tools.is_empty(),
            RoleKind::System => is_live_summary(msg),
        })
        .map(|msg| {
            estimate_tokens_for_model(provider, model, &replay_content(msg, shake))
                .saturating_add(replayed_images(msg, shake).saturating_mul(1_024))
        })
        .sum()
}

fn build_context_with(
    messages: &[Msg],
    budget_tokens: usize,
    shake: bool,
    estimate: &dyn Fn(&str) -> usize,
    images_of: &dyn Fn(&Msg) -> Vec<ImageAttachment>,
) -> Context {
    let mut eligible: Vec<(usize, &Msg, Role)> = Vec::new();
    for (index, msg) in messages.iter().enumerate().skip(live_start(messages)) {
        // Failed turns carry UI error copy, not model text; replaying them would feed the error
        // sentence back as if the assistant had said it.
        if msg.error {
            continue;
        }
        let role = match msg.role {
            RoleKind::User => Role::User,
            RoleKind::Assistant if !msg.text.trim().is_empty() || !msg.tools.is_empty() => {
                Role::Assistant
            }
            RoleKind::System if is_live_summary(msg) => Role::System,
            _ => continue,
        };
        eligible.push((index, msg, role));
    }
    let content_of = |msg: &Msg| replay_content(msg, shake);
    let images_cost = |msg: &Msg| replayed_images(msg, shake).saturating_mul(1_024);
    let pinned_cost: usize = eligible
        .iter()
        .filter(|(_, _, role)| *role == Role::System)
        .map(|(_, msg, _)| estimate(&msg.text))
        .sum();
    let mut remaining = budget_tokens.saturating_sub(pinned_cost);
    // Summaries are always kept; the rest is filled newest first until the budget is spent.
    let mut keep: Vec<bool> = eligible
        .iter()
        .map(|(_, _, role)| *role == Role::System)
        .collect();
    let mut kept_any = false;
    // A newest message that is too long for the window and already failed, cut to fit.
    let mut cut: Option<(usize, String, bool)> = None;
    for (slot, (index, msg, role)) in eligible.iter().enumerate().rev() {
        if *role == Role::System {
            continue;
        }
        let mut cost = estimate(&content_of(msg)).saturating_add(images_cost(msg));
        // The newest message always goes, however long; older ones only while they fit.
        if cost > remaining && kept_any {
            // The window is contiguous: nothing older leapfrogs a dropped message.
            break;
        }
        if cost > remaining && turn_failed(messages, *index) {
            // Sending it whole would fail this turn the same way.
            let images = images_cost(msg) <= remaining / 2;
            let room = remaining.saturating_sub(if images { images_cost(msg) } else { 0 });
            let short = cut_to(&content_of(msg), room, estimate);
            cost = estimate(&short).saturating_add(if images { images_cost(msg) } else { 0 });
            cut = Some((slot, short, images));
        }
        remaining = remaining.saturating_sub(cost);
        keep[slot] = true;
        kept_any = true;
    }
    let mut context = Context {
        first_kept: messages.len(),
        ..Context::default()
    };
    for (slot, (index, msg, role)) in eligible.iter().enumerate() {
        if !keep[slot] {
            context.omitted += 1;
            continue;
        }
        if *role != Role::System {
            context.first_kept = context.first_kept.min(*index);
        }
        let (content, images) = match &cut {
            Some((at, short, images)) if *at == slot => (short.clone(), *images),
            _ => (content_of(msg), true),
        };
        context.used_tokens =
            context
                .used_tokens
                .saturating_add(estimate(&content).saturating_add(if images {
                    images_cost(msg)
                } else {
                    0
                }));
        context.history.push(ChatMessage {
            role: *role,
            content,
            images: if images && *role == Role::User && replayed_images(msg, shake) > 0 {
                images_of(msg)
            } else {
                Vec::new()
            },
        });
    }
    context
}

/// Whether the prompt at `index` got an error instead of a reply.
fn turn_failed(messages: &[Msg], index: usize) -> bool {
    messages
        .get(index)
        .is_some_and(|msg| msg.role == RoleKind::User)
        && messages[index + 1..]
            .iter()
            .find(|msg| msg.role != RoleKind::System)
            .is_some_and(|reply| reply.error)
}

/// `content` with its middle left out until it is estimated at three quarters of `budget`, which
/// leaves room for the estimate being low.
fn cut_to(content: &str, budget: usize, estimate: &dyn Fn(&str) -> usize) -> String {
    let target = budget / 4 * 3;
    let mut limit = content.chars().count();
    let mut short = content.to_owned();
    loop {
        let tokens = estimate(&short);
        if tokens <= target || limit <= CUT_FLOOR_CHARS {
            return short;
        }
        // Scaled by what is over, and always smaller so the loop ends.
        limit = (limit / tokens.max(1) * target)
            .min(limit / 4 * 3)
            .max(CUT_FLOOR_CHARS);
        short = lumen_provider::head_tail(content, limit);
    }
}

/// Characters a cut message keeps however small the budget.
const CUT_FLOOR_CHARS: usize = 400;

/// Base system prompt sent with every chat turn (memory and skills are appended separately).
pub(crate) fn base_system_prompt(cwd: &Path, mode: HarnessMode, goal: Option<&str>) -> String {
    let mut prompt = format!(
        "You are Lumen, a concise coding agent inside the Lumen native desktop app. Working directory: {}. Harness mode: {}. Inspect files before editing, keep changes minimal, and never reveal or request secrets.",
        cwd.display(),
        mode.label()
    );
    if mode == HarnessMode::Plan {
        prompt.push_str(
            " Plan mode is on: do not edit files or run commands. Investigate with the read-only tools, then reply with a numbered plan (files to change, what changes, risks) and wait for the user's go-ahead before any edit.",
        );
    }
    if let Some(goal) = goal.filter(|goal| !goal.trim().is_empty()) {
        prompt.push_str(
            " Standing goal for this session, which every reply works toward until it is met: ",
        );
        prompt.push_str(goal.trim());
        prompt.push('.');
        prompt.push_str(crate::goal_check::GOAL_CHECK_PROMPT);
    }
    prompt
}

// ---- workspace instructions ----

/// Project memory file names, in load order inside one directory.
const INSTRUCTION_FILES: [&str; 3] = ["LUMEN.md", "AGENTS.md", "CLAUDE.md"];

/// Bytes read from an instructions file.
const INSTRUCTION_BYTE_CAP: u64 = 64 * 1024;

/// Characters of one instructions file that reach the system prompt.
const INSTRUCTION_CHAR_CAP: usize = 8000;

/// Characters all project memory files together may contribute to the system prompt.
const MEMORY_TOTAL_CHAR_CAP: usize = 16_000;

/// One project memory file found in the workspace or one of its parents up to the repo root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MemoryFile {
    /// File name (`AGENTS.md`, `LUMEN.md`, `CLAUDE.md`).
    pub(crate) name: String,
    /// Path relative to the repository root (or the file name outside a repository).
    pub(crate) display: String,
    /// Full path on disk (shown in the Context panel).
    pub(crate) path: String,
    /// Bounded text included in the system prompt.
    pub(crate) text: String,
    /// True when the file was cut at the per-file or total cap.
    pub(crate) truncated: bool,
    /// Bytes in the source file (bounded read may be smaller).
    pub(crate) bytes: usize,
    /// The file differs from the approved one: `text` is the approved version (empty when that
    /// was not kept) until the user reviews the change.
    pub(crate) changed: bool,
}

/// The text of the instructions file `name` in `root`, or `None`. Only a regular file that
/// lives under `root` counts: a symlink (to `~/.ssh/id_rsa`, say), a directory or a special
/// file is ignored, and at most [`INSTRUCTION_BYTE_CAP`] bytes are read.
fn read_instructions(root: &Path, name: &str) -> Option<String> {
    let path = root.join(name);
    if !fs::symlink_metadata(&path).ok()?.file_type().is_file() {
        return None;
    }
    let inside = lumen_common::paths::canonicalize(&path)
        .ok()
        .zip(lumen_common::paths::canonicalize(root).ok())
        .is_some_and(|(file, root)| file.starts_with(root));
    if !inside {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(&path)
        .ok()?
        .take(INSTRUCTION_BYTE_CAP)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Nearest ancestor with a `.git` directory or worktree pointer; `cwd` itself when outside a
/// repository (so no unrelated parent directory is read).
fn repo_root_for(cwd: &Path) -> PathBuf {
    let mut dir = Some(cwd);
    while let Some(current) = dir {
        if current.join(".git").exists() {
            return current.to_path_buf();
        }
        dir = current.parent();
    }
    cwd.to_path_buf()
}

/// Directories from the repository root down to the workspace, plus any extra workspace parents
/// up to and including the root. An outside-repository workspace only reads itself.
fn memory_dirs(cwd: &Path) -> Vec<PathBuf> {
    let root = repo_root_for(cwd);
    let mut chain = vec![cwd.to_path_buf()];
    let mut current = cwd.parent();
    while let Some(parent) = current {
        chain.push(parent.to_path_buf());
        if parent == root {
            break;
        }
        if parent.parent().is_none() {
            break;
        }
        current = parent.parent();
    }
    if root == cwd {
        chain.truncate(1);
    } else if chain.last() != Some(&root) {
        // `root` was not an ancestor after canonicalization differences: stay with the workspace.
        chain.truncate(1);
    }
    chain.reverse();
    chain
}

/// One instructions file found for a workspace, as it is on disk (bounded read).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct InstructionFile {
    pub(crate) name: &'static str,
    /// Path relative to the repository root (or the file name outside a repository).
    pub(crate) display: String,
    pub(crate) path: PathBuf,
    pub(crate) text: String,
}

impl InstructionFile {
    fn pin_item(&self) -> (String, Snapshot, PathBuf) {
        (
            content_pins::file_key(&self.path),
            Snapshot::of_text(self.name, &self.text),
            self.path.clone(),
        )
    }
}

/// The instructions files from the repository root down to the workspace (inclusive).
/// LUMEN.md, AGENTS.md and CLAUDE.md are all read when present; symlinks, escapes and blank
/// files are ignored.
pub(crate) fn instruction_files(cwd: &Path) -> Vec<InstructionFile> {
    let cwd = lumen_common::paths::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());
    let root = repo_root_for(&cwd);
    let mut files = Vec::new();
    for dir in memory_dirs(&cwd) {
        for name in INSTRUCTION_FILES {
            let Some(text) = read_instructions(&dir, name) else {
                continue;
            };
            if text.trim().is_empty() {
                continue;
            }
            let path = dir.join(name);
            let display = path
                .strip_prefix(&root)
                .ok()
                .and_then(|relative| relative.to_str())
                .map(|relative| relative.replace('\\', "/"))
                .unwrap_or_else(|| name.to_owned());
            files.push(InstructionFile {
                name,
                display,
                path,
                text,
            });
        }
    }
    files
}

/// Cut each `(file, text to send, changed)` to the per-file and total caps.
fn bounded_memory_files(
    files: impl Iterator<Item = (InstructionFile, String, bool)>,
) -> Vec<MemoryFile> {
    let mut out = Vec::new();
    let mut remaining = MEMORY_TOTAL_CHAR_CAP;
    for (file, text, changed) in files {
        if remaining == 0 {
            break;
        }
        let trimmed = text.trim();
        let cap = INSTRUCTION_CHAR_CAP.min(remaining);
        let truncated = trimmed.chars().count() > cap;
        let bounded = if truncated {
            truncate_output(trimmed, cap)
        } else {
            trimmed.to_owned()
        };
        remaining = remaining.saturating_sub(bounded.chars().count());
        out.push(MemoryFile {
            name: file.name.to_owned(),
            display: file.display,
            path: file.path.to_string_lossy().into_owned(),
            bytes: text.len(),
            text: bounded,
            truncated,
            changed,
        });
    }
    out
}

/// The instructions files as they are on disk, approved or not.
#[cfg(test)]
pub(crate) fn load_memory_files(cwd: &Path) -> Vec<MemoryFile> {
    bounded_memory_files(instruction_files(cwd).into_iter().map(|file| {
        let text = file.text.clone();
        (file, text, false)
    }))
}

/// Bounded project memory files to send: a file that changed since it was approved contributes
/// its approved text.
pub(crate) fn pinned_memory_files(cwd: &Path, pins: &ContentPins) -> Vec<MemoryFile> {
    let files = instruction_files(cwd);
    let items: Vec<_> = files.iter().map(InstructionFile::pin_item).collect();
    let verdicts = pins.check_all(&items);
    bounded_memory_files(files.into_iter().zip(verdicts).map(|(file, verdict)| {
        let (text, changed) = match verdict {
            Verdict::Approved => (file.text.clone(), false),
            Verdict::Changed(pin) => (
                pin.files
                    .first()
                    .and_then(|approved| approved.text.clone())
                    .unwrap_or_default(),
                true,
            ),
            Verdict::Unreadable(_) => (String::new(), true),
        };
        (file, text, changed)
    }))
}

/// Names of the instructions files and indexed skills of `cwd` that are held back for review.
/// At most `budget` bytes of skills are hashed: a skill that does not fit is not named here
/// (the turn's own thread still checks it before it offers it).
pub(crate) fn held_content(cwd: &Path, pins: &ContentPins, budget: u64) -> Vec<String> {
    let files = instruction_files(cwd);
    let items: Vec<_> = files.iter().map(InstructionFile::pin_item).collect();
    let mut held: Vec<String> = files
        .into_iter()
        .zip(pins.check_all(&items))
        .filter(|(_, verdict)| verdict.held())
        .map(|(file, _)| file.display)
        .collect();
    let (skills, items) = index_candidates(cwd, budget);
    held.extend(
        skills
            .into_iter()
            .zip(pins.check_all(&items))
            .filter(|(_, verdict)| verdict.held())
            .map(|(skill, _)| skill.name),
    );
    held
}

pub(crate) fn compose_system_prompt(base: &str, cwd: &Path, pins: &ContentPins) -> String {
    let mut prompt = base.to_owned();
    for file in pinned_memory_files(cwd, pins) {
        if file.text.is_empty() {
            continue;
        }
        prompt = format!(
            "{prompt}\n\nWorkspace instructions from {}:\n{}",
            file.display, file.text
        );
    }
    if let Some(index) = skills_index(cwd, pins) {
        prompt.push_str("\n\n");
        prompt.push_str(&index);
    }
    prompt
}

// ---- skills and custom slash commands ----

/// Most commands/skills read from one workspace.
const MAX_CUSTOM_COMMANDS: usize = 64;
const MAX_SKILLS: usize = 64;
/// Bytes read from one command/skill file.
const AGENT_FILE_BYTE_CAP: u64 = 64 * 1024;
/// Characters of a command body sent as the prompt.
const COMMAND_BODY_CHAR_CAP: usize = 32_000;
/// Characters of a skill description shown in the system prompt.
const SKILL_DESCRIPTION_CHAR_CAP: usize = 240;
/// Bytes read from a SKILL.md for its front matter (the rest is read by the model when needed).
const SKILL_METADATA_BYTE_CAP: u64 = 4 * 1024;
/// Total size of the skills index appended to the system prompt.
const SKILLS_INDEX_CHAR_CAP: usize = 4_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CustomCommand {
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) argument_hint: String,
    pub(crate) body: String,
    /// The command file.
    pub(crate) path: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AgentSkill {
    name: String,
    description: String,
    path: String,
}

/// Read a bounded regular file that resolves inside `base`. Links and escapes are ignored: these
/// files become prompt instructions, so a symlink must not pull in arbitrary host files.
fn read_agent_file_limited(base: &Path, path: &Path, limit: u64) -> Option<String> {
    if !fs::symlink_metadata(path).ok()?.file_type().is_file() {
        return None;
    }
    let inside = lumen_common::paths::canonicalize(path)
        .ok()
        .zip(lumen_common::paths::canonicalize(base).ok())
        .is_some_and(|(file, base)| file.starts_with(base));
    if !inside {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(limit)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn read_agent_file(base: &Path, path: &Path) -> Option<String> {
    read_agent_file_limited(base, path, AGENT_FILE_BYTE_CAP)
}

/// Split YAML front matter (`---` ... `---`) from the markdown body. Only flat `key: value`
/// pairs are read; other front matter is left alone.
fn split_frontmatter(text: &str) -> (String, String) {
    let (first, rest) = match text.split_once('\n') {
        Some(pair) => pair,
        None => return (String::new(), text.to_owned()),
    };
    if first.trim_end_matches('\r').trim() != "---" {
        return (String::new(), text.to_owned());
    }
    let mut meta = String::new();
    let mut body_start = 0usize;
    let mut offset = 0usize;
    for line in rest.split_inclusive('\n') {
        offset += line.len();
        if line.trim_end_matches(['\r', '\n']).trim() == "---" {
            body_start = offset;
            break;
        }
        meta.push_str(line);
    }
    if body_start == 0 {
        return (String::new(), text.to_owned());
    }
    let body = rest.get(body_start..).unwrap_or("").trim_start().to_owned();
    (meta, body)
}

fn frontmatter_value(meta: &str, key: &str) -> Option<String> {
    for line in meta.lines() {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.trim().eq_ignore_ascii_case(key) {
            let value = value.trim();
            let value = value
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .or_else(|| value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')))
                .unwrap_or(value);
            return Some(value.to_owned());
        }
    }
    None
}

fn collect_command_files(
    base: &Path,
    dir: &Path,
    prefix: &str,
    depth: usize,
    commands: &mut Vec<CustomCommand>,
    seen: &mut HashSet<String>,
) {
    if depth > 2 || commands.len() >= MAX_CUSTOM_COMMANDS {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut children: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    children.sort();
    for child in children {
        if commands.len() >= MAX_CUSTOM_COMMANDS {
            return;
        }
        let Ok(meta) = fs::symlink_metadata(&child) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let Some(name) = child.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if meta.is_dir() {
            if name.starts_with('.') {
                continue;
            }
            let nested = format!("{prefix}{name}:");
            collect_command_files(base, &child, &nested, depth + 1, commands, seen);
            continue;
        }
        if !meta.is_file() || !name.to_ascii_lowercase().ends_with(".md") {
            continue;
        }
        let stem = name.trim_end_matches(".md").trim_end_matches(".MD");
        if stem.is_empty() {
            continue;
        }
        let command_name = format!("{prefix}{stem}").to_ascii_lowercase();
        if !seen.insert(command_name.clone()) {
            continue;
        }
        let Some(text) = read_agent_file(base, &child) else {
            continue;
        };
        let (front, body) = split_frontmatter(&text);
        let body = truncate_output(body.trim(), COMMAND_BODY_CHAR_CAP);
        let description = frontmatter_value(&front, "description").unwrap_or_default();
        let argument_hint = frontmatter_value(&front, "argument-hint").unwrap_or_default();
        commands.push(CustomCommand {
            name: command_name,
            description,
            argument_hint,
            body,
            path: child,
        });
    }
}

/// Slash commands defined in `.claude/commands` (and `.agents/commands`) of the workspace and of
/// the user's home, one markdown file per command; subdirectories namespace commands as
/// `dir:name`. A workspace command shadows a personal one of the same name.
pub(crate) fn load_custom_commands(cwd: &Path) -> Vec<CustomCommand> {
    // Test builds stay independent of this machine's home.
    let home = (!cfg!(any(test, feature = "test-support")))
        .then(lumen_core::proc::home_dir)
        .flatten();
    load_commands_from(cwd, home.as_deref())
}

fn load_commands_from(cwd: &Path, home: Option<&Path>) -> Vec<CustomCommand> {
    let mut commands = Vec::new();
    let mut seen = HashSet::new();
    let roots = std::iter::once(cwd).chain(home);
    for dir in roots.flat_map(|root| {
        [".claude/commands", ".agents/commands"].map(|relative| root.join(relative))
    }) {
        let Ok(meta) = fs::symlink_metadata(&dir) else {
            continue;
        };
        if !meta.is_dir() || meta.file_type().is_symlink() {
            continue;
        }
        collect_command_files(&dir, &dir, "", 0, &mut commands, &mut seen);
    }
    commands
}

fn expand_placeholders(body: &str, args: &str, words: &[String]) -> (String, bool) {
    let mut out = String::with_capacity(body.len());
    let mut used = false;
    let mut at = 0usize;
    while let Some(offset) = body[at..].find('$') {
        let start = at + offset;
        out.push_str(&body[at..start]);
        let rest = &body[start + 1..];
        if let Some(after) = rest.strip_prefix("ARGUMENTS") {
            out.push_str(args);
            used = true;
            at = body.len() - after.len();
            continue;
        }
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if digits.is_empty() {
            out.push('$');
            at = start + 1;
            continue;
        }
        let index = digits.parse::<usize>().unwrap_or(0);
        if let Some(word) = index.checked_sub(1).and_then(|index| words.get(index)) {
            out.push_str(word);
        }
        used = true;
        at = start + 1 + digits.len();
    }
    out.push_str(&body[at..]);
    (out, used)
}

/// Expand a custom slash command (`/name rest`) into the prompt to send. `None` when no command
/// file matches; `Some(Err(..))` for an unusable command line.
pub(crate) fn expand_custom_command(
    cwd: &Path,
    command: &str,
    args: &str,
) -> Option<Result<String, String>> {
    let name = command.trim().trim_start_matches('/').to_ascii_lowercase();
    if name.is_empty() {
        return None;
    }
    let loaded = load_custom_commands(cwd);
    let found = loaded.iter().find(|entry| entry.name == name)?;
    if found.body.trim().is_empty() {
        return Some(Err(lumen_i18n::tr_with(
            "korean.msg.command_is_empty",
            &[("name", &name)],
        )));
    }
    let trimmed_args = args.trim();
    let words = if trimmed_args.is_empty() {
        Vec::new()
    } else {
        match crate::slash::words::split_words(trimmed_args) {
            Ok(words) => words,
            Err(err) => return Some(Err(format!("/{name}: {err}"))),
        }
    };
    let (mut prompt, used) = expand_placeholders(&found.body, trimmed_args, &words);
    if !used && !trimmed_args.is_empty() {
        prompt.push_str("\n\nArguments: ");
        prompt.push_str(trimmed_args);
    }
    Some(Ok(prompt))
}

/// Skills are `SKILL.md` files under `.claude/skills`, `.agents/skills` and `.lumen/skills`
/// (where installs go); only the name and description are injected, and the model reads the body
/// with `read_file` when a task matches.
fn load_skills(cwd: &Path) -> Vec<AgentSkill> {
    let mut skills: Vec<AgentSkill> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for relative in [".claude/skills", ".agents/skills", ".lumen/skills"] {
        let base = cwd.join(relative);
        let Ok(meta) = fs::symlink_metadata(&base) else {
            continue;
        };
        if !meta.is_dir() || meta.file_type().is_symlink() {
            continue;
        }
        let Ok(entries) = fs::read_dir(&base) else {
            continue;
        };
        let mut dirs: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        dirs.sort();
        for dir in dirs {
            if skills.len() >= MAX_SKILLS {
                break;
            }
            let Ok(meta) = fs::symlink_metadata(&dir) else {
                continue;
            };
            if !meta.is_dir() || meta.file_type().is_symlink() {
                continue;
            }
            let Some(dir_name) = dir.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let skill_file = dir.join("SKILL.md");
            let Some(text) = read_agent_file_limited(&base, &skill_file, SKILL_METADATA_BYTE_CAP)
            else {
                continue;
            };
            let (front, body) = split_frontmatter(&text);
            let name = frontmatter_value(&front, "name")
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| dir_name.to_string());
            let key = name.to_ascii_lowercase();
            if !seen.insert(key) {
                continue;
            }
            let description = frontmatter_value(&front, "description").unwrap_or_else(|| {
                body.lines()
                    .find(|line| {
                        let trimmed = line.trim();
                        !trimmed.is_empty() && !trimmed.starts_with('#')
                    })
                    .unwrap_or("")
                    .to_owned()
            });
            let description: String = description
                .replace('\n', " ")
                .chars()
                .take(SKILL_DESCRIPTION_CHAR_CAP)
                .collect();
            let path = format!("{relative}/{dir_name}/SKILL.md");
            skills.push(AgentSkill {
                name,
                description: description.trim().to_owned(),
                path,
            });
        }
    }
    skills
}

/// A skill a plugin contributes; the file is read like a workspace skill and may live outside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PluginSkill {
    pub(crate) plugin: String,
    pub(crate) name: String,
    pub(crate) description: String,
    /// Absolute path of the skill file, already confined to the plugin folder.
    pub(crate) path: PathBuf,
}

type SkillSets = std::collections::BTreeMap<String, Vec<PluginSkill>>;

/// Skills per holder (one application state), so two states never replace each other's set.
static PLUGIN_SKILLS: std::sync::Mutex<SkillSets> = std::sync::Mutex::new(SkillSets::new());

/// Replace the skills `holder`'s active plugins contribute. Returns true when the set changed.
pub(crate) fn set_plugin_skills(holder: &str, skills: Vec<PluginSkill>) -> bool {
    let mut guard = PLUGIN_SKILLS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if guard
        .get(holder)
        .map_or(skills.is_empty(), |old| *old == skills)
    {
        return false;
    }
    if skills.is_empty() {
        guard.remove(holder);
    } else {
        guard.insert(holder.to_owned(), skills);
    }
    true
}

fn plugin_skills() -> Vec<PluginSkill> {
    PLUGIN_SKILLS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .values()
        .flatten()
        .cloned()
        .collect()
}

/// The plugin skills as list entries for the Skills page.
pub(crate) fn plugin_skill_entries() -> Vec<crate::skills::SkillEntry> {
    plugin_skills()
        .into_iter()
        .map(|skill| crate::skills::SkillEntry {
            display: format!("{}: {}", skill.plugin, skill.path.display()),
            pin_key: content_pins::plugin_key(&skill.plugin, &skill.name),
            name: skill.name,
            description: skill.description,
            argument_hint: String::new(),
            kind: crate::skills::SkillKind::Skill,
            scope: crate::skills::SkillScope::Plugin,
            source: "plugin",
            path: skill.path,
            enabled: true,
            freshness: crate::skills::SkillFreshness::Local,
            review: crate::skills::ContentReview::default(),
        })
        .collect()
}

/// The text of the skills index line of each skill, for its always-loaded cost.
pub(crate) fn skill_index_line(name: &str, description: &str, path: &str) -> String {
    let description: String = description
        .chars()
        .take(SKILL_DESCRIPTION_CHAR_CAP)
        .collect();
    let mut line = format!("- {name}");
    if !description.is_empty() {
        line.push_str(": ");
        line.push_str(&description);
    }
    line.push_str(" [");
    line.push_str(path);
    line.push(']');
    line
}

/// Whether the skills index of a turn names the skill file at `path`.
pub(crate) fn in_skills_index(cwd: &Path, path: &Path) -> bool {
    load_skills(cwd)
        .iter()
        .any(|skill| cwd.join(&skill.path) == path)
        || plugin_skills().iter().any(|skill| skill.path == path)
}

type PinItem = (String, Snapshot, PathBuf);

/// The skills the index can name, each with what pins it. A skill that cannot be read, or whose
/// bytes do not fit in `budget`, is left out.
fn index_candidates(cwd: &Path, mut budget: u64) -> (Vec<AgentSkill>, Vec<PinItem>) {
    let mut skills = Vec::new();
    let mut items = Vec::new();
    for skill in load_skills(cwd) {
        let file = cwd.join(&skill.path);
        let Some(dir) = file.parent() else { continue };
        let Some(listing) = Listing::of(dir) else {
            continue;
        };
        let Some(left) = budget.checked_sub(listing.cost()) else {
            continue;
        };
        budget = left;
        items.push((
            content_pins::skill_key(dir),
            listing.snapshot(),
            dir.to_path_buf(),
        ));
        skills.push(skill);
    }
    for plugin in plugin_skills() {
        if skills.len() >= MAX_SKILLS {
            break;
        }
        if skills
            .iter()
            .any(|known| known.name.eq_ignore_ascii_case(&plugin.name))
        {
            continue;
        }
        let size = fs::symlink_metadata(&plugin.path).map_or(0, |meta| meta.len());
        let Some(left) = budget.checked_sub(size) else {
            continue;
        };
        budget = left;
        let Some(snapshot) = Snapshot::of_file(&plugin.path) else {
            continue;
        };
        items.push((
            content_pins::plugin_key(&plugin.plugin, &plugin.name),
            snapshot,
            plugin.path.clone(),
        ));
        skills.push(AgentSkill {
            name: plugin.name,
            description: plugin
                .description
                .chars()
                .take(SKILL_DESCRIPTION_CHAR_CAP)
                .collect(),
            path: plugin.path.to_string_lossy().into_owned(),
        });
    }
    (skills, items)
}

/// About what the skills index of a turn in `cwd` will hold, without checking any pin.
pub(crate) fn skills_index_estimate(cwd: &Path) -> String {
    let mut out = String::new();
    let (skills, plugins) = (load_skills(cwd), plugin_skills());
    let listed = skills
        .iter()
        .map(|skill| skill_index_line(&skill.name, &skill.description, &skill.path))
        .chain(plugins.iter().map(|skill| {
            let path = skill.path.to_string_lossy();
            skill_index_line(&skill.name, &skill.description, &path)
        }));
    for line in listed.take(MAX_SKILLS) {
        if out.len() >= SKILLS_INDEX_CHAR_CAP {
            break;
        }
        out.push_str(&line);
        out.push('\n');
    }
    out
}

fn skills_index(cwd: &Path, pins: &ContentPins) -> Option<String> {
    let (candidates, items) = index_candidates(cwd, u64::MAX);
    // A skill that changed since it was approved is not offered.
    let skills: Vec<AgentSkill> = candidates
        .into_iter()
        .zip(pins.check_all(&items))
        .filter(|(_, verdict)| !verdict.held())
        .map(|(skill, _)| skill)
        .collect();
    if skills.is_empty() {
        return None;
    }
    let mut out = String::from(
        "Available skills (when a task matches one, read its SKILL.md with read_file and follow it):",
    );
    for skill in skills {
        if out.len() >= SKILLS_INDEX_CHAR_CAP {
            out.push_str("\n- … more skills not listed");
            break;
        }
        out.push('\n');
        out.push_str(&skill_index_line(
            &skill.name,
            &skill.description,
            &skill.path,
        ));
    }
    Some(out)
}

// ---- @file attachments ----

/// Most `@path` attachments added to one prompt.
const MAX_MENTION_ATTACHMENTS: usize = 4;

/// Bytes read from one attached file.
const ATTACH_BYTE_CAP: u64 = 128 * 1024;

/// Characters of an attached file sent to the model.
const ATTACH_CHAR_CAP: usize = 32_000;

/// Whether the files `attached` adds to the typed `prompt` are longer than one attachment may
/// be: such a prompt is never stored inline in the session.
pub(crate) fn over_attach_cap(attached: &str, prompt: &str) -> bool {
    attached
        .chars()
        .count()
        .saturating_sub(prompt.chars().count())
        > ATTACH_CHAR_CAP
}

/// A code fence longer than any in `content`, so that the file stays one block.
fn fence_for(content: &str) -> String {
    let longest = content
        .lines()
        .map(|line| {
            line.trim_start_matches(' ')
                .chars()
                .take_while(|ch| *ch == '`')
                .count()
        })
        .max()
        .unwrap_or(0);
    "`".repeat(longest.max(2) + 1)
}

/// Extract the path from an `@path` token, ignoring wrapping and trailing punctuation.
fn mention_path(token: &str) -> Option<&str> {
    let token = token.trim_start_matches(['(', '[', '{', '"', '\'', '`', '<']);
    let rest = token.strip_prefix('@')?;
    let cleaned = rest.trim_end_matches([
        ',', '.', ')', ']', '}', ':', ';', '!', '?', '"', '\'', '`', '>',
    ]);
    (!cleaned.is_empty()).then_some(cleaned)
}

pub(crate) fn expand_mentions(raw: &str, cwd: &Path) -> String {
    let mut expanded = raw.to_owned();
    let mut attached = 0usize;
    let mut seen: HashSet<&str> = HashSet::new();
    let root_canon = lumen_common::paths::canonicalize(cwd).ok();
    for token in raw.split_whitespace() {
        if attached >= MAX_MENTION_ATTACHMENTS {
            break;
        }
        let Some(cleaned) = mention_path(token) else {
            continue;
        };
        if !seen.insert(cleaned) {
            continue;
        }
        let blocked = cleaned.split(['/', '\\']).any(is_secret_component);
        if blocked {
            expanded.push_str(&format!(
                "\n\n[attached file @{cleaned}: blocked sensitive path]\n"
            ));
            continue;
        }
        let requested = if Path::new(cleaned).is_absolute() {
            PathBuf::from(cleaned)
        } else {
            cwd.join(cleaned)
        };
        // Handles such as `@alice` are plain text: only attach paths that exist.
        let Ok(path) = lumen_common::paths::canonicalize(&requested) else {
            continue;
        };
        if let Some(root_canon) = &root_canon
            && !path.starts_with(root_canon)
        {
            expanded.push_str(&format!(
                "\n\n[attached file @{cleaned}: blocked outside workspace]\n"
            ));
            continue;
        }
        // The check above saw the name the user typed; a link can hide what it points at.
        if let Some(root_canon) = &root_canon
            && path.strip_prefix(root_canon).is_ok_and(is_secret_path)
        {
            expanded.push_str(&format!(
                "\n\n[attached file @{cleaned}: blocked sensitive path]\n"
            ));
            continue;
        }
        if path.is_dir() {
            expanded.push_str(&format!("\n\n[attached file @{cleaned}: is a directory]\n"));
            continue;
        }
        let content = (|| -> Option<String> {
            let file = fs::File::open(&path).ok()?;
            let mut bytes = Vec::new();
            file.take(ATTACH_BYTE_CAP).read_to_end(&mut bytes).ok()?;
            Some(String::from_utf8_lossy(&bytes).into_owned())
        })();
        match content {
            Some(content) => {
                let content = truncate_output(&content, ATTACH_CHAR_CAP);
                let fence = fence_for(&content);
                expanded.push_str(&format!(
                    "\n\n[attached file @{cleaned}]\n{fence}\n{content}\n{fence}\n"
                ));
                attached += 1;
            }
            None => {
                expanded.push_str(&format!("\n\n[attached file @{cleaned}: unreadable]\n"));
            }
        }
    }
    expanded
}

#[cfg(test)]
mod tests;
