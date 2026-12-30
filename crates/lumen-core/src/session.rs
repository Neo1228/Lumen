//! Conversation model shared by the desktop app, the headless CLI and the remote server:
//! sessions, messages, and the pure functions that fingerprint and merge session lists.
//!
//! No I/O beyond the clock; persistence stays with the caller.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::lenient::Extra;

pub use crate::shake::ShakeMark;
pub use lumen_common::ToolStatus;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RoleKind {
    User,
    Assistant,
    System,
}

/// A role a newer build added reads as a note of the system.
fn role_or_system<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<RoleKind, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(RoleKind::deserialize(value).unwrap_or(RoleKind::System))
}

/// What a call acts on. The built-in agent's `detail` starts with the tool's own name
/// (`read_file src/lib.rs`), which every place that names the tool would otherwise show twice.
#[must_use]
pub fn tool_target<'a>(name: &str, detail: &'a str) -> &'a str {
    detail
        .strip_prefix(name)
        .and_then(|rest| rest.strip_prefix(' '))
        .unwrap_or(detail)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolNote {
    pub name: String,
    pub detail: String,
    /// Wire form of [`ToolStatus`]; kept a string so saved sessions and providers stay compatible.
    pub status: String,
    /// Bounded tool output, replayed to the model on later turns with a truncation note.
    #[serde(default)]
    pub result: String,
    /// The provider's id of this call, when it has one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    /// The `id` of the subagent call this call ran under (`""` for the main agent).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub parent: String,
}

/// One round of tool calls of a reply, as it went to the model: what it said, what it called and
/// what each call answered. Later turns send it back as structured calls and results, so the
/// cached prefix of the conversation stays the same.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolRound {
    /// Text the model said before the calls of this round.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// Opaque reasoning items a wire format wants back with its calls, kept verbatim.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reasoning: Vec<serde_json::Value>,
    pub calls: Vec<ToolExchange>,
    /// How many of the reply's [`Msg::tools`] rows the rounds up to this one stand for, set by
    /// the host that keeps them.
    #[serde(default)]
    pub rows: usize,
}

impl ToolRound {
    /// Bytes of text the round holds, for memory accounting.
    #[must_use]
    pub fn text_bytes(&self) -> usize {
        let calls: usize = self
            .calls
            .iter()
            .map(|call| call.id.len() + call.name.len() + call.arguments.len() + call.result.len())
            .sum();
        let reasoning: usize = self.reasoning.iter().map(json_bytes).sum();
        self.text.len() + calls + reasoning
    }
}

/// Bytes of the strings in `value`.
fn json_bytes(value: &serde_json::Value) -> usize {
    use serde_json::Value;
    match value {
        Value::String(text) => text.len(),
        Value::Array(items) => items.iter().map(json_bytes).sum(),
        Value::Object(map) => map
            .iter()
            .map(|(key, value)| key.len() + json_bytes(value))
            .sum(),
        _ => 8,
    }
}

/// One call of a [`ToolRound`] and its result.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolExchange {
    /// The provider's id of the call; empty where the wire matches results by position.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    pub name: String,
    /// The arguments as a JSON object.
    pub arguments: String,
    /// The result as the model read it; a long one is cut and names where the whole is kept.
    pub result: String,
}

impl ToolNote {
    pub fn state(&self) -> ToolStatus {
        ToolStatus::parse(&self.status)
    }
}

/// A content-addressed image attached to a message: the bytes live in `<data dir>/attachments/`
/// under `sha256`, and this record lets the session replay them on later turns.
/// The user's answer to one approval request, kept as the transcript's audit trail.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decision {
    pub tool: String,
    pub detail: String,
    pub allowed: bool,
    /// What allowed a call nobody was asked about (`accept_edits`, `auto_mode`, `saved_rule`,
    /// `full_access`, `computer_setting`); `None` for an answer to a card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MsgImage {
    #[serde(default)]
    pub name: String,
    pub media_type: String,
    /// SHA-256 hex of the image bytes (also the file name in the attachment store).
    pub sha256: String,
    /// Byte length of the stored image.
    #[serde(default)]
    pub bytes: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Msg {
    #[serde(deserialize_with = "role_or_system")]
    pub role: RoleKind,
    #[serde(default)]
    pub text: String,
    /// Images sent with this message, as references into the attachment store.
    #[serde(default)]
    pub images: Vec<MsgImage>,
    #[serde(default)]
    pub thought: String,
    #[serde(default)]
    pub thought_secs: Option<u32>,
    /// How long the whole turn behind this reply ran; unknown for older sessions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worked_secs: Option<u32>,
    #[serde(default)]
    pub tools: Vec<ToolNote>,
    /// The calls of `tools` as the model made them, for later requests. Empty for replies saved
    /// before they were kept and for agents that keep their own history; not written while empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rounds: Vec<ToolRound>,
    /// Bytes of `text` the model said before its first tool call; they read above the calls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead: Option<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub decisions: Vec<Decision>,
    #[serde(default)]
    pub error: bool,
    #[serde(default)]
    pub tokens: u64,
    /// Prompt tokens of this turn served from the provider cache (included in `tokens`).
    #[serde(default)]
    pub cached_tokens: u64,
    /// Prompt tokens of this turn written to the provider cache (included in `tokens`). Not
    /// written while zero, so earlier files keep their exact bytes.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub cache_write_tokens: u64,
    #[serde(default)]
    pub cost_usd: f64,
    /// What the turn's model calls were made of. Not written for turns that reported none, so
    /// earlier files keep their exact bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage_detail: Option<Box<UsageDetail>>,
    /// When the message was created, in Unix seconds. `0` means unknown (sessions saved by
    /// earlier builds); an unknown time is not written, so old files keep their exact bytes.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub timestamp: u64,
    /// Set on the rolling context note: how many earlier messages were left out of requests.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub omitted: u64,
    /// What of this message is left out of requests (see [`crate::shake`]). Not written while
    /// nothing is, so unshaken files keep their exact bytes.
    #[serde(default, skip_serializing_if = "ShakeMark::is_none")]
    pub shake: ShakeMark,
    /// The prompt as it was sent, its `@file` attachments included, when that differs from
    /// `text`: later turns replay it, so an attachment does not vanish after one turn.
    /// Once `attached_ref` is set this is the stand-in, without the attached files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attached: Option<String>,
    /// The id under which the whole prompt of `attached` is kept outside the session, set when
    /// a shake or the size cap took the attached files out of it (see [`crate::shake`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attached_ref: Option<String>,
    /// Estimated tokens taken out of `attached` when its files left the session.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub attached_cut_tokens: u64,
    /// Who was answering when this reply failed, so its buttons act there. Boxed: rare.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed_on: Option<Box<FailedOn>>,
    /// Set on a row the app wrote itself that needs its own buttons.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::lenient::or_default"
    )]
    pub notice: Option<MsgNotice>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// What a row written by the app is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MsgNotice {
    /// Spending reached a limit; the next turn waits for the person.
    SpendPause,
}

/// The provider and model of a turn that failed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailedOn {
    pub provider: String,
    pub model: String,
}

/// The parts of a turn's usage that [`Msg::tokens`] and the cache counters do not say.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UsageDetail {
    /// Completion tokens (included in [`Msg::tokens`]).
    #[serde(default)]
    pub output_tokens: u64,
    /// Model calls made beside the conversation: side requests and compaction summaries.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub aux_calls: u32,
    /// Requests of this turn that could not reuse the prompt cache.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cache_breaks: Vec<CacheBreakNote>,
}

/// One request that could not reuse the prompt cache.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CacheBreakNote {
    /// The provider's name for the cause (`model`, `tools`, `history`, ...).
    pub cause: String,
    /// Prompt tokens written to the cache after it; 0 when the provider does not report them.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub write_tokens: u64,
    /// Estimated price of writing those tokens over reading them from the cache.
    #[serde(default)]
    pub extra_usd: f64,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference"
)]
fn is_zero_u32(value: &u32) -> bool {
    *value == 0
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference"
)]
fn is_zero(value: &u64) -> bool {
    *value == 0
}

impl Msg {
    fn with_role(role: RoleKind, text: impl Into<String>) -> Self {
        Self {
            extra: Default::default(),
            role,
            text: text.into(),
            images: Vec::new(),
            thought: String::new(),
            thought_secs: None,
            worked_secs: None,
            tools: Vec::new(),
            rounds: Vec::new(),
            lead: None,
            decisions: Vec::new(),
            error: false,
            tokens: 0,
            cached_tokens: 0,
            cache_write_tokens: 0,
            cost_usd: 0.0,
            usage_detail: None,
            timestamp: 0,
            omitted: 0,
            shake: ShakeMark::default(),
            attached: None,
            attached_ref: None,
            attached_cut_tokens: 0,
            failed_on: None,
            notice: None,
        }
    }

    /// Add a round to a reply; the rows it has now are the ones its rounds stand for.
    pub fn keep_round(&mut self, mut round: ToolRound) {
        round.rows = self.tools.len();
        self.rounds.push(round);
    }

    /// The rows of calls no round holds: the turn ended before their round was complete.
    #[must_use]
    pub fn unrecorded_tools(&self) -> &[ToolNote] {
        let covered = self.rounds.last().map_or(0, |round| round.rows);
        self.tools.get(covered..).unwrap_or_default()
    }

    /// The same message stamped with `unix_secs`.
    #[must_use]
    pub fn at(mut self, unix_secs: u64) -> Self {
        self.timestamp = unix_secs;
        self
    }

    pub fn user(text: impl Into<String>) -> Self {
        Self::with_role(RoleKind::User, text)
    }

    pub fn assistant(text: impl Into<String>) -> Self {
        Self::with_role(RoleKind::Assistant, text)
    }

    pub fn system(text: impl Into<String>) -> Self {
        Self::with_role(RoleKind::System, text)
    }
}

/// Reply quote carried by a sent message: `> Replying to <head>:` then the quoted lines, a blank
/// line and the user's own words. Returns `(head, first quoted line, remaining body)`.
pub fn reply_quote(text: &str) -> Option<(&str, &str, &str)> {
    let (head, after) = text.split_once('\n')?;
    let head = head.strip_prefix("> Replying to ")?.strip_suffix(':')?; // i18n-ignore
    let mut excerpt: Option<&str> = None;
    let mut offset = 0_usize;
    let mut saw_quote = false;
    for line in after.split_inclusive('\n') {
        let stripped = line.strip_suffix('\n').unwrap_or(line);
        if let Some(quoted) = stripped.strip_prefix("> ") {
            saw_quote = true;
            if excerpt.is_none() && !quoted.trim().is_empty() {
                excerpt = Some(quoted);
            }
            offset += line.len();
            continue;
        }
        if stripped == ">" || stripped.trim().is_empty() {
            offset += line.len();
            if saw_quote {
                break;
            }
            continue;
        }
        if saw_quote {
            break;
        }
        return None;
    }
    let excerpt = excerpt?;
    let rest = after.get(offset..)?;
    Some((head, excerpt, rest))
}

/// What a prompt's bubble shows, and what selection and find offsets into a prompt count in:
/// the words after its reply quote, inline markers removed.
#[must_use]
pub fn prompt_plain(text: &str) -> String {
    let body = reply_quote(text).map_or(text, |(_, _, rest)| rest);
    crate::markdown::inline_plain(body)
}

/// Longest quote a reply carries.
const REPLY_EXCERPT_MAX: usize = 500;

/// The message's own words for a reply quote: fences and markdown markers dropped, capped with "…".
pub fn reply_excerpt(text: &str) -> String {
    let own = text
        .lines()
        .filter(|line| {
            let t = line.trim_start();
            !t.starts_with("```") && !t.starts_with("~~~")
        })
        .map(|line| {
            let t = line.trim_start();
            let t = t.trim_start_matches('#').trim_start();
            let t = t.strip_prefix("> ").unwrap_or(t);
            t.strip_prefix("- ")
                .or_else(|| t.strip_prefix("* "))
                .unwrap_or(t)
        })
        .collect::<Vec<_>>()
        .join("\n");
    let own = own.trim();
    if own.chars().count() <= REPLY_EXCERPT_MAX {
        return own.to_owned();
    }
    let cut: String = own.chars().take(REPLY_EXCERPT_MAX - 1).collect();
    format!("{}…", cut.trim_end())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Session {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    #[serde(default = "default_session_title")]
    pub title: String,
    #[serde(default)]
    pub badge: String,
    #[serde(default)]
    pub badge_color: u8,
    #[serde(default)]
    pub messages: Vec<Msg>,
    #[serde(default)]
    pub updated: u64,
    #[serde(default)]
    pub unread: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

pub const NEW_SESSION_TITLE: &str = "New session";

fn default_session_title() -> String {
    NEW_SESSION_TITLE.to_owned()
}

/// First line of the system message that replaces compacted history.
pub const COMPACT_MARKER: &str = "[Compacted earlier session context]";

/// Marker written by earlier builds; still recognised when loading old sessions.
const LEGACY_COMPACT_MARKER: &str = "[Compacted earlier conversation]";

pub fn is_compact_summary(text: &str) -> bool {
    text.starts_with(COMPACT_MARKER) || text.starts_with(LEGACY_COMPACT_MARKER)
}

fn fp_mix(hash: &mut u64, value: u64) {
    *hash = (*hash ^ value).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    *hash ^= *hash >> 32;
}

/// Mix every byte of `text`, eight at a time: a mid-text edit must change the fingerprint
/// (hashing only the ends missed equal-length edits) yet cost ~1 ns per 8 bytes.
fn fp_mix_text(hash: &mut u64, text: &str) {
    let bytes = text.as_bytes();
    fp_mix(hash, bytes.len() as u64);
    let (words, tail) = bytes.as_chunks::<8>();
    for word in words {
        fp_mix(hash, u64::from_le_bytes(*word));
    }
    if !tail.is_empty() {
        let mut last = [0u8; 8];
        last[..tail.len()].copy_from_slice(tail);
        fp_mix(hash, u64::from_le_bytes(last));
    }
}

/// Fingerprint of one message, independent of its position in a session.
pub fn message_fingerprint(msg: &Msg) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    fp_mix(&mut hash, msg.role as u64);
    fp_mix_text(&mut hash, &msg.text);
    fp_mix_text(&mut hash, &msg.thought);
    fp_mix(&mut hash, u64::from(msg.thought_secs.unwrap_or(u32::MAX)));
    fp_mix(&mut hash, u64::from(msg.worked_secs.unwrap_or(u32::MAX)));
    fp_mix(&mut hash, u64::from(msg.error));
    fp_mix(&mut hash, msg.tokens);
    fp_mix(&mut hash, msg.cached_tokens);
    if msg.cache_write_tokens != 0 {
        fp_mix(&mut hash, msg.cache_write_tokens);
    }
    fp_mix(&mut hash, msg.cost_usd.to_bits());
    if let Some(detail) = &msg.usage_detail {
        fp_mix(&mut hash, detail.output_tokens);
        fp_mix(&mut hash, u64::from(detail.aux_calls));
        for note in &detail.cache_breaks {
            fp_mix_text(&mut hash, &note.cause);
            fp_mix(&mut hash, note.write_tokens);
            fp_mix(&mut hash, note.extra_usd.to_bits());
        }
    }
    // Mixed only when set, so a message without a time keeps its earlier fingerprint.
    if msg.timestamp != 0 {
        fp_mix(&mut hash, msg.timestamp);
    }
    fp_mix(&mut hash, msg.tools.len() as u64);
    for tool in &msg.tools {
        fp_mix_text(&mut hash, &tool.name);
        fp_mix_text(&mut hash, &tool.detail);
        fp_mix_text(&mut hash, &tool.status);
        fp_mix_text(&mut hash, &tool.result);
    }
    // Mixed only when set, so a message without rounds keeps its earlier fingerprint.
    for round in &msg.rounds {
        fp_mix_text(&mut hash, &round.text);
        for item in &round.reasoning {
            fp_mix_text(&mut hash, &item.to_string());
        }
        for call in &round.calls {
            fp_mix_text(&mut hash, &call.id);
            fp_mix_text(&mut hash, &call.name);
            fp_mix_text(&mut hash, &call.arguments);
            fp_mix_text(&mut hash, &call.result);
        }
    }
    // Mixed only when set, so a message without decisions keeps its earlier fingerprint.
    for decision in &msg.decisions {
        fp_mix_text(&mut hash, &decision.tool);
        fp_mix_text(&mut hash, &decision.detail);
        fp_mix(&mut hash, u64::from(decision.allowed));
        if let Some(by) = &decision.by {
            fp_mix_text(&mut hash, by);
        }
    }
    fp_mix(&mut hash, msg.images.len() as u64);
    for image in &msg.images {
        fp_mix_text(&mut hash, &image.name);
        fp_mix_text(&mut hash, &image.media_type);
        fp_mix_text(&mut hash, &image.sha256);
        fp_mix(&mut hash, image.bytes);
    }
    // Mixed only when set, so an unshaken message keeps its earlier fingerprint.
    if !msg.shake.is_none() {
        fp_mix(&mut hash, u64::from(msg.shake.tools));
        fp_mix(&mut hash, u64::from(msg.shake.images));
        fp_mix(&mut hash, u64::from(msg.shake.blocks_over));
    }
    if let Some(attached) = &msg.attached {
        fp_mix_text(&mut hash, attached);
    }
    if let Some(id) = &msg.attached_ref {
        fp_mix_text(&mut hash, id);
        fp_mix(&mut hash, msg.attached_cut_tokens);
    }
    if let Some(failed) = &msg.failed_on {
        fp_mix_text(&mut hash, &failed.provider);
        fp_mix_text(&mut hash, &failed.model);
    }
    if let Some(notice) = msg.notice {
        fp_mix(&mut hash, 1 + notice as u64);
    }
    hash
}

/// Fingerprint of a run of `(role, text)` rows, the same in every process: what a later turn
/// compares to tell whether the conversation an agent remembers is still the one on screen.
pub fn rows_fingerprint<'a>(rows: impl IntoIterator<Item = (RoleKind, &'a str)>) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for (role, text) in rows {
        fp_mix(&mut hash, role as u64);
        fp_mix_text(&mut hash, text);
    }
    hash
}

fn fingerprint_meta(hash: &mut u64, session: &Session) {
    fp_mix_text(hash, &session.id);
    fp_mix_text(hash, &session.title);
    fp_mix_text(hash, &session.badge);
    fp_mix_text(hash, session.parent_id.as_deref().unwrap_or(""));
    fp_mix(hash, u64::from(session.badge_color));
    fp_mix(hash, session.updated);
    fp_mix(hash, u64::from(session.unread));
    fp_mix(hash, session.messages.len() as u64);
}

/// Change detector for one session: one pass over its text at memory speed (~GB/s).
pub fn session_fingerprint(session: &Session) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    fingerprint_meta(&mut hash, session);
    for msg in &session.messages {
        fp_mix(&mut hash, message_fingerprint(msg));
    }
    hash
}

/// Session fingerprint and the fingerprint of every message, in file order, from one pass
/// over the transcript. The journal uses the per-message fingerprints to find the unchanged
/// prefix of a session and append only what changed.
pub fn session_fingerprint_with_messages(session: &Session) -> (u64, Vec<u64>) {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    fingerprint_meta(&mut hash, session);
    let mut messages = Vec::with_capacity(session.messages.len());
    for msg in &session.messages {
        let message = message_fingerprint(msg);
        fp_mix(&mut hash, message);
        messages.push(message);
    }
    (hash, messages)
}

/// Fingerprint of an ordered list from its sessions' own fingerprints.
pub fn combine_fingerprints(fingerprints: &[u64]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    fp_mix(&mut hash, fingerprints.len() as u64);
    for fingerprint in fingerprints {
        fp_mix(&mut hash, *fingerprint);
    }
    hash
}

/// Cheap O(messages) change key: counts and text lengths only. Enough for caches over
/// data that only ever grows or is cut (search hits), never for deciding what to persist.
pub fn sessions_shape(sessions: &[Session]) -> u64 {
    let mut hash: u64 = 0x517c_c1b7_2722_0a95;
    fp_mix(&mut hash, sessions.len() as u64);
    for session in sessions {
        fp_mix(&mut hash, session.title.len() as u64);
        fp_mix(&mut hash, session.updated);
        fp_mix(&mut hash, session.messages.len() as u64);
        for msg in &session.messages {
            fp_mix(&mut hash, msg.text.len() as u64);
        }
    }
    hash
}

/// Three-way merge of sessions from another writer into `mem`.
///
/// `synced` holds each session's fingerprint at the last sync with the store.
/// - Only on disk, never seen here: added, keeping the newest-first order by `updated`.
/// - Only on disk, previously synced: deleted locally, stays deleted.
/// - On both: unchanged locally takes the disk copy; changed only locally keeps ours;
///   changed on both sides keeps the copy with more messages (ties: newer `updated`,
///   then ours).
/// - Only in memory, previously synced and unchanged: deleted elsewhere, removed.
///
/// Returns true when `mem` changed.
pub fn merge_sessions(
    mem: &mut Vec<Session>,
    disk: Vec<Session>,
    synced: &mut HashMap<String, u64>,
) -> bool {
    let mut changed = false;
    let disk_ids: HashSet<&str> = disk.iter().map(|session| session.id.as_str()).collect();
    let before = mem.len();
    mem.retain(|session| {
        if disk_ids.contains(session.id.as_str()) {
            return true;
        }
        let untouched = synced.get(&session.id) == Some(&session_fingerprint(session));
        !untouched
    });
    if mem.len() != before {
        changed = true;
    }
    synced.retain(|id, _| mem.iter().any(|s| &s.id == id) || disk_ids.contains(id.as_str()));
    let mut added: Vec<Session> = Vec::new();
    for incoming in disk {
        match mem.iter().position(|session| session.id == incoming.id) {
            Some(index) => {
                let ours = session_fingerprint(&mem[index]);
                let theirs = session_fingerprint(&incoming);
                if ours == theirs {
                    continue;
                }
                let base = synced.get(&incoming.id).copied();
                let local_untouched = base == Some(ours);
                let disk_untouched = base == Some(theirs);
                let take_disk = if local_untouched {
                    true
                } else if disk_untouched {
                    false
                } else {
                    let (a, b) = (&mem[index], &incoming);
                    (b.messages.len(), b.updated) > (a.messages.len(), a.updated)
                };
                if take_disk {
                    mem[index] = incoming;
                    changed = true;
                }
            }
            None => {
                if synced.contains_key(&incoming.id) {
                    continue;
                }
                added.push(incoming);
            }
        }
    }
    if !added.is_empty() {
        changed = true;
        let mut floor = 0;
        for session in added {
            // Newest first: land before the first session that is strictly older.
            let at = mem
                .iter()
                .skip(floor)
                .position(|existing| existing.updated < session.updated)
                .map_or(mem.len(), |offset| floor + offset);
            mem.insert(at, session);
            floor = at + 1;
        }
    }
    changed
}

/// Session id unique across processes sharing a data dir: `s<counter>-<secs>-<nonce>`.
pub fn fresh_session_id(counter: u64) -> String {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let mut seed = Vec::with_capacity(16);
    seed.extend_from_slice(&std::process::id().to_le_bytes());
    seed.extend_from_slice(&nanos.to_le_bytes());
    seed.extend_from_slice(&SEQUENCE.fetch_add(1, Ordering::Relaxed).to_le_bytes());
    format!(
        "s{counter}-{}-{:x}",
        crate::timeutil::now_secs(),
        crate::hash::fnv1a64(&seed) & 0xff_ffff
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notice_round_trips_and_an_unmarked_message_is_unchanged() {
        let plain = Msg::assistant("paused");
        assert!(
            !serde_json::to_string(&plain)
                .expect("encodes")
                .contains("notice")
        );
        let mut marked = plain.clone();
        marked.notice = Some(MsgNotice::SpendPause);
        assert_ne!(message_fingerprint(&plain), message_fingerprint(&marked));
        let saved = serde_json::to_string(&marked).expect("encodes");
        let loaded: Msg = serde_json::from_str(&saved).expect("loads");
        assert_eq!(loaded.notice, Some(MsgNotice::SpendPause));
    }

    #[test]
    fn a_message_without_usage_detail_keeps_its_bytes_and_fingerprint() {
        let old = r#"{"role":"Assistant","text":"hi","tokens":7,"cost_usd":0.5}"#;
        let msg: Msg = serde_json::from_str(old).expect("old message loads");
        assert!(msg.usage_detail.is_none());
        assert!(
            !serde_json::to_string(&msg)
                .expect("encodes")
                .contains("usage_detail")
        );
        let mut detailed = msg.clone();
        detailed.usage_detail = Some(Box::default());
        assert_ne!(message_fingerprint(&msg), message_fingerprint(&detailed));
    }

    #[test]
    fn a_failed_reply_without_a_recorded_provider_keeps_its_bytes_and_fingerprint() {
        let old = r#"{"role":"Assistant","text":"no","error":true}"#;
        let msg: Msg = serde_json::from_str(old).expect("old message loads");
        assert!(msg.failed_on.is_none());
        assert!(
            !serde_json::to_string(&msg)
                .expect("encodes")
                .contains("failed_on")
        );
        // Pinned: the value a build without the field computed.
        assert_eq!(message_fingerprint(&msg), 1_595_301_979_175_492_873);
        let mut recorded = msg.clone();
        recorded.failed_on = Some(Box::new(FailedOn {
            provider: "claude-cli".into(),
            model: "sonnet".into(),
        }));
        assert_ne!(message_fingerprint(&msg), message_fingerprint(&recorded));
        let saved = serde_json::to_string(&recorded).expect("encodes");
        let loaded: Msg = serde_json::from_str(&saved).expect("loads");
        assert_eq!(loaded.failed_on, recorded.failed_on);
        assert_eq!(size_of_val(&recorded.failed_on), size_of::<usize>());
    }

    #[test]
    fn a_decision_without_a_reason_keeps_its_bytes_and_fingerprint() {
        let old = r#"{"role":"Assistant","text":"hi","decisions":[{"tool":"run_command","detail":"ls","allowed":true}]}"#;
        let msg: Msg = serde_json::from_str(old).expect("old message loads");
        assert!(
            !serde_json::to_string(&msg)
                .expect("encodes")
                .contains("\"by\"")
        );
        // Pinned: the value a build without the field computed.
        assert_eq!(message_fingerprint(&msg), 5_605_233_354_155_332_366);
        let mut automatic = msg.clone();
        automatic.decisions[0].by = Some("auto_mode".into());
        assert_ne!(message_fingerprint(&msg), message_fingerprint(&automatic));
        let saved = serde_json::to_string(&automatic).expect("encodes");
        let loaded: Msg = serde_json::from_str(&saved).expect("loads");
        assert_eq!(loaded.decisions, automatic.decisions);
    }

    fn base(n: usize) -> Session {
        Session {
            extra: Default::default(),
            id: "s".into(),
            parent_id: None,
            title: "t".into(),
            badge: "A".into(),
            badge_color: 0,
            messages: (0..n).map(|i| Msg::user(format!("m{i}"))).collect(),
            updated: 1,
            unread: false,
        }
    }

    #[test]
    fn merge_sessions_conflict_keeps_longer_transcript() {
        let mut synced = HashMap::from([("s".to_owned(), session_fingerprint(&base(1)))]);
        let mut mem = vec![base(2)];
        assert!(merge_sessions(&mut mem, vec![base(3)], &mut synced));
        assert_eq!(mem[0].messages.len(), 3);
        let mut mem = vec![base(4)];
        assert!(!merge_sessions(&mut mem, vec![base(3)], &mut synced));
        assert_eq!(mem[0].messages.len(), 4);
    }

    #[test]
    fn merge_sessions_adds_new_newest_first_and_respects_local_delete() {
        let mut older = base(1);
        older.id = "old".into();
        older.updated = 1;
        let mut newer = base(1);
        newer.id = "new".into();
        newer.updated = 9;
        let mut mem = vec![older.clone()];
        let mut synced = HashMap::new();
        assert!(merge_sessions(
            &mut mem,
            vec![older.clone(), newer],
            &mut synced
        ));
        assert_eq!(mem[0].id, "new");
        // Previously synced and absent here: a local deletion stays deleted.
        let mut mem = vec![];
        let mut synced = HashMap::from([("old".to_owned(), session_fingerprint(&older))]);
        assert!(!merge_sessions(&mut mem, vec![older], &mut synced));
        assert!(mem.is_empty());
    }

    #[test]
    fn fingerprint_tracks_content_not_identity() {
        assert_eq!(session_fingerprint(&base(2)), session_fingerprint(&base(2)));
        assert_ne!(session_fingerprint(&base(2)), session_fingerprint(&base(3)));
        let mut flagged = base(2);
        flagged.unread = true;
        assert_ne!(session_fingerprint(&base(2)), session_fingerprint(&flagged));
    }

    #[test]
    fn fingerprint_sees_equal_length_edits_in_the_middle_of_text() {
        let long = |c: char| {
            let mut s = Session {
                messages: vec![],
                ..base(0)
            };
            let mut text = "a".repeat(200);
            text.replace_range(100..101, &c.to_string());
            s.messages.push(Msg::user(text));
            let mut m = Msg::assistant("b".repeat(300));
            m.thought = "t".repeat(300);
            m.thought.replace_range(150..151, &c.to_string());
            s.messages.push(m);
            s
        };
        assert_ne!(
            session_fingerprint(&long('x')),
            session_fingerprint(&long('y'))
        );
        // Same two edits, one in the thought only.
        let mut a = long('x');
        let mut b = long('x');
        b.messages[1].thought.replace_range(150..151, "z");
        assert_ne!(session_fingerprint(&a), session_fingerprint(&b));
        a.messages[0].text.replace_range(10..11, "q");
        assert_ne!(session_fingerprint(&a), session_fingerprint(&long('x')));
    }

    #[test]
    fn an_old_message_with_an_inline_attachment_round_trips_byte_for_byte() {
        let old = concat!(
            r#"{"role":"User","text":"see @a","images":[],"thought":"","thought_secs":null,"#,
            r#""tools":[],"error":false,"tokens":0,"cached_tokens":0,"cost_usd":0.0,"#,
            r#""attached":"see @a\n\n[attached file @a]\n```\nbody\n```\n"}"#
        );
        let msg: Msg = serde_json::from_str(old).unwrap();
        assert_eq!(msg.attached_ref, None);
        assert_eq!(serde_json::to_string(&msg).unwrap(), old);
    }

    #[test]
    fn session_json_defaults_missing_fields() {
        let session: Session = serde_json::from_str("{}").unwrap_or_else(|_| base(0));
        assert_eq!(session.title, NEW_SESSION_TITLE);
        assert!(session.messages.is_empty());
    }
}
