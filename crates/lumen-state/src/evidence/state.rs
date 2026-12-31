use super::*;
use crate::evidence::EvidenceState;

impl State {
    pub(super) fn evidence_on(&self) -> bool {
        self.pane_prefs().evidence_ledger
    }

    pub(super) fn append_evidence(&mut self, session: &str, item: EvidenceItem) {
        if !self.evidence_on() || session.is_empty() {
            return;
        }
        let record = EvidenceRecord {
            ts: now_secs(),
            item,
        };
        let path = ledger_path(&self.host.data_dir, session);
        if let Err(err) =
            self.chat
                .evidence
                .write_evidence(&self.host.data_dir, session, &path, &record)
        {
            // Once is enough; a full disk would otherwise report every tool call.
            if !std::mem::replace(&mut self.chat.evidence.write_failed, true) {
                self.host.note(lumen_i18n::tr_args(
                    "chat_agents.evidence.write_failed",
                    &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                ));
            }
            return;
        }
        if let Some((shown, records)) = &mut self.chat.evidence.page
            && shown == session
        {
            records.push(record);
        }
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
            output: if lumen_provider::record::names_secret_file(&note.detail) {
                "[hidden]".to_owned()
            } else {
                clean(&note.result, OUTPUT_CHARS)
            },
            parent: note.parent.clone(),
        };
        self.append_evidence(session, item);
    }

    /// The spend and file changes since the last call, as the events a remote host sends the
    /// computer that shows the chat (paths and counts, never file contents). Kept whether or
    /// not the evidence ledger is on.
    pub fn take_turn_records(&mut self) -> Vec<serde_json::Value> {
        self.chat.evidence.take_turn_records()
    }

    pub(super) fn feed(&mut self, record: serde_json::Value) {
        self.chat.evidence.feed(record)
    }

    pub(crate) fn evidence_file(&mut self, session: &str, change: &FileChange) {
        self.feed(serde_json::json!({
            "event": "file_change",
            "path": change.path,
            "added": change.added,
            "removed": change.removed,
        }));
        let item = EvidenceItem::File {
            path: change.path.clone(),
            added: change.added,
            removed: change.removed,
            // A file a tool reported writing is the agent's own.
            during_turn: false,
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
        self.evidence_approval_by(session, tool, detail, allowed, None);
    }

    /// [`Self::evidence_approval`], keeping where the answer came from as the row's `by`.
    pub(crate) fn evidence_approval_by(
        &mut self,
        session: &str,
        tool: &str,
        detail: &str,
        allowed: bool,
        by: Option<&str>,
    ) {
        if self.evidence_on() {
            let item = EvidenceItem::Approval {
                tool: tool.to_owned(),
                detail: clean(detail, DETAIL_CHARS),
                allowed,
                by: by.unwrap_or_default().to_owned(),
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
        cache_write_tokens: u64,
        cost_usd: f64,
    ) {
        self.feed(serde_json::json!({
            "event": "usage",
            "model": model,
            "purpose": purpose,
            "input_tokens": input_tokens,
            "output_tokens": output_tokens,
            "cached_input_tokens": cached_tokens,
            "cache_write_tokens": cache_write_tokens,
            "cost_usd": cost_usd,
        }));
        let item = EvidenceItem::Usage {
            model: model.to_owned(),
            purpose: purpose.to_owned(),
            input_tokens,
            output_tokens,
            cached_tokens,
            cache_write_tokens,
            cost_usd,
        };
        self.append_evidence(session, item);
    }

    /// Record that the next request of `session` cannot reuse the cache.
    pub(crate) fn evidence_cache_break(
        &mut self,
        session: &str,
        cause: lumen_provider::CacheBreakCause,
        prefix: &str,
        model: &str,
    ) {
        self.feed(serde_json::json!({
            "event": "cache_break",
            "cause": cause.as_str(),
            "prefix": prefix,
            "model": model,
        }));
        let item = EvidenceItem::CacheBreak {
            cause: cause.as_str().to_owned(),
            prefix: prefix.to_owned(),
            model: model.to_owned(),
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
                0,
                used.cost_usd,
            );
        }
    }

    /// What a `/spawn` agent does counts for the chat it was started from.
    pub(crate) fn evidence_agent_event(&mut self, agent: u32, event: &ChatEvent) {
        if !self.evidence_on() {
            return;
        }
        let Some(session) = self.fleet.chat_of(agent).cloned() else {
            return;
        };
        let asked = self
            .chat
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
                        self.chat.evidence.running.insert(key, tool.detail.clone());
                    }
                    return;
                }
                let detail = self.chat.evidence.running.remove(&key);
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
                0,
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
                0,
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
        let path = ledger_path(&self.host.data_dir, session);
        let claims = {
            let cache = self
                .chat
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
            digest: lumen_provider::record::reply_digest(reply),
            claims,
        };
        self.append_evidence(session, item);
    }

    /// Changes whenever [`Self::evidence_claims`] may answer differently for `session`; `0`
    /// while no reply of it has anything to mark. Costs no hashing, so a layout cache can
    /// compare it on every frame.
    #[must_use]
    pub fn evidence_claims_revision(&self, session: &str) -> u64 {
        if !self.evidence_on() {
            return 0;
        }
        let mut caches = self.chat.evidence.cache.borrow_mut();
        if !caches.contains_key(session) {
            let cache = load_cache(&ledger_path(&self.host.data_dir, session));
            caches.insert(session.to_owned(), cache);
        }
        caches
            .get(session)
            .filter(|cache| !cache.claims.is_empty())
            .map_or(0, |cache| cache.revision)
    }

    /// The claims of a reply of `session` that the record did not fully back up when it
    /// finished. The transcript asks this for every reply on every frame.
    #[must_use]
    pub fn evidence_claims(&self, session: &str, reply: &str) -> Vec<Claim> {
        if !self.evidence_on() || reply.is_empty() {
            return Vec::new();
        }
        let mut caches = self.chat.evidence.cache.borrow_mut();
        if !caches.contains_key(session) {
            let cache = load_cache(&ledger_path(&self.host.data_dir, session));
            caches.insert(session.to_owned(), cache);
        }
        caches
            .get(session)
            // Most chats have nothing to mark: their replies are not even hashed.
            .filter(|cache| !cache.claims.is_empty())
            .and_then(|cache| {
                cache
                    .claims
                    .get(&lumen_provider::record::reply_digest(reply))
            })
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
        let records = read_records(&ledger_path(&self.host.data_dir, session))
            .into_iter()
            .map(|(record, _)| record)
            .collect();
        self.chat.evidence.page = Some((session.to_owned(), records));
        self.exit_edit_mode();
        self.palette.close();
        self.chats.searching = false;
        self.close_context_menu();
        self.route_to_page(crate::PageKind::Evidence);
        self.set_focus(crate::types::FocusArea::Chat);
        self.save();
    }

    /// The chat whose ledger the Evidence page shows.
    #[must_use]
    pub fn evidence_session(&self) -> Option<&str> {
        self.chat.evidence.evidence_session()
    }

    /// The records of the Evidence page, oldest first.
    #[must_use]
    pub fn evidence_records(&self) -> &[EvidenceRecord] {
        self.chat.evidence.evidence_records()
    }

    pub fn set_evidence_ledger(&mut self, on: bool) {
        self.edit_pane_prefs(|prefs| prefs.evidence_ledger = on);
    }
}

impl EvidenceState {
    pub(super) fn write_evidence(
        &mut self,
        data_dir: &Path,
        session: &str,
        path: &Path,
        record: &EvidenceRecord,
    ) -> std::io::Result<()> {
        let mut line = serde_json::to_string(record).map_err(std::io::Error::other)?;
        line.push('\n');
        fs::create_dir_all(data_dir.join(DIR))?;
        // Other writers of a ledger (bots, orchestration, another window) take the same lock,
        // so trimming it cannot lose their append.
        let _lock = lumen_common::fslock::lock_file(
            &lumen_orchestration::ledger::lock_path(path),
            LOCK_TIMEOUT,
        )?;
        let cache = self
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
            let mut file = fs::OpenOptions::new().read(true).append(true).open(path)?;
            // A crash or a full disk can leave half a line: this record gets a line of its own.
            if ends_mid_line(&mut file)? {
                line.insert(0, '\n');
            }
            file.write_all(line.as_bytes())?;
        } else {
            lumen_core::fsutil::write_private(path, line.as_bytes())?;
            prune(&data_dir.join(DIR), path);
        }
        cache.add(record, line.len() as u64);
        Ok(())
    }

    /// The spend and file changes since the last call, as the events a remote host sends the
    /// computer that shows the chat (paths and counts, never file contents). Kept whether or
    /// not the evidence ledger is on.
    pub(crate) fn take_turn_records(&mut self) -> Vec<serde_json::Value> {
        self.feed.drain(..).collect()
    }

    pub(super) fn feed(&mut self, record: serde_json::Value) {
        if self.feed.len() == FEED_MAX {
            self.feed.pop_front();
        }
        self.feed.push_back(record);
    }

    pub(crate) fn evidence_agent_started(&mut self, agent: u32, model: &str) {
        self.agent_models.insert(agent, model.to_owned());
    }

    /// The chat whose ledger the Evidence page shows.
    #[must_use]
    pub(crate) fn evidence_session(&self) -> Option<&str> {
        self.page.as_ref().map(|(session, _)| session.as_str())
    }

    /// The records of the Evidence page, oldest first.
    #[must_use]
    pub(crate) fn evidence_records(&self) -> &[EvidenceRecord] {
        self.page
            .as_ref()
            .map_or(&[], |(_, records)| records.as_slice())
    }
}
