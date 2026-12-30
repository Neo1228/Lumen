//! Cold transcripts: a long session nobody is looking at leaves memory and comes back on demand.
//!
//! `sessions.json` keeps its format and still holds every message. Only the in-memory copy
//! changes: an idle session with at least [`COLD_MIN_MESSAGES`] messages is written to a spill
//! file (`<data dir>/transcripts/<pid>/`, the JSON the save already cached), its `messages` are
//! emptied (a "stub": the title, badge, unread flag and `updated` stay), and the save splices the
//! spill file's text into the store instead of encoding the messages. Selecting the session, any
//! change to its stub, an external store merge or a missing spill file loads it back.
//!
//! What a stub changes for readers: `Session::messages` is empty and `State::cold_message_count`
//! has the real count. Export, fork, search and `sessions.read` use `State::transcript`, which
//! reads the spill file without loading the session back; search reads it on a worker.
//! Quick-open shows `State::cold_preview`.
//! The 24-message model context never reads a cold session: only the active one is sent.

use lumen_core::session::ToolRound;
use std::borrow::Cow;
use std::collections::HashSet;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lumen_core::fsutil::ensure_private_dir;
use lumen_core::jobs::{Job, JobPoll};
use lumen_core::session::{Msg, RoleKind, Session, ToolNote, session_fingerprint};
use lumen_core::textutil::fnv1a64;
use lumen_core::timeutil::now_secs;

use super::store::Spill;
use super::{Persisted, read_persisted};
use crate::State;
use crate::session::{ColdHits, Needle};
use crate::status::StatusMessage;
use crate::util::shorten;
use lumen_store::stream::JsonText;

/// Sessions shorter than this stay in memory whatever their age.
pub(crate) const COLD_MIN_MESSAGES: usize = 2_000;

/// A session whose messages hold this many bytes may leave memory whatever its message count
/// (a few huge tool outputs weigh more than two thousand short chat lines).
pub(crate) const COLD_MIN_BYTES: usize = 8 * 1024 * 1024;

/// What readers need from a transcript that is not in memory.
#[derive(Clone, Debug, Default)]
pub(crate) struct ColdSummary {
    tokens: u64,
    cost: f64,
    errors: usize,
    usage: crate::cost::UsageSummary,
    /// Role and first line of the last non-empty message.
    last_line: Option<(RoleKind, String)>,
    /// Hashes of the attached images, so pruning keeps their files.
    images: Vec<String>,
}

impl ColdSummary {
    fn of(messages: &[Msg]) -> Self {
        let (tokens, cost, errors) = totals_of(messages);
        Self {
            tokens,
            cost,
            errors,
            usage: crate::cost::UsageSummary::of(messages.iter()),
            last_line: last_line(messages),
            images: image_hashes(messages).map(str::to_owned).collect(),
        }
    }
}

fn totals_of(messages: &[Msg]) -> (u64, f64, usize) {
    messages
        .iter()
        .fold((0, 0.0, 0), |(tokens, cost, errors), msg| {
            (
                tokens.saturating_add(msg.tokens),
                cost + msg.cost_usd,
                errors + usize::from(msg.error),
            )
        })
}

fn last_line(messages: &[Msg]) -> Option<(RoleKind, String)> {
    let msg = messages
        .iter()
        .rev()
        .find(|msg| !msg.text.trim().is_empty())?;
    let line = msg.text.lines().next().unwrap_or_default().trim();
    Some((msg.role, shorten(line, 200)))
}

fn image_hashes(messages: &[Msg]) -> impl Iterator<Item = &str> {
    messages
        .iter()
        .flat_map(|msg| msg.images.iter().map(|image| image.sha256.as_str()))
}

/// The ids of `targets` whose transcript holds `needle`; the store stands in for a spill file
/// that is gone. Reads files, so it runs on a worker.
fn scan_cold(
    targets: &[(String, PathBuf, usize)],
    store: &Path,
    needle: &Needle,
) -> HashSet<String> {
    let mut stored: Option<Option<Persisted>> = None;
    targets
        .iter()
        .filter(|(id, path, len)| match read_spill(path, *len) {
            Some((messages, _)) => needle.matches_any(&messages),
            None => stored
                .get_or_insert_with(|| read_persisted(store))
                .iter()
                .flat_map(|persisted| &persisted.sessions)
                .any(|session| session.id == *id && needle.matches_any(&session.messages)),
        })
        .map(|(id, _, _)| id.clone())
        .collect()
}

/// The messages in a spill file, when it is still the one that was written.
fn read_spill(path: &Path, len: usize) -> Option<(Vec<Msg>, String)> {
    let text = fs::read_to_string(path)
        .ok()
        .filter(|text| text.len() == len)?;
    let loaded = serde_json::from_str::<Session>(&text).ok()?;
    Some((loaded.messages, text))
}

/// The transcript a spill file is being written for.
struct SpillPlan {
    id: String,
    fingerprint: u64,
    path: PathBuf,
    raw: Arc<JsonText>,
}

/// A spill write running on a worker.
pub(crate) struct PendingSpill {
    job: Job<bool>,
    plan: SpillPlan,
}

/// A session untouched for this long (seconds) may leave memory.
pub(crate) const COLD_IDLE_SECS: u64 = 120;

/// The eviction pass runs at most this often.
pub(super) const COLD_CHECK_INTERVAL: std::time::Duration = std::time::Duration::from_secs(10);

/// Directory of the spill files of every process using this data folder.
pub(crate) const SPILL_DIR: &str = "transcripts";

/// Spill folders of other processes this old (seconds) are removed: their process is long gone.
const STALE_SPILL_SECS: u64 = 24 * 60 * 60;

impl State {
    /// Real message count of a cold session (its stub holds none); `None` when it is in memory.
    pub fn cold_message_count(&self, id: &str) -> Option<usize> {
        self.store
            .sessions_cache
            .borrow()
            .spill_of(id)
            .map(|spill| spill.messages)
    }

    /// Last message of a cold session, shortened; `None` when it is in memory.
    pub fn cold_preview(&self, id: &str) -> Option<String> {
        self.store
            .sessions_cache
            .borrow()
            .spill_of(id)
            .map(|spill| spill.preview.clone())
    }

    /// The whole transcript of `session`, read from disk when it is cold and leaving it cold.
    /// `None` when a cold transcript cannot be read back.
    pub(crate) fn transcript<'a>(&self, session: &'a Session) -> Option<Cow<'a, [Msg]>> {
        let spill = self
            .store
            .sessions_cache
            .borrow()
            .spill_of(&session.id)
            .cloned();
        let Some(spill) = spill else {
            return Some(Cow::Borrowed(&session.messages));
        };
        let mut messages = match read_spill(&spill.path, spill.len) {
            Some((messages, _)) => messages,
            None => messages_from_store(self, &session.id)?,
        };
        messages.extend_from_slice(&session.messages);
        Some(Cow::Owned(messages))
    }

    /// Whether any message of `session` holds `needle`; `cold` answers for the spilled ones.
    pub(crate) fn transcript_contains(
        &self,
        session: &Session,
        needle: &Needle,
        cold: &ColdHits,
    ) -> bool {
        self.chats
            .search_index
            .borrow_mut()
            .contains(session, needle)
            || cold.as_ref().is_some_and(|hits| hits.contains(&session.id))
    }

    /// The cold sessions holding `needle`; `None` while a worker is still reading their files.
    /// The finished flag of [`crate::view_jobs`] redraws the view, which asks again.
    pub(crate) fn cold_hits(&self, needle: &Needle) -> ColdHits {
        let targets: Vec<(String, PathBuf, usize)> = {
            let cache = self.store.sessions_cache.borrow();
            self.chats
                .sessions
                .iter()
                .filter_map(|session| {
                    let spill = cache.spill_of(&session.id)?;
                    Some((session.id.clone(), spill.path.clone(), spill.len))
                })
                .collect()
        };
        if targets.is_empty() {
            return Some(Arc::default());
        }
        let key = (needle.as_str().to_owned(), targets);
        let mut index = self.chats.search_index.borrow_mut();
        if let Some(running) = index.scanning.clone()
            && running != key
            && index.scans.get(running, || None).is_none()
        {
            return None;
        }
        index.scanning = Some(key.clone());
        let (targets, store, needle) = (key.1.clone(), self.store.path.clone(), needle.clone());
        index.scans.get(key, move || {
            Some(Arc::new(scan_cold(&targets, &store, &needle)))
        })
    }

    /// The usage breakdown of a cold session's spilled messages; `None` when it is in memory.
    pub(crate) fn cold_usage(&self, id: &str) -> Option<crate::cost::UsageSummary> {
        self.store
            .sessions_cache
            .borrow()
            .spill_of(id)
            .map(|spill| spill.summary.usage.clone())
    }

    /// Tokens, cost and failed messages of `session`, cold or not.
    pub(crate) fn transcript_totals(&self, session: &Session) -> (u64, f64, usize) {
        let (mut tokens, mut cost, mut errors) = totals_of(&session.messages);
        if let Some(spill) = self.store.sessions_cache.borrow().spill_of(&session.id) {
            tokens = tokens.saturating_add(spill.summary.tokens);
            cost += spill.summary.cost;
            errors += spill.summary.errors;
        }
        (tokens, cost, errors)
    }

    /// Message count of `session`, cold or not.
    pub(crate) fn transcript_len(&self, session: &Session) -> usize {
        self.cold_message_count(&session.id).unwrap_or(0) + session.messages.len()
    }

    /// Role and first line of the last non-empty message, cold or not.
    pub(crate) fn transcript_last_line(&self, session: &Session) -> Option<(RoleKind, String)> {
        last_line(&session.messages).or_else(|| {
            let cache = self.store.sessions_cache.borrow();
            cache.spill_of(&session.id)?.summary.last_line.clone()
        })
    }

    /// Image hashes any transcript refers to, cold and undoable ones included.
    pub(crate) fn referenced_images(&self) -> HashSet<String> {
        let mut hashes = HashSet::new();
        let cache = self.store.sessions_cache.borrow();
        for session in self.chats.sessions.iter().chain(self.deleted_transcripts()) {
            hashes.extend(image_hashes(&session.messages).map(str::to_owned));
            if let Some(spill) = cache.spill_of(&session.id) {
                hashes.extend(spill.summary.images.iter().cloned());
            }
        }
        hashes
    }

    /// True when the session's messages are not in memory.
    pub fn is_cold(&self, id: &str) -> bool {
        self.store.sessions_cache.borrow().spill_of(id).is_some()
    }

    fn spill_dir(&self) -> PathBuf {
        self.host
            .data_dir
            .join(SPILL_DIR)
            .join(&self.store.spill_subdir)
    }

    fn spill_path(&self, id: &str, fingerprint: u64) -> PathBuf {
        self.spill_dir().join(format!(
            "{:016x}-{fingerprint:016x}.json",
            fnv1a64(id.as_bytes())
        ))
    }

    /// Move idle long sessions out of memory. Runs from `tick`, at most every
    /// [`COLD_CHECK_INTERVAL`], on desktop builds only; nothing happens while a turn, a task, an
    /// agent, a queued prompt or a save is in progress.
    pub(crate) fn evict_cold_transcripts_due(&mut self) {
        if self.store.save_debounce.is_zero() || self.store.session_only_writer {
            return;
        }
        let due = self
            .store
            .last_cold_check
            .get()
            .is_none_or(|at| self.store.clock.since(at) >= COLD_CHECK_INTERVAL);
        if !due {
            return;
        }
        self.store.last_cold_check.set(Some(self.store.clock.now()));
        self.reconcile_cold();
        self.start_eviction(COLD_MIN_MESSAGES, COLD_IDLE_SECS);
    }

    /// Write the heaviest candidate's spill file on a worker; [`Self::finish_eviction`] drops the
    /// messages once the file is on disk. One write is in flight at most, so the rest of the
    /// candidates follow on later passes.
    pub(crate) fn start_eviction(&mut self, min_messages: usize, idle_secs: u64) {
        if self.store.spill_job.is_some() {
            return;
        }
        let Some(&index) = self.cold_candidates(min_messages, idle_secs).first() else {
            return;
        };
        let Some(plan) = self.spill_plan(index) else {
            return;
        };
        let (path, raw) = (plan.path.clone(), Arc::clone(&plan.raw));
        let job = Job::spawn(move || write_spill_in_dir(&path, raw.as_str()));
        self.store.spill_job = Some(PendingSpill { job, plan });
    }

    /// Apply a finished spill write. A transcript that changed, was selected or became busy while
    /// the file was written stays in memory and the file is removed. True while still writing.
    pub(crate) fn finish_eviction(&mut self) -> bool {
        let Some(pending) = self.store.spill_job.as_mut() else {
            return false;
        };
        let written = match pending.job.poll() {
            JobPoll::Pending => return true,
            JobPoll::Done(written) => written,
            JobPoll::Lost => false,
        };
        let Some(PendingSpill { plan, .. }) = self.store.spill_job.take() else {
            return false;
        };
        let unchanged = written
            && self.quiet_for_eviction()
            && self
                .chats
                .sessions
                .iter()
                .position(|session| session.id == plan.id)
                .filter(|index| *index != self.active_index())
                .is_some_and(|index| {
                    session_fingerprint(&self.chats.sessions[index]) == plan.fingerprint
                        && self.drop_messages(index, &plan)
                });
        if unchanged {
            self.after_eviction();
        } else {
            let _ = fs::remove_file(&plan.path);
        }
        false
    }

    /// Evict every idle session with at least `min_messages` messages (or [`COLD_MIN_BYTES`]) on
    /// the calling thread. Returns how many left memory.
    #[cfg(test)]
    pub(crate) fn evict_cold_transcripts(&mut self, min_messages: usize, idle_secs: u64) -> usize {
        let mut evicted = 0;
        for index in self.cold_candidates(min_messages, idle_secs) {
            let done = self.spill_plan(index).is_some_and(|plan| {
                write_spill_in_dir(&plan.path, plan.raw.as_str())
                    && self.drop_messages(index, &plan)
            });
            evicted += usize::from(done);
        }
        if evicted > 0 {
            self.after_eviction();
        }
        evicted
    }

    fn quiet_for_eviction(&self) -> bool {
        !self.busy()
            && self.host.tasks.is_empty()
            && self.active_agents() == 0
            && self.chat.turn.queue.is_empty()
            && self.files.file_jobs.is_empty()
            && self.store.save_requested.is_none()
            && self.store.writer.as_ref().is_none_or(|w| !w.in_flight)
    }

    /// Sessions that may leave memory now, the heaviest first; empty while anything is busy.
    fn cold_candidates(&self, min_messages: usize, idle_secs: u64) -> Vec<usize> {
        if !self.quiet_for_eviction() {
            return Vec::new();
        }
        let now = now_secs();
        let active = self.active_index();
        let mut candidates: Vec<(usize, usize)> = self
            .chats
            .sessions
            .iter()
            .enumerate()
            .filter(|(index, session)| {
                *index != active
                    && !session.messages.is_empty()
                    && now.saturating_sub(session.updated) >= idle_secs
            })
            .filter_map(|(index, session)| {
                let bytes = session_heap_bytes(session);
                (session.messages.len() >= min_messages || bytes >= COLD_MIN_BYTES)
                    .then_some((index, bytes))
            })
            .collect();
        candidates.sort_by_key(|(_, bytes)| std::cmp::Reverse(*bytes));
        candidates.into_iter().map(|(index, _)| index).collect()
    }

    fn after_eviction(&mut self) {
        self.sweep_stale_spills();
        self.chats.search_cache.borrow_mut().take();
    }

    /// What to write for session `index`: only a transcript the cache holds exactly as it is now.
    fn spill_plan(&self, index: usize) -> Option<SpillPlan> {
        let session = self.chats.sessions.get(index)?;
        let fingerprint = session_fingerprint(session);
        let raw = self
            .store
            .sessions_cache
            .borrow_mut()
            .current_json(session, fingerprint)?;
        Some(SpillPlan {
            id: session.id.clone(),
            fingerprint,
            path: self.spill_path(&session.id, fingerprint),
            raw,
        })
    }

    /// Empty session `index` now that `plan`'s file holds its messages.
    fn drop_messages(&mut self, index: usize, plan: &SpillPlan) -> bool {
        let still_cached = self
            .store
            .sessions_cache
            .borrow()
            .session(&plan.id)
            .is_some_and(|(cached, _)| cached == plan.fingerprint);
        let Some(session) = self.chats.sessions.get_mut(index) else {
            return false;
        };
        if !still_cached {
            return false;
        }
        let preview = session
            .messages
            .iter()
            .rev()
            .find(|message| !message.text.trim().is_empty())
            .map(|message| shorten(&message.text.replace('\n', " "), 64))
            .unwrap_or_default();
        let messages = session.messages.len();
        let summary = Box::new(ColdSummary::of(&session.messages));
        session.messages = Vec::new();
        let stub = session_fingerprint(session);
        self.store.sessions_cache.borrow_mut().mark_spilled(
            &plan.id,
            Spill {
                path: plan.path.clone(),
                len: plan.raw.byte_len(),
                stub,
                messages,
                preview,
                summary,
            },
        );
        true
    }

    /// Remove spill folders other processes left behind (older than a day).
    fn sweep_stale_spills(&self) {
        let own = self.spill_dir();
        let own_pid = format!("{}-", std::process::id());
        let Ok(entries) = fs::read_dir(self.host.data_dir.join(SPILL_DIR)) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            // Another live state in this process keeps its own folder; only older folders of
            // other (or long-gone) processes are swept.
            if path
                .file_name()
                .and_then(std::ffi::OsStr::to_str)
                .is_some_and(|name| name.starts_with(&own_pid))
            {
                continue;
            }
            let age = entry
                .metadata()
                .and_then(|meta| meta.modified())
                .ok()
                .and_then(|time| time.elapsed().ok())
                .map_or(0, |elapsed| elapsed.as_secs());
            if path != own && age >= STALE_SPILL_SECS {
                let _ = fs::remove_dir_all(&path);
            }
        }
    }

    /// Delete this process's spill files (exit).
    pub(super) fn remove_spill_dir(&self) {
        let dir = self.spill_dir();
        if dir.is_dir() {
            let _ = fs::remove_dir_all(&dir);
            // Leaves the shared folder only when no other process still uses it.
            let _ = fs::remove_dir(self.host.data_dir.join(SPILL_DIR));
        }
    }

    /// Bring the cold entries in line with the sessions: drop those whose session is gone and
    /// load back a transcript whose stub was touched or whose file went missing. Called before a
    /// save and from the eviction pass.
    pub(crate) fn reconcile_cold(&mut self) {
        let ids = self.store.sessions_cache.borrow().spilled_ids();
        for id in ids {
            let Some(index) = self
                .chats
                .sessions
                .iter()
                .position(|session| session.id == id)
            else {
                self.drop_cold_entry(&id);
                continue;
            };
            let sound = {
                let cache = self.store.sessions_cache.borrow();
                cache
                    .untouched_spilled_fingerprint(&self.chats.sessions[index])
                    .is_some()
                    && cache
                        .spill_of(&id)
                        .is_some_and(|spill| spill_file_len(&spill.path) == Some(spill.len))
            };
            if !sound {
                self.hydrate_session(&id);
            }
        }
    }

    pub(super) fn drop_cold_entry(&mut self, id: &str) {
        let spill = self.store.sessions_cache.borrow().spill_of(id).cloned();
        if let Some(spill) = spill {
            let _ = fs::remove_file(&spill.path);
        }
        self.store.sessions_cache.borrow_mut().forget(id);
    }

    /// Load a cold session's messages back. True when it was cold. Messages appended to the stub
    /// since the eviction stay after the loaded ones. A missing spill file falls back to the
    /// session in the store; when both are gone the stub stays and the save is refused (it never
    /// writes a transcript without its messages).
    pub(crate) fn hydrate_session(&mut self, id: &str) -> bool {
        let Some(spill) = self.store.sessions_cache.borrow().spill_of(id).cloned() else {
            return false;
        };
        let Some(index) = self
            .chats
            .sessions
            .iter()
            .position(|session| session.id == id)
        else {
            self.drop_cold_entry(id);
            return true;
        };
        let untouched = session_fingerprint(&self.chats.sessions[index]) == spill.stub;
        let from_spill = read_spill(&spill.path, spill.len);
        let (mut loaded, text) = match from_spill {
            Some((messages, text)) => (messages, Some(text)),
            None => match messages_from_store(self, id) {
                Some(messages) => (messages, None),
                None => {
                    self.status = StatusMessage::error(lumen_i18n::tr_with(
                        "korean.msg.the_transcript_of_could_not_be_read_back",
                        &[("a1", &(self.chats.sessions[index].title))],
                    ));
                    return true;
                }
            },
        };
        let session = &mut self.chats.sessions[index];
        loaded.append(&mut session.messages);
        session.messages = loaded;
        let mut cache = self.store.sessions_cache.borrow_mut();
        match text.filter(|_| untouched) {
            Some(text) => cache.restore_resident(id, JsonText::new(text)),
            None => cache.forget(id),
        }
        drop(cache);
        let _ = fs::remove_file(&spill.path);
        self.chats.search_cache.borrow_mut().take();
        true
    }

    /// Load every cold session back (tests comparing a whole-value encoding).
    #[cfg(test)]
    pub(crate) fn hydrate_all_cold(&mut self) {
        let ids = self.store.sessions_cache.borrow().spilled_ids();
        for id in ids {
            self.hydrate_session(&id);
        }
    }

    /// Load the active session back if something activated it without `select_session`.
    pub(crate) fn hydrate_active_cold(&mut self) {
        let Some(id) = self.active_session().map(|session| session.id.clone()) else {
            return;
        };
        self.hydrate_session(&id);
    }
}

fn spill_file_len(path: &Path) -> Option<usize> {
    usize::try_from(fs::metadata(path).ok()?.len()).ok()
}

/// Create the private spill folder and write the file; false when either fails.
fn write_spill_in_dir(path: &Path, text: &str) -> bool {
    path.parent()
        .is_some_and(|dir| ensure_private_dir(dir).is_ok())
        && write_spill(path, text).is_ok()
}

/// Write a spill file without fsync: it is a rebuildable copy of the cached JSON in a private
/// directory (a torn file fails the length check and is rebuilt from the store), so evicting a
/// long transcript never pays for a disk sync.
fn write_spill(path: &Path, text: &str) -> std::io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(text.as_bytes())?;
    file.flush()
}

/// The messages of session `id` as the store on disk has them.
fn messages_from_store(state: &State, id: &str) -> Option<Vec<Msg>> {
    let persisted: Persisted = read_persisted(&state.store.path)?;
    persisted
        .sessions
        .into_iter()
        .find(|session| session.id == id)
        .map(|session| session.messages)
}

/// Heap bytes one session's messages hold (capacity, not length).
fn session_heap_bytes(session: &Session) -> usize {
    let per_message: usize = session
        .messages
        .iter()
        .map(|msg| {
            msg.text.capacity()
                + msg.thought.capacity()
                + msg.tools.capacity() * size_of::<ToolNote>()
                + msg
                    .tools
                    .iter()
                    .map(|tool| {
                        tool.name.capacity()
                            + tool.detail.capacity()
                            + tool.status.capacity()
                            + tool.result.capacity()
                    })
                    .sum::<usize>()
                + msg.rounds.capacity() * size_of::<ToolRound>()
                + msg.rounds.iter().map(ToolRound::text_bytes).sum::<usize>()
        })
        .sum();
    session.messages.capacity() * size_of::<Msg>() + per_message
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_long_session_of_recorded_calls_is_weighed_like_its_text() {
        let session = |rounds: usize| {
            let call = lumen_core::session::ToolExchange {
                id: "call_1".into(),
                name: "read_file".into(),
                arguments: "{}".into(),
                result: "x".repeat(8_000),
            };
            let mut reply = Msg::assistant("done");
            reply.rounds = vec![
                ToolRound {
                    calls: vec![call],
                    ..ToolRound::default()
                };
                rounds
            ];
            let mut session: Session = serde_json::from_str("{}").expect("an empty session");
            session.messages = vec![reply; 50];
            session
        };
        let held = session_heap_bytes(&session(10)) - session_heap_bytes(&session(0));
        let text = 50 * 10 * 8_000;
        assert!((text..text + text / 10).contains(&held), "{held}");
    }

    #[test]
    #[allow(
        clippy::assertions_on_constants,
        reason = "these assertions pin the relationships between compile-time constants"
    )]
    fn cold_thresholds_and_store_caps_stay_consistent() {
        assert!(COLD_MIN_MESSAGES > 0);
        assert!(u128::from(COLD_IDLE_SECS) > 0);
        assert!(
            COLD_CHECK_INTERVAL < Duration::from_secs(COLD_IDLE_SECS),
            "eviction polling must run faster than the idle threshold"
        );
        assert!(
            crate::persist::SAVE_DEBOUNCE < Duration::from_secs(COLD_IDLE_SECS),
            "an idle session must have finished saving before it can go cold"
        );
        assert!(
            STALE_SPILL_SECS > COLD_IDLE_SECS,
            "another process's spill folder must outlive a cold idle window"
        );
        assert!(
            crate::persist::MAX_DRAFT_BYTES < crate::persist::MAX_STORE_BYTES,
            "the draft sidecar cap must stay below the session store cap"
        );
        assert!(
            (crate::persist::LOG_THROTTLE_BYTES as u64) < crate::persist::LOG_ROTATE_BYTES,
            "throttle threshold must be below the rotation size"
        );
        assert!(crate::persist::LOG_ROTATE_BYTES < crate::persist::MAX_STORE_BYTES);
    }
}
