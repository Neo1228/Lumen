//! The evidence ledger: one append-only record per chat of what its turns were asked, ran,
//! changed, were allowed to do and spent, and how each reply's claims compare with that record.
//!
//! Records are redacted before they are written, live in `<data dir>/evidence/<chat>.jsonl`
//! readable only by the user, and stay within [`SESSION_MAX_BYTES`] per chat and
//! [`TOTAL_MAX_BYTES`] overall. Nothing is sent anywhere.

mod claims;
mod scene;
mod services;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use lumen_common::ToolStatus;
use lumen_core::session::ToolNote;
use lumen_core::timeutil::now_secs;
use lumen_provider::{ChatEvent, FileChange, ToolKind, head_tail};
use serde::{Deserialize, Serialize};

use crate::State;
use crate::chat_compact::SummaryOutcome;
use crate::session::shareable_text;
use crate::status::StatusMessage;

use claims::{Act, RunResult};
pub use claims::{CheckKind, Claim, Verdict};

const DIR: &str = "evidence";
/// Largest one chat's ledger grows before its oldest records are dropped.
const SESSION_MAX_BYTES: u64 = 8 * 1024 * 1024;
/// Most records one chat keeps.
pub(crate) const SESSION_MAX_RECORDS: usize = 20_000;
/// Largest all ledgers together; the longest untouched chats are removed first.
const TOTAL_MAX_BYTES: u64 = 128 * 1024 * 1024;
const MAX_FILES: usize = 500;
const PROMPT_CHARS: usize = 8_000;
const DETAIL_CHARS: usize = 2_000;
const OUTPUT_CHARS: usize = 2_000;
pub(crate) const TRASH: &str = "deleted";
/// Lies beside a trashed ledger while its delete can be undone: its age says since when.
const UNDOABLE: &str = "undoable";
/// How long another process leaves a trashed ledger alone: the undo window and some slack.
const TRASH_KEPT: std::time::Duration =
    crate::session_undo::UNDO_WINDOW.saturating_add(std::time::Duration::from_secs(5));
/// Most spend and file records waiting for a host that forwards them.
const FEED_MAX: usize = 512;
const LOCK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// One line of a ledger.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EvidenceRecord {
    pub ts: u64,
    #[serde(flatten)]
    pub item: EvidenceItem,
}

/// Serde skips a zero count, so earlier rows keep their bytes.
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference"
)]
fn is_zero(value: &u64) -> bool {
    *value == 0
}

/// What happened.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EvidenceItem {
    /// A prompt that started a turn.
    Prompt {
        text: String,
        provider: String,
        model: String,
    },
    /// A tool call that ended. `command` is set for calls that ran a command line; `checks`
    /// says what it tested or built, and `passed` is `None` when that cannot be told.
    Tool {
        name: String,
        detail: String,
        status: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        command: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exit: Option<i32>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        checks: Vec<CheckKind>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        passed: Option<bool>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        output: String,
        /// The subagent call this ran under.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        parent: String,
    },
    /// A workspace file a tool or command changed.
    File {
        path: String,
        added: u32,
        removed: u32,
        /// The file changed while the turn ran but no tool reported writing it, so another
        /// program may have (see [`lumen_provider::record::TurnFile::during_turn`]).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        during_turn: bool,
    },
    /// The user's answer to an approval request.
    Approval {
        tool: String,
        detail: String,
        allowed: bool,
        /// Where the answer came from (`local`, `phone`, `timeout` …); empty when unknown.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        by: String,
    },
    /// Tokens and cost of one model; `purpose` is `turn`, `explore`, `compaction` …
    Usage {
        model: String,
        purpose: String,
        input_tokens: u64,
        output_tokens: u64,
        cached_tokens: u64,
        #[serde(default, skip_serializing_if = "is_zero")]
        cache_write_tokens: u64,
        cost_usd: f64,
    },
    /// A request that could not reuse the prompt cache; `cause` and `prefix` are the
    /// provider's names for why and for the tools and system prompt sent.
    CacheBreak {
        cause: String,
        prefix: String,
        model: String,
    },
    /// A turn's end and the judgement of what its reply claimed.
    Reply {
        ok: bool,
        digest: u64,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        claims: Vec<Claim>,
    },
    /// An acceptance criterion of an orchestration task was judged, by its check `command` or by
    /// `by` (`person`, `session`). The engine writes these into the run's own ledger.
    Criterion {
        run: String,
        task: String,
        number: u32,
        text: String,
        #[serde(default)]
        command: String,
        passed: bool,
        by: String,
        #[serde(default)]
        output: String,
    },
}

impl EvidenceItem {
    /// What this record means for later claims.
    fn act(&self) -> Option<Act> {
        match self {
            Self::Tool {
                command,
                checks,
                passed,
                ..
            } if !checks.is_empty() => Some(Act::Check {
                kinds: checks.clone(),
                result: match passed {
                    Some(true) => RunResult::Passed,
                    Some(false) => RunResult::Failed,
                    None => RunResult::Unclear,
                },
                command: command.clone(),
            }),
            Self::Tool { name, status, .. }
                if ToolKind::of(name) == ToolKind::Edit
                    && ToolStatus::parse(status) == ToolStatus::Done =>
            {
                Some(Act::Edit)
            }
            Self::File { .. } => Some(Act::Edit),
            _ => None,
        }
    }
}

/// Numbers [`SessionCache::revision`]; never handed out twice, so a reloaded cache differs.
static CLAIMS_REVISION: AtomicU64 = AtomicU64::new(1);

/// What is kept in memory of one chat's ledger, enough to judge and mark replies.
#[derive(Debug, Default)]
struct SessionCache {
    acts: Vec<Act>,
    /// The claims of each reply the record does not fully back up, by the digest of its text.
    claims: HashMap<u64, Vec<Claim>>,
    /// Renewed whenever `claims` changes.
    revision: u64,
    bytes: u64,
    records: usize,
}

impl SessionCache {
    fn add(&mut self, record: &EvidenceRecord, line_bytes: u64) {
        if let Some(act) = record.item.act() {
            self.acts.push(act);
        }
        if let EvidenceItem::Reply { digest, claims, .. } = &record.item {
            if claims.iter().any(|claim| claim.verdict != Verdict::Proven) {
                self.claims.insert(*digest, claims.clone());
                self.revision = CLAIMS_REVISION.fetch_add(1, Ordering::Relaxed);
            } else if self.claims.remove(digest).is_some() {
                self.revision = CLAIMS_REVISION.fetch_add(1, Ordering::Relaxed);
            }
        }
        self.bytes += line_bytes;
        self.records += 1;
    }
}

#[derive(Debug, Default)]
pub(crate) struct EvidenceState {
    /// Read lazily: the transcript asks for claims while it draws.
    cache: RefCell<HashMap<String, SessionCache>>,
    /// The chat the Evidence page shows, with its records.
    page: Option<(String, Vec<EvidenceRecord>)>,
    /// Arguments of a `/spawn` agent's running calls.
    running: HashMap<(u32, String), String>,
    /// The model each `/spawn` agent was started with.
    agent_models: HashMap<u32, String>,
    write_failed: bool,
    /// Spend and file records not yet taken by [`State::take_turn_records`].
    feed: std::collections::VecDeque<serde_json::Value>,
}

impl EvidenceState {
    /// Deletes of an earlier run can no longer be undone: their ledgers go now.
    pub(crate) fn new(data_dir: &Path) -> Self {
        purge_deleted(data_dir);
        lumen_provider::record::prune_restore_points(data_dir);
        services::install();
        Self::default()
    }
}

/// A file name for a session id that cannot leave the ledger folder.
fn file_name(session: &str) -> String {
    let safe: String = session
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    format!("{safe}.jsonl")
}

pub(crate) fn ledger_path(data_dir: &Path, session: &str) -> PathBuf {
    data_dir.join(DIR).join(file_name(session))
}

/// A ledger's bytes, not its text: a line torn inside a character must cost only itself. Of a
/// file past twice the cap only the newest part is read.
fn read_ledger(path: &Path) -> std::io::Result<Vec<u8>> {
    let cap = SESSION_MAX_BYTES * 2;
    let mut file = fs::File::open(path)?;
    let skipped = file.metadata()?.len().saturating_sub(cap);
    file.seek(SeekFrom::Start(skipped))?;
    let mut bytes = Vec::new();
    file.take(cap).read_to_end(&mut bytes)?;
    if skipped > 0 {
        let first_break = bytes.iter().position(|byte| *byte == b'\n');
        bytes.drain(..first_break.map_or(bytes.len(), |at| at + 1));
    }
    Ok(bytes)
}

fn ledger_lines(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    bytes
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
}

/// The newest records of a ledger file; lines that do not parse are skipped.
pub(crate) fn read_records(path: &Path) -> Vec<(EvidenceRecord, u64)> {
    let bytes = read_ledger(path).unwrap_or_default();
    ledger_lines(&bytes)
        .filter_map(|line| {
            let record = serde_json::from_slice(line).ok()?;
            Some((record, line.len() as u64 + 1))
        })
        .collect()
}

fn load_cache(path: &Path) -> SessionCache {
    let mut cache = SessionCache::default();
    for (record, bytes) in read_records(path) {
        cache.add(&record, bytes);
    }
    cache
}

/// Keep the newest three quarters of a full ledger.
fn compact(path: &Path) -> std::io::Result<SessionCache> {
    // A ledger that cannot be read is left as it is, never written over.
    let text = read_ledger(path)?;
    let lines: Vec<&[u8]> = ledger_lines(&text).collect();
    let (byte_room, mut record_room) = (SESSION_MAX_BYTES / 4 * 3, SESSION_MAX_RECORDS / 4 * 3);
    let mut bytes = 0;
    let mut from = lines.len();
    while from > 0 && record_room > 0 {
        bytes += lines[from - 1].len() as u64 + 1;
        if bytes > byte_room {
            break;
        }
        record_room -= 1;
        from -= 1;
    }
    let mut kept = lines[from..].join(&b'\n');
    if !kept.is_empty() {
        kept.push(b'\n');
    }
    lumen_core::fsutil::write_private(path, kept)?;
    Ok(load_cache(path))
}

/// Remove the longest untouched ledgers until the folder is within its bounds.
fn prune(dir: &Path, keep: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<_> = entries
        .flatten()
        .filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            meta.is_file()
                .then(|| (meta.modified().ok(), meta.len(), entry.path()))
        })
        .collect();
    files.sort_by_key(|file| file.0);
    let mut total: u64 = files.iter().map(|file| file.1).sum();
    let mut count = files.len();
    for (_, len, path) in files {
        if total <= TOTAL_MAX_BYTES && count <= MAX_FILES {
            break;
        }
        if path != keep && fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
            count -= 1;
        }
    }
}

/// Remove the ledgers of deleted chats that can no longer be restored, and the restore copies
/// of their files.
pub(crate) fn purge_deleted(data_dir: &Path) {
    purge_trash(data_dir, &HashSet::new());
}

/// Whether the process that left `marker` may still undo its delete.
fn undo_open(marker: &Path) -> bool {
    fs::metadata(marker)
        .and_then(|meta| meta.modified())
        .is_ok_and(|at| !at.elapsed().is_ok_and(|age| age >= TRASH_KEPT))
}

/// [`purge_deleted`], where `given_up` names the chats whose delete this process can no longer
/// undo. Any other delete keeps its files while another process may still take it back.
fn purge_trash(data_dir: &Path, given_up: &HashSet<String>) {
    let Ok(entries) = fs::read_dir(data_dir.join(DIR)) else {
        return;
    };
    for path in entries.flatten().map(|entry| entry.path()) {
        if path.extension().is_some_and(|ext| ext == TRASH) {
            let marker = path.with_extension(UNDOABLE);
            if let Some(session) = path.file_stem().and_then(|stem| stem.to_str()) {
                if !given_up.contains(session) && undo_open(&marker) {
                    continue;
                }
                lumen_provider::record::purge_restore_points(data_dir, |name| name == session);
            }
            let _ = fs::remove_file(path);
            let _ = fs::remove_file(marker);
        }
    }
}

/// Whether the file's last line was cut off.
fn ends_mid_line(file: &mut fs::File) -> std::io::Result<bool> {
    if file.metadata()?.len() == 0 {
        return Ok(false);
    }
    file.seek(SeekFrom::End(-1))?;
    let mut last = [0_u8];
    file.read_exact(&mut last)?;
    Ok(last != *b"\n")
}

/// A stable digest of a reply's text (FNV-1a), to find its claims again.
fn digest(text: &str) -> u64 {
    text.trim()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        })
}

/// Redact, then bound.
fn clean(text: &str, limit: usize) -> String {
    head_tail(&shareable_text(text), limit)
}

/// Whether a call's one-line description names a credential file. What such a call returned is
/// not recorded: redaction only knows the shapes of some keys.
fn names_secret_file(detail: &str) -> bool {
    detail
        .split(|c: char| c.is_whitespace() || "\"'`=<>|;&()".contains(c))
        .any(|word| lumen_common::secret_paths::is_secret_path(Path::new(word)))
}

impl State {
    fn evidence_on(&self) -> bool {
        self.pane_prefs().evidence_ledger
    }

    fn append_evidence(&mut self, session: &str, item: EvidenceItem) {
        if !self.evidence_on() || session.is_empty() {
            return;
        }
        let record = EvidenceRecord {
            ts: now_secs(),
            item,
        };
        let path = ledger_path(&self.host.data_dir, session);
        if let Err(err) = self.write_evidence(session, &path, &record) {
            // Once is enough; a full disk would otherwise report every tool call.
            if !std::mem::replace(&mut self.chat.evidence.write_failed, true) {
                self.host.note(crate::i18n::tr_args(
                    "chat_agents.evidence.write_failed",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ));
            }
            return;
        }
        if let Some((shown, records)) = &mut self.chat.evidence.page
            && shown == session
        {
            records.push(record);
        }
    }

    fn write_evidence(
        &mut self,
        session: &str,
        path: &Path,
        record: &EvidenceRecord,
    ) -> std::io::Result<()> {
        let mut line = serde_json::to_string(record).map_err(std::io::Error::other)?;
        line.push('\n');
        fs::create_dir_all(self.host.data_dir.join(DIR))?;
        // Other writers of a ledger (bots, orchestration, another window) take the same lock,
        // so trimming it cannot lose their append.
        let _lock = lumen_common::fslock::lock_file(
            &lumen_orchestration::ledger::lock_path(path),
            LOCK_TIMEOUT,
        )?;
        let cache = self
            .chat
            .evidence
            .cache
            .get_mut()
            .entry(session.to_owned())
            .or_insert_with(|| load_cache(path));
        if cache.bytes + line.len() as u64 > SESSION_MAX_BYTES
            || cache.records >= SESSION_MAX_RECORDS
        {
            *cache = compact(path)?;
        }
        if path.exists() {
            let mut file = fs::OpenOptions::new().read(true).append(true).open(path)?;
            // A crash or a full disk can leave half a line: this record gets a line of its own.
            if ends_mid_line(&mut file)? {
                line.insert(0, '\n');
            }
            file.write_all(line.as_bytes())?;
        } else {
            lumen_core::fsutil::write_private(path, line.as_bytes())?;
            prune(&self.host.data_dir.join(DIR), path);
        }
        cache.add(record, line.len() as u64);
        Ok(())
    }

    /// A turn started in `session`.
    pub(crate) fn evidence_prompt(
        &mut self,
        session: &str,
        prompt: &str,
        provider: &str,
        model: &str,
    ) {
        if self.evidence_on() {
            let item = EvidenceItem::Prompt {
                text: clean(prompt, PROMPT_CHARS),
                provider: provider.to_owned(),
                model: model.to_owned(),
            };
            self.append_evidence(session, item);
        }
    }

    /// A tool call of `session` ended; `note` is its merged transcript row.
    pub(crate) fn evidence_tool(&mut self, session: &str, note: &ToolNote) {
        let status = note.state();
        // The subagent's own text and spend have their records elsewhere.
        if !self.evidence_on()
            || status == ToolStatus::Running
            || note.name == lumen_provider::SUBAGENT_MESSAGE
            || note.name == lumen_provider::SUBAGENT_USAGE
        {
            return;
        }
        let command = claims::command_line(&note.name, &note.detail).unwrap_or_default();
        let (checks, masked) = claims::classify(&command);
        let result = claims::run_result(status, masked, &note.result);
        // A call the user refused never ran, so it checked nothing.
        let checks = if result.is_some() { checks } else { Vec::new() };
        let item = EvidenceItem::Tool {
            name: note.name.clone(),
            detail: clean(&note.detail, DETAIL_CHARS),
            status: note.status.clone(),
            command: clean(&command, DETAIL_CHARS),
            exit: claims::exit_code(&note.result),
            passed: match result {
                Some(RunResult::Passed) if !checks.is_empty() => Some(true),
                Some(RunResult::Failed) if !checks.is_empty() => Some(false),
                _ => None,
            },
            checks,
            output: if names_secret_file(&note.detail) {
                "[hidden]".to_owned()
            } else {
                clean(&note.result, OUTPUT_CHARS)
            },
            parent: note.parent.clone(),
        };
        self.append_evidence(session, item);
    }

    /// The spend and file changes since the last call, as the events a remote host sends the
    /// computer that shows the chat (paths and counts, never file contents). Kept whether or
    /// not the evidence ledger is on.
    pub fn take_turn_records(&mut self) -> Vec<serde_json::Value> {
        self.chat.evidence.feed.drain(..).collect()
    }

    fn feed(&mut self, record: serde_json::Value) {
        if self.chat.evidence.feed.len() == FEED_MAX {
            self.chat.evidence.feed.pop_front();
        }
        self.chat.evidence.feed.push_back(record);
    }

    pub(crate) fn evidence_file(&mut self, session: &str, change: &FileChange) {
        self.feed(serde_json::json!({
            "event": "file_change",
            "path": change.path,
            "added": change.added,
            "removed": change.removed,
        }));
        let item = EvidenceItem::File {
            path: change.path.clone(),
            added: change.added,
            removed: change.removed,
            // A file a tool reported writing is the agent's own.
            during_turn: false,
        };
        self.append_evidence(session, item);
    }

    pub(crate) fn evidence_approval(
        &mut self,
        session: &str,
        tool: &str,
        detail: &str,
        allowed: bool,
    ) {
        self.evidence_approval_by(session, tool, detail, allowed, None);
    }

    /// [`Self::evidence_approval`], keeping where the answer came from as the row's `by`.
    pub(crate) fn evidence_approval_by(
        &mut self,
        session: &str,
        tool: &str,
        detail: &str,
        allowed: bool,
        by: Option<&str>,
    ) {
        if self.evidence_on() {
            let item = EvidenceItem::Approval {
                tool: tool.to_owned(),
                detail: clean(detail, DETAIL_CHARS),
                allowed,
                by: by.unwrap_or_default().to_owned(),
            };
            self.append_evidence(session, item);
        }
    }

    #[allow(clippy::too_many_arguments, reason = "the fields of one usage record")]
    pub(crate) fn evidence_usage(
        &mut self,
        session: &str,
        model: &str,
        purpose: &str,
        input_tokens: u64,
        output_tokens: u64,
        cached_tokens: u64,
        cache_write_tokens: u64,
        cost_usd: f64,
    ) {
        self.feed(serde_json::json!({
            "event": "usage",
            "model": model,
            "purpose": purpose,
            "input_tokens": input_tokens,
            "output_tokens": output_tokens,
            "cached_input_tokens": cached_tokens,
            "cache_write_tokens": cache_write_tokens,
            "cost_usd": cost_usd,
        }));
        let item = EvidenceItem::Usage {
            model: model.to_owned(),
            purpose: purpose.to_owned(),
            input_tokens,
            output_tokens,
            cached_tokens,
            cache_write_tokens,
            cost_usd,
        };
        self.append_evidence(session, item);
    }

    /// Record that the next request of `session` cannot reuse the cache.
    pub(crate) fn evidence_cache_break(
        &mut self,
        session: &str,
        cause: lumen_provider::CacheBreakCause,
        prefix: &str,
        model: &str,
    ) {
        self.feed(serde_json::json!({
            "event": "cache_break",
            "cause": cause.as_str(),
            "prefix": prefix,
            "model": model,
        }));
        let item = EvidenceItem::CacheBreak {
            cause: cause.as_str().to_owned(),
            prefix: prefix.to_owned(),
            model: model.to_owned(),
        };
        self.append_evidence(session, item);
    }

    /// Record what each model spent on a side request.
    pub(crate) fn record_side_spend(
        &mut self,
        session: &str,
        purpose: &str,
        outcome: &SummaryOutcome,
    ) {
        for used in &outcome.spend {
            self.evidence_usage(
                session,
                &used.model,
                purpose,
                used.input_tokens,
                used.output_tokens,
                used.cached_input_tokens,
                0,
                used.cost_usd,
            );
        }
    }

    pub(crate) fn evidence_agent_started(&mut self, agent: u32, model: &str) {
        self.chat
            .evidence
            .agent_models
            .insert(agent, model.to_owned());
    }

    /// What a `/spawn` agent does counts for the chat it was started from.
    pub(crate) fn evidence_agent_event(&mut self, agent: u32, event: &ChatEvent) {
        if !self.evidence_on() {
            return;
        }
        let Some(session) = self.fleet.chat_of(agent).cloned() else {
            return;
        };
        let asked = self
            .chat
            .evidence
            .agent_models
            .get(&agent)
            .cloned()
            .unwrap_or_default();
        match event {
            ChatEvent::Tool(tool) => {
                // A finished event's detail may only preview the result: keep the arguments.
                let key = (agent, format!("{}\u{1f}{}", tool.id, tool.name));
                if tool.status == ToolStatus::Running {
                    if !tool.detail.is_empty() {
                        self.chat.evidence.running.insert(key, tool.detail.clone());
                    }
                    return;
                }
                let detail = self.chat.evidence.running.remove(&key);
                let note = ToolNote {
                    name: tool.name.clone(),
                    detail: detail.unwrap_or_else(|| tool.detail.clone()),
                    status: tool.status.to_string(),
                    result: tool.result.clone(),
                    id: tool.id.clone(),
                    parent: format!("agent {agent}"),
                };
                self.evidence_tool(&session, &note);
            }
            ChatEvent::FileChange(change) => self.evidence_file(&session, change),
            ChatEvent::Usage {
                input_tokens,
                output_tokens,
                cached_input_tokens,
                cost_usd,
            } => self.evidence_usage(
                &session,
                &asked,
                "agent",
                *input_tokens,
                *output_tokens,
                *cached_input_tokens,
                0,
                *cost_usd,
            ),
            ChatEvent::RoutedUsage {
                model,
                purpose,
                input_tokens,
                output_tokens,
                cached_input_tokens,
                cost_usd,
            } => self.evidence_usage(
                &session,
                model,
                purpose.as_str(),
                *input_tokens,
                *output_tokens,
                *cached_input_tokens,
                0,
                *cost_usd,
            ),
            _ => {}
        }
    }

    /// A turn of `session` ended with `reply`: judge what it claims and keep the verdicts.
    pub(crate) fn evidence_reply(&mut self, session: &str, reply: &str, ok: bool) {
        if !self.evidence_on() {
            return;
        }
        let path = ledger_path(&self.host.data_dir, session);
        let claims = {
            let cache = self
                .chat
                .evidence
                .cache
                .get_mut()
                .entry(session.to_owned())
                .or_insert_with(|| load_cache(&path));
            // A turn that was not recorded from its start cannot be judged.
            if cache.records == 0 {
                return;
            }
            claims::check(reply, &cache.acts)
        };
        let item = EvidenceItem::Reply {
            ok,
            digest: digest(reply),
            claims,
        };
        self.append_evidence(session, item);
    }

    /// Changes whenever [`Self::evidence_claims`] may answer differently for `session`; `0`
    /// while no reply of it has anything to mark. Costs no hashing, so a layout cache can
    /// compare it on every frame.
    #[must_use]
    pub fn evidence_claims_revision(&self, session: &str) -> u64 {
        if !self.evidence_on() {
            return 0;
        }
        let mut caches = self.chat.evidence.cache.borrow_mut();
        if !caches.contains_key(session) {
            let cache = load_cache(&ledger_path(&self.host.data_dir, session));
            caches.insert(session.to_owned(), cache);
        }
        caches
            .get(session)
            .filter(|cache| !cache.claims.is_empty())
            .map_or(0, |cache| cache.revision)
    }

    /// The claims of a reply of `session` that the record did not fully back up when it
    /// finished. The transcript asks this for every reply on every frame.
    #[must_use]
    pub fn evidence_claims(&self, session: &str, reply: &str) -> Vec<Claim> {
        if !self.evidence_on() || reply.is_empty() {
            return Vec::new();
        }
        let mut caches = self.chat.evidence.cache.borrow_mut();
        if !caches.contains_key(session) {
            let cache = load_cache(&ledger_path(&self.host.data_dir, session));
            caches.insert(session.to_owned(), cache);
        }
        caches
            .get(session)
            // Most chats have nothing to mark: their replies are not even hashed.
            .filter(|cache| !cache.claims.is_empty())
            .and_then(|cache| cache.claims.get(&digest(reply)))
            .cloned()
            .unwrap_or_default()
    }

    /// `/evidence [export]`.
    pub(crate) fn slash_evidence(&mut self, rest: &str) {
        self.open_evidence_page();
        if rest.trim() == "export" {
            self.export_evidence();
        }
    }

    /// Show the ledger of the chat on screen.
    pub fn open_evidence_page(&mut self) {
        let session = self.active_session_id();
        self.open_evidence_of(&session);
    }

    /// Show the ledger of one chat.
    pub fn open_evidence_of(&mut self, session: &str) {
        let records = read_records(&ledger_path(&self.host.data_dir, session))
            .into_iter()
            .map(|(record, _)| record)
            .collect();
        self.chat.evidence.page = Some((session.to_owned(), records));
        self.exit_edit_mode();
        self.palette.close();
        self.chats.searching = false;
        self.close_context_menu();
        self.route_to_page(crate::pages::PageKind::Evidence);
        self.set_focus(crate::types::FocusArea::Chat);
        self.save();
    }

    /// The chat whose ledger the Evidence page shows.
    #[must_use]
    pub fn evidence_session(&self) -> Option<&str> {
        self.chat
            .evidence
            .page
            .as_ref()
            .map(|(session, _)| session.as_str())
    }

    /// The records of the Evidence page, oldest first.
    #[must_use]
    pub fn evidence_records(&self) -> &[EvidenceRecord] {
        self.chat
            .evidence
            .page
            .as_ref()
            .map_or(&[], |(_, records)| records.as_slice())
    }

    pub fn set_evidence_ledger(&mut self, on: bool) {
        self.edit_pane_prefs(|prefs| prefs.evidence_ledger = on);
    }

    /// Write the shown chat's ledger as JSON lines and as a readable Markdown report under
    /// `<data dir>/exports/`. Returns the report's path.
    pub fn export_evidence(&mut self) -> Option<PathBuf> {
        let (session, records) = self.chat.evidence.page.as_ref()?;
        if records.is_empty() {
            self.status =
                StatusMessage::info(crate::i18n::tr("chat_agents.evidence.nothing_recorded"));
            return None;
        }
        let dir = self.host.data_dir.join("exports");
        let stem = format!(
            "evidence-{}-{}",
            file_name(session).trim_end_matches(".jsonl"),
            now_secs()
        );
        let mut lines = String::new();
        for record in records {
            if let Ok(line) = serde_json::to_string(record) {
                lines.push_str(&line);
                lines.push('\n');
            }
        }
        let report = dir.join(format!("{stem}.md"));
        let written = fs::create_dir_all(&dir)
            .and_then(|()| {
                lumen_core::fsutil::write_private(&dir.join(format!("{stem}.jsonl")), lines)
            })
            .and_then(|()| lumen_core::fsutil::write_private(&report, markdown(records)));
        match written {
            Ok(()) => {
                let shown = report.display().to_string();
                self.status = StatusMessage::success(crate::i18n::tr_args(
                    "chat_agents.evidence.exported",
                    &[(
                        "path",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&shown)),
                    )],
                ));
                Some(report)
            }
            Err(err) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "chat_agents.evidence.export_failed",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ));
                None
            }
        }
    }

    /// A chat was deleted: set its ledger aside while the delete can be undone.
    pub(crate) fn evidence_trash(&mut self, session: &str) {
        self.chat.evidence.cache.get_mut().remove(session);
        if self
            .chat
            .evidence
            .page
            .as_ref()
            .is_some_and(|(shown, _)| shown == session)
        {
            self.chat.evidence.page = None;
        }
        let path = ledger_path(&self.host.data_dir, session);
        if path.exists() {
            // Written first: the trashed ledger must never look abandoned to another process.
            let _ = fs::write(path.with_extension(UNDOABLE), b"");
            let _ = fs::rename(&path, path.with_extension(TRASH));
        }
    }

    pub(crate) fn evidence_restore(&mut self, session: &str) {
        let path = ledger_path(&self.host.data_dir, session);
        let trashed = path.with_extension(TRASH);
        if trashed.exists() {
            self.chat.evidence.cache.get_mut().remove(session);
            let _ = fs::remove_file(path.with_extension(UNDOABLE));
            let _ = fs::rename(trashed, path);
        }
    }

    /// Earlier deletes can no longer be undone.
    pub(crate) fn evidence_purge_deleted(&mut self) {
        let given_up = self
            .deleted_transcripts()
            .map(|session| file_name(&session.id).replace(".jsonl", ""))
            .collect();
        purge_trash(&self.host.data_dir, &given_up);
    }
}

/// The ledger as a report a person can read.
fn markdown(records: &[EvidenceRecord]) -> String {
    let mut out = String::from("# Evidence ledger\n");
    for record in records {
        match &record.item {
            EvidenceItem::Prompt {
                text,
                provider,
                model,
            } => {
                out.push_str(&format!(
                    "\n## Turn at {} UTC on {provider}/{model}\n\n",
                    utc(record.ts)
                ));
                for line in text.lines() {
                    out.push_str(&format!("> {line}\n"));
                }
                out.push('\n');
            }
            EvidenceItem::Tool {
                name,
                detail,
                status,
                command,
                exit,
                ..
            } => {
                let what = if command.is_empty() {
                    lumen_core::session::tool_target(name, detail)
                } else {
                    command
                };
                let exit = exit.map_or_else(String::new, |code| format!(", exit {code}"));
                out.push_str(&format!("- {name} `{}`: {status}{exit}\n", one_line(what)));
            }
            EvidenceItem::File {
                path,
                added,
                removed,
                during_turn,
            } => {
                let whose = if *during_turn {
                    ", changed during the turn, not by the agent"
                } else {
                    ""
                };
                out.push_str(&format!(
                    "- changed `{path}` (+{added} -{removed}){whose}\n"
                ));
            }
            EvidenceItem::Approval {
                tool,
                detail,
                allowed,
                by,
            } => {
                let answer = if *allowed { "allowed" } else { "denied" };
                let by = if by.is_empty() {
                    String::new()
                } else {
                    format!(" (by {})", one_line(by))
                };
                out.push_str(&format!("- {answer} {tool}: `{}`{by}\n", one_line(detail)));
            }
            EvidenceItem::Usage {
                model,
                purpose,
                input_tokens,
                output_tokens,
                cached_tokens,
                cost_usd,
                ..
            } => out.push_str(&format!(
                "- usage {model} ({purpose}): {input_tokens} in ({cached_tokens} cached), \
                 {output_tokens} out, ${cost_usd:.6}\n"
            )),
            EvidenceItem::CacheBreak { cause, model, .. } => {
                out.push_str(&format!("- cache miss ({cause}) for {model}\n"));
            }
            EvidenceItem::Criterion {
                task,
                number,
                text,
                command,
                passed,
                by,
                ..
            } => {
                let verdict = if *passed { "passed" } else { "failed" };
                let how = if command.is_empty() {
                    by.clone()
                } else {
                    format!("`{}`", one_line(command))
                };
                out.push_str(&format!(
                    "- task {task}, criterion {number} {verdict} ({how}): {}\n",
                    one_line(text)
                ));
            }
            EvidenceItem::Reply { ok, claims, .. } => {
                let end = if *ok { "finished" } else { "failed" };
                out.push_str(&format!("- turn {end}\n"));
                for claim in claims {
                    out.push_str(&format!(
                        "  - claim {:?}: {:?} — \"{}\"\n",
                        claim.kind,
                        claim.verdict,
                        one_line(&claim.quote)
                    ));
                }
            }
        }
    }
    out
}

fn one_line(text: &str) -> String {
    text.replace(['\n', '\r'], " ").replace('`', "'")
}

/// `YYYY-MM-DD HH:MM` for a Unix timestamp.
fn utc(ts: u64) -> String {
    format!(
        "{} {:02}:{:02}",
        crate::stats::day_key(ts),
        ts / 3_600 % 24,
        ts / 60 % 60
    )
}

#[cfg(test)]
mod torn_tests;

#[cfg(test)]
mod tests {
    use lumen_core::testutil::TestDir;

    use super::*;

    #[test]
    fn a_ledger_with_newer_words_and_fields_keeps_every_record_it_knows() {
        let dir = TestDir::new("evidence-newer");
        let path = dir.join("chat.jsonl");
        fs::write(
            &path,
            concat!(
                r#"{"ts":1,"kind":"approval","tool":"a","detail":"b","allowed":false,"by":"timeout"}"#,
                "\n",
                r#"{"ts":2,"kind":"approval","tool":"a","detail":"b","allowed":true,"by":"watch","device":"x"}"#,
                "\n",
                r#"{"ts":3,"kind":"a_newer_kind","x":1}"#,
                "\n",
                r#"{"ts":4,"kind":"file","path":"a.rs","added":1,"removed":0,"during_turn":true}"#,
                "\n",
            ),
        )
        .unwrap_or_else(|err| panic!("{err}"));
        let seen: Vec<u64> = read_records(&path)
            .iter()
            .map(|(record, _)| record.ts)
            .collect();
        assert_eq!(seen, [1, 2, 4]);
    }

    #[test]
    fn the_recorder_and_the_engine_take_the_same_ledger_lock() {
        let dir = TestDir::new("evidence-lock");
        let path = dir.join("evidence").join("orchestration-r.jsonl");
        let held = lumen_common::fslock::lock_file(
            &lumen_orchestration::ledger::lock_path(&path),
            LOCK_TIMEOUT,
        )
        .unwrap_or_else(|err| panic!("{err}"));
        let writer = {
            let path = path.clone();
            std::thread::spawn(move || lumen_provider::record::append_ledger(&path, "{}\n"))
        };
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(!path.exists(), "it did not wait");
        drop(held);
        assert!(writer.join().is_ok_and(|written| written.is_ok()));
        assert!(path.exists());
    }

    #[test]
    fn a_deleted_chats_restore_copies_go_with_its_ledger() {
        let dir = TestDir::new("evidence-purge");
        let folder = dir.join(DIR);
        fs::create_dir_all(&folder).unwrap_or_else(|err| panic!("{err}"));
        fs::write(folder.join("gone.deleted"), "").unwrap_or_else(|err| panic!("{err}"));
        let point = |session: &str| {
            let point = dir.join("restore").join(session).join("1-000000");
            fs::create_dir_all(&point).unwrap_or_else(|err| panic!("{err}"));
            point
        };
        let (gone, kept) = (point("gone"), point("kept"));
        purge_deleted(&dir);
        assert!(!gone.exists() && kept.exists());
    }
}

#[cfg(test)]
mod surface_tests {
    use super::*;
    use lumen_core::testutil::TestDir;

    #[test]
    fn rows_say_who_answered_and_which_files_no_tool_reported() {
        let dir = TestDir::new("evidence-surfaces");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.evidence_approval_by("chat", "run_command", "ls", false, Some("phone"));
        lumen_provider::record::append_ledger(
            &ledger_path(&dir, "chat"),
            "{\"ts\":1,\"kind\":\"file\",\"path\":\"a\",\"added\":1,\"removed\":0,\"during_turn\":true}\n",
        )
        .expect("row");
        let records = read_records(&ledger_path(&dir, "chat"));
        assert!(records.iter().any(|(record, _)| matches!(
            &record.item,
            EvidenceItem::Approval { by, allowed: false, .. } if by == "phone"
        )));
        assert!(records.iter().any(|(record, _)| matches!(
            record.item,
            EvidenceItem::File {
                during_turn: true,
                ..
            }
        )));
    }

    #[test]
    fn the_claims_revision_changes_only_with_the_claims() {
        let dir = TestDir::new("evidence-revision");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.evidence_prompt("chat", "go", "p", "m");
        assert_eq!(state.evidence_claims_revision("chat"), 0);
        state.evidence_reply("chat", "All tests pass.", true);
        let first = state.evidence_claims_revision("chat");
        assert_ne!(first, 0);
        state.evidence_prompt("chat", "again", "p", "m");
        assert_eq!(state.evidence_claims_revision("chat"), first);
        state.evidence_reply("chat", "The build succeeds.", true);
        assert_ne!(state.evidence_claims_revision("chat"), first);
    }
}
