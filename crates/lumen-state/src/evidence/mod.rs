//! The evidence ledger: one append-only record per chat of what its turns were asked, ran,
//! changed, were allowed to do and spent, and how each reply's claims compare with that record.
//!
//! Records are redacted before they are written, live in `<data dir>/evidence/<chat>.jsonl`
//! readable only by the user, and stay within [`SESSION_MAX_BYTES`] per chat and
//! [`TOTAL_MAX_BYTES`] overall. Nothing is sent anywhere.

mod claims;
mod scene;

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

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

/// One line of a ledger.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EvidenceRecord {
    pub ts: u64,
    #[serde(flatten)]
    pub item: EvidenceItem,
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
    },
    /// The user's answer to an approval request.
    Approval {
        tool: String,
        detail: String,
        allowed: bool,
    },
    /// Tokens and cost of one model; `purpose` is `turn`, `explore`, `compaction` …
    Usage {
        model: String,
        purpose: String,
        input_tokens: u64,
        output_tokens: u64,
        cached_tokens: u64,
        cost_usd: f64,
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

/// What is kept in memory of one chat's ledger, enough to judge and mark replies.
#[derive(Debug, Default)]
struct SessionCache {
    acts: Vec<Act>,
    /// The claims of each reply the record does not fully back up, by the digest of its text.
    claims: HashMap<u64, Vec<Claim>>,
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
            } else {
                self.claims.remove(digest);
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
}

impl EvidenceState {
    /// Deletes of an earlier run can no longer be undone: their ledgers go now.
    pub(crate) fn new(data_dir: &Path) -> Self {
        purge_deleted(data_dir);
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

/// The newest records of a ledger file; lines that do not parse are skipped.
pub(crate) fn read_records(path: &Path) -> Vec<(EvidenceRecord, u64)> {
    let text = crate::persist::read_capped_at(path, SESSION_MAX_BYTES * 2).unwrap_or_default();
    text.lines()
        .filter_map(|line| {
            let record = serde_json::from_str(line).ok()?;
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
    let text = crate::persist::read_capped_at(path, SESSION_MAX_BYTES * 2).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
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
    let mut kept = lines[from..].join("\n");
    if !kept.is_empty() {
        kept.push('\n');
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

/// Remove the ledgers of deleted chats that can no longer be restored.
pub(crate) fn purge_deleted(data_dir: &Path) {
    let Ok(entries) = fs::read_dir(data_dir.join(DIR)) else {
        return;
    };
    for path in entries.flatten().map(|entry| entry.path()) {
        if path.extension().is_some_and(|ext| ext == TRASH) {
            let _ = fs::remove_file(path);
        }
    }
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
        let path = ledger_path(&self.data_dir, session);
        if let Err(err) = self.write_evidence(session, &path, &record) {
            // Once is enough; a full disk would otherwise report every tool call.
            if !std::mem::replace(&mut self.evidence.write_failed, true) {
                self.notices.push(crate::i18n::tr_args(
                    "chat_agents.evidence.write_failed",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ));
            }
            return;
        }
        if let Some((shown, records)) = &mut self.evidence.page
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
        let cache = self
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
            fs::OpenOptions::new()
                .append(true)
                .open(path)?
                .write_all(line.as_bytes())?;
        } else {
            let dir = self.data_dir.join(DIR);
            fs::create_dir_all(&dir)?;
            lumen_core::fsutil::write_private(path, line.as_bytes())?;
            prune(&dir, path);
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

    pub(crate) fn evidence_file(&mut self, session: &str, change: &FileChange) {
        let item = EvidenceItem::File {
            path: change.path.clone(),
            added: change.added,
            removed: change.removed,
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
        if self.evidence_on() {
            let item = EvidenceItem::Approval {
                tool: tool.to_owned(),
                detail: clean(detail, DETAIL_CHARS),
                allowed,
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
        cost_usd: f64,
    ) {
        let item = EvidenceItem::Usage {
            model: model.to_owned(),
            purpose: purpose.to_owned(),
            input_tokens,
            output_tokens,
            cached_tokens,
            cost_usd,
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
                used.cost_usd,
            );
        }
    }

    pub(crate) fn evidence_agent_started(&mut self, agent: u32, model: &str) {
        self.evidence.agent_models.insert(agent, model.to_owned());
    }

    /// What a `/spawn` agent does counts for the chat it was started from.
    pub(crate) fn evidence_agent_event(&mut self, agent: u32, event: &ChatEvent) {
        if !self.evidence_on() {
            return;
        }
        let Some(session) = self.agent_sessions.get(&agent).cloned() else {
            return;
        };
        let asked = self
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
                        self.evidence.running.insert(key, tool.detail.clone());
                    }
                    return;
                }
                let detail = self.evidence.running.remove(&key);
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
        let path = ledger_path(&self.data_dir, session);
        let claims = {
            let cache = self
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

    /// The claims of a reply of `session` that the record did not fully back up when it
    /// finished. The transcript asks this for every reply on every frame.
    #[must_use]
    pub fn evidence_claims(&self, session: &str, reply: &str) -> Vec<Claim> {
        if !self.evidence_on() || reply.is_empty() {
            return Vec::new();
        }
        let mut caches = self.evidence.cache.borrow_mut();
        if !caches.contains_key(session) {
            let cache = load_cache(&ledger_path(&self.data_dir, session));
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
        let records = read_records(&ledger_path(&self.data_dir, session))
            .into_iter()
            .map(|(record, _)| record)
            .collect();
        self.evidence.page = Some((session.to_owned(), records));
        self.exit_edit_mode();
        self.picker = crate::types::PickerKind::None;
        self.picker_query.clear();
        self.searching = false;
        self.close_context_menu();
        self.route_to_page(crate::pages::PageKind::Evidence);
        self.set_focus(crate::types::FocusArea::Chat);
        self.save();
    }

    /// The chat whose ledger the Evidence page shows.
    #[must_use]
    pub fn evidence_session(&self) -> Option<&str> {
        self.evidence
            .page
            .as_ref()
            .map(|(session, _)| session.as_str())
    }

    /// The records of the Evidence page, oldest first.
    #[must_use]
    pub fn evidence_records(&self) -> &[EvidenceRecord] {
        self.evidence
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
        let (session, records) = self.evidence.page.as_ref()?;
        if records.is_empty() {
            self.status =
                StatusMessage::info(crate::i18n::tr("chat_agents.evidence.nothing_recorded"));
            return None;
        }
        let dir = self.data_dir.join("exports");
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
        self.evidence.cache.get_mut().remove(session);
        if self
            .evidence
            .page
            .as_ref()
            .is_some_and(|(shown, _)| shown == session)
        {
            self.evidence.page = None;
        }
        let path = ledger_path(&self.data_dir, session);
        if path.exists() {
            let _ = fs::rename(&path, path.with_extension(TRASH));
        }
    }

    pub(crate) fn evidence_restore(&mut self, session: &str) {
        let path = ledger_path(&self.data_dir, session);
        let trashed = path.with_extension(TRASH);
        if trashed.exists() {
            self.evidence.cache.get_mut().remove(session);
            let _ = fs::rename(trashed, path);
        }
    }

    /// Earlier deletes can no longer be undone.
    pub(crate) fn evidence_purge_deleted(&mut self) {
        purge_deleted(&self.data_dir);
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
            } => out.push_str(&format!("- changed `{path}` (+{added} -{removed})\n")),
            EvidenceItem::Approval {
                tool,
                detail,
                allowed,
            } => {
                let answer = if *allowed { "allowed" } else { "denied" };
                out.push_str(&format!("- {answer} {tool}: `{}`\n", one_line(detail)));
            }
            EvidenceItem::Usage {
                model,
                purpose,
                input_tokens,
                output_tokens,
                cached_tokens,
                cost_usd,
            } => out.push_str(&format!(
                "- usage {model} ({purpose}): {input_tokens} in ({cached_tokens} cached), \
                 {output_tokens} out, ${cost_usd:.6}\n"
            )),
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
