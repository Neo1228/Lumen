//! On-disk schema of `sessions.json` and the per-session serialization cache.

use lumen_core::session::ToolRound;
use lumen_provider::Permission;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use lumen_core::dock::SplitDock;
use lumen_core::session::{
    Session, combine_fingerprints, session_fingerprint, session_fingerprint_with_messages,
};
use lumen_core::tabs::TabModel;
use serde::{Deserialize, Serialize};

use crate::types::{InboxEntry, WorkspaceMeta};
use lumen_store::stream::{Blob, JsonText};

/// Schema version written to `sessions.json` and the append-only log. A store of a newer version is
/// copied aside before it is replaced.
pub(super) const PERSIST_VERSION: u32 = 4;

fn default_true() -> bool {
    true
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde `skip_serializing_if` passes a reference"
)]
fn is_zero_usize(value: &usize) -> bool {
    *value == 0
}

fn inspector_tab_is_default(tab: &str) -> bool {
    tab.is_empty() || tab == "files"
}

pub(crate) fn default_sidebar_width() -> f32 {
    280.0
}

pub(crate) fn default_inspector_width() -> f32 {
    350.0
}

fn default_ui_zoom() -> f32 {
    1.0
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde `skip_serializing_if` passes a reference"
)]
fn zoom_is_default(zoom: &f32) -> bool {
    (*zoom - 1.0).abs() < f32::EPSILON
}

/// The whole store, declared once for both directions.
///
/// Loading deserializes into owned data (`Store<'static, Vec<Session>>`, see [`Persisted`]);
/// saving borrows from `State` (`Cow::Borrowed`) and passes the transcript as pre-serialized
/// JSON (`S = &RawValue`), so a save never copies or re-encodes unchanged sessions.
/// Field order is the order on disk; `tests/persist_golden.rs` pins it byte for byte.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Store<'a, S> {
    #[serde(default)]
    pub(crate) version: u32,
    #[serde(default)]
    pub(crate) sessions: S,
    #[serde(default)]
    pub(crate) active: usize,
    #[serde(default)]
    pub(crate) provider: Cow<'a, str>,
    #[serde(default)]
    pub(crate) model: Cow<'a, str>,
    #[serde(default)]
    pub(crate) effort: Cow<'a, str>,
    /// What agents may do without asking. It reads and writes its own keys, so no writer of a
    /// store can pass the older pair on unread or drop it.
    #[serde(flatten)]
    pub(crate) permission: StoredPermission,
    #[serde(default)]
    pub(crate) total_tokens: u64,
    #[serde(default)]
    pub(crate) total_cost: f64,
    #[serde(default)]
    pub(crate) cwd: Cow<'a, str>,
    #[serde(default)]
    pub(crate) counter: u64,
    #[serde(default)]
    pub(crate) keepawake: Cow<'a, str>,
    #[serde(default)]
    pub(crate) notify: bool,
    #[serde(default, deserialize_with = "lumen_core::lenient::or_default")]
    pub(crate) tabs: Option<Cow<'a, TabModel>>,
    #[serde(default = "default_true")]
    pub(crate) theme_dark: bool,
    #[serde(default)]
    pub(crate) open_tabs: Vec<String>,
    #[serde(default)]
    pub(crate) sample_data: bool,
    #[serde(default)]
    pub(crate) draft: Cow<'a, str>,
    #[serde(default)]
    pub(crate) cursor: usize,
    #[serde(default = "default_true")]
    pub(crate) sidebar_open: bool,
    #[serde(default = "default_sidebar_width")]
    pub(crate) sidebar_width: f32,
    #[serde(default = "default_true")]
    pub(crate) inspector_open: bool,
    #[serde(default = "default_inspector_width")]
    pub(crate) inspector_width: f32,
    #[serde(default)]
    pub(crate) inspector_wide: bool,
    /// Selected right-inspector tab; omitted while it is the default.
    #[serde(default, skip_serializing_if = "inspector_tab_is_default")]
    pub(crate) inspector_tab: Cow<'a, str>,
    /// Written only when changed, so a default install keeps the same file bytes.
    #[serde(default = "default_ui_zoom", skip_serializing_if = "zoom_is_default")]
    pub(crate) ui_zoom: f32,
    #[serde(default, deserialize_with = "lumen_core::lenient::or_default")]
    pub(crate) dock: Cow<'a, SplitDock>,
    /// The diff a split pane shows, so the pane comes back with it.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lumen_core::lenient::or_default"
    )]
    pub(crate) split_diff: Option<crate::panes::SplitDiff>,
    /// The editor's split pane.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lumen_core::lenient::or_default"
    )]
    pub(crate) split_editor: Option<crate::editor::SplitRecord>,
    #[serde(default)]
    pub(crate) focus: Cow<'a, str>,
    #[serde(default)]
    pub(crate) viewer_path: Cow<'a, str>,
    #[serde(default)]
    pub(crate) viewer_scroll: f32,
    /// Open editor buffers for session restore (path, scroll, caret, editing).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) open_buffers: Vec<crate::editor::OpenBufferRecord>,
    /// Caret byte offset of the single foreground buffer (legacy single-buffer sessions).
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub(crate) viewer_cursor: usize,
    #[serde(default)]
    pub(crate) recent_files: Cow<'a, [String]>,
    #[serde(default)]
    pub(crate) recent_workspaces: Cow<'a, [String]>,
    #[serde(default)]
    pub(crate) inbox: Cow<'a, [InboxEntry]>,
    #[serde(default)]
    pub(crate) muted_workspaces: Cow<'a, [String]>,
    #[serde(default)]
    pub(crate) workspace_meta: Cow<'a, HashMap<String, WorkspaceMeta>>,
    /// Sessions of workspaces that are not active, keyed by canonical path.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub(crate) workspace_sessions: Cow<'a, HashMap<String, super::ws_state::WorkspaceSession>>,
    #[serde(default)]
    pub(crate) diag_completed: bool,
    #[serde(default)]
    pub(crate) vim_mode: bool,
    #[serde(default)]
    pub(crate) format_on_save: bool,
    /// The changed-files summary under a turn is turned off.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) hide_turn_diffs: bool,
    /// The JSON and YAML language servers may download schemas; off unless turned on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) remote_schemas: bool,
    /// Saved after plain entries stopped being the default: a plain choice now was picked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) tool_models: bool,
    /// Written by the process that first used this data folder, until the desktop app has started
    /// in it: the folder is a new installation, whoever came first.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) new_install: bool,
    /// What a newer build stored and this one does not know.
    #[serde(flatten)]
    pub(crate) extra: Cow<'a, lumen_core::lenient::Extra>,
}

/// The permission keys of a store: read from `permission` and the `mode` and `approval` of older
/// releases together, by [`Permission::from_store`], and written as `permission` alone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "PermissionWords", into = "PermissionWord")]
pub(crate) struct StoredPermission(pub(crate) Permission);

#[derive(Deserialize)]
struct PermissionWords {
    #[serde(default)]
    permission: serde_json::Value,
    #[serde(default)]
    mode: serde_json::Value,
    #[serde(default)]
    approval: serde_json::Value,
}

#[derive(Serialize)]
struct PermissionWord {
    permission: &'static str,
}

impl From<PermissionWords> for StoredPermission {
    fn from(words: PermissionWords) -> Self {
        // Something that is no word is a choice that cannot be read, not a missing one.
        let word = |value: serde_json::Value| match value {
            serde_json::Value::Null => String::new(),
            serde_json::Value::String(word) => word,
            other => other.to_string(),
        };
        Self(Permission::from_store(
            &word(words.permission),
            &word(words.mode),
            &word(words.approval),
        ))
    }
}

impl From<StoredPermission> for PermissionWord {
    fn from(stored: StoredPermission) -> Self {
        Self {
            permission: stored.0.as_str(),
        }
    }
}

/// A store as read from disk or the log.
pub(crate) type Persisted = Store<'static, Vec<Session>>;

/// A transcript moved out of memory: the file holding its JSON, and what the UI still shows of it.
#[derive(Clone, Debug)]
pub(crate) struct Spill {
    pub(crate) path: PathBuf,
    /// Length of the file; a different length means it was damaged or replaced.
    pub(super) len: usize,
    /// `session_fingerprint` of the stub (messages emptied) as evicted: any other value means the
    /// session was touched since and must be loaded back before it is saved.
    pub(super) stub: u64,
    /// Messages the transcript has (the stub holds none).
    pub(super) messages: usize,
    /// Last non-empty message, shortened (the quick-open row of the session).
    pub(super) preview: String,
    pub(super) summary: Box<super::cold::ColdSummary>,
}

/// One save's change list: the list fingerprint and the sessions that changed.
pub(super) struct Refresh {
    pub(super) list_fingerprint: u64,
    pub(super) encoded: u64,
    /// `(session id, new fingerprint)` for every session whose content changed.
    pub(super) changed: Vec<(String, u64)>,
}

enum Body {
    /// Shared with the writer thread and the log: handing a save over clones the pointer.
    Resident(Arc<JsonText>),
    Spilled(Spill),
    /// The session text is newer than the last snapshot; the journal carries a patch or a
    /// full blob for it, and a compaction encodes it again.
    Dirty,
    /// Written whole by a snapshot and then let go to save memory (see
    /// [`SessionsCache::release`]); encoded again when something needs it.
    Released,
}

struct CachedSession {
    fingerprint: u64,
    body: Body,
    /// Per-message fingerprints of the resident copy, used to find the unchanged prefix.
    message_hashes: Option<Vec<u64>>,
    /// Journal patch for the latest change of this session, when it had a base copy.
    patch: Option<JsonText>,
}

/// Serialized transcripts, one JSON blob per session, reused while its fingerprint holds.
///
/// A save fingerprints every session (one pass over its text), re-encodes only the ones
/// that changed and streams the blobs into the `sessions` array of the file (see
/// `stream.rs`): the array is never assembled in memory. A transcript evicted from memory (see
/// `cold.rs`) keeps only its [`Spill`]: the stream copies its JSON from the spill file.
#[derive(Default)]
pub(crate) struct SessionsCache {
    entries: HashMap<String, CachedSession>,
    list_fingerprint: Option<u64>,
}

/// One session as compact JSON in a buffer sized up front. Serializing into a buffer sized from
/// the text lengths avoids the doubling that briefly holds two buffers for a tens-of-MiB
/// transcript, and the writer's output is already valid JSON text, so no re-scan is needed.
fn encode_session(session: &Session) -> Option<JsonText> {
    let text_bytes: usize = session
        .messages
        .iter()
        .map(|msg| {
            let rounds: usize = msg.rounds.iter().map(ToolRound::text_bytes).sum();
            msg.text.len() + msg.thought.len() + rounds + ENCODED_MESSAGE_OVERHEAD
        })
        .sum();
    let mut buf = Vec::with_capacity(text_bytes + text_bytes / 16 + ENCODED_MESSAGE_OVERHEAD);
    serde_json::to_writer(&mut buf, session).ok()?;
    Some(JsonText::new(String::from_utf8(buf).ok()?))
}

/// Bytes a message adds to its JSON besides its text (keys, the role, flags and the tool list).
const ENCODED_MESSAGE_OVERHEAD: usize = 160;

/// Transcript text above which fingerprinting and encoding use more than the calling thread.
const PARALLEL_BYTES: usize = 2 * 1024 * 1024;
/// Most threads one save uses.
const PARALLEL_THREADS: usize = 8;

/// Roughly the text one pass over `session` reads.
fn text_bytes(session: &Session) -> usize {
    session
        .messages
        .iter()
        .map(|msg| {
            msg.text.len()
                + msg.thought.len()
                + msg
                    .tools
                    .iter()
                    .map(|tool| tool.detail.len() + tool.result.len())
                    .sum::<usize>()
                + msg.rounds.iter().map(ToolRound::text_bytes).sum::<usize>()
        })
        .sum()
}

/// `work` on every session, in order. Large histories are shared between scoped threads that
/// borrow the sessions, so the calling thread is held for a fraction of one pass.
pub(super) fn per_session<T: Send>(
    sessions: &[&Session],
    work: impl Fn(&Session) -> T + Sync,
) -> Vec<T> {
    let threads = std::thread::available_parallelism()
        .map_or(1, std::num::NonZero::get)
        .min(PARALLEL_THREADS)
        .min(sessions.len());
    let bytes: usize = sessions.iter().map(|session| text_bytes(session)).sum();
    if threads < 2 || bytes < PARALLEL_BYTES {
        return sessions.iter().map(|session| work(session)).collect();
    }
    let next = AtomicUsize::new(0);
    let share = || {
        let mut done = Vec::new();
        loop {
            let at = next.fetch_add(1, Ordering::Relaxed);
            let Some(session) = sessions.get(at) else {
                return done;
            };
            done.push((at, work(session)));
        }
    };
    let mut done = std::thread::scope(|scope| {
        let workers: Vec<_> = (1..threads)
            .filter_map(|_| {
                std::thread::Builder::new()
                    .name("session-pass".to_owned())
                    .spawn_scoped(scope, share)
                    .ok()
            })
            .collect();
        // The calling thread takes a share too, and all of it when no thread could start.
        let mut done = share();
        for worker in workers {
            match worker.join() {
                Ok(part) => done.extend(part),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        done
    });
    done.sort_unstable_by_key(|(at, _)| *at);
    done.into_iter().map(|(_, value)| value).collect()
}

/// True when the spill file is there and has the length it was written with.
fn spill_is_whole(spill: &Spill) -> bool {
    std::fs::metadata(&spill.path)
        .ok()
        .is_some_and(|meta| usize::try_from(meta.len()).ok() == Some(spill.len))
}

#[derive(Serialize)]
struct PatchRef<'a> {
    id: &'a str,
    prefix: usize,
    meta: &'a Session,
    tail: &'a [lumen_core::session::Msg],
}

/// Encode a patch: metadata plus the messages after the unchanged prefix.
fn encode_patch(session: &Session, prefix: usize) -> Option<JsonText> {
    let meta = Session {
        extra: Default::default(),
        id: session.id.clone(),
        parent_id: session.parent_id.clone(),
        title: session.title.clone(),
        badge: session.badge.clone(),
        badge_color: session.badge_color,
        messages: Vec::new(),
        updated: session.updated,
        unread: session.unread,
    };
    let patch = PatchRef {
        id: &session.id,
        prefix,
        meta: &meta,
        tail: &session.messages[prefix..],
    };
    let text = serde_json::to_string(&patch).ok()?;
    Some(JsonText::new(text))
}

impl SessionsCache {
    /// Bring the cache up to date with `sessions` and report what changed.
    ///
    /// A changed resident session with a previous copy gets a journal patch (metadata plus
    /// messages after the unchanged prefix) when it shares any prefix; a new or rewritten
    /// session is encoded whole. Returns `None` when a session could not be encoded or a
    /// spilled one could not be read back.
    pub(super) fn refresh(&mut self, sessions: &[Session]) -> Option<Refresh> {
        let mut fingerprints = vec![0; sessions.len()];
        let mut message_hashes: Vec<Option<Vec<u64>>> = vec![None; sessions.len()];
        let mut resident = Vec::with_capacity(sessions.len());
        for (at, session) in sessions.iter().enumerate() {
            match self.entries.get(&session.id) {
                Some(CachedSession {
                    fingerprint,
                    body: Body::Spilled(spill),
                    ..
                }) => {
                    if session_fingerprint(session) == spill.stub {
                        fingerprints[at] = *fingerprint;
                    } else {
                        return None;
                    }
                }
                _ => resident.push((at, session)),
            }
        }
        let borrowed: Vec<&Session> = resident.iter().map(|(_, session)| *session).collect();
        for ((at, _), (fingerprint, hashes)) in resident
            .iter()
            .zip(per_session(&borrowed, session_fingerprint_with_messages))
        {
            fingerprints[*at] = fingerprint;
            message_hashes[*at] = Some(hashes);
        }
        let list = combine_fingerprints(&fingerprints);
        let mut changed = Vec::new();
        let mut encoded = 0;
        if self.list_fingerprint == Some(list)
            && sessions
                .iter()
                .zip(&fingerprints)
                .all(|(session, fingerprint)| {
                    self.entries
                        .get(&session.id)
                        .is_some_and(|cached| cached.fingerprint == *fingerprint)
                })
        {
            return Some(Refresh {
                list_fingerprint: list,
                encoded: 0,
                changed,
            });
        }
        for ((session, fingerprint), hashes) in
            sessions.iter().zip(&fingerprints).zip(message_hashes)
        {
            let fresh = self
                .entries
                .get(&session.id)
                .is_none_or(|cached| cached.fingerprint != *fingerprint);
            if !fresh {
                continue;
            }
            let message_hashes = hashes?;
            let previous = self.entries.get(&session.id);
            let prefix = previous
                .and_then(|cached| cached.message_hashes.as_deref())
                .map_or(0, |old| {
                    old.iter()
                        .zip(&message_hashes)
                        .take_while(|(a, b)| a == b)
                        .count()
                });
            let patch = (prefix > 0)
                .then(|| encode_patch(session, prefix))
                .flatten();
            let (body, patch) = match patch {
                Some(patch) => (Body::Dirty, Some(patch)),
                None => (Body::Resident(Arc::new(encode_session(session)?)), None),
            };
            encoded += 1;
            changed.push((session.id.clone(), *fingerprint));
            self.entries.insert(
                session.id.clone(),
                CachedSession {
                    fingerprint: *fingerprint,
                    body,
                    message_hashes: Some(message_hashes),
                    patch,
                },
            );
        }
        let ids: HashSet<&str> = sessions.iter().map(|session| session.id.as_str()).collect();
        self.entries.retain(|id, _| ids.contains(id.as_str()));
        self.list_fingerprint = Some(list);
        Some(Refresh {
            list_fingerprint: list,
            encoded,
            changed,
        })
    }

    /// Seed the cache from a loaded store: fingerprints and message hashes for every session,
    /// no serialized transcript held until a write needs one.
    pub(super) fn seed(&mut self, sessions: &[Session]) {
        self.entries.clear();
        let mut fingerprints = Vec::with_capacity(sessions.len());
        let borrowed: Vec<&Session> = sessions.iter().collect();
        for (session, (fingerprint, message_hashes)) in sessions
            .iter()
            .zip(per_session(&borrowed, session_fingerprint_with_messages))
        {
            fingerprints.push(fingerprint);
            self.entries.insert(
                session.id.clone(),
                CachedSession {
                    fingerprint,
                    body: Body::Dirty,
                    message_hashes: Some(message_hashes),
                    patch: None,
                },
            );
        }
        self.list_fingerprint = Some(combine_fingerprints(&fingerprints));
    }

    /// The journal patch of a changed session, when it has one.
    pub(super) fn patch(&self, id: &str) -> Option<&JsonText> {
        self.entries.get(id)?.patch.as_ref()
    }

    /// The JSON of every session in order, ready to stream: resident blobs are shared, spilled
    /// ones are named by their file, and dirty sessions are encoded now. `None` when a session
    /// cannot be encoded or a spill file is gone or has the wrong length. Returns how many
    /// sessions were encoded for this call.
    pub(super) fn blobs(&mut self, sessions: &[Session]) -> Option<(Vec<Blob>, u64)> {
        let mut dirty = Vec::new();
        for session in sessions {
            if matches!(
                self.entries.get(&session.id)?.body,
                Body::Dirty | Body::Released
            ) {
                dirty.push(session);
            }
        }
        let mut encoded = 0;
        for (session, raw) in dirty.iter().zip(per_session(&dirty, encode_session)) {
            encoded += 1;
            if let Some(cached) = self.entries.get_mut(&session.id) {
                cached.body = Body::Resident(Arc::new(raw?));
                cached.patch = None;
            }
        }
        let blobs = sessions
            .iter()
            .map(|session| self.blob(&session.id).map(|(_, blob)| blob))
            .collect::<Option<Vec<_>>>()?;
        Some((blobs, encoded))
    }

    /// One session's blob and the fingerprint it was encoded at (see [`blobs`](Self::blobs)).
    pub(super) fn blob(&self, id: &str) -> Option<(u64, Blob)> {
        let cached = self.entries.get(id)?;
        let blob = match &cached.body {
            Body::Resident(raw) => Blob::Resident(Arc::clone(raw)),
            Body::Spilled(spill) if spill_is_whole(spill) => Blob::Spilled {
                path: spill.path.clone(),
                len: spill.len,
            },
            Body::Spilled(_) | Body::Dirty | Body::Released => return None,
        };
        Some((cached.fingerprint, blob))
    }

    /// Hold at most `keep` bytes of encoded transcripts, the smallest first. The text is
    /// already in memory as sessions; a large history is not kept there a second time.
    pub(super) fn release(&mut self, keep: usize) {
        let mut resident: Vec<(usize, &mut CachedSession)> = self
            .entries
            .values_mut()
            .filter_map(|cached| match &cached.body {
                Body::Resident(raw) => Some((raw.byte_len(), cached)),
                _ => None,
            })
            .collect();
        resident.sort_by_key(|(bytes, _)| *bytes);
        let mut held = 0_usize;
        for (bytes, cached) in resident {
            held = held.saturating_add(bytes);
            if held > keep {
                cached.body = Body::Released;
            }
        }
    }

    #[cfg(test)]
    pub(super) fn resident_bytes(&self) -> usize {
        self.entries
            .values()
            .map(|cached| match &cached.body {
                Body::Resident(raw) => raw.byte_len(),
                _ => 0,
            })
            .sum()
    }

    /// The JSON of `session` when the cache holds it as it is now (`fingerprint`), encoding one
    /// that was released.
    pub(super) fn current_json(
        &mut self,
        session: &Session,
        fingerprint: u64,
    ) -> Option<Arc<JsonText>> {
        let cached = self.entries.get_mut(&session.id)?;
        if cached.fingerprint != fingerprint {
            return None;
        }
        if matches!(cached.body, Body::Released) {
            cached.body = Body::Resident(Arc::new(encode_session(session)?));
        }
        match &cached.body {
            Body::Resident(raw) => Some(Arc::clone(raw)),
            _ => None,
        }
    }

    /// One resident session's cached JSON and the fingerprint it was encoded at.
    pub(super) fn session(&self, id: &str) -> Option<(u64, &JsonText)> {
        match self.entries.get(id) {
            Some(CachedSession {
                fingerprint,
                body: Body::Resident(raw),
                ..
            }) => Some((*fingerprint, raw)),
            _ => None,
        }
    }

    /// The fingerprint of the cached entry, resident or spilled.
    pub(super) fn fingerprint(&self, id: &str) -> Option<u64> {
        self.entries.get(id).map(|cached| cached.fingerprint)
    }

    /// Fingerprint of the ordered session list as of the last refresh or seed.
    pub(super) fn list_fingerprint(&self) -> Option<u64> {
        self.list_fingerprint
    }

    /// The fingerprint a spilled `session` had when it was evicted, while it is still untouched.
    pub(super) fn untouched_spilled_fingerprint(&self, session: &Session) -> Option<u64> {
        match self.entries.get(&session.id)? {
            CachedSession {
                fingerprint,
                body: Body::Spilled(spill),
                ..
            } if session_fingerprint(session) == spill.stub => Some(*fingerprint),
            _ => None,
        }
    }

    pub(crate) fn spill_of(&self, id: &str) -> Option<&Spill> {
        match &self.entries.get(id)?.body {
            Body::Spilled(spill) => Some(spill),
            Body::Resident(_) | Body::Dirty | Body::Released => None,
        }
    }

    pub(super) fn spilled_ids(&self) -> Vec<String> {
        self.entries
            .iter()
            .filter(|(_, cached)| matches!(cached.body, Body::Spilled(_)))
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// Swap a resident entry for its spill (the caller wrote the file).
    pub(super) fn mark_spilled(&mut self, id: &str, spill: Spill) {
        if let Some(cached) = self.entries.get_mut(id) {
            cached.body = Body::Spilled(spill);
            cached.patch = None;
        }
    }

    /// Put a loaded-back transcript's JSON in place of its spill.
    pub(super) fn restore_resident(&mut self, id: &str, raw: JsonText) {
        if let Some(cached) = self.entries.get_mut(id) {
            cached.body = Body::Resident(Arc::new(raw));
            cached.patch = None;
        }
    }

    /// Forget one entry (the session changed or is gone): it is encoded again on the next save.
    pub(super) fn forget(&mut self, id: &str) {
        self.entries.remove(id);
        self.list_fingerprint = None;
    }

    /// Drop every entry after a failed write so the next save starts from the store on disk.
    /// The record of a cold transcript stays: without it the next save would take the emptied
    /// session for the whole one and write it over the transcript.
    pub(super) fn clear(&mut self) {
        self.entries
            .retain(|_, cached| matches!(cached.body, Body::Spilled(_)));
        self.list_fingerprint = None;
    }
}
