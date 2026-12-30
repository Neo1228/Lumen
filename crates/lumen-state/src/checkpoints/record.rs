//! Recording the file changes of a turn.

use super::*;

impl CheckpointState {
    pub(crate) fn begin_turn(&mut self, session_id: &str, message_index: usize, workspace: &Path) {
        self.commit_turn(session_id);
        self.open_pending(session_id, session_id, message_index, workspace);
    }

    pub(crate) fn open_pending(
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
    pub(crate) fn record_agent(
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
    pub(crate) fn record_sibling(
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

    pub(crate) fn session_turns(&self, session_id: &str, workspace: &str) -> Vec<&CheckpointTurn> {
        let mut turns: Vec<&CheckpointTurn> = self
            .turns
            .iter()
            .filter(|turn| turn.session_id == session_id && turn.workspace == workspace)
            .collect();
        turns.sort_by_key(|turn| (turn.message_index, turn.id));
        turns
    }
}
