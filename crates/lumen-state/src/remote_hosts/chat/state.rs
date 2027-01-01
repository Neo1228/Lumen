use super::*;
use lumen_provider::Permission;

/// The mode asked of a host, which may run another release: the three names every one knows.
/// The cards come back here, so the ordinary edits of Edit freely are allowed on this side.
const fn wire_mode(permission: Permission) -> &'static str {
    match permission {
        Permission::Plan => "plan",
        Permission::Full => "full",
        Permission::Refuse | Permission::Ask | Permission::Edit | Permission::Auto => "build",
    }
}

impl State {
    /// The host link of chat `session`, when its turns run remotely.
    #[must_use]
    pub fn remote_chat(&self, session: &str) -> Option<&RemoteChat> {
        self.remote_store().chats.get(session)
    }

    /// The host link of the chat on screen.
    #[must_use]
    pub fn active_remote_chat(&self) -> Option<&RemoteChat> {
        let session = self.active_session()?;
        self.remote_chat(&session.id)
    }

    /// Open a new chat whose turns run in the open workspace of saved host `index`.
    pub fn remote_new_chat(&mut self, index: usize) {
        let Some(host) = self.remote_hosts().get(index).cloned() else {
            self.status = StatusMessage::error(lumen_i18n::tr("settings_a.remote.host_gone"));
            return;
        };
        let Some(workspace) = self
            .remote_session(index)
            .filter(|session| session.status == RemoteStatus::Connected)
            .and_then(|session| session.workspace.clone())
        else {
            self.status = StatusMessage::error(lumen_i18n::tr_with(
                "terminal_browser.remote.connect_first",
                &[("host", &host.label)],
            ));
            return;
        };
        self.new_session();
        let index = self.active_index();
        let title = format!("{} · {}", host.label, super::super::short_path(&workspace));
        let Some(session) = self.chats.sessions.get_mut(index) else {
            return;
        };
        session.title = title;
        let id = session.id.clone();
        self.edit_remote_store(|store| {
            store.chats.insert(
                id,
                RemoteChat {
                    model: None,
                    host: HostKey::of(&host),
                    label: host.label.clone(),
                    workspace,
                    remote_session: None,
                    turn: None,
                    recorded: 0,
                },
            );
        });
        self.close_settings();
        self.set_focus(crate::types::FocusArea::Chat);
        self.save();
    }

    /// Send `raw` to the host that chat `session_index` works on. `None` when the chat runs
    /// on this computer; else whether it was sent.
    pub(crate) fn try_host_turn(
        &mut self,
        session_index: usize,
        raw: &str,
        images: &[ImageAttachment],
    ) -> Option<bool> {
        let session_id = self.chats.sessions.get(session_index)?.id.clone();
        let chat = self.remote_chat(&session_id)?.clone();
        Some(
            !self.refuse_new_turn(&session_id, None)
                && self.start_host_turn(session_index, session_id, chat, raw, images),
        )
    }

    pub(super) fn start_host_turn(
        &mut self,
        session_index: usize,
        session_id: String,
        chat: RemoteChat,
        raw: &str,
        images: &[ImageAttachment],
    ) -> bool {
        let Some(index) = self.remote_host_index(&chat.host) else {
            self.push_system(lumen_i18n::tr_with(
                "terminal_browser.remote.chat_host_gone",
                &[("host", &chat.label)],
            ));
            return false;
        };
        let Some(connect) = self.remote_connect_for(index) else {
            return false;
        };
        let image_refs = self.persist_turn_images(images);
        let Some(session) = self.chats.sessions.get_mut(session_index) else {
            return false;
        };
        let mut user = Msg::user(raw.to_owned()).at(now_secs());
        user.images = image_refs;
        session.messages.push(user);
        session.messages.push(Msg::assistant("").at(now_secs()));
        session.updated = now_secs();
        let placeholder = session.messages.len() - 1;
        self.run_remote_turn(
            session_id,
            placeholder,
            connect,
            chat,
            raw.to_owned(),
            images.to_vec(),
            None,
        );
        true
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "one start point for sent and followed turns"
    )]
    pub(super) fn run_remote_turn(
        &mut self,
        session: String,
        message: usize,
        connect: RemoteConnect,
        chat: RemoteChat,
        text: String,
        images: Vec<ImageAttachment>,
        attach: Option<(String, RemoteLink)>,
    ) {
        let (attach, link) = attach.map_or((None, None), |(turn, link)| (Some(turn), Some(link)));
        let answers = attach
            .as_ref()
            .and_then(|turn| self.app.settings_ui.remote.turns.answers.remove(turn))
            .unwrap_or_default();
        let cancel = Arc::new(AtomicBool::new(false));
        let detach = Arc::new(AtomicBool::new(false));
        let meta = Arc::new(Mutex::new(LiveMeta {
            turn: attach.clone(),
            remote_session: chat.remote_session.clone(),
            ..LiveMeta::default()
        }));
        let skip = if attach.is_some() { chat.recorded } else { 0 };
        if attach.is_none() && chat.recorded > 0 {
            self.edit_remote_store(|store| {
                if let Some(chat) = store.chats.get_mut(&session) {
                    chat.recorded = 0;
                }
            });
        }
        let turn_id = self.chat.turn.next_id();
        let approve: ApprovalHook = self
            .approval_hook(Owner::Turn(turn_id))
            .unwrap_or_else(|| Arc::new(|_| ApprovalDecision::Deny));
        let job = TurnJob {
            skip,
            connect,
            workspace: chat.workspace.clone(),
            attach,
            link,
            answers,
            text,
            images,
            mode: wire_mode(self.models.permission),
            model: chat.model,
            remote_session: chat.remote_session,
            approve,
            cancel: Arc::clone(&cancel),
            detach: Arc::clone(&detach),
            meta: Arc::clone(&meta),
        };
        let (tx, rx) = mpsc::sync_channel::<ChatEvent>(EVENT_QUEUE);
        let language = lumen_i18n::current();
        std::thread::spawn(lumen_i18n::inherit(move || {
            lumen_i18n::set_current(language);
            let last = job.run(&mut |event| {
                let _ = tx.send(event);
                lumen_core::jobs::notify_completion();
            });
            let _ = tx.send(last);
            lumen_core::jobs::notify_completion();
        }));
        self.app.settings_ui.remote.live.push(LiveTurn {
            session: session.clone(),
            host: chat.host,
            meta,
            detach,
        });
        let run = Run::new(Some(rx), cancel, self.ws.cwd.clone(), message);
        self.begin_chat_turn(&session, run, turn_id);
    }

    /// Record what running turns learned, and follow turns left running on a connected host.
    pub(crate) fn poll_remote_turns(&mut self) -> bool {
        let mut updates = Vec::new();
        let mut files = Vec::new();
        let mut offers = Vec::new();
        let mut replays = Vec::new();
        let mut lost = Vec::new();
        let mut ended = Vec::new();
        self.app.settings_ui.remote.live.retain(|live| {
            // The worker dropped its handle: it sent its last event.
            let finished = Arc::strong_count(&live.meta) == 1;
            let mut meta = lock(&live.meta);
            if let Some(done) = meta.replay.take() {
                replays.push((live.session.clone(), done));
            }
            if finished && let Some(turn) = &meta.turn {
                if meta.done {
                    ended.push(turn.clone());
                } else {
                    lost.push((turn.clone(), meta.lost, std::mem::take(&mut meta.answers)));
                }
            }
            let turn = (!meta.done).then(|| meta.turn.clone()).flatten();
            updates.push((
                live.session.clone(),
                turn,
                meta.remote_session.clone(),
                meta.records,
            ));
            files.extend(
                std::mem::take(&mut meta.files)
                    .into_iter()
                    .map(|change| (live.session.clone(), change)),
            );
            if finished && meta.done && meta.changed > 0 {
                offers.push((live.session.clone(), meta.changed));
            }
            !finished
        });
        for turn in ended {
            self.app.settings_ui.remote.turns.forget(&turn);
        }
        for (turn, dropped, answers) in lost {
            if !answers.is_empty() {
                let memory = &mut self.app.settings_ui.remote.turns;
                memory.answers.insert(turn.clone(), answers);
            }
            if dropped {
                self.app.settings_ui.remote.followed.remove(&turn);
                self.app.settings_ui.remote.turns.later(&turn);
            }
        }
        for (session, done) in replays {
            if let Some((index, message)) = self.turn_slot(&session)
                && let Some(msg) = self
                    .chats
                    .sessions
                    .get_mut(index)
                    .and_then(|item| item.messages.get_mut(message))
            {
                *msg = Msg::assistant("").at(msg.timestamp);
            }
            let _ = done.send(());
        }
        for (session, mut change) in files {
            // A file on the host must not read as one on this computer.
            if let Some(chat) = self.remote_chat(&session) {
                change.path = format!("{}:{}", chat.label, change.path);
            }
            self.evidence_file(&session, &change);
        }
        for (session, turn, remote_session, records) in updates {
            let changed = self.remote_chat(&session).is_some_and(|chat| {
                chat.turn != turn
                    || chat.remote_session != remote_session
                    || chat.recorded < records
            });
            if changed {
                self.edit_remote_store(|store| {
                    if let Some(chat) = store.chats.get_mut(&session) {
                        chat.turn = turn;
                        chat.remote_session = remote_session;
                        chat.recorded = chat.recorded.max(records);
                    }
                });
            }
        }
        for (session, count) in offers {
            self.offer_remote_restore(&session, count);
        }
        self.remote_reattach()
    }

    /// Put the files of the chat on screen back to what they held before its latest turn that
    /// changed any: what the computer showing a remote chat asks its host for. The conversation
    /// stays, and the current files are backed up as for any restore.
    ///
    /// # Errors
    /// No turn changed files, or they can no longer be put back; the message says why.
    pub fn undo_latest_turn_files(&mut self) -> Result<String, String> {
        self.checkpoint_commit_stopping();
        let session = self.active_session_id();
        let message = self
            .checkpoint_turns()
            .last()
            .map(|turn| turn.message_index)
            .ok_or_else(|| lumen_i18n::tr("state.msg.no_checkpoint_for_that_turn"))?;
        self.chat
            .checkpoints
            .request_message_rewind(&session, message)?;
        if self.confirm_file_rewind() {
            Ok(self.status().to_string())
        } else {
            Err(self.status().to_string())
        }
    }

    /// Say that the host changed files and how to put them back there.
    pub(super) fn offer_remote_restore(&mut self, session: &str, count: usize) {
        let Some(label) = self.remote_chat(session).map(|chat| chat.label.clone()) else {
            return;
        };
        let text = lumen_i18n::tr_args(
            "surfaces.remote.changed_files",
            &[
                ("host", lumen_i18n::Arg::Str(&label)),
                ("n", lumen_i18n::Arg::Usize(count)),
            ],
        );
        if let Some(chat) = self
            .chats
            .sessions
            .iter_mut()
            .find(|item| item.id == session)
        {
            chat.messages.push(Msg::system(text).at(now_secs()));
            self.save();
        }
    }

    /// Follow one turn a connected host still runs, when no local turn is in the way.
    pub(super) fn remote_reattach(&mut self) -> bool {
        if self.chat.context.compacting {
            return false;
        }
        if self.app.settings_ui.remote.turns.joining.is_some() {
            return self.remote_join();
        }
        let found = self
            .remote_store()
            .chats
            .iter()
            .find_map(|(session, chat)| {
                let turn = chat.turn.as_ref()?;
                let index = self.remote_host_index(&chat.host)?;
                let connected = self
                    .remote_session(index)
                    .is_some_and(|host| host.status == RemoteStatus::Connected);
                let ready = connected
                    && self.turn_admission(session, None).is_ok()
                    && !self.app.settings_ui.remote.followed.contains(turn)
                    && self.app.settings_ui.remote.turns.due(turn)
                    && !self
                        .app
                        .settings_ui
                        .remote
                        .live
                        .iter()
                        .any(|live| live.session == *session);
                ready.then(|| (session.clone(), turn.clone(), index))
            });
        let Some((session_id, turn, host)) = found else {
            return false;
        };
        // One try at a time; a failed one is repeated later (see `TurnMemory::later`).
        self.app.settings_ui.remote.followed.insert(turn.clone());
        if !self.chats.sessions.iter().any(|item| item.id == session_id) {
            self.edit_remote_store(|store| {
                store.chats.remove(&session_id);
            });
            return false;
        }
        let Some(connect) = self.remote_connect_for(host) else {
            return false;
        };
        let (sender, link) = mpsc::sync_channel(1);
        let language = lumen_i18n::current();
        std::thread::spawn(lumen_i18n::inherit(move || {
            lumen_i18n::set_current(language);
            let _ = sender.send(connect.open(None));
            lumen_core::jobs::notify_completion();
        }));
        self.app.settings_ui.remote.turns.joining = Some(Joining {
            turn,
            session: session_id,
            link,
        });
        false
    }

    /// Once the link to a turn is open, show the turn as running and replay it. The partial
    /// reply on screen stays until the replay reaches it.
    pub(super) fn remote_join(&mut self) -> bool {
        let Some(joining) = self.app.settings_ui.remote.turns.joining.take() else {
            return false;
        };
        let link = match joining.link.try_recv() {
            Ok(link) => link,
            Err(mpsc::TryRecvError::Empty) => {
                self.app.settings_ui.remote.turns.joining = Some(joining);
                return false;
            }
            Err(mpsc::TryRecvError::Disconnected) => Err(String::new()),
        };
        let Joining { turn, session, .. } = joining;
        let Ok(link) = link else {
            self.app.settings_ui.remote.followed.remove(&turn);
            self.app.settings_ui.remote.turns.later(&turn);
            return false;
        };
        let chat = self
            .remote_chat(&session)
            .filter(|chat| chat.turn.as_ref() == Some(&turn))
            .cloned();
        let index = self
            .chats
            .sessions
            .iter()
            .position(|item| item.id == session);
        let connect = chat
            .as_ref()
            .and_then(|chat| self.remote_host_index(&chat.host))
            .and_then(|host| self.remote_connect_for(host));
        let (Some(chat), Some(index), Some(connect), true) = (
            chat,
            index,
            connect,
            self.turn_admission(&session, None).is_ok(),
        ) else {
            self.app.settings_ui.remote.followed.remove(&turn);
            return false;
        };
        let Some(item) = self.chats.sessions.get_mut(index) else {
            return false;
        };
        if item
            .messages
            .last()
            .is_none_or(|last| last.role != lumen_core::session::RoleKind::Assistant)
        {
            item.messages.push(Msg::assistant("").at(now_secs()));
        }
        let message = item.messages.len() - 1;
        self.run_remote_turn(
            session,
            message,
            connect,
            chat,
            String::new(),
            Vec::new(),
            Some((turn, link)),
        );
        true
    }

    /// Leave the turns of `host` running there and drop their connections.
    pub(crate) fn detach_remote_turns(&mut self, host: &HostKey) {
        for live in self
            .app
            .settings_ui
            .remote
            .live
            .iter()
            .filter(|live| live.host == *host)
        {
            live.detach.store(true, Ordering::SeqCst);
        }
    }

    /// Composer lines that would act on this computer in a remote chat; true when handled.
    pub(crate) fn remote_intercept_line(&mut self, raw: &str) -> bool {
        let Some(chat) = self.active_remote_chat().cloned() else {
            return false;
        };
        if raw.starts_with('!') {
            self.status = StatusMessage::error(lumen_i18n::tr_with(
                "terminal_browser.remote.no_shell",
                &[("host", &chat.label)],
            ));
            return true;
        }
        let command = raw.split_whitespace().next().unwrap_or("");
        if raw.split_whitespace().eq(RESTORE_LINE.split_whitespace()) {
            let index = self.active_index();
            self.try_host_turn(index, RESTORE_LINE, &[]);
            return true;
        }
        if command != "/diff"
            && command != "/git"
            && crate::slash::is_built_in(command)
            && !CHAT_COMMANDS.contains(&command)
        {
            self.status = StatusMessage::error(lumen_i18n::tr_with(
                "terminal_browser.remote.local_command",
                &[("command", &command), ("host", &chat.label)],
            ));
            return true;
        }
        if command == "/diff" || command == "/git" {
            match self.remote_host_index(&chat.host) {
                Some(index) => self.remote_show_changes(index, Some(chat.workspace)),
                None => {
                    self.status =
                        StatusMessage::error(lumen_i18n::tr("settings_a.remote.host_gone"));
                }
            }
            return true;
        }
        false
    }
}
