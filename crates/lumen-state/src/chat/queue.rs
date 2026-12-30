use super::*;

#[derive(Clone, Debug)]
pub(crate) struct PendingPrompt {
    pub(crate) text: String,
    pub(crate) workspace: Option<String>,
    pub(crate) session: Option<String>,
    /// A paired phone's request id: the turn must not move the desktop (`remote_prompt.rs`).
    pub(crate) remote: Option<String>,
    /// Review notes this prompt carries: they count as sent once its turn starts.
    pub(crate) notes: Vec<u64>,
    /// Stop holds what was queued; only "Send now" releases it.
    pub(crate) held: bool,
    /// The pane key of the terminal agent this is for, instead of a chat.
    pub(crate) terminal: Option<String>,
    /// Provider and model picked when it was queued, so a later switch does not send this chat
    /// elsewhere.
    pub(crate) model: Option<(String, String)>,
}

/// A reply the user cut off: it offers Retry like a failed one.
pub(super) fn is_stopped_reply(msg: &Msg) -> bool {
    msg.role == RoleKind::Assistant && msg.text.ends_with("_Stopped_")
}

impl State {
    /// Another chat is in the way: the composer's prompt waits its turn and says for what.
    pub(super) fn queue_behind_others(&mut self, id: &str) -> bool {
        let Err(blocked @ (Blocked::Folder(_) | Blocked::Full)) = self.turn_admission(id, None)
        else {
            return false;
        };
        // A queued prompt carries no images and compaction refuses for itself.
        if !self.composer.pending_images.is_empty() || self.chat.context.compacting {
            return false;
        }
        if self.chats.sessions.is_empty() {
            self.new_session();
        }
        if self.queue_composer_draft()
            && let Some(reason) = self.blocked_reason(&blocked)
        {
            self.status = StatusMessage::info(reason);
        }
        true
    }

    /// Send `text` as a chat prompt and nothing else: no `!command` or `/command` routing, and the
    /// composer draft is untouched. For callers that already decided it is a prompt (CLI `ask`,
    /// SSH remote). False when nothing was sent (the reason is shown).
    pub fn send_prompt_text(&mut self, text: &str) -> bool {
        let raw = text.trim();
        if raw.is_empty() {
            return false;
        }
        let id = self.active_session_id();
        if self.refuse_new_turn(&id, None) {
            return false;
        }
        if self.chats.sessions.is_empty() {
            self.new_session();
        }
        let session_index = self.active_index();
        self.start_chat(session_index, raw.to_owned())
    }

    /// Put `text` in line for `session`, to run in that chat's own folder. False (with the
    /// reason in the status line) when the queue is full; nothing is dropped.
    pub(crate) fn queue_prompt(
        &mut self,
        text: String,
        session: Option<String>,
        notes: Vec<u64>,
    ) -> bool {
        if self.chat.turn.queue.len() >= MAX_PENDING_PROMPTS {
            self.status = StatusMessage::error(lumen_i18n::tr("state.msg.queue_full"));
            return false;
        }
        let folder = session
            .as_deref()
            .and_then(|id| self.session_home(id).map(str::to_owned))
            .unwrap_or_else(|| self.ws.cwd.to_string_lossy().into_owned());
        self.chat.turn.queue.push_back(PendingPrompt {
            text,
            workspace: Some(folder),
            session,
            remote: None,
            notes,
            held: false,
            terminal: None,
            model: Some((self.models.provider.clone(), self.models.model.clone())),
        });
        true
    }

    /// Start the oldest queued prompt whose chat may run now. A chat's prompts stay in order.
    pub(crate) fn drain_pending_prompt(&mut self) -> bool {
        if self.chat.context.compacting {
            return false;
        }
        let mut blocked: Vec<String> = Vec::new();
        for next in 0..self.chat.turn.queue.len() {
            let Some(pending) = self.chat.turn.queue.get(next) else {
                break;
            };
            // Queued follow-ups stay queued while their chat's spending pause holds them.
            if pending.held {
                continue;
            }
            if let Some(pane) = &pending.terminal {
                if self.pane_agent_ready(pane) && self.deliver_queued_to_terminal(next) {
                    return true;
                }
                continue;
            }
            let position = pending
                .session
                .as_deref()
                .and_then(|id| self.chats.session_position(id));
            // A prompt whose chat is gone goes through at once, to report that.
            let gone = pending.session.is_some() && position.is_none();
            let target = position.unwrap_or_else(|| self.active_index());
            let id = self
                .chats
                .sessions
                .get(target)
                .map(|session| session.id.clone())
                .unwrap_or_default();
            let remote = pending.remote.is_some();
            if !gone {
                if blocked.contains(&id) {
                    continue;
                }
                let folder = pending.workspace.as_deref().map(PathBuf::from);
                if self.turn_admission(&id, folder.as_deref()).is_err()
                    || (!remote && self.spend_hold(target))
                {
                    blocked.push(id);
                    continue;
                }
            }
            let Some(pending) = self.chat.turn.queue.remove(next) else {
                return false;
            };
            if let Some(request) = &pending.remote {
                self.run_remote_prompt(request, &pending);
                return true;
            }
            let pin = pending.model.clone();
            self.with_pinned_model(pin.as_ref(), |state| state.run_queued_prompt(pending));
            return true;
        }
        false
    }

    /// Start a queued prompt in its own chat and folder. The view does not move.
    pub(super) fn run_queued_prompt(&mut self, pending: PendingPrompt) {
        let text = pending.text.trim().to_owned();
        if text.is_empty() {
            return;
        }
        let index = match &pending.session {
            Some(id) => {
                let Some(index) = self
                    .chats
                    .sessions
                    .iter()
                    .position(|session| &session.id == id)
                else {
                    let notice = lumen_i18n::tr("state.msg.queued_prompt_not_sent_session_deleted");
                    self.status = StatusMessage::error(notice.clone());
                    self.push_system(notice);
                    return;
                };
                index
            }
            None => {
                if self.chats.sessions.is_empty() {
                    self.new_session();
                }
                self.active_index()
            }
        };
        // A prompt for no chat in particular (the CLI naming a folder) opens that folder.
        if pending.session.is_none()
            && let Some(workspace) = &pending.workspace
            && Path::new(workspace).is_dir()
        {
            if self.code.editor.as_ref().is_some_and(|editor| editor.dirty)
                && lumen_common::paths::canonicalize(Path::new(workspace)).ok()
                    != lumen_common::paths::canonicalize(&self.ws.cwd).ok()
            {
                let notice = lumen_i18n::tr(
                    "state.msg.queued_prompt_not_sent_save_or_discard_the_editor_buffer_first",
                );
                self.status = StatusMessage::from(notice.clone());
                self.push_system(notice);
                return;
            }
            self.set_workspace(Path::new(workspace));
        }
        let index = match &pending.session {
            Some(_) => index,
            None => self.active_index(),
        };
        let folder = pending
            .workspace
            .as_ref()
            .map_or_else(|| self.ws.cwd.clone(), PathBuf::from);
        if !folder.is_dir() {
            let notice = lumen_i18n::tr_args(
                "state.msg.queued_prompt_not_sent_workspace_not_found_workspace",
                &[(
                    "workspace",
                    lumen_i18n::Arg::Str(&folder.display().to_string()),
                )],
            );
            self.status = StatusMessage::from(notice.clone());
            self.push_system(notice);
            return;
        }
        if let Some(id) = self
            .chats
            .sessions
            .get(index)
            .map(|session| session.id.clone())
        {
            self.hydrate_session(&id);
        }
        // Queued text came from another process (the CLI, a phone) or was typed for the model:
        // it is never a command for this app, whatever it starts with.
        let sent = match self.try_host_turn(index, &text, &[]) {
            Some(sent) => sent,
            None => self.start_turn(index, text, Vec::new(), Some(folder), false),
        };
        if sent {
            self.mark_notes_sent(&pending.notes);
        }
    }

    pub(crate) fn with_stream_msg(&mut self, id: &str, update: impl FnOnce(&mut Msg)) {
        if let Some((session_index, msg_index)) = self.turn_slot(id)
            && let Some(msg) = self
                .chats
                .sessions
                .get_mut(session_index)
                .and_then(|session| session.messages.get_mut(msg_index))
        {
            update(msg);
        }
    }
}
