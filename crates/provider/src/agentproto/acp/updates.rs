use super::*;

pub(super) fn content_text(content: &Value) -> Option<String> {
    match content.get("type").and_then(Value::as_str) {
        Some("text") => content
            .get("text")
            .and_then(Value::as_str)
            .map(str::to_string),
        Some("resource_link") => {
            let uri = content
                .get("uri")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let name = content.get("name").and_then(Value::as_str).unwrap_or(uri);
            Some(format!("[{name}]({uri})"))
        }
        Some("resource") => content
            .pointer("/resource/text")
            .and_then(Value::as_str)
            .map(str::to_string),
        Some("image") => Some("[image]".to_string()),
        Some("audio") => Some("[audio]".to_string()),
        _ => None,
    }
}

impl Turn<'_> {
    pub(super) fn append_text(&mut self, text: &str) -> bool {
        if self.text.len().saturating_add(text.len()) > MAX_RESPONSE_BYTES {
            return false;
        }
        self.text.push_str(text);
        true
    }

    pub(super) fn on_update(&mut self, params: &Value) {
        let Some(update) = params.get("update") else {
            return;
        };
        let kind = update
            .get("sessionUpdate")
            .and_then(Value::as_str)
            .unwrap_or_default();
        // The command list describes the session, not its replayed history.
        if kind == "available_commands_update" {
            crate::discovery::report_commands(
                &self.request.provider,
                crate::discovery::parse_commands(update.get("availableCommands")),
            );
            return;
        }
        // Children are registered during a replay too: their live updates follow it.
        if kind == "subagent_update" {
            self.child_update(params.get("sessionId"), update);
            return;
        }
        if self.replaying {
            return;
        }
        let scoped;
        let update = match self.child_of(params) {
            Some(child) => match self.child_session_update(&child, kind, update) {
                Some(rewritten) => {
                    scoped = rewritten;
                    &scoped
                }
                None => return,
            },
            None => update,
        };
        if self.subagent_update(kind, update) {
            return;
        }
        match kind {
            "agent_message_chunk" => {
                if let Some(text) = update.get("content").and_then(content_text)
                    && !text.is_empty()
                    && self.append_text(&text)
                {
                    self.emit(ChatEvent::Delta(text));
                }
            }
            "agent_thought_chunk" => {
                if let Some(text) = update.get("content").and_then(content_text)
                    && !text.is_empty()
                {
                    self.emit(ChatEvent::Thought(text));
                }
            }
            "tool_call" => self.tool_call(update, false),
            "tool_call_update" => self.tool_call(update, true),
            "plan" => self.plan(update),
            "usage_update" => {
                if let Some(size) = update.get("size").and_then(Value::as_u64) {
                    self.report_window(size);
                }
                if let Some(cost) = update.get("cost")
                    && cost.get("currency").and_then(Value::as_str) == Some("USD")
                    && let Some(amount) = cost.get("amount").and_then(Value::as_f64)
                {
                    self.cost = Some(amount);
                    self.priced = true;
                }
            }
            "current_mode_update" => {
                if let Some(mode) = update.get("currentModeId").and_then(Value::as_str) {
                    self.emit(ChatEvent::Status(format!("{} mode: {mode}", self.label)));
                    self.hold_asking_mode(mode);
                }
            }
            "notice" => self.notice(update),
            "compaction_update" => self.compaction(update),
            "compaction_summary_chunk" => self.compaction_chunk(update),
            "plan_update" => self.plan_update(update),
            "plan_removed" => self.plan_removed(update),
            "session_message" | "session_message_chunk" => self.child_report(kind, update),
            _ => {}
        }
    }

    /// Remember the window under the requested model, and under the id it stands for.
    pub(super) fn report_window(&self, tokens: u64) {
        let provider = &self.request.provider;
        crate::discovery::report_context_window(provider, &self.request.model, tokens);
        if self.request.model == "default"
            && let Some(current) = self
                .session_info
                .pointer("/models/currentModelId")
                .and_then(Value::as_str)
        {
            crate::discovery::report_context_window(provider, current, tokens);
        }
    }

    pub(super) fn plan(&mut self, update: &Value) {
        if let Some(entries) = update.get("entries").and_then(Value::as_array) {
            self.checklist(String::new(), entries);
        }
    }

    /// Show a checklist as the plan row `id`.
    pub(super) fn checklist(&mut self, id: String, entries: &[Value]) {
        let mut lines = Vec::new();
        let mut done = 0usize;
        for entry in entries {
            let content = entry
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let status = entry
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("pending");
            let mark = match status {
                "completed" => {
                    done += 1;
                    "[x]"
                }
                "in_progress" => "[~]",
                _ => "[ ]",
            };
            lines.push(format!("{mark} {content}"));
        }
        let status = if done == entries.len() && !entries.is_empty() {
            ToolStatus::Done
        } else {
            ToolStatus::Running
        };
        self.plan_row(id, status, &lines.join("\n"));
    }

    pub(super) fn plan_row(&mut self, id: String, status: ToolStatus, text: &str) {
        self.emit(ChatEvent::Tool(ToolActivity {
            id,
            parent: String::new(),
            name: "plan".to_string(),
            detail: "Agent plan".to_string(),
            status,
            result: truncate_chars(text, RESULT_CHARS),
        }));
    }

    pub(super) fn rel_path(&self, path: &Path) -> String {
        let root = lumen_common::paths::canonicalize(&self.request.cwd)
            .unwrap_or_else(|_| self.request.cwd.clone());
        path.strip_prefix(&root)
            .or_else(|_| path.strip_prefix(&self.request.cwd))
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/")
    }

    pub(super) fn tool_call(&mut self, update: &Value, is_update: bool) {
        let Some(id) = update.get("toolCallId").and_then(Value::as_str) else {
            return;
        };
        let kind_field = update.get("kind").and_then(Value::as_str);
        let title = update
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !self.tools.contains_key(id) {
            if self.tools.len() >= MAX_TRACKED_TOOLS {
                return;
            }
            let kind = kind_field.unwrap_or("other").to_string();
            let mut detail = title.to_string();
            if detail.is_empty()
                && let Some(command) = update.pointer("/rawInput/command").and_then(Value::as_str)
            {
                detail = command.to_string();
            }
            let mut name = tool_name(&kind, update.get("name").and_then(Value::as_str));
            if subagents::spawns(update) {
                name = "Agent".to_string();
                if let Some(task) = subagents::task_of(update) {
                    detail = task.to_string();
                }
            }
            self.tools.insert(
                id.to_string(),
                ToolNote {
                    name,
                    parent: subagents::parent_of(update).to_string(),
                    detail: truncate_chars(&detail, DETAIL_TEXT_CHARS),
                    kind,
                    result: String::new(),
                    input: Value::Null,
                    files: Vec::new(),
                },
            );
        }
        if let Some(note) = self.tools.get_mut(id) {
            if let Some(input) = update.get("rawInput").filter(|input| !input.is_null()) {
                note.input = input.clone();
            }
            for file in call_files(update) {
                if !note.files.contains(&file) {
                    note.files.push(file);
                }
            }
        }
        let status = update
            .get("status")
            .and_then(Value::as_str)
            .map_or(ToolStatus::Running, status_of);
        let mut result = String::new();
        if let Some(items) = update.get("content").and_then(Value::as_array) {
            result = self.render_content(items, status != ToolStatus::Running);
            if status == ToolStatus::Done {
                self.record_diffs(items);
            }
        }
        if result.is_empty()
            && status != ToolStatus::Running
            && let Some(raw) = update.get("rawOutput")
        {
            result = match raw {
                Value::String(text) => text.clone(),
                Value::Null => String::new(),
                other => other.to_string(),
            };
        }
        let _ = is_update;
        let Some(note) = self.tools.get_mut(id) else {
            return;
        };
        if !result.is_empty() {
            note.result = truncate_chars(&result, RESULT_CHARS);
        }
        let activity = ToolActivity {
            id: id.to_string(),
            parent: note.parent.clone(),
            name: note.name.clone(),
            detail: note.detail.clone(),
            status,
            result: note.result.clone(),
        };
        // The update that ends the call is the one that names the status.
        let ended = update.get("status").is_some() && status != ToolStatus::Running;
        if ended {
            self.settle_agent_call(id, update, status == ToolStatus::Error);
        }
        self.emit(ChatEvent::Tool(activity));
    }

    /// The post-tool checks of a call the agent ran itself. Terminals are checked when they end.
    pub(super) fn settle_agent_call(&mut self, id: &str, update: &Value, failed: bool) {
        let Some(note) = self.tools.get(id) else {
            return;
        };
        let command = raw_command(&note.input);
        let changes = matches!(note.kind.as_str(), "edit" | "delete" | "move" | "execute");
        let terminal = update
            .get("content")
            .and_then(Value::as_array)
            .is_some_and(|items| items.iter().any(|item| item["type"] == "terminal"));
        if self.history || !changes || terminal {
            return;
        }
        // The agent did not ask, so no pre-tool gate saw this call.
        if self.screens && !failed && !self.asked_calls.contains(id) {
            let warning = format!(
                "{} ran `{}` without asking, so it could not be checked first",
                self.label,
                truncate_chars(&note.detail, 160)
            );
            self.pipeline.defer(warning.clone());
            self.emit(ChatEvent::Status(warning));
        }
        let Some(note) = self.tools.get(id) else {
            return;
        };
        let name = gate_name(&note.kind, command.as_deref(), &note.name);
        let root = self.gate_root(note.files.first());
        let call = ExternalCall::new(
            &root,
            name,
            &note.files,
            command.as_deref(),
            &note.detail,
            note.input.clone(),
        )
        .subagent(!note.parent.is_empty());
        let result = note.result.clone();
        self.settle(&call, &root, &result, failed);
    }

    pub(super) fn settle(&mut self, call: &ExternalCall, root: &Path, result: &str, failed: bool) {
        let report = self.pipeline.settle(
            &call.call(&self.request.provider, root),
            &Outcome { result, failed },
        );
        if let Some(checks) = report.checks {
            self.pipeline.defer(checks);
        }
    }

    pub(super) fn settle_terminal(&mut self, terminal: &str, code: Option<i32>) {
        let Some(line) = self.commands.remove(terminal) else {
            return;
        };
        let output = self
            .terminals
            .output(terminal)
            .ok()
            .and_then(|output| output["output"].as_str().map(str::to_string))
            .unwrap_or_default();
        let root = self.gate_root(None);
        let call = ExternalCall::new(
            &root,
            "run_command",
            &[],
            Some(&line),
            &line,
            json!({"command": line}),
        );
        self.settle(&call, &root, &output, code != Some(0));
    }

    /// The folder whose gate hooks apply to a call on `file`.
    pub(super) fn gate_root(&self, file: Option<&String>) -> PathBuf {
        let root = file.map_or_else(|| self.request.cwd.clone(), |file| self.root_for(file));
        lumen_common::paths::canonicalize(&root).unwrap_or(root)
    }

    pub(super) fn render_content(&mut self, items: &[Value], finished: bool) -> String {
        let mut out = String::new();
        for item in items {
            match item.get("type").and_then(Value::as_str) {
                Some("content") => {
                    if let Some(text) = item.get("content").and_then(content_text) {
                        out.push_str(&text);
                        out.push('\n');
                    }
                }
                Some("diff") => {
                    let path = item.get("path").and_then(Value::as_str).unwrap_or_default();
                    let old = item.get("oldText").and_then(Value::as_str);
                    let new = item
                        .get("newText")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let preview = crate::native::text_diff_preview(path, old, Some(new));
                    let (added, removed) = preview
                        .files
                        .first()
                        .map_or((0, 0), |file| (file.added, file.removed));
                    out.push_str(&format!("{path} (+{added} -{removed})\n"));
                }
                Some("terminal") if finished => {
                    if let Some(id) = item.get("terminalId").and_then(Value::as_str)
                        && let Ok(output) = self.terminals.output(id)
                        && let Some(text) = output.get("output").and_then(Value::as_str)
                    {
                        out.push_str(text);
                    }
                }
                _ => {}
            }
        }
        out.trim_end().to_string()
    }

    /// Completed edit calls that carry diffs become checkpointable file changes, except paths
    /// this client already wrote through `fs/write_text_file`.
    pub(super) fn record_diffs(&mut self, items: &[Value]) {
        let mut files: Vec<(PathBuf, Vec<Edit<'_>>)> = Vec::new();
        for item in items {
            if item.get("type").and_then(Value::as_str) != Some("diff") {
                continue;
            }
            let (Some(path), Some(new)) = (
                item.get("path").and_then(Value::as_str),
                item.get("newText").and_then(Value::as_str),
            ) else {
                continue;
            };
            let Ok(full) = acp_host::resolve_in_root(&self.root_for(path), path) else {
                continue;
            };
            if self.written.contains(&full) {
                continue;
            }
            let edit = (item.get("oldText").and_then(Value::as_str), new);
            match files.iter_mut().find(|(known, _)| *known == full) {
                Some((_, edits)) => edits.push(edit),
                None => files.push((full, vec![edit])),
            }
        }
        for (full, edits) in files {
            let disk = std::fs::read(&full)
                .ok()
                .and_then(|bytes| text_encoding::decode(&bytes).ok());
            // The reported texts go into the checkpoint as the file holds them, so that a
            // restore does not change its encoding.
            let encoding = disk.as_ref().map(|(_, encoding)| *encoding);
            let encoding = encoding.unwrap_or_default();
            let (old, new) = whole_file(disk.map(|(text, _)| text), &edits);
            let rel = self.rel_path(&full);
            let preview = crate::native::text_diff_preview(&rel, old.as_deref(), Some(&new));
            let (added, removed) = preview
                .files
                .first()
                .map_or((0, 0), |file| (file.added, file.removed));
            self.emit(ChatEvent::FileChange(FileChange {
                path: rel,
                before: old
                    .map(|old| text_encoding::encode_over(&old, encoding))
                    .into(),
                after: Some(text_encoding::encode_over(&new, encoding)).into(),
                added,
                removed,
                executable: false,
            }));
        }
    }
}

/// The text of a file's bytes, without its byte order mark; `None` when they are not text.
pub(super) fn decoded(bytes: &[u8]) -> Option<String> {
    text_encoding::decode(bytes).ok().map(|(text, _)| text)
}

/// One reported edit: the old text (absent for a new file) and the new one.
pub(super) type Edit<'a> = (Option<&'a str>, &'a str);

/// The whole file before and after `edits`. An agent may report whole files or only the replaced
/// fragments; fragments that each occur exactly once in the file on disk are undone there to
/// rebuild what came before. Anything else is taken as reported.
pub(super) fn whole_file(disk: Option<String>, edits: &[Edit<'_>]) -> (Option<String>, String) {
    let old = edits.first().and_then(|edit| edit.0).map(str::to_owned);
    let new = edits.last().map_or("", |edit| edit.1).to_owned();
    let Some(disk) = disk.filter(|disk| *disk != new) else {
        return (old, new);
    };
    let mut before = disk.clone();
    for (replaced, replacement) in edits.iter().rev() {
        match replaced {
            Some(replaced)
                if !replacement.is_empty() && before.matches(replacement).count() == 1 =>
            {
                before = before.replacen(replacement, replaced, 1);
            }
            _ => return (old, new),
        }
    }
    (Some(before), disk)
}

/// `(optionId, kind)` of the first option whose kind is in `kinds`, tried in order.
pub(super) fn pick(options: &[(String, String)], kinds: &[&str]) -> Option<String> {
    kinds.iter().find_map(|wanted| {
        options
            .iter()
            .find(|(_, kind)| kind == wanted)
            .map(|(id, _)| id.clone())
    })
}

pub(super) fn outcome(option: Option<String>) -> Value {
    match option {
        Some(id) => json!({"outcome": {"outcome": "selected", "optionId": id}}),
        None => json!({"outcome": {"outcome": "cancelled"}}),
    }
}
