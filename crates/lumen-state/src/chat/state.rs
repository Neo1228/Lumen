use super::*;

impl State {
    pub fn markdown_blocks(&self, text: &str) -> Arc<[Block]> {
        let key = text_key(text);
        if let Some(blocks) = self.transcript.markdown_cache.borrow().get(&key, text) {
            return blocks;
        }
        let mut cache = self.transcript.markdown_cache.borrow_mut();
        let blocks: Arc<[Block]> = cache.parse(text).into();
        cache.insert(key, text, Arc::clone(&blocks));
        blocks
    }

    /// Provider name for failure sentences (lumen_i18n::tr("korean.msg.the_agent") when none is known).
    pub(crate) fn provider_agent_label(&self) -> String {
        self.models
            .providers
            .find(&self.models.provider, &self.models.model)
            .map(|spec| spec.provider_label.clone())
            .unwrap_or_else(|| "The agent".to_owned())
    }

    /// True when the last message of the active session is a failed assistant turn that
    /// [`State::retry_last_turn`] can resend (the view draws the retry action from this).
    pub fn can_retry_last_turn(&self) -> bool {
        !self.turn_is_here()
            && self.active_session().is_some_and(|session| {
                session
                    .messages
                    .last()
                    .is_some_and(|m| m.error || is_stopped_reply(m))
                    && session.messages.iter().any(|m| m.role == RoleKind::User)
            })
    }

    /// `(message index, signature)` of what is opened under the messages of chat `session_id`
    /// (tool rows, full outputs, reasoning): their heights change with it.
    #[must_use]
    pub fn open_details_of(&self, session_id: &str) -> HashMap<usize, u64> {
        let prefix = format!("{session_id}:");
        let mut open: HashMap<usize, u64> = HashMap::new();
        for key in &self.transcript.expanded_details {
            let Some((_, rest)) = key.split_once(prefix.as_str()) else {
                continue;
            };
            let digits = rest.len()
                - rest
                    .trim_start_matches(|ch: char| ch.is_ascii_digit())
                    .len();
            let Ok(index) = rest[..digits].parse::<usize>() else {
                continue;
            };
            // Summed, so the order of a hash set does not show.
            let signature = open.entry(index).or_default();
            *signature = signature.wrapping_add(lumen_core::textutil::fnv1a64(key.as_bytes()));
        }
        open
    }

    /// Resend the user prompt of the failed turn: drops the failed answer, keeps the prompt.
    pub fn retry_last_turn(&mut self) -> bool {
        if !self.can_retry_last_turn() {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.nothing_to_retry"));
            return false;
        }
        let index = self.active_index();
        let Some(session) = self.chats.sessions.get_mut(index) else {
            return false;
        };
        let Some(prompt_at) = session
            .messages
            .iter()
            .rposition(|m| m.role == RoleKind::User)
        else {
            return false;
        };
        let raw = session.messages[prompt_at].text.clone();
        let removed = session.messages.split_off(prompt_at);
        self.transcript_cut(prompt_at);
        if !self.start_chat(index, raw) {
            if let Some(session) = self.chats.sessions.get_mut(index) {
                // Nothing was sent: put the turn back as it was, plus the new error row.
                let fresh = session
                    .messages
                    .split_off(prompt_at.min(session.messages.len()));
                session.messages.extend(removed);
                session.messages.extend(fresh);
            }
            self.refresh_chat_find(false);
            return false;
        }
        true
    }

    pub(crate) fn push_system(&mut self, text: impl Into<String>) {
        if let Some(session) = self.active_session_mut() {
            session.messages.push(Msg::system(text).at(now_secs()));
            session.updated = now_secs();
        }
        self.save();
    }

    pub(crate) fn push_assistant_error(&mut self, text: impl Into<String>) {
        let failed_on = Box::new(self.picked_provider());
        if let Some(session) = self.active_session_mut() {
            let mut msg = Msg::assistant(text).at(now_secs());
            msg.error = true;
            msg.failed_on = Some(failed_on);
            session.messages.push(msg);
            session.updated = now_secs();
        }
        self.save();
    }

    pub fn submit(&mut self) {
        let raw = self.composer.draft.trim().to_owned();
        let has_images = !self.composer.pending_images.is_empty();
        if raw.is_empty() && !has_images {
            return;
        }
        if !raw.starts_with('!') && !is_slash_command(&raw) && self.answer_pending_with_draft(&raw)
        {
            return;
        }
        // In a remote chat these act on the host, not on this computer.
        if self.remote_intercept_line(&raw) {
            self.composer.draft.clear();
            self.composer.cursor = 0;
            self.composer.preedit.clear();
            self.clear_draft_history();
            return;
        }
        if let Some(command) = raw.strip_prefix('!') {
            if self.turn_is_here() {
                self.status =
                    StatusMessage::info(lumen_i18n::tr("state.msg.busy_stop_or_wait_first"));
                return;
            }
            self.composer.draft.clear();
            self.composer.cursor = 0;
            self.composer.preedit.clear();
            self.clear_draft_history();
            let command = command.trim();
            if command.is_empty() {
                self.push_system(lumen_i18n::tr("korean.msg.usage_shell_command"));
            } else {
                self.run_local_command(command);
            }
            return;
        }
        if is_slash_command(&raw) {
            let draft_before = std::mem::take(&mut self.composer.draft);
            let cursor_before = self.composer.cursor;
            self.composer.cursor = 0;
            self.composer.preedit.clear();
            self.clear_draft_history();
            if !self.handle_command_depth(&raw, 0) && self.composer.draft.is_empty() {
                // A mistyped command must not cost the user the message.
                self.composer.draft = draft_before;
                self.composer.cursor = clamp_boundary(&self.composer.draft, cursor_before);
                self.composer.draft_dirty = true;
                self.status = StatusMessage::info(lumen_i18n::tr("fixup.depth.slash.kept_draft"));
            }
            return;
        }
        let id = self.active_session_id();
        if self.queue_behind_others(&id) {
            return;
        }
        if self.refuse_new_turn(&id, None) {
            return;
        }
        let draft_before = std::mem::take(&mut self.composer.draft);
        let cursor_before = self.composer.cursor;
        let images_before = std::mem::take(&mut self.composer.pending_images);
        self.composer.cursor = 0;
        self.composer.preedit.clear();
        self.clear_draft_history();
        if self.chats.sessions.is_empty() {
            self.new_session();
        }
        let session_index = self.active_index();
        self.spend_confirm(session_index);
        if !self.start_chat_with_images(session_index, raw, images_before.clone()) {
            // Nothing was sent: keep the text and images so the user can retry.
            self.composer.draft = draft_before;
            self.composer.cursor = clamp_boundary(&self.composer.draft, cursor_before);
            self.composer.pending_images = images_before;
            self.composer.draft_dirty = true;
        }
    }

    /// Start a turn; returns false when nothing was sent (error already shown).
    pub(crate) fn start_chat(&mut self, session_index: usize, raw: String) -> bool {
        let images = std::mem::take(&mut self.composer.pending_images);
        let sent = self.start_chat_with_images(session_index, raw, images.clone());
        if !sent {
            self.composer.pending_images = images;
        }
        sent
    }

    pub(crate) fn start_chat_with_images(
        &mut self,
        session_index: usize,
        raw: String,
        images: Vec<lumen_provider::ImageAttachment>,
    ) -> bool {
        // A remote chat's turns run on its host, with that machine's providers.
        if let Some(sent) = self.try_host_turn(session_index, &raw, &images) {
            return sent;
        }
        self.start_turn(session_index, raw, images, None, false)
    }

    /// A turn for a phone in `folder`, whatever workspace the desktop has open. The
    /// composer's attachments and standing goal stay with the desktop.
    pub(crate) fn start_remote_chat(
        &mut self,
        session_index: usize,
        raw: String,
        folder: PathBuf,
    ) -> bool {
        if let Some(sent) = self.try_host_turn(session_index, &raw, &[]) {
            return sent;
        }
        self.start_turn(session_index, raw, Vec::new(), Some(folder), true)
    }

    /// The picked model as (provider, id, context window), or `None` after telling the user why
    /// no turn can use it.
    pub(super) fn sendable_model(&mut self) -> Option<(String, String, usize)> {
        let Some(spec) = self
            .models
            .providers
            .find(&self.models.provider, &self.models.model)
        else {
            self.push_assistant_error(lumen_i18n::tr(
                "korean.msg.no_model_selected_pick_a_model_from_the",
            ));
            return None;
        };
        if !spec.available {
            self.push_assistant_error(lumen_i18n::tr_with(
                "korean.msg.provider_unavailable",
                &[
                    ("a1", &spec.provider_label),
                    ("a2", &lumen_i18n::error_text::localize(&spec.note)),
                ],
            ));
            return None;
        }
        Some((
            spec.provider.clone(),
            spec.id.clone(),
            spec.context_window(),
        ))
    }

    pub(super) fn start_turn(
        &mut self,
        session_index: usize,
        raw: String,
        images: Vec<lumen_provider::ImageAttachment>,
        folder: Option<PathBuf>,
        phone: bool,
    ) -> bool {
        let id = self
            .chats
            .sessions
            .get(session_index)
            .map(|session| session.id.clone())
            .unwrap_or_default();
        if self.refuse_new_turn(&id, folder.as_deref()) || self.spend_hold(session_index) {
            return false;
        }
        if !self.has_connection() {
            self.push_assistant_error(lumen_i18n::tr("sidebar_home.connect.send_blocked"));
            return false;
        }
        let Some((provider, model, window)) = self.sendable_model() else {
            return false;
        };
        if self.refuse_retired(&provider, &model) {
            return false;
        }
        let (effort, mode) = (self.models.effort, self.models.mode);
        let bot_binding = self.automation.bots.chat_binding_for(&id);
        let cwd = match &bot_binding {
            Some((bot_cwd, _)) => bot_cwd.clone(),
            None => folder.unwrap_or_else(|| self.turn_folder(&id)),
        };
        let base_system = match &bot_binding {
            Some((_, system)) => system.clone(),
            None => self.folder_system_prompt(&cwd, mode, phone),
        };
        // The prompt may inline files, and the agent reads them from disk.
        let after_save = self.save_before_turn(&cwd);
        let content = sent_prompt(&raw, &cwd);
        // Images have no text estimate; reserve a conservative allowance.
        let sent = estimate_tokens_for_model(&provider, &model, &content)
            .saturating_add(images.len().saturating_mul(1_024));
        let fixed_tokens = self
            .fixed_tokens(&provider, &model, mode, &cwd, &base_system)
            .saturating_add(sent);
        let history_budget = lumen_provider::input_budget(window)
            .saturating_sub(fixed_tokens)
            .max(256);
        let image_refs = self.persist_turn_images(&images);
        let trimmed = self.shake_before_turn(session_index, history_budget, &provider, &model);
        let Some((context, placeholder_index, session_id, compaction)) = self.prepare_chat_turn(
            session_index,
            (&raw, &content),
            &image_refs,
            history_budget,
            &provider,
            &model,
        ) else {
            self.push_assistant_error(lumen_i18n::tr("korean.msg.session_no_longer_exists"));
            return false;
        };
        self.transcript.selection.current = None;
        let placeholder_index = if bot_binding.is_none() {
            self.note_folder_gone(session_index, &session_id, &cwd, placeholder_index)
        } else {
            placeholder_index
        };
        let placeholder_index = self.note_held_content(session_index, &cwd, placeholder_index);
        self.note_session_home(&session_id, &cwd);
        self.checkpoint_begin_turn(&session_id, placeholder_index, &cwd);
        let (cancel, turn_id) = (Arc::new(AtomicBool::new(false)), self.chat.turn.next_id());
        let hook = self.approval_hook_for(Owner::Turn(turn_id), &provider);
        let approval = self.with_saved_rules(hook, &provider, &cwd);
        // Resume the external agent's session when the transcript still matches it.
        let agent_session = self.agent_slot(
            &session_id,
            &provider,
            placeholder_index.saturating_sub(1),
            placeholder_index + 1,
        );
        let request = ChatRequest {
            provider,
            model,
            effort,
            mode,
            cwd: cwd.clone(),
            extra_roots: self.turn_extra_roots(bot_binding.is_some(), &cwd),
            system: String::new(),
            messages: context.history,
            cancel: Arc::clone(&cancel),
            approval,
            mcp_servers: plugin_mcp_servers(&self.ext.plugins),
            budget: self.turn_token_budget(),
            agent_session,
            side: false,
            diagnostics: Some(self.diagnostics_hook()),
            env: Default::default(),
        };
        self.hold_agent_turn(&session_id, &request, placeholder_index);
        let mut extras =
            self.turn_extras(session_index, &request.provider, content, context.spills);
        if after_save.is_some() {
            // Mentioned files are read again on the worker, after the save has landed.
            extras.content = None;
            extras.after_save = after_save;
        }
        let prep = TurnPrep {
            models: self.turn_started(&session_id, &raw, &request.provider, &request.model),
            base_system,
            prompt: raw,
            cwd: cwd.clone(),
            images,
            disabled_skills: self.disabled_skill_paths(),
            pins: self.content_pins(),
            compaction,
        };
        let rx = spawn_chat_turn_with(Arc::clone(&self.models.providers), request, prep, extras);
        self.begin_chat_turn(
            &session_id,
            Run::new(Some(rx), cancel, cwd, placeholder_index),
            turn_id,
        );
        self.note_trimmed(session_id, trimmed);
        self.count_sent_prompt();
        true
    }

    /// Say so instead of sending to a model its vendor has retired: the API's own answer is a
    /// bare "not found".
    pub(super) fn refuse_retired(&mut self, provider: &str, model: &str) -> bool {
        let Some(retired) = lumen_provider::lifecycle::retired_model(provider, model) else {
            return false;
        };
        self.push_assistant_error(lumen_i18n::tr_with(
            "shake.model_retired",
            &[
                ("model", &model),
                ("date", &retired.date),
                ("replacement", &retired.replacement),
            ],
        ));
        true
    }

    /// Estimated tokens of what a request carries besides the history and the new prompt.
    pub(super) fn fixed_tokens(
        &self,
        provider: &str,
        model: &str,
        mode: HarnessMode,
        cwd: &Path,
        base_system: &str,
    ) -> usize {
        let estimate = |text: &str| estimate_tokens_for_model(provider, model, text);
        let memory: usize = self
            .memory_files_in(cwd)
            .iter()
            .map(|file| estimate(&file.text).saturating_add(12))
            .sum();
        estimate(base_system)
            .saturating_add(memory)
            .saturating_add(self.tool_cost_tokens(provider, model, mode, cwd))
            .saturating_add(128)
    }

    /// Run the shake policy before a turn's history is built; the tokens it saved, when it did.
    pub(super) fn shake_before_turn(
        &mut self,
        session_index: usize,
        history_budget: usize,
        provider: &str,
        model: &str,
    ) -> Option<usize> {
        lumen_provider::spill::set_root(&self.host.data_dir.join(SPILL_DIR));
        let mode = ShakeMode::current();
        self.auto_shake(session_index, history_budget, provider, model, mode)
    }

    pub(super) fn turn_extras(
        &self,
        session_index: usize,
        provider: &str,
        content: String,
        // What the history cuts from recorded calls on top of the marks.
        cut: Vec<ShakenRow>,
    ) -> TurnExtras {
        let mut spills: Vec<ShakenRow> = self
            .chats
            .sessions
            .get(session_index)
            .filter(|_| applies_shake(provider))
            .map(|session| shaken_rows(&session.messages))
            .unwrap_or_default();
        spills.extend(cut);
        TurnExtras {
            conversation: self
                .chats
                .sessions
                .get(session_index)
                .map(|session| session.id.clone())
                .unwrap_or_default(),
            content: Some(content),
            spills,
            after_save: None,
        }
    }

    /// Say on the chat on screen that the policy trimmed it.
    pub(super) fn note_trimmed(&mut self, session_id: String, saved: Option<usize>) {
        let Some(saved) = saved.filter(|_| self.session_on_screen(&session_id)) else {
            return;
        };
        let tokens = crate::context_info::format_context_tokens(saved);
        self.status =
            StatusMessage::info(lumen_i18n::tr_with("shake.trimmed", &[("tokens", &tokens)]));
        self.chat.turn.status_line = Some((session_id, self.status.clone()));
    }

    /// Estimated tokens of what the request carries besides the history: the tool definitions,
    /// the MCP servers' definitions and the skills index.
    pub(crate) fn tool_cost_tokens(
        &self,
        provider: &str,
        model: &str,
        mode: HarnessMode,
        cwd: &Path,
    ) -> usize {
        let plan = mode == HarnessMode::Plan;
        let builtin = lumen_provider::fixed_cost::tool_definition_tokens(provider, model, plan);
        let skills = estimate_tokens_for_model(
            provider,
            model,
            &crate::chat_context::skills_index_estimate(cwd),
        );
        // Only the loops Lumen runs send the servers' definitions, and none of them in Plan mode.
        if builtin == 0 || plan {
            return builtin.saturating_add(skills);
        }
        let files: Vec<PathBuf> = [
            self.host.data_dir.join(lumen_core::paths::MCP_FILE),
            cwd.join(lumen_core::paths::LUMEN_DIR)
                .join(lumen_core::paths::MCP_FILE),
            cwd.join(lumen_core::paths::MCP_FILE),
        ]
        .into_iter()
        .filter(|path| path.is_file())
        .collect();
        let mut servers = plugin_mcp_servers(&self.ext.plugins);
        if !files.is_empty() {
            servers.extend(lumen_provider::load_mcp_config_from_paths(&files).servers);
        }
        // What each server's definitions cost when they were last listed.
        let mcp: usize = servers
            .iter()
            .filter_map(|config| lumen_provider::mcp_server_stats(&self.host.data_dir, cwd, config))
            .map(|stats| stats.tokens)
            .sum();
        builtin.saturating_add(skills).saturating_add(mcp)
    }

    /// The memory files of a turn in `cwd`; the open workspace's are already loaded.
    pub(super) fn memory_files_in(&self, cwd: &Path) -> Vec<crate::chat_context::MemoryFile> {
        if cwd == self.ws.cwd {
            self.memory_files()
        } else {
            crate::chat_context::pinned_memory_files(cwd, &self.content_pins())
        }
    }

    /// The system prompt of a turn in `cwd`.
    pub(super) fn folder_system_prompt(
        &self,
        cwd: &Path,
        mode: HarnessMode,
        phone: bool,
    ) -> String {
        // The standing goal belongs to the folder on screen.
        let goal = self
            .goal_for_prompt()
            .filter(|_| !phone && cwd == self.ws.cwd);
        let mut prompt = base_system_prompt(cwd, mode, goal);
        prompt.push_str(&self.task_prompt_section(cwd));
        prompt
    }

    /// Say so when the chat's own folder is gone and its turn runs in `cwd` instead. Returns
    /// where the reply now sits.
    pub(super) fn note_folder_gone(
        &mut self,
        session_index: usize,
        session_id: &str,
        cwd: &Path,
        reply: usize,
    ) -> usize {
        let Some(home) = self
            .session_home(session_id)
            .filter(|home| !Path::new(home).is_dir())
            .map(str::to_owned)
        else {
            return reply;
        };
        let note = lumen_i18n::tr_args(
            "checkpoint.folder_gone",
            &[
                ("old", lumen_i18n::Arg::Str(&home)),
                ("new", lumen_i18n::Arg::Str(&cwd.display().to_string())),
            ],
        );
        let Some(session) = self.chats.sessions.get_mut(session_index) else {
            return reply;
        };
        // Before this turn's prompt and reply.
        session
            .messages
            .insert(reply.saturating_sub(1), Msg::system(note));
        reply + 1
    }

    /// Register a started turn with its chat and, when that is on screen, show it working.
    pub(crate) fn begin_chat_turn(&mut self, session_id: &str, mut run: Run, turn_id: u64) {
        run.id = turn_id;
        run.folder = self.writer_folder(session_id, Some(&run.cwd));
        run.writes = self.turn_writes();
        run.provider = self.models.provider.clone();
        run.model = self.models.model.clone();
        self.drop_usage_notice(session_id);
        self.models.provider_headers.by_chat.remove(session_id);
        if run.writes {
            self.chat.checkpoints.drop_rewind_in(&run.folder);
        }
        // Admitted a moment ago and nothing ran in between.
        let _ = self.chat.turn.begin(session_id, run);
        if self.session_on_screen(session_id) {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.thinking"));
            self.chat.turn.status_line = Some((session_id.to_owned(), self.status.clone()));
            self.transcript.jump_to_end();
        }
        self.note_feature("agents");
        self.save();
    }

    pub(super) fn prepare_chat_turn(
        &mut self,
        session_index: usize,
        // The prompt as typed and as sent.
        (raw, content): (&str, &str),
        image_refs: &[crate::model::MsgImage],
        history_budget: usize,
        provider: &str,
        model: &str,
    ) -> Option<(Context, usize, String, Option<CompactionPlan>)> {
        let data_dir = self.host.data_dir.clone();
        let images_of = |msg: &Msg| crate::attachments::load_message_images(&data_dir, msg);
        let checkpoints = &mut self.chat.checkpoints;
        let prepared = self.chats.sessions.get_mut(session_index).map(|session| {
            if session.title == NEW_SESSION_TITLE {
                session.title = title_from_prompt(raw);
            }
            // The note about what the window leaves out is redrawn every turn.
            for at in (0..session.messages.len()).rev() {
                if is_context_marker(&session.messages[at]) {
                    session.messages.remove(at);
                    checkpoints.move_rows(&session.id, at, false);
                }
            }
            let mut compaction: Option<CompactionPlan> = None;
            let estimated = estimate_messages_for_model(&session.messages, provider, model);
            if estimated > history_budget
                && let Some(plan) = crate::chat_compact::auto_plan_for(
                    &session.messages,
                    history_budget,
                    &|text: &str| estimate_tokens_for_model(provider, model, text),
                    applies_shake(provider),
                )
            {
                // Replace the oldest turns with a pinned placeholder; the worker fills the
                // summary with the active model and emits `Compacted`.
                let removed = plan.cut;
                // The rows stay readable; context is built from the summary on.
                let replaced = removed - crate::chat_context::live_start(&session.messages);
                session.messages.insert(
                    removed,
                    Msg::system(crate::chat_compact::pending_summary(replaced)),
                );
                checkpoints.move_rows(&session.id, removed, true);
                compaction = Some(plan);
            }
            // What a compaction of this turn summarizes goes in the summary the worker adds.
            let from = compaction.as_ref().map_or(0, |plan| plan.cut + 1);
            let context = build_context_for_model_with_images(
                &session.messages[from..],
                history_budget,
                provider,
                model,
                &images_of,
            );
            if context.omitted > 0 {
                let at = (from + context.first_kept).min(session.messages.len());
                session.messages.insert(at, marker_message(context.omitted));
                checkpoints.move_rows(&session.id, at, true);
            }
            let placeholder_index = session.messages.len() + 1;
            let mut user_msg = Msg::user(raw.to_owned()).at(now_secs());
            user_msg.images = image_refs.to_vec();
            user_msg.attached = (content != raw).then(|| content.to_owned());
            session.messages.push(user_msg);
            session.messages.push(Msg::assistant("").at(now_secs()));
            session.updated = now_secs();
            (context, placeholder_index, session.id.clone(), compaction)
        });
        // An over-cap attachment leaves the chat as soon as a worker has stored it.
        if let Some((_, reply, ..)) = &prepared {
            self.queue_detach(session_index, [reply - 1], provider, model);
        }
        prepared
    }

    /// The provider error that ended the on-screen chat's last turn, until its next turn starts
    /// or [`State::stop`] dismisses it (for callers that report a failure, such as `lumen ask`).
    pub fn turn_failure(&self) -> Option<&str> {
        self.chat.turn.chat(&self.active_session_id())?.failure()
    }

    /// Run `start` with `pin` as the selected provider and model, then put the selection back.
    pub(crate) fn with_pinned_model<R>(
        &mut self,
        pin: Option<&(String, String)>,
        start: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let Some((provider, model)) = pin.filter(|(provider, model)| {
            *provider != self.models.provider || *model != self.models.model
        }) else {
            return start(self);
        };
        let selected = (
            std::mem::replace(&mut self.models.provider, provider.clone()),
            std::mem::replace(&mut self.models.model, model.clone()),
        );
        let result = start(self);
        (self.models.provider, self.models.model) = selected;
        self.save();
        result
    }

    pub(crate) fn elapsed_secs(&self, id: &str) -> u32 {
        self.chat
            .turn
            .chat(id)
            .and_then(|machine| machine.current())
            .map(|run| Instant::now().duration_since(run.started).as_secs() as u32)
            .unwrap_or(0)
    }
}
