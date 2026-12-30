use super::*;

/// A tool-server call, named the way rules name it.
pub(super) fn mcp_call(cwd: &Path, server: &str, tool: &str, arguments: Value) -> ExternalCall {
    let name = format!("mcp__{server}__{tool}");
    let detail = arguments.to_string();
    ExternalCall::new(cwd, &name, &[], None, &detail, arguments)
}

pub(super) fn item_str<'a>(item: &'a Value, key: &str) -> &'a str {
    item.get(key).and_then(Value::as_str).unwrap_or_default()
}

pub(super) fn mcp_text(result: &Value) -> String {
    let mut out = String::new();
    if let Some(parts) = result.get("content").and_then(Value::as_array) {
        for part in parts {
            if let Some(text) = part.get("text").and_then(Value::as_str) {
                out.push_str(text);
                out.push('\n');
            }
        }
    }
    out.trim_end().to_string()
}

impl Turn<'_> {
    pub(super) fn append_text(&mut self, text: &str) -> bool {
        if self.text.len().saturating_add(text.len()) > MAX_RESPONSE_BYTES {
            return false;
        }
        self.text.push_str(text);
        true
    }

    pub(super) fn on_output_delta(&mut self, params: &Value) {
        if let Some(id) = params.get("itemId").and_then(Value::as_str)
            && let Some(note) = self.items.get_mut(id)
            && note.output.len() < 64 * 1024
        {
            note.output.push_str(item_str(params, "delta"));
        }
    }

    pub(super) fn count_usage(&mut self, params: &Value) {
        let last = params.pointer("/tokenUsage/last").unwrap_or(&Value::Null);
        let get = |key: &str| last.get(key).and_then(Value::as_u64).unwrap_or(0);
        self.usage.0 += get("inputTokens");
        self.usage.1 += get("outputTokens");
        self.usage.2 += get("cachedInputTokens");
        self.saw_usage = true;
    }

    pub(super) fn on_notification(&mut self, method: &str, params: &Value) {
        match method {
            "item/agentMessage/delta" => {
                let delta = item_str(params, "delta");
                if delta.is_empty() {
                    return;
                }
                if let Some(id) = params.get("itemId").and_then(Value::as_str)
                    && let Some(note) = self.items.get_mut(id)
                {
                    note.streamed = true;
                }
                if self.append_text(delta) {
                    self.emit(ChatEvent::Delta(delta.to_string()));
                }
            }
            "item/reasoning/textDelta" | "item/reasoning/summaryTextDelta" => {
                let delta = item_str(params, "delta");
                if !delta.is_empty() {
                    self.emit(ChatEvent::Thought(delta.to_string()));
                }
            }
            "item/commandExecution/outputDelta" => self.on_output_delta(params),
            "thread/started" => self.thread_started(params),
            "item/started" => {
                if let Some(item) = params.get("item") {
                    self.item_started(item);
                }
            }
            "item/fileChange/patchUpdated" => self.patch_updated(params),
            "item/completed" => {
                if let Some(item) = params.get("item") {
                    self.item_completed(item);
                }
            }
            "turn/started" => {
                if self.turn_id.is_none()
                    && let Some(id) = params.pointer("/turn/id").and_then(Value::as_str)
                {
                    self.turn_id = Some(id.to_string());
                }
            }
            "turn/plan/updated" => self.plan_updated(params),
            "thread/tokenUsage/updated" => {
                self.count_usage(params);
                if let Some(window) = params
                    .pointer("/tokenUsage/modelContextWindow")
                    .and_then(Value::as_u64)
                {
                    crate::discovery::report_context_window(
                        crate::codex::PROVIDER_ID,
                        &self.request.model,
                        window,
                    );
                }
            }
            "error" => {
                let will_retry = params
                    .get("willRetry")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let message = params
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .unwrap_or("Codex reported an error");
                if will_retry {
                    self.emit(ChatEvent::Status(format!(
                        "Codex is retrying: {}",
                        truncate_chars(message, 160)
                    )));
                } else {
                    self.last_error = Some(truncate_chars(message, ERROR_TEXT_CHARS));
                }
            }
            "turn/completed" => self.turn_completed(params),
            _ => {}
        }
    }

    pub(super) fn turn_completed(&mut self, params: &Value) {
        let status = params
            .pointer("/turn/status")
            .and_then(Value::as_str)
            .unwrap_or("completed");
        self.finished = Some(match status {
            "completed" => Ok(()),
            "interrupted" => Err(ProviderError::Cancelled),
            _ => {
                let message = params
                    .pointer("/turn/error/message")
                    .and_then(Value::as_str)
                    .map(|m| truncate_chars(m, ERROR_TEXT_CHARS))
                    .or_else(|| self.last_error.clone())
                    .unwrap_or_else(|| "Codex turn failed".to_string());
                Err(ProviderError::Api(message))
            }
        });
    }

    pub(super) fn plan_updated(&mut self, params: &Value) {
        let Some(steps) = params.get("plan").and_then(Value::as_array) else {
            return;
        };
        let mut lines = Vec::new();
        let mut done = 0usize;
        for step in steps {
            let mark = match item_str(step, "status") {
                "completed" => {
                    done += 1;
                    "[x]"
                }
                "inProgress" => "[~]",
                _ => "[ ]",
            };
            lines.push(format!("{mark} {}", item_str(step, "step")));
        }
        self.emit(ChatEvent::Tool(ToolActivity {
            id: String::new(),
            parent: String::new(),
            name: "plan".to_string(),
            detail: "Agent plan".to_string(),
            status: if !steps.is_empty() && done == steps.len() {
                ToolStatus::Done
            } else {
                ToolStatus::Running
            },
            result: truncate_chars(&lines.join("\n"), RESULT_CHARS),
        }));
    }

    pub(super) fn resolve(&self, path: &str) -> PathBuf {
        let candidate = Path::new(path);
        if candidate.is_absolute() {
            candidate.to_path_buf()
        } else {
            self.request.cwd.join(candidate)
        }
    }

    pub(super) fn rel(&self, full: &Path) -> String {
        full.strip_prefix(&self.request.cwd)
            .unwrap_or(full)
            .to_string_lossy()
            .replace('\\', "/")
    }

    pub(super) fn snapshot(&self, path: &str) -> Option<Vec<u8>> {
        let full = self.resolve(path);
        let meta = std::fs::metadata(&full).ok()?;
        (meta.is_file() && meta.len() <= MAX_SNAPSHOT_BYTES)
            .then(|| std::fs::read(&full).ok())
            .flatten()
    }

    pub(super) fn item_started(&mut self, item: &Value) {
        let Some(id) = item.get("id").and_then(Value::as_str) else {
            return;
        };
        if self.items.len() >= MAX_TRACKED_ITEMS {
            return;
        }
        if self.collab_item(item, false) {
            return;
        }
        let kind = item_str(item, "type");
        let mut note = ItemNote::default();
        match kind {
            "commandExecution" => {
                note.name = "run_command".to_string();
                note.detail = truncate_chars(item_str(item, "command"), DETAIL_TEXT_CHARS);
            }
            "fileChange" => {
                note.name = "edit".to_string();
                self.note_changes(&mut note, item.get("changes"));
            }
            "mcpToolCall" => {
                note.name = format!("{}:{}", item_str(item, "server"), item_str(item, "tool"));
                note.detail = truncate_chars(
                    &item
                        .get("arguments")
                        .map(Value::to_string)
                        .unwrap_or_default(),
                    DETAIL_TEXT_CHARS,
                );
            }
            "dynamicToolCall" => {
                note.name = item_str(item, "tool").to_string();
                note.detail = truncate_chars(
                    &item
                        .get("arguments")
                        .map(Value::to_string)
                        .unwrap_or_default(),
                    DETAIL_TEXT_CHARS,
                );
            }
            "webSearch" => {
                note.name = "web_search".to_string();
                note.detail = truncate_chars(item_str(item, "query"), DETAIL_TEXT_CHARS);
            }
            "plan" => {
                note.name = "plan".to_string();
                note.detail = "Proposed plan".to_string();
            }
            "agentMessage" => {}
            _ => return,
        }
        let activity = (!note.name.is_empty()).then(|| ToolActivity {
            id: String::new(),
            parent: String::new(),
            name: note.name.clone(),
            detail: note.detail.clone(),
            status: ToolStatus::Running,
            result: String::new(),
        });
        self.items.insert(id.to_string(), note);
        if let Some(activity) = activity {
            self.emit(ChatEvent::Tool(activity));
        }
    }

    pub(super) fn item_completed(&mut self, item: &Value) {
        let Some(id) = item.get("id").and_then(Value::as_str) else {
            return;
        };
        if self.collab_item(item, true) {
            return;
        }
        let kind = item_str(item, "type");
        if kind == "agentMessage" {
            let streamed = self.items.remove(id).is_some_and(|n| n.streamed);
            let full = item_str(item, "text");
            if !streamed && !full.is_empty() && self.append_text(full) {
                self.emit(ChatEvent::Delta(full.to_string()));
            }
            return;
        }
        // A finished item is forgotten, so that a long turn never runs out of room for the
        // ones whose approval is still to come.
        let Some(note) = self.items.remove(id) else {
            return;
        };
        let raw_status = item_str(item, "status");
        let status = match raw_status {
            "failed" | "declined" | "error" => ToolStatus::Error,
            _ => ToolStatus::Done,
        };
        let mut result = String::new();
        match kind {
            "commandExecution" => {
                result = item
                    .get("aggregatedOutput")
                    .and_then(Value::as_str)
                    .map_or_else(|| note.output.clone(), str::to_string);
                if let Some(code) = item.get("exitCode").and_then(Value::as_i64)
                    && code != 0
                {
                    result.push_str(&format!("\n(exit code {code})"));
                }
            }
            "fileChange" => {
                let changes = item
                    .get("changes")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                for change in &changes {
                    result.push_str(item_str(change, "path"));
                    result.push('\n');
                }
                if status == ToolStatus::Done {
                    self.apply_reverts(id);
                    self.record_file_changes(&note, &changes);
                } else {
                    self.reverts.remove(id);
                }
            }
            "mcpToolCall" => {
                result = item
                    .get("result")
                    .filter(|r| !r.is_null())
                    .map(mcp_text)
                    .or_else(|| {
                        item.pointer("/error/message")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    })
                    .unwrap_or_default();
            }
            "plan" => result = item_str(item, "text").to_string(),
            _ => {}
        }
        self.settle(item, &note, &result, status == ToolStatus::Error);
        self.emit(ChatEvent::Tool(ToolActivity {
            id: String::new(),
            parent: String::new(),
            name: note.name,
            detail: note.detail,
            status,
            result: truncate_chars(result.trim(), RESULT_CHARS),
        }));
    }

    /// The post-tool checks of a finished item; their reports go back with the next follow-up.
    pub(super) fn settle(&mut self, item: &Value, note: &ItemNote, result: &str, failed: bool) {
        // A declined call did not run.
        if item_str(item, "status") == "declined" {
            return;
        }
        let call = match item_str(item, "type") {
            "commandExecution" => self.command_call(item),
            "fileChange" => self.change_call(&note.changes, &note.detail),
            "mcpToolCall" => mcp_call(
                &self.request.cwd,
                item_str(item, "server"),
                item_str(item, "tool"),
                item.get("arguments").cloned().unwrap_or_default(),
            ),
            _ => return,
        }
        .subagent(self.under.is_some());
        let root = self.gate_root(&note.changes);
        let report = self.pipeline.settle(
            &call.call(&self.request.provider, &root),
            &Outcome { result, failed },
        );
        if let Some(checks) = report.checks {
            self.pipeline.defer(checks);
        }
    }

    pub(super) fn command_call(&self, params: &Value) -> ExternalCall {
        let command = item_str(params, "command");
        ExternalCall::new(
            &self.request.cwd,
            "run_command",
            &[],
            (!command.is_empty()).then_some(command),
            command,
            params.clone(),
        )
    }

    pub(super) fn change_call(&self, changes: &[ChangeNote], detail: &str) -> ExternalCall {
        let files: Vec<String> = changes
            .iter()
            .flat_map(|change| std::iter::once(&change.path).chain(&change.move_to))
            .map(|path| self.resolve(path).to_string_lossy().into_owned())
            .collect();
        let raw: Vec<Value> = changes
            .iter()
            .map(|change| {
                json!({"path": change.path, "kind": change.kind, "move_path": change.move_to,
                       "diff": change.diff})
            })
            .collect();
        ExternalCall::new(
            &self.gate_root(changes),
            "edit",
            &files,
            None,
            detail,
            json!({"changes": raw}),
        )
    }

    /// The folder whose gate hooks apply: the one that holds the first changed file.
    pub(super) fn gate_root(&self, changes: &[ChangeNote]) -> PathBuf {
        let root = changes
            .first()
            .map(|change| self.resolve(&change.path))
            .and_then(|full| {
                self.request
                    .extra_roots
                    .iter()
                    .find(|root| full.starts_with(root))
            })
            .unwrap_or(&self.request.cwd);
        lumen_common::paths::canonicalize(root).unwrap_or_else(|_| root.clone())
    }

    /// Take `changes` as what file-change item `note` writes. A file already snapshotted keeps
    /// what it held before the item could touch it.
    pub(super) fn note_changes(&self, note: &mut ItemNote, changes: Option<&Value>) {
        let changes = changes.and_then(Value::as_array);
        note.changes = changes
            .into_iter()
            .flatten()
            .map(|c| ChangeNote {
                path: item_str(c, "path").to_string(),
                move_to: c
                    .pointer("/kind/move_path")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                kind: c
                    .pointer("/kind/type")
                    .or_else(|| c.get("kind"))
                    .and_then(Value::as_str)
                    .unwrap_or("update")
                    .to_string(),
                diff: item_str(c, "diff").to_string(),
            })
            .collect();
        for change in &note.changes {
            // A move can replace a file that already exists: keep what both names held.
            for path in std::iter::once(&change.path).chain(&change.move_to) {
                if !note.before.iter().any(|(known, _)| known == path) {
                    note.before.push((path.clone(), self.snapshot(path)));
                }
            }
        }
        let paths: Vec<String> = note
            .changes
            .iter()
            .map(|c| match &c.move_to {
                Some(to) => format!("{} \u{2192} {to}", c.path),
                None => c.path.clone(),
            })
            .collect();
        note.detail = truncate_chars(&paths.join(", "), DETAIL_TEXT_CHARS);
    }

    /// `item/fileChange/patchUpdated`: the item's changes, whole, replacing what it said before.
    pub(super) fn patch_updated(&mut self, params: &Value) {
        let id = item_str(params, "itemId");
        let changes = params.get("changes");
        if let Some(mut note) = self.items.remove(id) {
            self.note_changes(&mut note, changes);
            self.items.insert(id.to_string(), note);
        } else {
            self.item_started(&json!({"type": "fileChange", "id": id, "changes": changes}));
        }
    }

    /// The before and after content of every file of file-change item `item_id`, and the
    /// preview of the whole change (hunks the user can pick one by one). Empty when the item's
    /// diffs cannot be applied to the files as they are now (the card then asks yes or no).
    pub(super) fn file_plans(&self, item_id: &str) -> (Vec<FilePlan>, Option<ApprovalPreview>) {
        let Some(note) = self.items.get(item_id) else {
            return (Vec::new(), None);
        };
        let mut plans = Vec::new();
        let mut sides = Vec::new();
        // Whether what every file will hold is known, so that hunks can be taken back.
        let mut applies = true;
        for change in &note.changes {
            let full = self.resolve(&change.path);
            let rel = self.rel(&full);
            let before = Content::read(&full);
            let after = match change.kind.as_str() {
                "add" => Some(Content::of_bytes(change.diff.clone().into_bytes())),
                "delete" => Some(Content::Absent),
                _ => match &before {
                    Content::Absent => Some(""),
                    other => other.text(),
                }
                .and_then(|text| crate::native::apply_diff_text(text, &change.diff, &rel).ok())
                .map(Content::Text),
            };
            let Some(after) = after else {
                // The diff is still what would be written: show it as it was sent.
                applies = false;
                let (old, new) = diff_fragments(&change.diff);
                sides.push(Side::fragment(&rel, &old, &new, &before));
                continue;
            };
            if let Some(to) = &change.move_to {
                // A move: the source goes away and the destination gets the new text, replacing
                // whatever is there now. Hunks cannot be taken back across a rename, so the card
                // asks yes or no for the whole change.
                applies = false;
                let dest = self.resolve(to);
                let dest_rel = self.rel(&dest);
                sides.push(Side::of(&rel, before, Content::Absent));
                sides.push(Side::of(&dest_rel, Content::read(&dest), after));
                continue;
            }
            plans.push(FilePlan {
                full,
                rel: rel.clone(),
                before: before.text().map(str::to_owned),
                after: after.text().map(str::to_owned),
                encoding: before.encoding(),
            });
            sides.push(Side::of(&rel, before, after));
        }
        if sides.is_empty() {
            return (Vec::new(), None);
        }
        if !applies {
            plans.clear();
        }
        (plans, Some(crate::native::sides_preview(sides)))
    }

    /// Tell the agent why the user said no, as a steering message into the running turn
    /// (Codex's approval reply has no text field of its own).
    pub(super) fn say_why_declined(
        &mut self,
        decision: &ApprovalDecision,
        what: &str,
        detail: &str,
    ) -> Result<(), ProviderError> {
        let ApprovalDecision::DenyWith(reason) = decision else {
            return Ok(());
        };
        let reason = reason.trim();
        if reason.is_empty() {
            return Ok(());
        }
        let note = format!(
            "The user declined the {what} ({}) and said: {reason}",
            truncate_chars(detail, 160)
        );
        self.steer(&note);
        Ok(())
    }

    /// `turn/steer`: add a message to the running turn. Fire and forget; a refusal changes nothing.
    pub(super) fn steer(&mut self, text: &str) {
        let (Some(thread), Some(turn)) = (self.thread_id.clone(), self.turn_id.clone()) else {
            return;
        };
        let id = self.id();
        let message = self.builder.request(
            id,
            "turn/steer",
            json!({
                "threadId": thread,
                "expectedTurnId": turn,
                "input": [{"type": "text", "text": text, "text_elements": []}],
            }),
        );
        let _ = self.send(&message);
    }

    pub(super) fn record_file_changes(&mut self, note: &ItemNote, changes: &[Value]) {
        for change in changes {
            let path = item_str(change, "path");
            let full = self.resolve(path);
            let before = note
                .before
                .iter()
                .find(|(p, _)| p == path)
                .and_then(|(_, bytes)| bytes.clone());
            let after = self.snapshot(path);
            if before == after {
                continue;
            }
            let rel = self.rel(&full);
            let decoded = |bytes: &[u8]| text_encoding::decode(bytes).ok().map(|(text, _)| text);
            let before_text = before.as_deref().and_then(decoded);
            let after_text = after.as_deref().and_then(decoded);
            let (added, removed) = if before.is_some() && before_text.is_none()
                || after.is_some() && after_text.is_none()
            {
                (0, 0)
            } else {
                crate::native::text_diff_preview(
                    &rel,
                    before_text.as_deref(),
                    after_text.as_deref(),
                )
                .files
                .first()
                .map_or((0, 0), |file| (file.added, file.removed))
            };
            self.emit(ChatEvent::FileChange(FileChange {
                path: rel,
                before: before.into(),
                after: after.into(),
                added,
                removed,
                executable: false,
            }));
        }
    }
}
