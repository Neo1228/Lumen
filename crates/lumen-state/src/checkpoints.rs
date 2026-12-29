//! Per-turn workspace checkpoints: content-addressed file snapshots taken from agent tool changes,
//! a bounded on-disk store in the data directory, and confirmed rollback to a chosen turn.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use lumen_core::timeutil::now_secs;
use lumen_provider::{FileChange, FileContent};
use serde::{Deserialize, Serialize};

use crate::State;
use crate::status::StatusMessage;

const DIR_NAME: &str = "checkpoints";
const INDEX_FILE: &str = "index.json";
const OBJECTS_DIR: &str = "objects";
const BACKUPS_DIR: &str = "backups";
/// Separates the chat id from the agent number in the key of a subagent's checkpoint.
const AGENT_MARK: char = '\u{1}';
/// Separates a chat's (or its subagent's) pending key from another repository of its task.
const ROOT_MARK: char = '\u{2}';
/// Largest single blob kept; bigger changes are still previewed but cannot be rolled back.
pub(crate) const MAX_OBJECT_BYTES: usize = 2 * 1024 * 1024;
/// Turns kept before the oldest are pruned.
const MAX_TURNS: usize = 200;
/// Largest index file read or written.
const MAX_INDEX_BYTES: u64 = 4 * 1024 * 1024;
/// Largest index file still read, so one written past the limit is trimmed and not dropped.
const MAX_INDEX_READ_BYTES: u64 = 16 * MAX_INDEX_BYTES;
/// Guards the index and objects, which every window of one data directory shares.
const INDEX_LOCK: &str = "index.lock";
/// How long a commit waits for another window to finish with the index.
const INDEX_LOCK_WAIT: std::time::Duration = if cfg!(test) {
    std::time::Duration::from_millis(300)
} else {
    std::time::Duration::from_secs(5)
};
/// Stands where the hash of a side would be when the file existed but its bytes were never seen.
/// Always paired with `stored: false`.
const UNSEEN: &str = "";
/// Total object directory budget; oldest turns are pruned past this.
const MAX_OBJECT_STORE_BYTES: u64 = 64 * 1024 * 1024;
/// Most changed files recorded per turn.
const MAX_FILES_PER_TURN: usize = 200;
/// Longest relative path accepted in a checkpoint.
const MAX_PATH_BYTES: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileAction {
    Added,
    Modified,
    Deleted,
}

impl FileAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Modified => "modified",
            Self::Deleted => "deleted",
        }
    }
}

/// One file changed in a turn, as hashes into the content-addressed object store.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnChange {
    pub path: String,
    pub action: FileAction,
    /// SHA-256 of the file before the turn (`None` when the file did not exist).
    pub before: Option<String>,
    /// SHA-256 of the file after the turn (`None` when the file was deleted).
    pub after: Option<String>,
    /// False when the blob was too large to snapshot.
    pub before_stored: bool,
    pub after_stored: bool,
    pub added: u32,
    pub removed: u32,
    /// The file the turn found was executable, so a restore that recreates it makes it so.
    #[serde(default)]
    pub executable: bool,
}

fn saved_workspace<'de, D: serde::Deserializer<'de>>(source: D) -> Result<String, D::Error> {
    String::deserialize(source).map(crate::util::plain_path_text)
}

/// All files changed by one agent turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckpointTurn {
    pub id: u64,
    pub session_id: String,
    pub message_index: usize,
    /// Canonical workspace root at the time of the turn.
    #[serde(deserialize_with = "saved_workspace")]
    pub workspace: String,
    pub created: u64,
    pub files: Vec<TurnChange>,
    /// More files were touched than `MAX_FILES_PER_TURN`.
    #[serde(default)]
    pub truncated: bool,
}

impl CheckpointTurn {
    pub fn added_total(&self) -> u32 {
        self.files.iter().map(|file| file.added).sum()
    }

    pub fn removed_total(&self) -> u32 {
        self.files.iter().map(|file| file.removed).sum()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StoredIndex {
    version: u32,
    next_id: u64,
    turns: Vec<CheckpointTurn>,
}

#[derive(Clone, Debug)]
struct PendingChange {
    before: FileContent,
    after: FileContent,
    added: u32,
    removed: u32,
    executable: bool,
}

struct PendingTurn {
    session_id: String,
    message_index: usize,
    workspace: PathBuf,
    ordered: Vec<String>,
    files: HashMap<String, PendingChange>,
    truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RewindPath {
    pub path: String,
    /// Desired content hash; `None` removes the file.
    pub content: Option<String>,
    pub action: FileAction,
    /// Make the written file executable.
    pub executable: bool,
}

/// A confirmed-pending file rollback produced by `/rewind files` or the chat restore button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingFileRewind {
    pub target_turn: Option<u64>,
    pub session_id: String,
    pub workspace: PathBuf,
    pub target_label: String,
    pub paths: Vec<RewindPath>,
    /// Files changed since the checkpoint; restoring them loses that work (a backup is kept).
    pub changed: Vec<String>,
    /// Files the undone turns changed whose earlier content was never captured: left as they are.
    pub kept: Vec<String>,
    /// Takes changes back (to before a turn or a message), rather than returning to the end of
    /// one.
    pub undo: bool,
    pub(crate) requested: std::time::Instant,
    /// Turns after this id count as later than the restore point.
    base_turn: u64,
}

/// What a restore would write, and what it has to leave alone.
struct RestorePlan {
    paths: Vec<RewindPath>,
    kept: Vec<String>,
}

impl RestorePlan {
    fn nothing_to_restore(&self, otherwise: &'static str) -> String {
        crate::restore_guard::kept_warning(&self.kept)
            .unwrap_or_else(|| crate::i18n::tr(otherwise).to_string())
    }
}

pub(crate) struct CheckpointState {
    data_dir: PathBuf,
    turns: Vec<CheckpointTurn>,
    next_id: u64,
    /// The changes of each running turn, by session id.
    pending: BTreeMap<String, PendingTurn>,
    rewind: Option<PendingFileRewind>,
    /// Bytes in the object directory once measured; kept current by `store_blob` and `prune` so a
    /// turn commit does not rescan every object (that made N commits cost N^2 file stats).
    object_bytes: std::cell::Cell<Option<u64>>,
    /// The index on disk could not be read, so its blobs must not be collected.
    keep_objects: bool,
    /// The last save failed: the turns in memory are newer than the index on disk.
    unsaved: bool,
}

impl CheckpointState {
    pub(crate) fn new(data_dir: &Path) -> Self {
        let mut state = Self {
            data_dir: data_dir.to_path_buf(),
            turns: Vec::new(),
            next_id: 1,
            pending: BTreeMap::new(),
            rewind: None,
            object_bytes: std::cell::Cell::new(None),
            keep_objects: false,
            unsaved: false,
        };
        state.load();
        state
    }

    fn dir(&self) -> PathBuf {
        self.data_dir.join(DIR_NAME)
    }

    fn index_path(&self) -> PathBuf {
        self.dir().join(INDEX_FILE)
    }

    fn objects_dir(&self) -> PathBuf {
        self.dir().join(OBJECTS_DIR)
    }

    fn load(&mut self) {
        let path = self.index_path();
        let Ok(meta) = fs::metadata(&path) else {
            return;
        };
        let index = (meta.is_file() && meta.len() <= MAX_INDEX_READ_BYTES)
            .then(|| fs::read(&path).ok())
            .flatten()
            .and_then(|bytes| serde_json::from_slice::<StoredIndex>(&bytes).ok());
        let Some(index) = index else {
            self.keep_objects = true;
            return;
        };
        let mut turns = index.turns;
        if turns.len() > MAX_TURNS {
            let drop = turns.len() - MAX_TURNS;
            turns.drain(0..drop);
        }
        let max_id = turns.iter().map(|turn| turn.id).max().unwrap_or(0);
        self.next_id = index
            .next_id
            .max(max_id.saturating_add(1))
            .max(self.next_id);
        self.turns = turns;
    }

    fn save_index(&mut self) {
        self.unsaved = true;
        if lumen_core::fsutil::ensure_private_dir(&self.dir()).is_err() {
            return;
        }
        let index = StoredIndex {
            version: 1,
            next_id: self.next_id,
            turns: self.turns.clone(),
        };
        if let Ok(json) = serde_json::to_vec(&index) {
            self.unsaved = lumen_core::fsutil::write_private(&self.index_path(), json).is_err();
        }
    }

    /// Write the index only while holding its lock. Without it another window may be writing, so
    /// the turn stays in memory until a later commit can merge it.
    fn save_locked(&mut self, locked: bool) {
        if locked {
            self.save_index();
        } else {
            self.unsaved = true;
        }
    }

    /// Read the index again, keeping turns this window could not write yet.
    fn reload(&mut self) {
        if !self.unsaved {
            self.load();
            return;
        }
        let mine = std::mem::take(&mut self.turns);
        self.load();
        for mut turn in mine {
            if self.turns.contains(&turn) {
                continue;
            }
            // Another window may have taken the id while this turn waited.
            if let Some(at) = self.turns.iter().position(|other| other.id == turn.id) {
                let other = &self.turns[at];
                if other.session_id == turn.session_id
                    && other.message_index == turn.message_index
                    && other.workspace == turn.workspace
                {
                    self.turns[at] = turn;
                    continue;
                }
                turn.id = self.next_id;
                self.next_id = self.next_id.saturating_add(1);
            }
            self.next_id = self.next_id.max(turn.id.saturating_add(1));
            self.turns.push(turn);
        }
        self.turns.sort_by_key(|turn| turn.id);
    }

    fn store_blob(&self, bytes: &[u8]) -> (String, bool) {
        let hash = lumen_common::hash::sha256_hex(bytes);
        if bytes.len() > MAX_OBJECT_BYTES {
            return (hash, false);
        }
        let dir = self.objects_dir();
        if lumen_core::fsutil::ensure_private_dir(&dir).is_err() {
            return (hash, false);
        }
        let path = dir.join(&hash);
        if path.is_file() {
            return (hash, true);
        }
        let stored = lumen_core::fsutil::write_private(&path, bytes).is_ok();
        if stored && let Some(total) = self.object_bytes.get() {
            self.object_bytes
                .set(Some(total.saturating_add(bytes.len() as u64)));
        }
        (hash, stored)
    }

    fn read_blob(&self, hash: &str) -> Result<Vec<u8>, String> {
        if hash.len() != 64 || !hash.chars().all(|ch| ch.is_ascii_hexdigit()) {
            return Err(crate::i18n::tr("state.msg.invalid_snapshot_hash").to_string());
        }
        let path = self.objects_dir().join(hash);
        let meta = fs::metadata(&path).map_err(|err| {
            crate::i18n::tr_args(
                "state.msg.snapshot_object_hash_is_missing_err",
                &[
                    (
                        "hash",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&hash)),
                    ),
                    (
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    ),
                ],
            )
        })?;
        if meta.len() > MAX_OBJECT_BYTES as u64 {
            return Err(crate::i18n::tr_args(
                "state.msg.snapshot_object_hash_is_too_large",
                &[(
                    "hash",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&hash)),
                )],
            ));
        }
        let bytes = fs::read(&path).map_err(|err| {
            crate::i18n::tr_args(
                "state.msg.could_not_read_snapshot_object_hash_err",
                &[
                    (
                        "hash",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&hash)),
                    ),
                    (
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    ),
                ],
            )
        })?;
        if lumen_common::hash::sha256_hex(&bytes) != hash {
            return Err(crate::i18n::tr_args(
                "state.msg.snapshot_object_hash_is_corrupt",
                &[(
                    "hash",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&hash)),
                )],
            ));
        }
        Ok(bytes)
    }

    fn referenced_hashes(&self) -> HashSet<String> {
        let mut hashes = HashSet::new();
        for turn in &self.turns {
            for file in &turn.files {
                if file.before_stored
                    && let Some(hash) = &file.before
                {
                    hashes.insert(hash.clone());
                }
                if file.after_stored
                    && let Some(hash) = &file.after
                {
                    hashes.insert(hash.clone());
                }
            }
        }
        hashes
    }

    /// Drop the oldest turns until the index is small enough to be read back.
    fn fit_index(&mut self) -> bool {
        let sizes: Vec<u64> = self
            .turns
            .iter()
            .map(|turn| serde_json::to_vec(turn).map_or(0, |json| json.len() as u64 + 1))
            .collect();
        let mut total: u64 = sizes.iter().sum::<u64>() + 128;
        let mut drop = 0;
        while total > MAX_INDEX_BYTES && drop + 1 < sizes.len() {
            total -= sizes[drop];
            drop += 1;
        }
        self.turns.drain(0..drop);
        drop > 0
    }

    /// Delete old turns past the limits and, when `collect`, the objects nothing refers to.
    fn prune(&mut self, collect: bool) {
        let mut dropped = self.fit_index();
        if self.turns.len() > MAX_TURNS {
            let drop = self.turns.len() - MAX_TURNS;
            self.turns.drain(0..drop);
            dropped = true;
        }
        if !collect || self.keep_objects {
            return;
        }
        let dir = self.objects_dir();
        // References only vanish when turns are dropped; the first prune after startup also clears
        // blobs a crashed run left behind. Every other commit skips the directory scans.
        let first = self.object_bytes.get().is_none();
        if dropped || first {
            remove_unreferenced(&dir, &self.referenced_hashes());
            self.object_bytes.set(Some(object_dir_bytes(&dir)));
        }
        let mut total = self.object_bytes.get().unwrap_or(0);
        while total > MAX_OBJECT_STORE_BYTES && !self.turns.is_empty() {
            self.turns.remove(0);
            remove_unreferenced(&dir, &self.referenced_hashes());
            total = object_dir_bytes(&dir);
            self.object_bytes.set(Some(total));
        }
    }

    /// A row was added to (`added`) or removed from chat `session_id` at index `at`: keep every
    /// checkpoint on the reply it belongs to. Checkpoints name replies by their row.
    pub(crate) fn move_rows(&mut self, session_id: &str, at: usize, added: bool) {
        let moves = |index: usize| if added { index >= at } else { index > at };
        let step = |index: &mut usize| {
            *index = if added {
                index.saturating_add(1)
            } else {
                index.saturating_sub(1)
            };
        };
        for turn in self.pending.values_mut() {
            if turn.session_id == session_id && moves(turn.message_index) {
                step(&mut turn.message_index);
            }
        }
        let moved =
            |turn: &CheckpointTurn| turn.session_id == session_id && moves(turn.message_index);
        if !self.turns.iter().any(moved) {
            return;
        }
        let lock =
            lumen_core::fsutil::FileLock::acquire(&self.dir().join(INDEX_LOCK), INDEX_LOCK_WAIT);
        if lock.is_some() {
            self.reload();
        }
        for turn in &mut self.turns {
            if turn.session_id == session_id && moves(turn.message_index) {
                step(&mut turn.message_index);
            }
        }
        self.save_locked(lock.is_some());
    }

    pub(crate) fn begin_turn(&mut self, session_id: &str, message_index: usize, workspace: &Path) {
        self.commit_turn(session_id);
        self.open_pending(session_id, session_id, message_index, workspace);
    }

    fn open_pending(
        &mut self,
        key: &str,
        session_id: &str,
        message_index: usize,
        workspace: &Path,
    ) {
        let canonical = lumen_common::paths::canonicalize(workspace)
            .unwrap_or_else(|_| workspace.to_path_buf());
        let pending = PendingTurn {
            session_id: session_id.to_owned(),
            message_index,
            workspace: canonical,
            ordered: Vec::new(),
            files: HashMap::new(),
            truncated: false,
        };
        self.pending.insert(key.to_owned(), pending);
    }

    /// Record a subagent's change under its own chat and folder: with that chat's running turn
    /// when it writes there, else in a checkpoint of the agent's own.
    fn record_agent(
        &mut self,
        agent: u32,
        session_id: &str,
        message_index: usize,
        workspace: &Path,
        change: FileChange,
    ) {
        let canonical = lumen_common::paths::canonicalize(workspace)
            .unwrap_or_else(|_| workspace.to_path_buf());
        let with_turn = self
            .pending
            .get(session_id)
            .is_some_and(|turn| turn.workspace == canonical);
        let key = if with_turn {
            session_id.to_owned()
        } else {
            format!("{session_id}{AGENT_MARK}{agent}")
        };
        if !self.pending.contains_key(&key) {
            self.open_pending(&key, session_id, message_index, &canonical);
        }
        self.record_change(&key, change);
    }

    /// Record a change in another repository of the chat's task under that repository, so it can
    /// be rewound there. `change.path` is relative to `root`.
    fn record_sibling(
        &mut self,
        owner: &str,
        session_id: &str,
        message_index: usize,
        root: &Path,
        change: FileChange,
    ) {
        let key = format!("{owner}{ROOT_MARK}{}", root.display());
        if !self.pending.contains_key(&key) {
            self.open_pending(&key, session_id, message_index, root);
        }
        self.record_change(&key, change);
    }

    /// Commit the checkpoints of subagents for which `done` holds.
    pub(crate) fn commit_agents(&mut self, done: impl Fn(u32) -> bool) {
        let keys: Vec<String> = self
            .pending
            .keys()
            .filter(|key| {
                key.split_once(AGENT_MARK)
                    .and_then(|(_, agent)| agent.split(ROOT_MARK).next()?.parse().ok())
                    .is_some_and(&done)
            })
            .cloned()
            .collect();
        for key in keys {
            self.commit_turn(&key);
        }
    }

    /// Whether one checkpoint of chat `session_id` can hold `paths` beside the files its
    /// running turn already changed.
    pub(crate) fn turn_holds(&self, session_id: &str, paths: &[&str]) -> bool {
        let recorded = self.pending.get(session_id).map(|turn| &turn.files);
        let known = recorded.map_or(0, HashMap::len);
        let new = paths
            .iter()
            .filter(|path| recorded.is_none_or(|files| !files.contains_key(**path)))
            .count();
        known + new <= MAX_FILES_PER_TURN
    }

    pub(crate) fn record_change(&mut self, session_id: &str, change: FileChange) {
        let Some(pending) = self.pending.get_mut(session_id) else {
            return;
        };
        if !safe_relative(&change.path) {
            return;
        }
        if let Some(existing) = pending.files.get_mut(&change.path) {
            existing.after = change.after;
            existing.added = existing.added.saturating_add(change.added);
            existing.removed = existing.removed.saturating_add(change.removed);
            return;
        }
        if pending.ordered.len() >= MAX_FILES_PER_TURN {
            pending.truncated = true;
            return;
        }
        // A file that still exists tells its own mode; a deleted one is reported by the tool.
        let executable = change.executable
            || lumen_core::fsutil::is_executable(&pending.workspace.join(&change.path));
        pending.ordered.push(change.path.clone());
        pending.files.insert(
            change.path,
            PendingChange {
                before: change.before,
                after: change.after,
                added: change.added,
                removed: change.removed,
                executable,
            },
        );
    }

    pub(crate) fn commit_turn(&mut self, key: &str) -> Option<CheckpointTurn> {
        // The task's other repositories commit with the turn that changed them.
        let prefix = format!("{key}{ROOT_MARK}");
        let siblings: Vec<String> = self
            .pending
            .keys()
            .filter(|other| other.starts_with(&prefix))
            .cloned()
            .collect();
        for sibling in siblings {
            self.commit_turn(&sibling);
        }
        let pending = self.pending.remove(key)?;
        // Held from before the first blob is written until the index refers to it: another
        // window must neither collect the blob nor overwrite this turn.
        let lock = lumen_core::fsutil::ensure_private_dir(&self.dir())
            .ok()
            .and_then(|()| {
                lumen_core::fsutil::FileLock::acquire(&self.dir().join(INDEX_LOCK), INDEX_LOCK_WAIT)
            });
        if lock.is_some() {
            self.reload();
        }
        let mut files = Vec::new();
        for path in &pending.ordered {
            let Some(change) = pending.files.get(path) else {
                continue;
            };
            // Two unseen sides are not known to be equal.
            if change.before == change.after && change.before != FileContent::Unknown {
                continue;
            }
            let action = match (&change.before, &change.after) {
                (FileContent::Absent, _) => FileAction::Added,
                (_, FileContent::Absent) => FileAction::Deleted,
                _ => FileAction::Modified,
            };
            let keep = |content: &FileContent| match content {
                FileContent::Absent => (None, true),
                FileContent::Unknown => (Some(UNSEEN.to_owned()), false),
                FileContent::Bytes(bytes) => {
                    let (hash, stored) = self.store_blob(bytes);
                    (Some(hash), stored)
                }
            };
            let (before, before_stored) = keep(&change.before);
            let (after, after_stored) = keep(&change.after);
            // Counted from the turn's first and last content, not summed over its edits.
            let unseen =
                change.before == FileContent::Unknown || change.after == FileContent::Unknown;
            let (added, removed) = if unseen {
                (0, 0)
            } else {
                lumen_provider::line_counts(
                    change.before.bytes().unwrap_or_default(),
                    change.after.bytes(),
                )
            };
            files.push(TurnChange {
                path: path.clone(),
                action,
                before,
                before_stored,
                after,
                after_stored,
                added,
                removed,
                executable: change.executable,
            });
        }
        if files.is_empty() {
            return None;
        }
        // Files were written after a restore was planned there: its plan is stale.
        if self
            .rewind
            .as_ref()
            .is_some_and(|rewind| rewind.workspace == pending.workspace)
        {
            self.rewind = None;
        }
        let workspace = pending.workspace.to_string_lossy().into_owned();
        // A late subagent joins the checkpoint its chat's reply already has.
        if let Some(turn) = self.turns.iter_mut().rev().find(|turn| {
            turn.session_id == pending.session_id
                && turn.message_index == pending.message_index
                && turn.workspace == workspace
        }) {
            for file in files {
                if let Some(known) = turn.files.iter_mut().find(|known| known.path == file.path) {
                    known.after = file.after;
                    known.after_stored = file.after_stored;
                    known.action = match (&known.before, &known.after) {
                        (None, Some(_)) => FileAction::Added,
                        (Some(_), None) => FileAction::Deleted,
                        _ => FileAction::Modified,
                    };
                    known.added = known.added.saturating_add(file.added);
                    known.removed = known.removed.saturating_add(file.removed);
                } else {
                    turn.files.push(file);
                }
            }
            turn.truncated |= pending.truncated;
            let merged = turn.clone();
            self.prune(lock.is_some());
            self.save_locked(lock.is_some());
            return Some(merged);
        }
        let turn = CheckpointTurn {
            id: self.next_id,
            session_id: pending.session_id,
            message_index: pending.message_index,
            workspace,
            created: now_secs(),
            files,
            truncated: pending.truncated,
        };
        self.next_id = self.next_id.saturating_add(1);
        self.turns.push(turn.clone());
        self.prune(lock.is_some());
        self.save_locked(lock.is_some());
        Some(turn)
    }

    fn session_turns(&self, session_id: &str, workspace: &str) -> Vec<&CheckpointTurn> {
        let mut turns: Vec<&CheckpointTurn> = self
            .turns
            .iter()
            .filter(|turn| turn.session_id == session_id && turn.workspace == workspace)
            .collect();
        turns.sort_by_key(|turn| (turn.message_index, turn.id));
        turns
    }

    /// Paths of `paths` whose content now is neither what the restore writes nor what this chat
    /// last left, or which another chat changed after the restore point.
    fn drifted(
        &self,
        session_id: &str,
        workspace: &str,
        base_turn: u64,
        paths: &[RewindPath],
    ) -> Vec<String> {
        let turns = self.session_turns(session_id, workspace);
        paths
            .iter()
            .filter(|path| {
                let Ok(target) = workspace_file(Path::new(workspace), &path.path) else {
                    return false; // refused by the restore itself
                };
                let Ok(now) = crate::restore_guard::disk_hash(&target) else {
                    return true;
                };
                // Work done between two of the turns being undone is in neither end state.
                let mut undone = turns
                    .iter()
                    .filter(|turn| turn.id > base_turn)
                    .filter_map(|turn| turn.files.iter().find(|file| file.path == path.path));
                let mut previous = undone.next();
                for next in undone {
                    if previous.is_some_and(|file| file.after != next.before) {
                        return true;
                    }
                    previous = Some(next);
                }
                if now == path.content {
                    return false;
                }
                let left = turns
                    .iter()
                    .rev()
                    .find_map(|turn| turn.files.iter().find(|file| file.path == path.path))
                    .map(|file| file.after.clone());
                left != Some(now)
                    || self.turns.iter().any(|turn| {
                        turn.id > base_turn
                            && turn.session_id != session_id
                            && turn.workspace == workspace
                            && turn.files.iter().any(|file| file.path == path.path)
                    })
            })
            .map(|path| path.path.clone())
            .collect()
    }

    fn arm(
        &mut self,
        session_id: &str,
        workspace: &str,
        base_turn: u64,
        target_turn: Option<u64>,
        target_label: String,
        plan: RestorePlan,
    ) {
        let RestorePlan { paths, kept } = plan;
        let changed = self.drifted(session_id, workspace, base_turn, &paths);
        self.rewind = Some(PendingFileRewind {
            target_turn,
            session_id: session_id.to_owned(),
            workspace: PathBuf::from(workspace),
            target_label,
            paths,
            changed,
            kept,
            undo: false,
            requested: std::time::Instant::now(),
            base_turn,
        });
    }

    fn plan_restore(
        &self,
        session_id: &str,
        workspace: &str,
        include_count: usize,
    ) -> Result<RestorePlan, String> {
        let turns = self.session_turns(session_id, workspace);
        let include = include_count.min(turns.len());
        // What the first undone turn found is the state to return to: it keeps work done by hand
        // since the last kept turn. A file no undone turn touched takes what the kept turns left.
        let mut desired: BTreeMap<String, (Option<String>, bool, bool)> = BTreeMap::new();
        for turn in turns.iter().skip(include) {
            for file in &turn.files {
                desired
                    .entry(file.path.clone())
                    .or_insert_with(|| (file.before.clone(), file.before_stored, file.executable));
            }
        }
        for turn in turns.iter().take(include).rev() {
            for file in &turn.files {
                desired
                    .entry(file.path.clone())
                    .or_insert_with(|| (file.after.clone(), file.after_stored, file.executable));
            }
        }
        let mut paths = Vec::new();
        let mut kept = Vec::new();
        for (path, (hash, stored, executable)) in desired {
            if hash.as_deref() == Some(UNSEEN) {
                kept.push(path);
                continue;
            }
            if hash.is_some() && !stored {
                return Err(crate::i18n::tr_args(
                    "state.msg.snapshot_for_path_was_too_large_to_keep_cannot_restore_it",
                    &[(
                        "path",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&path)),
                    )],
                ));
            }
            let action = match &hash {
                Some(_) => FileAction::Modified,
                None => FileAction::Deleted,
            };
            paths.push(RewindPath {
                path,
                content: hash,
                action,
                executable,
            });
        }
        Ok(RestorePlan { paths, kept })
    }

    /// Arm a restore to how the files were at the end of turn `target_turn` (`/rewind files`).
    pub(crate) fn request_turn_rewind(
        &mut self,
        session_id: &str,
        target_turn: u64,
    ) -> Result<usize, String> {
        let Some(turn) = self
            .turns
            .iter()
            .find(|turn| turn.id == target_turn)
            .cloned()
        else {
            return Err(crate::i18n::tr("state.msg.no_checkpoint_for_that_turn").to_string());
        };
        if turn.session_id != session_id {
            return Err(
                crate::i18n::tr("state.msg.that_checkpoint_belongs_to_another_session").to_string(),
            );
        }
        let turns = self.session_turns(session_id, &turn.workspace);
        let position = turns
            .iter()
            .position(|candidate| candidate.id == target_turn)
            .map(|pos| pos + 1)
            .unwrap_or(turns.len());
        let plan = self.plan_restore(session_id, &turn.workspace, position)?;
        if plan.paths.is_empty() {
            return Err(plan.nothing_to_restore("state.msg.no_file_changes_before_that_turn"));
        }
        let count = plan.paths.len();
        self.arm(
            session_id,
            &turn.workspace,
            target_turn,
            Some(target_turn),
            format!("turn #{target_turn}"),
            plan,
        );
        Ok(count)
    }

    pub(crate) fn request_message_rewind(
        &mut self,
        session_id: &str,
        message_index: usize,
    ) -> Result<usize, String> {
        let Some(workspace) = self
            .turns
            .iter()
            .filter(|turn| turn.session_id == session_id)
            .max_by_key(|turn| (turn.message_index, turn.id))
            .map(|turn| turn.workspace.clone())
        else {
            return Err(crate::i18n::tr("state.msg.no_checkpoints_for_this_session").to_string());
        };
        let turns = self.session_turns(session_id, &workspace);
        let include = turns
            .iter()
            .take_while(|turn| turn.message_index < message_index)
            .count();
        if include == turns.len() {
            return Err(
                crate::i18n::tr("state.msg.no_file_changes_in_the_rewound_turns").to_string(),
            );
        }
        let plan = self.plan_restore(session_id, &workspace, include)?;
        if plan.paths.is_empty() {
            return Err(plan.nothing_to_restore("state.msg.no_file_changes_in_the_rewound_turns"));
        }
        let count = plan.paths.len();
        let target_turn = turns.get(include).map(|turn| turn.id);
        let base_turn = target_turn.map_or(0, |id| id.saturating_sub(1));
        let label =
            crate::i18n::tr_with("korean.msg.before_message", &[("a1", &(message_index + 1))]);
        self.arm(session_id, &workspace, base_turn, target_turn, label, plan);
        if let Some(rewind) = &mut self.rewind {
            rewind.undo = true;
        }
        Ok(count)
    }

    /// Arm a restore that takes back what turn `target_turn` and every later turn of the chat
    /// changed. Files only earlier turns touched, and files already as they were, are left out.
    pub(crate) fn request_turn_undo(
        &mut self,
        session_id: &str,
        target_turn: u64,
    ) -> Result<usize, String> {
        let Some(workspace) = self
            .turns
            .iter()
            .find(|turn| turn.id == target_turn && turn.session_id == session_id)
            .map(|turn| turn.workspace.clone())
        else {
            return Err(crate::i18n::tr("state.msg.no_checkpoint_for_that_turn").to_string());
        };
        let turns = self.session_turns(session_id, &workspace);
        let position = turns
            .iter()
            .position(|turn| turn.id == target_turn)
            .unwrap_or(turns.len());
        let touched: HashSet<String> = turns[position..]
            .iter()
            .flat_map(|turn| turn.files.iter().map(|file| file.path.clone()))
            .collect();
        let mut plan = self.plan_restore(session_id, &workspace, position)?;
        plan.kept.retain(|path| touched.contains(path));
        plan.paths.retain_mut(|path| {
            if !touched.contains(&path.path) {
                return false;
            }
            let Ok(target) = workspace_file(Path::new(&workspace), &path.path) else {
                return true; // refused by the restore itself
            };
            match crate::restore_guard::disk_hash(&target) {
                Ok(now) if now == path.content => false,
                Ok(None) => {
                    path.action = FileAction::Added;
                    true
                }
                _ => true,
            }
        });
        if plan.paths.is_empty() {
            return Err(plan.nothing_to_restore("state.msg.no_file_changes_before_that_turn"));
        }
        let count = plan.paths.len();
        self.arm(
            session_id,
            &workspace,
            target_turn.saturating_sub(1),
            Some(target_turn),
            format!("turn #{target_turn}"),
            plan,
        );
        if let Some(rewind) = &mut self.rewind {
            rewind.undo = true;
        }
        Ok(count)
    }

    pub(crate) fn request_back(&mut self, session_id: &str, back: usize) -> Result<usize, String> {
        let turn_id = self
            .turns
            .iter()
            .rev()
            .filter(|turn| turn.session_id == session_id)
            .nth(back.saturating_sub(1))
            .map(|turn| turn.id)
            .ok_or_else(|| crate::i18n::tr("state.msg.no_checkpoint_for_that_turn").to_string())?;
        self.request_turn_rewind(session_id, turn_id)
    }

    pub(crate) fn pending_rewind(&self) -> Option<&PendingFileRewind> {
        self.rewind.as_ref()
    }

    /// Forget a pending restore of `folder`: a turn is about to write there.
    pub(crate) fn drop_rewind_in(&mut self, folder: &Path) {
        if self
            .rewind
            .as_ref()
            .is_some_and(|rewind| crate::turn_machine::folders_overlap(&rewind.workspace, folder))
        {
            self.rewind = None;
        }
    }

    pub(crate) fn cancel_rewind(&mut self) -> bool {
        self.rewind.take().is_some()
    }

    /// Work that appeared after the request was shown needs its own confirmation: the restore
    /// is armed again with those files named.
    fn recheck_drift(&mut self, rewind: PendingFileRewind) -> Result<PendingFileRewind, String> {
        let now = self.drifted(
            &rewind.session_id,
            &rewind.workspace.to_string_lossy(),
            rewind.base_turn,
            &rewind.paths,
        );
        if now.iter().all(|path| rewind.changed.contains(path)) {
            return Ok(rewind);
        }
        let mut armed = rewind;
        armed.changed = now;
        let warning = crate::restore_guard::restore_warning(&armed).unwrap_or_default();
        self.rewind = Some(armed);
        Err(warning)
    }

    /// Apply the pending restore: the number of files and where their old contents were saved.
    pub(crate) fn confirm_rewind(&mut self) -> Result<(usize, Option<PathBuf>), String> {
        let Some(rewind) = self.rewind.take() else {
            return Err(
                crate::i18n::tr("state.msg.no_file_restore_is_waiting_for_confirmation")
                    .to_string(),
            );
        };
        let canonical = lumen_common::paths::canonicalize(&rewind.workspace).map_err(|err| {
            crate::i18n::tr_args(
                "state.msg.workspace_is_unavailable_err",
                &[(
                    "err",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                )],
            )
        })?;
        if canonical.to_string_lossy() != rewind.workspace.to_string_lossy() {
            return Err(crate::i18n::tr(
                "state.msg.workspace_moved_since_the_checkpoint_refusing_to_restore",
            )
            .to_string());
        }
        let mut targets: Vec<(PathBuf, Option<Vec<u8>>)> = Vec::with_capacity(rewind.paths.len());
        for path in &rewind.paths {
            let target = workspace_file(&canonical, &path.path)?;
            let bytes = match &path.content {
                Some(hash) => Some(self.read_blob(hash)?),
                None => None,
            };
            targets.push((target, bytes));
        }
        let executable: Vec<bool> = rewind.paths.iter().map(|path| path.executable).collect();
        self.recheck_drift(rewind)?;
        let files: Vec<PathBuf> = targets.iter().map(|(target, _)| target.clone()).collect();
        let backup =
            crate::restore_guard::back_up(&self.dir().join(BACKUPS_DIR), &canonical, &files)
                .map_err(|err| {
                    crate::i18n::tr_args(
                        "checkpoint.restore.backup_failed",
                        &[(
                            "err",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                        )],
                    )
                })?;
        apply_restore(&targets)?;
        for ((target, bytes), path) in targets.iter().zip(&executable) {
            if *path && bytes.is_some() {
                lumen_core::fsutil::set_executable(target).map_err(|err| err.to_string())?;
            }
        }
        Ok((targets.len(), backup))
    }
}

/// The text of a stored blob, without a byte order mark; `None` when it is not text.
fn decoded(bytes: &[u8]) -> Option<String> {
    lumen_common::text_encoding::decode(bytes)
        .ok()
        .map(|(text, _)| text)
}

/// Write every target, putting the earlier ones back when one of them fails.
fn apply_restore(targets: &[(PathBuf, Option<Vec<u8>>)]) -> Result<(), String> {
    let mut applied: Vec<(PathBuf, Option<Vec<u8>>)> = Vec::new();
    for (target, bytes) in targets {
        let previous = match fs::symlink_metadata(target) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(crate::i18n::tr_args(
                    "state.msg.refusing_to_restore_through_symlink_path",
                    &[(
                        "path",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&(target.display()))),
                    )],
                ));
            }
            Ok(meta) if meta.is_dir() => {
                return Err(crate::i18n::tr_args(
                    "state.msg.cannot_restore_a_file_over_directory_path",
                    &[(
                        "path",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&(target.display()))),
                    )],
                ));
            }
            Ok(_) => fs::read(target).ok(),
            Err(_) => None,
        };
        let result = match bytes {
            Some(contents) => if let Some(parent) = target.parent()
                && !parent.exists()
            {
                fs::create_dir_all(parent)
            } else {
                Ok(())
            }
            .and_then(|()| lumen_core::fsutil::write_atomic(target, contents)),
            None => match fs::remove_file(target) {
                Ok(()) => Ok(()),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(err) => Err(err),
            },
        };
        if let Err(err) = result {
            let mut rollback_failed = 0usize;
            for (done, old) in applied.iter().rev() {
                let restored = match old {
                    Some(contents) => user_atomic(done, contents),
                    None => match fs::remove_file(done) {
                        Ok(()) => Ok(()),
                        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
                        Err(err) => Err(err),
                    },
                };
                if restored.is_err() {
                    rollback_failed += 1;
                }
            }
            let suffix = if rollback_failed == 0 {
                crate::i18n::tr("state.msg.earlier_files_were_rolled_back")
            } else {
                crate::i18n::tr_args(
                    "a11y_i18n.plural.state.msg.rollback_could_not_restore_n_file_s",
                    &[(
                        "n",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&rollback_failed)),
                    )],
                )
            };
            return Err(crate::i18n::tr_args(
                "state.msg.restore_failed_for_path_err_suffix",
                &[
                    (
                        "path",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&(target.display()))),
                    ),
                    (
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    ),
                    (
                        "suffix",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&suffix)),
                    ),
                ],
            ));
        }
        applied.push((target.clone(), previous));
    }
    Ok(())
}

fn user_atomic(target: &Path, contents: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = target.parent()
        && !parent.exists()
    {
        fs::create_dir_all(parent)?;
    }
    lumen_core::fsutil::write_atomic(target, contents)
}

fn object_dir_bytes(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter_map(|entry| entry.metadata().ok())
        .filter(|meta| meta.is_file())
        .map(|meta| meta.len())
        .sum()
}

fn remove_unreferenced(dir: &Path, referenced: &HashSet<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !referenced.contains(&name) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn safe_relative(path: &str) -> bool {
    if path.is_empty()
        || path.len() > MAX_PATH_BYTES
        || path.contains('\0')
        || path.contains('\\')
        || path.starts_with('/')
    {
        return false;
    }
    let mut normal = 0usize;
    for component in Path::new(path).components() {
        match component {
            Component::Normal(name) => {
                let text = name.to_string_lossy();
                let lower = text.to_ascii_lowercase();
                if matches!(
                    lower.as_str(),
                    ".git" | ".lumen" | ".gitmodules" | ".git-credentials" | ".worktreeinclude"
                ) {
                    return false;
                }
                normal += 1;
            }
            _ => return false,
        }
    }
    normal > 0
}

fn workspace_file(root: &Path, relative: &str) -> Result<PathBuf, String> {
    if !safe_relative(relative) {
        return Err(crate::i18n::tr_args(
            "state.msg.unsafe_checkpoint_path_relative",
            &[(
                "relative",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&relative)),
            )],
        ));
    }
    let mut current = root.to_path_buf();
    let components: Vec<_> = Path::new(relative).components().collect();
    for (index, component) in components.iter().enumerate() {
        let Component::Normal(name) = component else {
            return Err(crate::i18n::tr_args(
                "state.msg.unsafe_checkpoint_path_relative",
                &[(
                    "relative",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&relative)),
                )],
            ));
        };
        current.push(name);
        let last = index + 1 == components.len();
        match fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(crate::i18n::tr_args(
                    "state.msg.refusing_to_restore_through_symlink_relative",
                    &[(
                        "relative",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&relative)),
                    )],
                ));
            }
            Ok(meta) if !last && !meta.is_dir() => {
                return Err(crate::i18n::tr_args(
                    "state.msg.checkpoint_path_has_a_file_as_a_parent_relative",
                    &[(
                        "relative",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&relative)),
                    )],
                ));
            }
            _ => {}
        }
    }
    Ok(current)
}

impl State {
    pub(crate) fn checkpoint_begin_turn(&mut self, session_id: &str, msg_index: usize, cwd: &Path) {
        self.chat.checkpoints.begin_turn(session_id, msg_index, cwd);
    }

    /// Record a file change the turn of chat `session_id` made. Falls back to the chat's last
    /// message when no checkpoint was started, so scripted turns also keep snapshots.
    pub(crate) fn checkpoint_record_change(&mut self, session_id: &str, change: FileChange) {
        self.checkpoint_ensure(session_id, self.ws.cwd.clone());
        if let Some((root, change)) = self.task_change(&change) {
            let message = self
                .chat
                .checkpoints
                .pending
                .get(session_id)
                .map_or(0, |turn| turn.message_index);
            self.authorship_record_agent(&root, &change);
            self.chat
                .checkpoints
                .record_sibling(session_id, session_id, message, &root, change);
            return;
        }
        let folder = self
            .chat
            .checkpoints
            .pending
            .get(session_id)
            .map_or_else(|| self.ws.cwd.clone(), |turn| turn.workspace.clone());
        self.authorship_record_agent(&folder, &change);
        self.chat.checkpoints.record_change(session_id, change);
    }

    /// Record a subagent's file change for the chat that spawned it, in the agent's folder.
    pub(crate) fn record_agent_change(&mut self, agent: u32, change: FileChange) {
        let Some(session) = self.fleet.chat_of(agent).cloned() else {
            return;
        };
        let Some(index) = self.chats.session_position(&session) else {
            return;
        };
        let folder = self
            .fleet
            .folder_of(agent)
            .cloned()
            .unwrap_or_else(|| self.ws.cwd.clone());
        let message = self.turn_slot(&session).map_or_else(
            || self.chats.sessions[index].messages.len().saturating_sub(1),
            |(_, message)| message,
        );
        if let Some((root, change)) = self.task_change(&change) {
            self.authorship_record_agent(&root, &change);
            let owner = format!("{session}{AGENT_MARK}{agent}");
            self.chat
                .checkpoints
                .record_sibling(&owner, &session, message, &root, change);
            return;
        }
        self.authorship_record_agent(&folder, &change);
        self.chat
            .checkpoints
            .record_agent(agent, &session, message, &folder, change);
    }

    fn checkpoint_ensure(&mut self, session_id: &str, cwd: PathBuf) {
        if self.chat.checkpoints.pending.contains_key(session_id) {
            return;
        }
        let message = self
            .turn_slot(session_id)
            .map(|(_, message)| message)
            .or_else(|| {
                let index = self.chats.session_position(session_id)?;
                Some(
                    self.chats
                        .sessions
                        .get(index)?
                        .messages
                        .len()
                        .saturating_sub(1),
                )
            });
        if let Some(message) = message {
            self.chat.checkpoints.begin_turn(session_id, message, &cwd);
        }
    }

    /// Reopen the checkpoint of a stopped turn for a change that arrives after it was committed
    /// early: it joins the same reply's entry, whatever the transcript looks like now.
    pub(crate) fn checkpoint_reopen_turn(
        &mut self,
        session_id: &str,
        message: usize,
        folder: &Path,
    ) {
        if !self.chat.checkpoints.pending.contains_key(session_id) {
            self.chat
                .checkpoints
                .begin_turn(session_id, message, folder);
        }
    }

    /// Before planning a restore: a stopped turn still winding down has changes on record that
    /// its own end would only commit later.
    pub(crate) fn checkpoint_commit_stopping(&mut self) {
        let id = self.active_session_id();
        if self
            .chat
            .turn
            .chat(&id)
            .is_some_and(|machine| machine.kind() == crate::turn_machine::PhaseKind::Stopping)
        {
            self.checkpoint_commit_turn(&id);
        }
    }

    pub(crate) fn checkpoint_commit_turn(&mut self, session_id: &str) -> Option<CheckpointTurn> {
        self.chat.checkpoints.commit_turn(session_id)
    }

    /// Checkpoint turn recorded for message `message_index` of `session_id`, if any.
    pub fn turn_checkpoint(
        &self,
        session_id: &str,
        message_index: usize,
    ) -> Option<&CheckpointTurn> {
        self.chat
            .checkpoints
            .turns
            .iter()
            .rev()
            .find(|turn| turn.session_id == session_id && turn.message_index == message_index)
    }

    /// The line diff of `path` in checkpoint turn `turn_id`, from the stored before and after
    /// snapshots (`None` for binary, oversized or unsnapshotted files). Computed once per file.
    pub fn turn_file_diff(
        &self,
        turn_id: u64,
        path: &str,
    ) -> Option<std::sync::Arc<lumen_provider::PreviewFile>> {
        const MAX_DIFF_BYTES: usize = 256 * 1024;
        let key = (turn_id, path.to_owned());
        if let Some(hit) = self.transcript.chat_extras.rollup_diffs.borrow().get(&key) {
            return hit.clone();
        }
        let built = self.build_turn_file_diff(turn_id, path, MAX_DIFF_BYTES);
        self.transcript
            .chat_extras
            .rollup_diffs
            .borrow_mut()
            .insert(key, built.clone());
        built
    }

    /// The stored before and after text of `path` in turn `turn_id` (`None` for binary,
    /// oversized or unsnapshotted files; a missing side is empty).
    pub(crate) fn turn_file_texts(&self, turn_id: u64, path: &str) -> Option<(String, String)> {
        let turn = self
            .chat
            .checkpoints
            .turns
            .iter()
            .find(|turn| turn.id == turn_id)?;
        let change = turn.files.iter().find(|file| file.path == path)?;
        let read = |hash: &Option<String>, stored: bool| -> Option<String> {
            match hash {
                None => Some(String::new()),
                Some(_) if !stored => None,
                Some(hash) => decoded(&self.chat.checkpoints.read_blob(hash).ok()?),
            }
        };
        Some((
            read(&change.before, change.before_stored)?,
            read(&change.after, change.after_stored)?,
        ))
    }

    fn build_turn_file_diff(
        &self,
        turn_id: u64,
        path: &str,
        max_bytes: usize,
    ) -> Option<std::sync::Arc<lumen_provider::PreviewFile>> {
        let turn = self
            .chat
            .checkpoints
            .turns
            .iter()
            .find(|turn| turn.id == turn_id)?;
        let change = turn.files.iter().find(|file| file.path == path)?;
        let read = |hash: &Option<String>, stored: bool| -> Option<Option<String>> {
            match hash {
                None => Some(None),
                Some(_) if !stored => None,
                Some(hash) => {
                    let bytes = self.chat.checkpoints.read_blob(hash).ok()?;
                    if bytes.len() > max_bytes {
                        return None;
                    }
                    decoded(&bytes).map(Some)
                }
            }
        };
        let before = read(&change.before, change.before_stored)?;
        let after = read(&change.after, change.after_stored)?;
        let preview = lumen_provider::text_diff_preview(path, before.as_deref(), after.as_deref());
        preview.files.into_iter().next().map(std::sync::Arc::new)
    }

    /// Open the Source Control panel and the diff of the first changed file of checkpoint turn
    /// `turn_id` (the rollup card's "Review").
    pub fn review_turn_changes(&mut self, turn_id: u64) -> bool {
        let Some(files) = self
            .chat
            .checkpoints
            .turns
            .iter()
            .find(|turn| turn.id == turn_id)
            .map(|turn| &turn.files)
        else {
            return false;
        };
        let Some(path) = files
            .iter()
            .find(|file| self.turn_file_texts(turn_id, &file.path).is_some())
            .or_else(|| files.first())
            .map(|file| file.path.clone())
        else {
            return false;
        };
        self.set_inspector_tab(crate::InspectorTab::SourceControl);
        self.open_turn_diff(turn_id, &path)
    }

    /// All checkpoint turns of the active session, oldest first.
    pub fn checkpoint_turns(&self) -> Vec<&CheckpointTurn> {
        let Some(session) = self.active_session() else {
            return Vec::new();
        };
        self.chat
            .checkpoints
            .turns
            .iter()
            .filter(|turn| turn.session_id == session.id)
            .collect()
    }

    /// Whether a later turn of its chat changed files after checkpoint turn `turn_id`, so that
    /// undoing it takes those back too.
    #[must_use]
    pub fn turn_has_later_changes(&self, turn_id: u64) -> bool {
        let turns = &self.chat.checkpoints.turns;
        let Some(turn) = turns.iter().find(|turn| turn.id == turn_id) else {
            return false;
        };
        turns.iter().any(|later| {
            later.session_id == turn.session_id
                && later.workspace == turn.workspace
                && (later.message_index, later.id) > (turn.message_index, turn.id)
        })
    }

    /// Ask to take back what `turn_id` (and any later turn) changed; requires confirmation.
    pub fn request_undo_turn_files(&mut self, turn_id: u64) -> bool {
        self.checkpoint_commit_stopping();
        let Some(session) = self.active_session() else {
            return false;
        };
        let session_id = session.id.clone();
        match self
            .chat
            .checkpoints
            .request_turn_undo(&session_id, turn_id)
        {
            Ok(count) => {
                let text = crate::i18n::tr_args(
                    "ui_polish.undo.confirm_status",
                    &[("n", crate::i18n::Arg::Usize(count))],
                );
                self.status = StatusMessage::info(self.with_restore_warning(text));
                self.save();
                true
            }
            Err(message) => {
                self.status = StatusMessage::info(message);
                false
            }
        }
    }

    /// Pending file restore waiting for confirmation.
    pub fn pending_file_rewind(&self) -> Option<&PendingFileRewind> {
        self.chat.checkpoints.pending_rewind()
    }

    pub fn cancel_file_rewind(&mut self) -> bool {
        let cancelled = self.chat.checkpoints.cancel_rewind();
        if cancelled {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.file_restore_cancelled"));
        }
        cancelled
    }

    /// `/rewind files [n]`: restore the workspace to the latest turn (or `n` turns back), confirming.
    pub(super) fn slash_rewind_files(&mut self, arg: &str) {
        let back = match arg.trim() {
            "" => 1,
            other => match other.parse::<usize>() {
                Ok(n) if n > 0 => n,
                _ => {
                    self.status =
                        StatusMessage::info(crate::i18n::tr("state.msg.usage_rewind_files_n"));
                    return;
                }
            },
        };
        self.checkpoint_commit_stopping();
        let Some(session) = self.active_session() else {
            return;
        };
        let session_id = session.id.clone();
        match self.chat.checkpoints.request_back(&session_id, back) {
            Ok(count) => {
                let text = crate::i18n::tr_args(
                    "ui_polish.restore.back_status",
                    &[
                        ("n", crate::i18n::Arg::Usize(count)),
                        ("back", crate::i18n::Arg::Usize(back)),
                    ],
                );
                self.status = StatusMessage::info(self.with_restore_warning(text));
                self.save();
            }
            Err(message) => self.status = StatusMessage::info(message),
        }
    }

    pub(super) fn slash_rewind_confirm(&mut self) {
        if self.pending_file_rewind().is_none() {
            self.status = StatusMessage::info(crate::i18n::tr(
                "state.msg.no_file_restore_is_waiting_for_confirmation",
            ));
            return;
        }
        self.confirm_file_rewind();
    }

    pub(super) fn slash_rewind_cancel(&mut self) {
        if !self.cancel_file_rewind() {
            self.status = StatusMessage::info(crate::i18n::tr(
                "state.msg.no_file_restore_is_waiting_for_confirmation",
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_provider::HarnessMode;

    fn setup(
        tag: &str,
    ) -> (
        State,
        lumen_core::testutil::TestDir,
        lumen_core::testutil::TestDir,
    ) {
        let data = lumen_core::testutil::TestDir::with_prefix("lumen-ckpt-data", tag);
        let workspace =
            lumen_core::testutil::TestDir::with_prefix("lumen-ckpt-ws", tag).canonical();
        let mut state = State::new_with_data_dir(data.to_path_buf());
        state.ws.cwd = workspace.to_path_buf();
        (state, data, workspace)
    }

    fn change(path: &str, before: Option<&str>, after: Option<&str>) -> FileChange {
        FileChange {
            path: path.to_owned(),
            before: before.map(|text| text.as_bytes().to_vec()).into(),
            after: after.map(|text| text.as_bytes().to_vec()).into(),
            added: 1,
            removed: 1,
            executable: false,
        }
    }

    #[test]
    fn undo_takes_back_a_turn_and_leaves_files_it_never_touched() {
        let (mut state, _data, ws) = setup("undo-turn");
        let text = |name: &str| fs::read_to_string(ws.join(name)).unwrap_or_default();
        state.new_session();
        let session_id = state.active_session_id();
        let turn = |state: &mut State, row: usize, changes: Vec<FileChange>| {
            state.checkpoint_begin_turn(&session_id, row, &ws);
            for change in changes {
                state.checkpoint_record_change(&session_id, change);
            }
            state.checkpoint_commit_turn(&session_id).expect("turn").id
        };
        let first = turn(&mut state, 1, vec![change("a.txt", Some("a0"), Some("a1"))]);
        let second = turn(
            &mut state,
            3,
            vec![
                change("b.txt", Some("b0"), Some("b1")),
                change("new.txt", None, Some("n")),
            ],
        );
        for (name, contents) in [("a.txt", "by hand"), ("b.txt", "b1"), ("new.txt", "n")] {
            let _ = fs::write(ws.join(name), contents);
        }
        assert!(state.turn_has_later_changes(first));
        assert!(!state.turn_has_later_changes(second));

        // The latest turn: its own files only, previewed before anything is written.
        assert!(state.request_undo_turn_files(second));
        let preview: Vec<(&str, FileAction)> = state
            .pending_file_rewind()
            .map(|rewind| {
                assert!(rewind.undo);
                rewind
                    .paths
                    .iter()
                    .map(|path| (path.path.as_str(), path.action))
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            preview,
            [
                ("b.txt", FileAction::Modified),
                ("new.txt", FileAction::Deleted)
            ]
        );
        assert_eq!(text("b.txt"), "b1", "nothing is written before the confirm");
        assert!(state.confirm_file_rewind());
        assert_eq!(text("b.txt"), "b0");
        assert!(!ws.join("new.txt").exists());
        assert_eq!(
            text("a.txt"),
            "by hand",
            "an earlier turn's file is left alone"
        );

        // Again there is nothing left to take back.
        assert!(!state.request_undo_turn_files(second));

        // An earlier turn takes the later ones with it and names what changed by hand.
        assert!(state.request_undo_turn_files(first));
        assert!(
            state
                .pending_file_rewind()
                .is_some_and(|rewind| rewind.changed == ["a.txt"])
        );
        assert!(state.confirm_file_rewind());
        assert_eq!(text("a.txt"), "a0");
    }

    #[test]
    fn checkpoints_store_and_restore_created_modified_and_deleted_files() {
        let (mut state, _data, ws) = setup("restore");
        let _ = fs::write(ws.join("mod.txt"), "v1\n");
        let _ = fs::write(ws.join("del.txt"), "old\n");
        state.new_session();
        let session_id = state
            .active_session()
            .map(|s| s.id.clone())
            .unwrap_or_default();
        state.checkpoint_begin_turn(&session_id, 2, &ws);
        state.checkpoint_record_change(&session_id, change("mod.txt", Some("v1\n"), Some("v2\n")));
        state.checkpoint_record_change(&session_id, change("new.txt", None, Some("fresh\n")));
        state.checkpoint_record_change(&session_id, change("del.txt", Some("old\n"), None));
        let turn1 = state
            .checkpoint_commit_turn(&session_id)
            .expect("turn 1 checkpoint");
        assert_eq!(turn1.files.len(), 3);
        assert_eq!(
            fs::read_to_string(ws.join("mod.txt")).unwrap_or_default(),
            "v1\n"
        );

        // Simulate the tool output on disk as well, then a second turn.
        let _ = fs::write(ws.join("mod.txt"), "v2\n");
        let _ = fs::write(ws.join("new.txt"), "fresh\n");
        let _ = fs::write(ws.join("later.txt"), "later\n");
        let _ = fs::remove_file(ws.join("del.txt"));
        state.checkpoint_begin_turn(&session_id, 4, &ws);
        state.checkpoint_record_change(&session_id, change("mod.txt", Some("v2\n"), Some("v3\n")));
        state.checkpoint_record_change(&session_id, change("later.txt", None, Some("later\n")));
        let _ = state
            .checkpoint_commit_turn(&session_id)
            .expect("turn 2 checkpoint");
        let _ = fs::write(ws.join("mod.txt"), "v3\n");

        // Back to the end of turn 1: the second checkpoint from the last.
        state.slash_rewind_files("2");
        assert_eq!(
            state.pending_file_rewind().and_then(|r| r.target_turn),
            Some(turn1.id)
        );
        assert!(state.confirm_file_rewind());
        assert_eq!(
            fs::read_to_string(ws.join("mod.txt")).unwrap_or_default(),
            "v2\n"
        );
        assert_eq!(
            fs::read_to_string(ws.join("new.txt")).unwrap_or_default(),
            "fresh\n"
        );
        assert!(!ws.join("del.txt").exists());
        assert!(!ws.join("later.txt").exists());

        // Restoring before the first turn brings back the deleted file and removes created ones.
        assert_eq!(
            state
                .chat
                .checkpoints
                .request_message_rewind(&session_id, 2),
            Ok(4)
        );
        assert!(state.confirm_file_rewind());
        assert_eq!(
            fs::read_to_string(ws.join("mod.txt")).unwrap_or_default(),
            "v1\n"
        );
        assert_eq!(
            fs::read_to_string(ws.join("del.txt")).unwrap_or_default(),
            "old\n"
        );
        assert!(!ws.join("new.txt").exists());
        assert!(!ws.join("later.txt").exists());
    }

    #[test]
    fn a_marked_file_has_a_turn_diff() {
        use lumen_common::text_encoding::{Encoding, encode};
        let (mut state, _data, ws) = setup("marked");
        state.new_session();
        let session_id = state
            .active_session()
            .map(|s| s.id.clone())
            .unwrap_or_default();
        state.checkpoint_begin_turn(&session_id, 1, &ws);
        let files = [
            ("le.txt", Encoding::Utf16Le),
            ("be.txt", Encoding::Utf16Be),
            ("bom.txt", Encoding::Utf8Bom),
        ];
        for (name, encoding) in files {
            let mut edit = change(name, None, None);
            edit.before = Some(encode("one\n", encoding)).into();
            edit.after = Some(encode("two\n", encoding)).into();
            state.checkpoint_record_change(&session_id, edit);
        }
        let turn = state.checkpoint_commit_turn(&session_id).expect("turn");
        for (name, _) in files {
            assert_eq!(
                state.turn_file_texts(turn.id, name),
                Some(("one\n".to_owned(), "two\n".to_owned())),
                "{name}"
            );
            let diff = state.turn_file_diff(turn.id, name).expect("diff");
            assert_eq!((diff.added, diff.removed), (1, 1), "{name}");
        }
    }

    #[test]
    fn restore_refuses_paths_outside_workspace_and_symlinks() {
        let (mut state, _data, ws) = setup("safe");
        let outside =
            lumen_core::testutil::TestDir::with_prefix("lumen-ckpt-out", "safe").canonical();
        let _ = fs::write(outside.join("secret.txt"), "secret\n");
        state.new_session();
        let session_id = state
            .active_session()
            .map(|s| s.id.clone())
            .unwrap_or_default();
        state.checkpoint_begin_turn(&session_id, 1, &ws);
        state.checkpoint_record_change(
            &session_id,
            change("escape.txt", Some("../secret.txt"), Some("../secret.txt")),
        );
        state.checkpoint_record_change(&session_id, change(".git/config", Some("x"), Some("y")));
        assert!(
            state.checkpoint_commit_turn(&session_id).is_none(),
            "unsafe paths are never recorded"
        );
        #[cfg(unix)]
        {
            let _ = std::os::unix::fs::symlink(outside.join("secret.txt"), ws.join("link.txt"));
            state.checkpoint_begin_turn(&session_id, 2, &ws);
            state.checkpoint_record_change(
                &session_id,
                change("link.txt", Some("old"), Some("new")),
            );
            let turn2 = state
                .checkpoint_commit_turn(&session_id)
                .expect("link entry");
            state.slash_rewind_files("1");
            assert_eq!(
                state.pending_file_rewind().and_then(|r| r.target_turn),
                Some(turn2.id)
            );
            assert!(!state.confirm_file_rewind());
            assert_eq!(
                fs::read_to_string(outside.join("secret.txt")).unwrap_or_default(),
                "secret\n"
            );
        }
    }

    #[test]
    fn scripted_turn_events_commit_checkpoint_and_slash_rewind_restores() {
        use lumen_provider::ChatEvent;
        use std::sync::mpsc;
        let (mut state, _data, ws) = setup("turn-events");
        let _ = fs::write(ws.join("edit.txt"), "before\n");
        state.new_session();
        let session_id = state
            .active_session()
            .map(|s| s.id.clone())
            .unwrap_or_default();
        let session_index = state.active_index();
        let user_index = state
            .active_session()
            .map(|s| s.messages.len())
            .unwrap_or(0);
        if let Some(session) = state.chats.sessions.get_mut(session_index) {
            session.messages.push(crate::model::Msg::user("edit"));
            session.messages.push(crate::model::Msg::assistant(""));
        }
        let msg_index = user_index + 1;
        let (tx, rx) = mpsc::channel();
        state.script_turn((session_index, msg_index), rx);
        let _ = tx.send(ChatEvent::FileChange(change(
            "edit.txt",
            Some("before\n"),
            Some("after\n"),
        )));
        let _ = tx.send(ChatEvent::Done {
            text: "done".into(),
        });
        state.tick();
        let turn = state
            .turn_checkpoint(&session_id, msg_index)
            .cloned()
            .expect("turn checkpoint committed");
        assert_eq!(turn.files.len(), 1);
        assert_eq!(turn.files[0].path, "edit.txt");
        // `/rewind files` restores the workspace to the chosen turn's end state.
        let _ = fs::write(ws.join("edit.txt"), "drift\n");
        state.handle_command("/rewind files");
        assert!(state.status.contains("Restore"), "{}", state.status);
        state.handle_command("/rewind confirm");
        assert_eq!(
            fs::read_to_string(ws.join("edit.txt")).unwrap_or_default(),
            "after\n"
        );
        // Transcript rewind prepares a restore to the state before the removed turn.
        state.handle_command("/rewind 1");
        assert!(state.pending_file_rewind().is_some());
        state.handle_command("/rewind confirm");
        assert_eq!(
            fs::read_to_string(ws.join("edit.txt")).unwrap_or_default(),
            "before\n"
        );
    }

    #[test]
    fn store_prunes_old_turns_and_is_reloaded() {
        let (mut state, data, ws) = setup("reload");
        state.new_session();
        let session_id = state
            .active_session()
            .map(|s| s.id.clone())
            .unwrap_or_default();
        for index in 0..(MAX_TURNS + 5) {
            state.checkpoint_begin_turn(&session_id, index, &ws);
            let before = format!("before {index}\n");
            let after = format!("after {index}\n");
            state.checkpoint_record_change(
                &session_id,
                change(&format!("f{index}.txt"), Some(&before), Some(&after)),
            );
            let _ = state.checkpoint_commit_turn(&session_id);
        }
        assert!(state.checkpoint_turns().len() <= MAX_TURNS);
        let index = fs::read_to_string(data.join(DIR_NAME).join(INDEX_FILE)).unwrap_or_default();
        assert!(!index.is_empty());
        let reloaded = State::new_with_data_dir(data.to_path_buf());
        assert!(
            !reloaded.checkpoint_turns().is_empty()
                || reloaded.chat.checkpoints.turns.len() <= MAX_TURNS
        );
        assert!(reloaded.chat.checkpoints.turns.len() <= MAX_TURNS);
        // Unreferenced blobs were removed by pruning.
        let objects = data.join(DIR_NAME).join(OBJECTS_DIR);
        let referenced = reloaded.chat.checkpoints.referenced_hashes();
        if let Ok(entries) = fs::read_dir(&objects) {
            for entry in entries.flatten() {
                if let Some(name) = entry.file_name().to_str() {
                    assert!(referenced.contains(name), "orphan object {name}");
                }
            }
        }
        let _ = HarnessMode::Build;
    }

    #[test]
    fn review_opens_the_turns_diff_with_counts_from_its_first_and_last_content() {
        let (mut state, _data, ws) = setup("review");
        state.new_session();
        let session_id = state
            .active_session()
            .map(|s| s.id.clone())
            .unwrap_or_default();
        state.checkpoint_begin_turn(&session_id, 2, &ws);
        // Two edits of one file: the card counts the net change, as git does.
        state.checkpoint_record_change(
            &session_id,
            change("a.txt", Some("one\ntwo\n"), Some("one\nTWO\n")),
        );
        state.checkpoint_record_change(
            &session_id,
            change("a.txt", Some("one\nTWO\n"), Some("one\n2\nthree\n")),
        );
        let turn = state
            .checkpoint_commit_turn(&session_id)
            .expect("turn checkpoint");
        assert_eq!((turn.files[0].added, turn.files[0].removed), (2, 1));

        assert!(state.review_turn_changes(turn.id));
        let diff = state.scm.diff.as_ref().expect("a diff is open");
        assert_eq!(diff.path, "a.txt");
        assert!(matches!(diff.source, crate::DiffSource::Turn(_)));
    }

    #[test]
    fn a_second_window_keeps_the_first_windows_turns_and_blobs() {
        let (mut first, data, ws) = setup("two-windows");
        let mut second = State::new_with_data_dir(data.to_path_buf());
        second.ws.cwd = ws.to_path_buf();
        second.checkpoint_begin_turn("b", 1, &ws);
        second.checkpoint_record_change("b", change("b.txt", Some("old-b\n"), Some("new-b\n")));
        let other = second.checkpoint_commit_turn("b").expect("second window");
        first.checkpoint_begin_turn("a", 1, &ws);
        first.checkpoint_record_change("a", change("a.txt", None, Some("new-a\n")));
        let mine = first.checkpoint_commit_turn("a").expect("first window");
        assert_ne!(mine.id, other.id);

        let reloaded = CheckpointState::new(&data);
        assert_eq!(reloaded.turns.len(), 2);
        let before = other.files[0].before.clone().expect("hash");
        assert_eq!(reloaded.read_blob(&before).expect("blob"), b"old-b\n");
    }

    #[test]
    fn an_index_past_the_size_limit_is_trimmed_and_still_loads() {
        let (mut state, data, ws) = setup("big-index");
        let folder = "d".repeat(100);
        let file = |turn: usize, index: usize| TurnChange {
            path: format!("{folder}/{index}"),
            action: FileAction::Added,
            before: None,
            after: Some("0".repeat(64)),
            before_stored: true,
            after_stored: false,
            added: u32::try_from(turn).unwrap_or(0),
            removed: 0,
            executable: false,
        };
        // Sixty-nine turns written at once: committing each would rewrite the whole index.
        state.chat.checkpoints.turns = (0..69)
            .map(|turn| CheckpointTurn {
                id: turn as u64 + 1,
                session_id: "a".to_owned(),
                message_index: turn,
                workspace: ws.to_string_lossy().into_owned(),
                created: 0,
                files: (0..MAX_FILES_PER_TURN)
                    .map(|index| file(turn, index))
                    .collect(),
                truncated: false,
            })
            .collect();
        state.chat.checkpoints.next_id = 70;
        state.chat.checkpoints.save_index();
        let index = state.chat.checkpoints.index_path();
        let size = || fs::metadata(&index).expect("index").len();
        assert!(
            size() > MAX_INDEX_BYTES,
            "the index must start past the limit"
        );
        state.checkpoint_begin_turn("a", 69, &ws);
        state.checkpoint_record_change("a", change("last", None, Some("x")));
        state.checkpoint_commit_turn("a");
        assert!(size() <= MAX_INDEX_BYTES, "{}", size());
        let reloaded = CheckpointState::new(&data);
        assert!(reloaded.turns.len() < 70, "the oldest turns were dropped");
        assert_eq!(reloaded.turns.len(), state.chat.checkpoints.turns.len());
        assert_eq!(
            reloaded.turns.last().map(|turn| turn.message_index),
            Some(69)
        );
    }

    #[test]
    fn a_file_whose_earlier_content_was_never_seen_is_left_alone_not_deleted() {
        let (mut state, _data, ws) = setup("unseen");
        fs::write(ws.join("data.bin"), "truncated").expect("data");
        fs::write(ws.join("small.txt"), "new").expect("small");
        state.checkpoint_begin_turn("a", 0, &ws);
        state.checkpoint_record_change("a", change("small.txt", Some("old"), Some("new")));
        let mut unseen = change("data.bin", None, Some("truncated"));
        unseen.before = FileContent::Unknown;
        state.checkpoint_record_change("a", unseen);
        let turn = state.checkpoint_commit_turn("a").expect("turn");
        let data_row = turn.files.iter().find(|file| file.path == "data.bin");
        assert_eq!(data_row.map(|file| file.action), Some(FileAction::Modified));
        assert_eq!(state.chat.checkpoints.request_message_rewind("a", 0), Ok(1));
        let pending = state.chat.checkpoints.pending_rewind().expect("pending");
        assert_eq!(pending.kept, ["data.bin"]);
        let warning = crate::restore_guard::restore_warning(pending).unwrap_or_default();
        assert!(warning.contains("data.bin"), "{warning}");
        state.chat.checkpoints.confirm_rewind().expect("restore");
        assert_eq!(
            fs::read_to_string(ws.join("small.txt")).ok().as_deref(),
            Some("old")
        );
        assert_eq!(
            fs::read_to_string(ws.join("data.bin")).ok().as_deref(),
            Some("truncated")
        );
    }

    #[test]
    fn a_commit_that_cannot_take_the_index_lock_never_writes_over_another_window() {
        let (mut state, data, ws) = setup("locked-index");
        state.checkpoint_begin_turn("a", 0, &ws);
        state.checkpoint_record_change("a", change("one", None, Some("1")));
        let held = lumen_core::fsutil::FileLock::acquire(
            &state.chat.checkpoints.dir().join(INDEX_LOCK),
            std::time::Duration::from_secs(1),
        )
        .expect("lock");
        state.checkpoint_commit_turn("a").expect("kept in memory");
        assert!(CheckpointState::new(&data).turns.is_empty());
        drop(held);
        // Another window writes meanwhile; the deferred turn joins it instead of replacing it.
        let mut other = State::new_with_data_dir(data.to_path_buf());
        other.ws.cwd = ws.to_path_buf();
        other.checkpoint_begin_turn("b", 0, &ws);
        other.checkpoint_record_change("b", change("two", None, Some("2")));
        other.checkpoint_commit_turn("b").expect("other window");
        state.checkpoint_begin_turn("a", 1, &ws);
        state.checkpoint_record_change("a", change("three", None, Some("3")));
        state.checkpoint_commit_turn("a").expect("locked commit");
        let reloaded = CheckpointState::new(&data);
        let mut paths: Vec<&str> = reloaded
            .turns
            .iter()
            .flat_map(|turn| turn.files.iter().map(|file| file.path.as_str()))
            .collect();
        paths.sort_unstable();
        assert_eq!(paths, ["one", "three", "two"]);
    }
}

#[cfg(test)]
#[cfg(unix)]
mod mode_tests {
    use super::*;

    #[test]
    fn restoring_a_deleted_program_makes_it_runnable_again() {
        let dir = lumen_core::testutil::TestDir::with_prefix("lumen-restore", "mode");
        let root = lumen_common::paths::canonicalize(&dir).expect("canonical");
        let ws = root.join("w");
        fs::create_dir_all(&ws).expect("workspace");
        let mut state = CheckpointState::new(&root.join("data"));
        state.begin_turn("s", 0, &ws);
        state.record_change(
            "s",
            FileChange {
                path: "run.sh".into(),
                before: Some(b"#!/bin/sh\n".to_vec()).into(),
                after: None.into(),
                added: 0,
                removed: 1,
                executable: true,
            },
        );
        state.commit_turn("s");
        state.request_message_rewind("s", 0).expect("plan");
        state.confirm_rewind().expect("restore");
        assert!(lumen_core::fsutil::is_executable(&ws.join("run.sh")));
    }
}
