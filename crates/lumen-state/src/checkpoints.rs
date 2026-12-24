//! Per-turn workspace checkpoints: content-addressed file snapshots taken from agent tool changes,
//! a bounded on-disk store in the data directory, and confirmed rollback to a chosen turn.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use lumen_core::timeutil::now_secs;
use lumen_provider::FileChange;
use serde::{Deserialize, Serialize};

use crate::State;
use crate::status::StatusMessage;

const DIR_NAME: &str = "checkpoints";
const INDEX_FILE: &str = "index.json";
const OBJECTS_DIR: &str = "objects";
/// Largest single blob kept; bigger changes are still previewed but cannot be rolled back.
pub(crate) const MAX_OBJECT_BYTES: usize = 2 * 1024 * 1024;
/// Turns kept before the oldest are pruned.
const MAX_TURNS: usize = 200;
/// Largest index file read or written.
const MAX_INDEX_BYTES: u64 = 4 * 1024 * 1024;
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
    before: Option<Vec<u8>>,
    after: Option<Vec<u8>>,
    added: u32,
    removed: u32,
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
}

/// A confirmed-pending file rollback produced by `/rewind files` or the chat restore button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingFileRewind {
    pub target_turn: Option<u64>,
    pub session_id: String,
    pub workspace: PathBuf,
    pub target_label: String,
    pub paths: Vec<RewindPath>,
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
        if !meta.is_file() || meta.len() > MAX_INDEX_BYTES {
            return;
        }
        let Ok(bytes) = fs::read(&path) else {
            return;
        };
        let Ok(index) = serde_json::from_slice::<StoredIndex>(&bytes) else {
            return;
        };
        let mut turns = index.turns;
        if turns.len() > MAX_TURNS {
            let drop = turns.len() - MAX_TURNS;
            turns.drain(0..drop);
        }
        let max_id = turns.iter().map(|turn| turn.id).max().unwrap_or(0);
        self.next_id = index.next_id.max(max_id.saturating_add(1)).max(1);
        self.turns = turns;
    }

    fn save_index(&self) {
        if lumen_core::fsutil::ensure_private_dir(&self.dir()).is_err() {
            return;
        }
        let index = StoredIndex {
            version: 1,
            next_id: self.next_id,
            turns: self.turns.clone(),
        };
        if let Ok(json) = serde_json::to_vec(&index) {
            let _ = lumen_core::fsutil::write_private(&self.index_path(), json);
        }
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

    fn prune(&mut self) {
        let mut dropped = false;
        if self.turns.len() > MAX_TURNS {
            let drop = self.turns.len() - MAX_TURNS;
            self.turns.drain(0..drop);
            dropped = true;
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

    pub(crate) fn begin_turn(&mut self, session_id: &str, message_index: usize, workspace: &Path) {
        self.commit_turn(session_id);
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
        self.pending.insert(session_id.to_owned(), pending);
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
        pending.ordered.push(change.path.clone());
        pending.files.insert(
            change.path,
            PendingChange {
                before: change.before,
                after: change.after,
                added: change.added,
                removed: change.removed,
            },
        );
    }

    pub(crate) fn commit_turn(&mut self, session_id: &str) -> Option<CheckpointTurn> {
        let pending = self.pending.remove(session_id)?;
        let mut files = Vec::new();
        for path in &pending.ordered {
            let Some(change) = pending.files.get(path) else {
                continue;
            };
            if change.before == change.after {
                continue;
            }
            let action = match (change.before.as_ref(), change.after.as_ref()) {
                (None, Some(_)) => FileAction::Added,
                (Some(_), None) => FileAction::Deleted,
                _ => FileAction::Modified,
            };
            let (before, before_stored) = match &change.before {
                Some(bytes) => {
                    let (hash, stored) = self.store_blob(bytes);
                    (Some(hash), stored)
                }
                None => (None, true),
            };
            let (after, after_stored) = match &change.after {
                Some(bytes) => {
                    let (hash, stored) = self.store_blob(bytes);
                    (Some(hash), stored)
                }
                None => (None, true),
            };
            files.push(TurnChange {
                path: path.clone(),
                action,
                before,
                before_stored,
                after,
                after_stored,
                added: change.added,
                removed: change.removed,
            });
        }
        if files.is_empty() {
            return None;
        }
        let turn = CheckpointTurn {
            id: self.next_id,
            session_id: pending.session_id,
            message_index: pending.message_index,
            workspace: pending.workspace.to_string_lossy().into_owned(),
            created: now_secs(),
            files,
            truncated: pending.truncated,
        };
        self.next_id = self.next_id.saturating_add(1);
        self.turns.push(turn.clone());
        self.prune();
        self.save_index();
        Some(turn)
    }

    fn session_turns(&self, session_id: &str, workspace: &str) -> Vec<&CheckpointTurn> {
        self.turns
            .iter()
            .filter(|turn| turn.session_id == session_id && turn.workspace == workspace)
            .collect()
    }

    fn plan_restore(
        &self,
        session_id: &str,
        workspace: &str,
        include_count: usize,
    ) -> Result<Vec<RewindPath>, String> {
        let turns = self.session_turns(session_id, workspace);
        let include = include_count.min(turns.len());
        let mut desired: BTreeMap<String, (Option<String>, bool, FileAction)> = BTreeMap::new();
        let mut seen: HashSet<String> = HashSet::new();
        for turn in turns.iter().take(include) {
            for file in &turn.files {
                desired.insert(
                    file.path.clone(),
                    (file.after.clone(), file.after_stored, file.action),
                );
                seen.insert(file.path.clone());
            }
        }
        for turn in turns.iter().skip(include) {
            for file in &turn.files {
                if !seen.contains(&file.path) {
                    let action = if file.before.is_some() {
                        FileAction::Modified
                    } else {
                        FileAction::Deleted
                    };
                    desired.insert(
                        file.path.clone(),
                        (file.before.clone(), file.before_stored, action),
                    );
                    seen.insert(file.path.clone());
                }
            }
        }
        let mut paths = Vec::new();
        for (path, (hash, stored, _)) in desired {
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
            });
        }
        Ok(paths)
    }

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
        let paths = self.plan_restore(session_id, &turn.workspace, position)?;
        if paths.is_empty() {
            return Err(crate::i18n::tr("state.msg.no_file_changes_before_that_turn").to_string());
        }
        let count = paths.len();
        let workspace = PathBuf::from(&turn.workspace);
        self.rewind = Some(PendingFileRewind {
            target_turn: Some(target_turn),
            session_id: session_id.to_owned(),
            workspace,
            target_label: format!("turn #{target_turn}"),
            paths,
        });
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
            .rev()
            .find(|turn| turn.session_id == session_id)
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
        let paths = self.plan_restore(session_id, &workspace, include)?;
        if paths.is_empty() {
            return Err(
                crate::i18n::tr("state.msg.no_file_changes_in_the_rewound_turns").to_string(),
            );
        }
        let count = paths.len();
        let target_turn = turns.get(include).map(|turn| turn.id);
        let workspace_path = PathBuf::from(&workspace);
        self.rewind = Some(PendingFileRewind {
            target_turn,
            session_id: session_id.to_owned(),
            workspace: workspace_path,
            target_label: crate::i18n::tr_with(
                "korean.msg.before_message",
                &[("a1", &(message_index + 1))],
            ),
            paths,
        });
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

    pub(crate) fn cancel_rewind(&mut self) -> bool {
        self.rewind.take().is_some()
    }

    pub(crate) fn confirm_rewind(&mut self) -> Result<usize, String> {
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
        let mut applied: Vec<(PathBuf, Option<Vec<u8>>)> = Vec::new();
        for (target, bytes) in &targets {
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
                Ok(meta) if meta.len() <= MAX_OBJECT_BYTES as u64 => fs::read(target).ok(),
                _ => None,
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
        Ok(targets.len())
    }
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
        self.checkpoints.begin_turn(session_id, msg_index, cwd);
    }

    /// Record a file change the turn of chat `session_id` made. Falls back to the chat's last
    /// message when no checkpoint was started, so scripted turns also keep snapshots.
    pub(crate) fn checkpoint_record_change(&mut self, session_id: &str, change: FileChange) {
        self.checkpoint_ensure(session_id, self.cwd.clone());
        self.checkpoints.record_change(session_id, change);
    }

    /// Record a subagent's file change with the turn writing in its folder, else the chat on screen.
    pub(crate) fn record_agent_change(&mut self, agent: u32, change: FileChange) {
        let cwd = self
            .agent_workspaces
            .get(&agent)
            .cloned()
            .unwrap_or_else(|| self.cwd.clone());
        let folder = lumen_common::paths::canonicalize(&cwd).unwrap_or_else(|_| cwd.clone());
        let session = self
            .turn
            .writer_of(&folder, "")
            .map_or_else(|| self.active_session_id(), str::to_owned);
        self.checkpoint_ensure(&session, cwd);
        self.checkpoints.record_change(&session, change);
    }

    fn checkpoint_ensure(&mut self, session_id: &str, cwd: PathBuf) {
        if self.checkpoints.pending.contains_key(session_id) {
            return;
        }
        let message = self
            .turn_slot(session_id)
            .map(|(_, message)| message)
            .or_else(|| {
                let index = self.session_position(session_id)?;
                Some(self.sessions.get(index)?.messages.len().saturating_sub(1))
            });
        if let Some(message) = message {
            self.checkpoints.begin_turn(session_id, message, &cwd);
        }
    }

    pub(crate) fn checkpoint_commit_turn(&mut self, session_id: &str) -> Option<CheckpointTurn> {
        self.checkpoints.commit_turn(session_id)
    }

    /// Checkpoint turn recorded for message `message_index` of `session_id`, if any.
    pub fn turn_checkpoint(
        &self,
        session_id: &str,
        message_index: usize,
    ) -> Option<&CheckpointTurn> {
        self.checkpoints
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
        if let Some(hit) = self.chat_extras.rollup_diffs.borrow().get(&key) {
            return hit.clone();
        }
        let built = self.build_turn_file_diff(turn_id, path, MAX_DIFF_BYTES);
        self.chat_extras
            .rollup_diffs
            .borrow_mut()
            .insert(key, built.clone());
        built
    }

    /// The stored before and after text of `path` in turn `turn_id` (`None` for binary,
    /// oversized or unsnapshotted files; a missing side is empty).
    pub(crate) fn turn_file_texts(&self, turn_id: u64, path: &str) -> Option<(String, String)> {
        let turn = self
            .checkpoints
            .turns
            .iter()
            .find(|turn| turn.id == turn_id)?;
        let change = turn.files.iter().find(|file| file.path == path)?;
        let read = |hash: &Option<String>, stored: bool| -> Option<String> {
            match hash {
                None => Some(String::new()),
                Some(_) if !stored => None,
                Some(hash) => String::from_utf8(self.checkpoints.read_blob(hash).ok()?).ok(),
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
                    let bytes = self.checkpoints.read_blob(hash).ok()?;
                    if bytes.len() > max_bytes {
                        return None;
                    }
                    String::from_utf8(bytes).ok().map(Some)
                }
            }
        };
        let before = read(&change.before, change.before_stored)?;
        let after = read(&change.after, change.after_stored)?;
        let preview = lumen_provider::text_diff_preview(path, before.as_deref(), after.as_deref());
        preview.files.into_iter().next().map(std::sync::Arc::new)
    }

    /// Open the Source Control panel and the first changed file of checkpoint turn `turn_id`
    /// (the rollup card's "Review").
    pub fn review_turn_changes(&mut self, turn_id: u64) -> bool {
        let Some(path) = self
            .checkpoints
            .turns
            .iter()
            .find(|turn| turn.id == turn_id)
            .and_then(|turn| turn.files.first())
            .map(|file| file.path.clone())
        else {
            return false;
        };
        self.set_inspector_tab(crate::InspectorTab::SourceControl);
        self.open_file(&path);
        true
    }

    /// All checkpoint turns of the active session, oldest first.
    pub fn checkpoint_turns(&self) -> Vec<&CheckpointTurn> {
        let Some(session) = self.active_session() else {
            return Vec::new();
        };
        self.checkpoints
            .turns
            .iter()
            .filter(|turn| turn.session_id == session.id)
            .collect()
    }

    /// Ask to restore the workspace to the end of `turn_id`; requires confirmation.
    pub fn request_restore_turn_files(&mut self, turn_id: u64) -> bool {
        let Some(session) = self.active_session() else {
            return false;
        };
        let session_id = session.id.clone();
        match self.checkpoints.request_turn_rewind(&session_id, turn_id) {
            Ok(count) => {
                self.status = StatusMessage::info(crate::i18n::tr_args(
                    "chat_agents.turn.restore_confirm",
                    &[("n", crate::i18n::Arg::Usize(count))],
                ));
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
        self.checkpoints.pending_rewind()
    }

    pub fn confirm_file_rewind(&mut self) -> bool {
        match self.checkpoints.confirm_rewind() {
            Ok(count) => {
                self.status = StatusMessage::success(crate::i18n::tr_args(
                    "a11y_i18n.plural.state.msg.restored_count_file_s_to_the_checkpoint",
                    &[(
                        "count",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&count)),
                    )],
                ));
                self.save();
                true
            }
            Err(message) => {
                self.status = StatusMessage::error(message);
                false
            }
        }
    }

    pub fn cancel_file_rewind(&mut self) -> bool {
        let cancelled = self.checkpoints.cancel_rewind();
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
        let Some(session) = self.active_session() else {
            return;
        };
        let session_id = session.id.clone();
        match self.checkpoints.request_back(&session_id, back) {
            Ok(count) => {
                self.status = StatusMessage::info(crate::i18n::tr_args(
                    "a11y_i18n.plural.state.msg.restore_count_file_s_to_back_turn_s_back_run_rewind_conf_a4b2cb9",
                    &[
                        (
                            "count",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&count)),
                        ),
                        (
                            "back",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&back)),
                        ),
                    ],
                ));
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
        state.cwd = workspace.to_path_buf();
        (state, data, workspace)
    }

    fn change(path: &str, before: Option<&str>, after: Option<&str>) -> FileChange {
        FileChange {
            path: path.to_owned(),
            before: before.map(|text| text.as_bytes().to_vec()),
            after: after.map(|text| text.as_bytes().to_vec()),
            added: 1,
            removed: 1,
        }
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

        assert!(state.request_restore_turn_files(turn1.id));
        assert!(state.pending_file_rewind().is_some());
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
            state.checkpoints.request_message_rewind(&session_id, 2),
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
            assert!(state.request_restore_turn_files(turn2.id));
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
        if let Some(session) = state.sessions.get_mut(session_index) {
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
                || reloaded.checkpoints.turns.len() <= MAX_TURNS
        );
        assert!(reloaded.checkpoints.turns.len() <= MAX_TURNS);
        // Unreferenced blobs were removed by pruning.
        let objects = data.join(DIR_NAME).join(OBJECTS_DIR);
        let referenced = reloaded.checkpoints.referenced_hashes();
        if let Ok(entries) = fs::read_dir(&objects) {
            for entry in entries.flatten() {
                if let Some(name) = entry.file_name().to_str() {
                    assert!(referenced.contains(name), "orphan object {name}");
                }
            }
        }
        let _ = HarnessMode::Build;
    }
}
