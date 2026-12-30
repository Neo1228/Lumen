use super::*;

/// The calls of one model message: the sanitized `tool_calls` to echo back in the transcript, and
/// the calls to run. A missing call id becomes `call_<turn>_<index>`.
pub(super) fn collect_calls(tool_calls: &[Value], turn: usize) -> (Vec<Value>, Vec<PendingCall>) {
    let mut sanitized_calls: Vec<Value> = Vec::with_capacity(tool_calls.len());
    let mut pending: Vec<PendingCall> = Vec::new();
    for (index, call) in tool_calls.iter().enumerate() {
        let mut id = call
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if id.is_empty() {
            id = format!("call_{turn}_{index}");
        }
        let name = call
            .pointer("/function/name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let args_value = call
            .pointer("/function/arguments")
            .cloned()
            .unwrap_or_else(|| Value::String("{}".to_string()));
        let args_string = match &args_value {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        sanitized_calls.push(json!({
            "id": id,
            "type": "function",
            "function": {"name": name, "arguments": args_string}
        }));
        pending.push(PendingCall {
            id,
            name,
            args_string,
            args_value,
        });
    }
    (sanitized_calls, pending)
}

/// The arguments as a JSON object, or the message to hand back to the model.
pub(super) fn parse_args(call: &PendingCall) -> Result<Value, ToolError> {
    match &call.args_value {
        Value::String(s) => parse_tool_arguments(s),
        Value::Object(_) => Ok(call.args_value.clone()),
        _ => Err(ToolError::Message(
            "arguments must be a JSON object".to_string(),
        )),
    }
}

/// Per-request context a tool call needs.
pub(super) struct StepContext<'a> {
    pub(super) request: &'a ChatRequest,
    pub(super) root: &'a std::path::Path,
    pub(super) depth: usize,
    /// Set in a subagent: how it shares the workspace and the provider with its siblings.
    pub(super) sibling: Option<&'a Sibling>,
    /// The turn's gates, which its subagents keep.
    pub(super) gates: &'a std::sync::Arc<Gates>,
    /// The tool pipeline of this request: gates, protected files, masking and stop checks.
    pub(super) pipeline: Pipeline,
}

impl StepContext<'_> {
    /// A call as the pipeline sees it. `patched` are the files a patch writes
    /// ([`gate::patched_files`]); other tools name their file in their arguments.
    pub(super) fn tool_call<'c>(
        &self,
        name: &'c str,
        args: &'c Value,
        patched: &'c [String],
        root: &'c std::path::Path,
    ) -> ToolCall<'c> {
        ToolCall {
            agent: gate::BUILTIN_AGENT,
            subagent: self.sibling.is_some(),
            name,
            args,
            paths: patched,
            root,
        }
    }
}

/// Tools that only read, need no approval and do not depend on each other.
pub(super) const PARALLEL_TOOLS: [&str; 7] = [
    "read_file",
    "list_dir",
    "glob",
    "search_files",
    "symbol_map",
    "file_hash",
    "web_fetch",
];

/// Threads used for one batch of read-only calls.
pub(super) const PARALLEL_LIMIT: usize = 8;

pub(super) type Traced = (ToolOutcome, Vec<crate::types::FileChange>);

/// Whether a call shows the model the content of the file it names.
pub(super) fn reads_one_file(name: &str) -> bool {
    matches!(name, "read_file" | "file_hash")
}

/// When every call of a model message only reads, run them side by side. The results come back
/// in call order; an empty vector means the calls run one after another as usual.
pub(super) fn run_reads_together(
    pending: &[PendingCall],
    ctx: &StepContext<'_>,
    turn: usize,
    emit: &mut dyn FnMut(ChatEvent),
) -> Vec<Option<Traced>> {
    // Gate hooks see each call before it runs, so screened turns take them one by one.
    if pending.len() < 2
        || ctx.gates.screens_calls()
        || !pending
            .iter()
            .all(|call| PARALLEL_TOOLS.contains(&call.name.as_str()))
    {
        return Vec::new();
    }
    let parsed: Vec<Option<Value>> = pending.iter().map(|call| parse_args(call).ok()).collect();
    if let Some(sibling) = ctx.sibling {
        for (call, args) in pending.iter().zip(&parsed) {
            if let Some(args) = args.as_ref().filter(|_| reads_one_file(&call.name)) {
                sibling.note_read(ctx.root, args);
            }
        }
    }
    if let (Some(first), Some(Some(args))) = (pending.first(), parsed.first()) {
        emit(ChatEvent::Tool(ToolActivity {
            id: row_id(ctx, turn, 0, &first.name),
            parent: String::new(),
            name: first.name.clone(),
            detail: tool_summary(&first.name, args),
            status: ToolStatus::Running,
            result: String::new(),
        }));
    } else {
        return Vec::new();
    }
    let (primary, request) = (ctx.root, ctx.request);
    let mut results = Vec::with_capacity(pending.len());
    for (calls, args) in pending
        .chunks(PARALLEL_LIMIT)
        .zip(parsed.chunks(PARALLEL_LIMIT))
    {
        std::thread::scope(|threads| {
            // Every call of the chunk is spawned before the first join, so they run in parallel.
            let mut handles = Vec::with_capacity(calls.len());
            for (call, args) in calls.iter().zip(args) {
                handles.push(args.as_ref().map(|args| {
                    threads.spawn(lumen_common::proc::turn_env::carried(
                        lumen_common::admin_policy::carried(move || {
                            super::super::cancel::scope(&request.cancel, || {
                                let root =
                                    root_for_call(primary, &request.extra_roots, &call.name, args)
                                        .unwrap_or(primary);
                                let (outcome, changes) =
                                    execute_tool_traced(root, request.mode, &call.name, args, None);
                                (labelled(primary, root, &call.name, outcome), changes)
                            })
                        }),
                    ))
                }));
            }
            // A call whose arguments did not parse, or whose thread died, runs in order instead.
            results.extend(
                handles
                    .into_iter()
                    .map(|handle| handle.and_then(|handle| handle.join().ok())),
            );
        });
    }
    results
}

/// A finished listing or search in another repository says which folder its paths belong to.
pub(super) fn labelled(
    primary: &std::path::Path,
    root: &std::path::Path,
    name: &str,
    outcome: ToolOutcome,
) -> ToolOutcome {
    match outcome {
        ToolOutcome::Done(text) => ToolOutcome::Done(label_output(primary, root, name, text)),
        other => other,
    }
}

/// The id of a call's row. A subagent's rows need one, to stay apart from its siblings' and from
/// its own repeats; so does a `task` row, which they are listed under. Other rows are matched by
/// name and arguments.
pub(super) fn row_id(ctx: &StepContext<'_>, turn: usize, index: usize, name: &str) -> String {
    if ctx.sibling.is_some() {
        format!("{turn}.{index}")
    } else if name == "task" {
        format!("task-{turn}.{index}")
    } else {
        String::new()
    }
}

/// Run one call (or refuse it) and append the tool message the model reads next.
#[allow(
    clippy::too_many_arguments,
    reason = "the call, its context, the loop's transcript and sink are all explicit"
)]
pub(super) fn run_call(
    call: PendingCall,
    ctx: &StepContext<'_>,
    row_id: &str,
    mcp: &mut crate::mcp::McpManager,
    messages: &mut Vec<Value>,
    emit: &mut dyn FnMut(ChatEvent),
    prefetched: Option<Traced>,
    announced: bool,
) -> bool {
    let PendingCall { id, name, .. } = &call;
    let request = ctx.request;
    let args = match parse_args(&call) {
        Ok(args) => args,
        Err(detail) => {
            let detail = detail.to_string();
            emit(ChatEvent::Tool(ToolActivity {
                id: row_id.to_owned(),
                parent: String::new(),
                name: name.clone(),
                detail: truncate_chars(&call.args_string, 160),
                status: ToolStatus::Error,
                result: bounded_tool_result(&detail),
            }));
            messages.push(json!({"role": "tool", "tool_call_id": id, "content": detail}));
            return true;
        }
    };
    let summary = tool_summary(name, &args);
    if plan_denied(request.mode, name, &args) {
        let detail = plan_denial_detail(name);
        emit(ChatEvent::Tool(ToolActivity {
            id: row_id.to_owned(),
            parent: String::new(),
            name: name.clone(),
            detail: summary,
            status: ToolStatus::Denied,
            result: bounded_tool_result(&detail),
        }));
        messages.push(json!({"role": "tool", "tool_call_id": id, "content": detail}));
        return true;
    }
    if let Some(detail) = Pipeline::forbidden(name, &args) {
        emit(ChatEvent::Tool(ToolActivity {
            id: row_id.to_owned(),
            parent: String::new(),
            name: name.clone(),
            detail: summary,
            status: ToolStatus::Denied,
            result: bounded_tool_result(&detail),
        }));
        messages.push(json!({"role": "tool", "tool_call_id": id, "content": detail}));
        return true;
    }
    // The folder this call works in: the working directory or another chosen repository.
    let root = match root_for_call(ctx.root, &request.extra_roots, name, &args) {
        Ok(root) => root,
        Err(detail) => {
            let detail = detail.to_string();
            emit(ChatEvent::Tool(ToolActivity {
                id: row_id.to_owned(),
                parent: String::new(),
                name: name.clone(),
                detail: summary,
                status: ToolStatus::Error,
                result: bounded_tool_result(&detail),
            }));
            messages.push(json!({"role": "tool", "tool_call_id": id, "content": detail}));
            return true;
        }
    };
    let patched = gate::patched_files(ctx.gates, root, name, &args);
    let tool = ctx.tool_call(name, &args, &patched, root);
    let required = match gate::screened(ctx.pipeline.admit(&tool)) {
        Ok(required) => required,
        Err(detail) => {
            emit(ChatEvent::Tool(ToolActivity {
                id: row_id.to_owned(),
                parent: String::new(),
                name: name.clone(),
                detail: summary,
                status: ToolStatus::Denied,
                result: bounded_tool_result(&detail),
            }));
            messages.push(json!({"role": "tool", "tool_call_id": id, "content": detail}));
            return true;
        }
    };
    // What changes the workspace, the desktop or the browser; siblings take turns at these.
    let changes_something = requires_approval(name, &args) || name == "todo";
    let sibling = ctx.sibling.filter(|_| changes_something);
    // Do not ask the user about a write that would be refused anyway.
    if let Some(message) = sibling.and_then(|sibling| sibling.conflict(root, name, &args)) {
        emit(ChatEvent::Tool(ToolActivity {
            id: row_id.to_owned(),
            parent: String::new(),
            name: name.clone(),
            detail: summary,
            status: ToolStatus::Error,
            result: bounded_tool_result(&message),
        }));
        messages.push(json!({"role": "tool", "tool_call_id": id, "content": message}));
        return true;
    }
    let preview =
        if asks_first(request.mode) && requires_approval(name, &args) && request.approval.is_some()
        {
            // A required approval shows the same diff.
            match preview_for_call(root, request.mode, name, &args) {
                Ok(preview) => absolute_preview(ctx.root, root, preview).map(|mut preview| {
                    super::super::user_input::current().scrub_preview(&mut preview);
                    preview
                }),
                Err(message) => {
                    emit(ChatEvent::Tool(ToolActivity {
                        id: row_id.to_owned(),
                        parent: String::new(),
                        name: name.clone(),
                        detail: summary,
                        status: ToolStatus::Error,
                        result: bounded_tool_result(&message),
                    }));
                    messages.push(json!({"role": "tool", "tool_call_id": id, "content": message}));
                    return true;
                }
            }
        } else {
            None
        };
    let gated = required.is_some();
    // A commit or push that would carry a key is for a person to decide, in every mode.
    let required = required.or_else(|| {
        let command = args.get("command")?.as_str()?;
        (name == "run_command")
            .then(|| crate::approval_risk::secret_reason(command, root))
            .flatten()
    });
    let selection = match request_approval(
        request.mode,
        name,
        &args,
        approval_detail(name, &args),
        preview,
        request.approval.as_ref(),
        required,
    ) {
        Ok(selection) => selection,
        Err(detail) => {
            let detail = detail.to_string();
            emit(ChatEvent::Tool(ToolActivity {
                id: row_id.to_owned(),
                parent: String::new(),
                name: name.clone(),
                detail: summary,
                status: ToolStatus::Denied,
                result: bounded_tool_result(&detail),
            }));
            messages.push(json!({"role": "tool", "tool_call_id": id, "content": detail}));
            return true;
        }
    };
    if !announced {
        emit(ChatEvent::Tool(ToolActivity {
            id: row_id.to_owned(),
            parent: String::new(),
            name: name.clone(),
            detail: summary.clone(),
            status: ToolStatus::Running,
            result: String::new(),
        }));
    }
    let mut auto_approved = crate::native::auto_approved_rule(request.mode, name, &args, gated)
        .map(|by| ChatEvent::AutoApproved {
            tool: name.clone(),
            detail: summary.clone(),
            by,
        });
    let mut edited = Vec::new();
    let mut undone = None;
    let (mut result, mut status) = if crate::mcp::runs_on_mcp(name) {
        // Siblings take turns here too: one must not watch the files while another writes them.
        let turn = sibling.map(Sibling::take_turn);
        if matches!(turn, Some(None)) {
            auto_approved = None;
            ("stopped before the tool ran".to_string(), ToolStatus::Error)
        } else {
            let watched = ctx.pipeline.watch(&tool);
            let answer = match super::super::cancel::scope(&request.cancel, || {
                mcp.call_tool_reporting(name, &args, &mut |line| emit(ChatEvent::Status(line)))
            }) {
                Ok(text) => (text, ToolStatus::Done),
                Err(err) => (err.to_string(), ToolStatus::Error),
            };
            undone = watched.settle(&[]);
            answer
        }
    } else if super::super::user_input::is_user_input(name) {
        super::super::user_input::run(name, &args, request)
    } else {
        if let Some(sibling) = ctx.sibling
            && reads_one_file(name)
            && prefetched.is_none()
        {
            sibling.note_read(root, &args);
        }
        let turn = sibling.map(Sibling::take_turn);
        // A sibling may have changed the file while this call waited for approval or its turn.
        let refusal = match &turn {
            Some(None) => Some("stopped before the tool ran".to_string()),
            _ => sibling.and_then(|sibling| sibling.conflict(root, name, &args)),
        };
        if let Some(message) = refusal {
            auto_approved = None;
            (message, ToolStatus::Error)
        } else {
            let watched = ctx.pipeline.watch(&tool);
            let (outcome, mut changes) = prefetched.unwrap_or_else(|| {
                super::super::cancel::scope(&request.cancel, || {
                    let (outcome, changes) =
                        execute_tool_traced(root, request.mode, name, &args, selection.as_deref());
                    (labelled(ctx.root, root, name, outcome), changes)
                })
            });
            let changed: Vec<String> = changes.iter().map(|change| change.path.clone()).collect();
            undone = watched.settle(&changed);
            if let Some(reverted) = &undone {
                changes.retain(|change| {
                    !reverted
                        .paths
                        .iter()
                        .any(|path| path.ends_with(&change.path))
                });
            }
            if let Some(sibling) = sibling
                && (matches!(outcome, ToolOutcome::Done(_)) || !changes.is_empty())
            {
                sibling.note_changes(root, name, &args, &changes);
            }
            edited = edited_files(root, name, &changes);
            absolute_changes(ctx.root, root, &mut changes);
            super::super::user_input::current().scrub_changes(&mut changes);
            // Sent while the turn is held, so changes are recorded in the order they happened.
            for change in changes {
                emit(ChatEvent::FileChange(change));
            }
            match outcome {
                ToolOutcome::Done(text) => (text, ToolStatus::Done),
                ToolOutcome::Denied(text) => (text, ToolStatus::Denied),
                ToolOutcome::Error(text) => (text, ToolStatus::Error),
            }
        }
    };
    if let Some(ran) = auto_approved {
        emit(ran);
    }
    // Everything hooks, the model, the transcript and the logs get from here on.
    let vault = super::super::user_input::current();
    if let Some(report) = post_edit_errors(request.diagnostics.as_ref(), &edited) {
        result.push_str(&report);
    }
    result = vault.scrub(result);
    if let Some(reverted) = undone {
        result.push_str(&reverted.note);
        status = ToolStatus::Error;
    }
    let (shown, image) = super::super::agent_tools::split_image_result(&result);
    let mut shown_result = shown.to_owned();
    let outcome = Outcome {
        result: shown,
        failed: status == ToolStatus::Error,
    };
    if status != ToolStatus::Denied
        && let Some(report) = ctx.pipeline.settle(&tool, &outcome).checks
    {
        shown_result = format!("{shown_result}\n{report}");
    }
    emit(ChatEvent::Tool(ToolActivity {
        id: row_id.to_owned(),
        parent: String::new(),
        name: name.clone(),
        detail: summary,
        status,
        result: bounded_tool_result(&shown_result),
    }));
    let tool_content = match image {
        Some((mime, data)) => json!([
            {"type": "text", "text": shown_result},
            {"type": "image_url", "image_url": {"url": format!("data:{mime};base64,{data}")}}
        ]),
        None => json!(shown_result),
    };
    messages.push(json!({"role": "tool", "tool_call_id": id, "content": tool_content}));
    status == ToolStatus::Error
}
