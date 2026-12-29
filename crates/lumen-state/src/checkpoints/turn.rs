//! Checkpoints as the chat turns of `State` drive them.

use super::*;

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

    pub(crate) fn checkpoint_ensure(&mut self, session_id: &str, cwd: PathBuf) {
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

    pub(crate) fn build_turn_file_diff(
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
}
