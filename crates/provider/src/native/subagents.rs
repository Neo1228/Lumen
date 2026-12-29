//! The subagents of one model message run side by side, up to the request's cap.
//!
//! The thread of the turn schedules them and is the only one that emits events. Each subagent runs
//! on a thread of its own and reports over a channel, so stopping never waits for a network read.
//! Subagents of one batch share [`Shared`]: calls that change something take turns, the user is
//! asked about one call at a time, a rate limit pauses all of them, and a file one subagent changed
//! cannot be overwritten by another that has not read it since.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::{Duration, Instant};

use lumen_common::ToolStatus;
use serde_json::Value;

use crate::config::truncate_chars;
use crate::native::approval::preview_for_call;
use crate::native::context::head_tail;
use crate::native::defs::{arg_str, tool_summary};
use crate::native::gate::Gates;
use crate::native::paths::resolve_tool_path;
use crate::types::{
    ApprovalDecision, ApprovalHook, ChatEvent, ChatMessage, ChatRequest, FileChange, HarnessMode,
    Role, SubagentRef, ToolActivity,
};

/// Longest prompt a `task` tool call may pass to a subagent.
const PROMPT_MAX_BYTES: usize = 32 * 1024;
/// Characters of a subagent's report returned to the parent model.
const RESULT_CHARS: usize = 16_000;
/// Characters of a subagent's prompt shown to tell it apart from its siblings.
const LABEL_CHARS: usize = 60;
/// Characters of what a subagent said that are kept on its row.
const SAID_KEEP_CHARS: usize = 2_000;
/// How often the turn looks for a stop while its subagents work.
const POLL: Duration = Duration::from_millis(25);

/// The row detail and result of a subagent the user stopped.
const STOPPED: &str = "subagent stopped before it finished";

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Take `mutex`, giving up as soon as `stopped` says so.
fn lock_unless<'a>(mutex: &'a Mutex<()>, stopped: impl Fn() -> bool) -> Option<MutexGuard<'a, ()>> {
    loop {
        if stopped() {
            return None;
        }
        match mutex.try_lock() {
            Ok(guard) => return Some(guard),
            Err(TryLockError::Poisoned(poisoned)) => return Some(poisoned.into_inner()),
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(10)),
        }
    }
}

/// What the subagents of one batch share.
#[derive(Default)]
struct Shared {
    /// Held by the one subagent that is changing something.
    changes: Mutex<()>,
    /// Held while one subagent waits for an approval.
    asking: Mutex<()>,
    ledger: Mutex<Ledger>,
    /// No request leaves before this, after a rate limit.
    resume_at: Mutex<Option<Instant>>,
}

#[derive(Default)]
struct FileState {
    /// Changes made to the file by this batch.
    changes: u64,
    /// The number of each subagent's latest change.
    by: HashMap<usize, u64>,
}

/// Who changed which file, and what each subagent has seen of it.
#[derive(Default)]
struct Ledger {
    files: HashMap<String, FileState>,
    /// The change count of a file when a subagent last read or wrote it.
    seen: HashMap<(usize, String), u64>,
}

impl Ledger {
    fn read(&mut self, who: usize, file: String) {
        let changes = self.files.get(&file).map_or(0, |state| state.changes);
        self.seen.insert((who, file), changes);
    }

    /// Another subagent that changed `file` since `who` last saw it.
    fn unseen_by(&self, who: usize, file: &str) -> Option<usize> {
        let seen = self
            .seen
            .get(&(who, file.to_owned()))
            .copied()
            .unwrap_or_default();
        self.files
            .get(file)?
            .by
            .iter()
            .find(|(by, change)| **by != who && **change > seen)
            .map(|(by, _)| *by)
    }

    fn wrote(&mut self, who: usize, file: String) {
        // A command can change a file its subagent never read; that one stays out of date.
        let current = self.unseen_by(who, &file).is_none();
        let state = self.files.entry(file.clone()).or_default();
        state.changes += 1;
        state.by.insert(who, state.changes);
        if current {
            let changes = state.changes;
            self.seen.insert((who, file), changes);
        }
    }
}

/// One spelling per file. The default file systems of macOS and Windows ignore case.
pub(super) fn file_key(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(any(target_os = "macos", windows)) {
        text.to_lowercase()
    } else {
        text.into_owned()
    }
}

/// Every file a patch call writes, as the patch names it. The preview shows only the first
/// ones; rules and protected files have to see all of them.
pub(super) fn written_files(root: &Path, name: &str, args: &Value) -> Vec<String> {
    let Some(preview) = preview_for_call(root, HarnessMode::Full, name, args)
        .ok()
        .flatten()
    else {
        return Vec::new();
    };
    if preview.truncated {
        return super::patch::planned_paths(root, args);
    }
    preview.files.into_iter().map(|file| file.path).collect()
}

/// The files a call is about to change, as far as its arguments tell.
pub(super) fn targets(root: &Path, name: &str, args: &Value) -> Vec<String> {
    let resolve = |path: &str| {
        resolve_tool_path(root, path, true)
            .ok()
            .map(|path| file_key(&path))
    };
    match name {
        "write_file" | "replace_in_file" => arg_str(args, "path")
            .and_then(resolve)
            .into_iter()
            .collect(),
        "apply_patch" | "edit" => written_files(root, name, args)
            .iter()
            .filter_map(|path| resolve(path))
            .collect(),
        _ => Vec::new(),
    }
}

/// One subagent's link to the batch it runs in.
pub(super) struct Sibling {
    shared: Arc<Shared>,
    /// Position in the model message, starting at zero.
    index: usize,
    /// Set to stop this subagent alone; also set once the whole turn is stopped.
    cancel: Arc<AtomicBool>,
    turn_cancel: Arc<AtomicBool>,
}

impl Sibling {
    /// Whether this subagent must end, because it or the whole turn was stopped.
    pub(super) fn stopped(&self) -> bool {
        if self.turn_cancel.load(Ordering::Relaxed) {
            self.cancel.store(true, Ordering::Relaxed);
        }
        self.cancel.load(Ordering::Relaxed)
    }

    /// Remember that the subagent is about to read the file named by `args`.
    pub(super) fn note_read(&self, root: &Path, args: &Value) {
        let Some(path) = arg_str(args, "path") else {
            return;
        };
        if let Ok(path) = resolve_tool_path(root, path, true) {
            lock(&self.shared.ledger).read(self.index, file_key(&path));
        }
    }

    /// Why the call would lose a sibling's change, as the message the model reads.
    pub(super) fn conflict(&self, root: &Path, name: &str, args: &Value) -> Option<String> {
        let files = targets(root, name, args);
        let ledger = lock(&self.shared.ledger);
        files.iter().find_map(|file| {
            let by = ledger.unseen_by(self.index, file)?;
            let shown = arg_str(args, "path").unwrap_or(file);
            Some(format!(
                "{name} refused: subagent #{} changed {shown} after you last read it, and writing \
                 now could lose that change. Read the file again, then redo your edit.",
                by + 1
            ))
        })
    }

    /// Wait until no sibling is changing something. `None` when stopped first.
    pub(super) fn take_turn(&self) -> Option<MutexGuard<'_, ()>> {
        let guard = lock_unless(&self.shared.changes, || self.stopped())?;
        (!self.stopped()).then_some(guard)
    }

    /// Record what a call changed. Call it while holding the turn from [`Self::take_turn`].
    pub(super) fn note_changes(
        &self,
        root: &Path,
        name: &str,
        args: &Value,
        changes: &[FileChange],
    ) {
        let mut files: Vec<String> = changes
            .iter()
            .map(|change| file_key(&root.join(&change.path)))
            .collect();
        files.extend(targets(root, name, args));
        files.sort();
        files.dedup();
        let mut ledger = lock(&self.shared.ledger);
        for file in files {
            ledger.wrote(self.index, file);
        }
    }

    /// Hold every subagent of the batch back for `wait`, after the provider asked to slow down.
    pub(super) fn back_off(&self, wait: Duration) {
        let until = Instant::now() + wait;
        let mut resume_at = lock(&self.shared.resume_at);
        *resume_at = Some(resume_at.map_or(until, |current| current.max(until)));
    }

    /// Sleep out a back-off. False when stopped meanwhile.
    pub(super) fn wait_to_send(&self) -> bool {
        loop {
            if self.stopped() {
                return false;
            }
            let Some(until) = *lock(&self.shared.resume_at) else {
                return true;
            };
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return true;
            }
            std::thread::sleep(left.min(POLL));
        }
    }

    /// The parent's approval hook, asked one subagent at a time and told who is asking.
    fn approval(self: &Arc<Self>, inner: ApprovalHook, who: SubagentRef) -> ApprovalHook {
        let sibling = Arc::clone(self);
        Arc::new(move |mut request| {
            // One question at a time: none is answered unseen or times out behind another.
            let Some(_asking) = lock_unless(&sibling.shared.asking, || sibling.stopped()) else {
                return ApprovalDecision::Deny;
            };
            request.context.subagent = Some(who.clone());
            inner(request)
        })
    }
}

fn role(raw: &str) -> Option<(&'static str, &'static str, bool)> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "scout" => Some((
            "scout",
            "You are Scout, a read-only codebase research subagent. Inspect files and report concise, concrete findings with file paths. Do not edit files or run mutating commands.",
            true,
        )),
        "reviewer" => Some((
            "reviewer",
            "You are Reviewer, a read-only review subagent. Find bugs, regressions, risky assumptions, and missing tests. Return prioritized findings with file paths and minimal fixes.",
            true,
        )),
        "worker" => Some((
            "worker",
            "You are Worker, a focused implementation subagent. Make minimal workspace changes, verify them when possible, and report exact files changed, commands run, and remaining risks.",
            false,
        )),
        "tester" => Some((
            "tester",
            "You are Tester, a verification subagent. Run targeted checks and tests, capture evidence, and report failures or gaps clearly. Avoid unrelated edits.",
            false,
        )),
        _ => None,
    }
}

/// A validated `task` call, ready to start.
struct Job {
    role: &'static str,
    label: String,
    request: ChatRequest,
    /// The turn's own model, set when the subagent starts on a cheaper one: it redoes the task
    /// once if the cheaper model fails.
    escalate_to: Option<String>,
}

/// Turn the arguments of a `task` call into the subagent's own request. The subagent keeps the
/// parent's permission mode (read-only roles are held to Plan) and approval hook.
fn prepare(args: &Value, parent: &ChatRequest, root: &Path, number: usize) -> Result<Job, String> {
    let Some(role_raw) = arg_str(args, "role") else {
        return Err("task requires a role (scout, reviewer, worker, or tester)".to_string());
    };
    let Some((role, role_prompt, read_only)) = role(role_raw) else {
        return Err(format!(
            "unknown task role '{role_raw}': use scout, reviewer, worker, or tester"
        ));
    };
    let Some(prompt) = arg_str(args, "prompt").filter(|prompt| !prompt.trim().is_empty()) else {
        return Err("task requires a non-empty prompt".to_string());
    };
    if prompt.len() > PROMPT_MAX_BYTES {
        return Err(format!("task prompt exceeds {PROMPT_MAX_BYTES} bytes"));
    }
    let mut request = parent.clone();
    if read_only {
        request.mode = HarnessMode::Plan;
    }
    request.mcp_servers = Vec::new();
    request.agent_session = None;
    request.budget = crate::TokenBudget {
        own: parent.budget.subagent,
        ..Default::default()
    };
    // Exploration only reads, so a failed cheap attempt leaves nothing behind to undo.
    let mut escalate_to = None;
    let cheap = super::routing::current().explore_model;
    if role == "scout" && !cheap.is_empty() && cheap != parent.model {
        request.model = cheap;
        escalate_to = Some(parent.model.clone());
    }
    request.system = if parent.system.trim().is_empty() {
        format!("{role_prompt} Working directory: {}", root.display())
    } else {
        format!("{role_prompt}\n\n{}", parent.system)
    };
    request.messages = vec![ChatMessage {
        role: Role::User,
        content: prompt.to_string(),
        images: Vec::new(),
        rounds: Vec::new(),
    }];
    let line = prompt.split_whitespace().collect::<Vec<_>>().join(" ");
    Ok(Job {
        role,
        label: format!("#{number} {role}: {}", truncate_chars(&line, LABEL_CHARS)),
        request,
        escalate_to,
    })
}

/// How a child reaches the model; cloned into its thread.
#[derive(Clone)]
pub(super) struct Transport {
    pub(super) agent: ureq::Agent,
    pub(super) base: String,
    pub(super) key: String,
}

/// One `task` call of the model message.
pub(super) struct TaskCall {
    /// The id of the call's row; its subagent's rows are listed under it.
    pub(super) row_id: String,
    pub(super) args: Result<Value, String>,
}

/// What the parent model reads for one `task` call.
pub(super) struct TaskResult {
    pub(super) text: String,
    pub(super) failed: bool,
}

enum Report {
    Event(usize, ChatEvent),
    Finished(usize, Result<String, String>),
}

/// Tokens and cost of one subagent so far.
#[derive(Default)]
struct Spent {
    input: u64,
    output: u64,
    cost: f64,
}

/// The turn's view of one running subagent.
struct Running {
    row_id: String,
    detail: String,
    /// Provider and model, to price usage the server reports without a cost.
    priced_as: (String, String),
    cancel: Arc<AtomicBool>,
    spent: Spent,
    /// Cache-write tokens of its next usage report, held so that the two are sent together.
    cache_write: u64,
    /// Text of the message the subagent is writing.
    said: String,
    messages: usize,
    /// Its calls that have not reported an end.
    open: Vec<ToolActivity>,
}

fn row(id: String, parent: &str, name: &str, detail: String, status: ToolStatus) -> ToolActivity {
    ToolActivity {
        id,
        parent: parent.to_owned(),
        name: name.to_owned(),
        detail,
        status,
        result: String::new(),
    }
}

impl Running {
    /// The row of the message being written, when there is one.
    fn said_row(&self, status: ToolStatus) -> Option<ToolActivity> {
        let text = self.said.trim();
        if text.is_empty() {
            return None;
        }
        let line = text.lines().last().unwrap_or_default();
        let mut said = row(
            format!("{}/say{}", self.row_id, self.messages),
            &self.row_id,
            crate::SUBAGENT_MESSAGE,
            truncate_chars(line, 160),
            status,
        );
        said.result = head_tail(text, SAID_KEEP_CHARS);
        Some(said)
    }

    fn end_message(&mut self, emit: &mut dyn FnMut(ChatEvent)) {
        if let Some(said) = self.said_row(ToolStatus::Done) {
            emit(ChatEvent::Tool(said));
            self.messages += 1;
        }
        self.said.clear();
    }

    fn usage_row(&self, status: ToolStatus) -> ToolActivity {
        row(
            format!("{}/usage", self.row_id),
            &self.row_id,
            crate::SUBAGENT_USAGE,
            format!(
                "{} {} {:.6}",
                self.spent.input, self.spent.output, self.spent.cost
            ),
            status,
        )
    }

    /// One event of the subagent, passed on as the turn's own.
    fn forward(&mut self, event: ChatEvent, emit: &mut dyn FnMut(ChatEvent)) {
        match event {
            ChatEvent::Delta(delta) => {
                self.said.push_str(&delta);
                if let Some(said) = self.said_row(ToolStatus::Running) {
                    emit(ChatEvent::Tool(said));
                }
            }
            ChatEvent::Tool(mut tool) => {
                self.end_message(emit);
                tool.id = format!("{}/{}", self.row_id, tool.id);
                tool.parent.clone_from(&self.row_id);
                self.open.retain(|open| open.id != tool.id);
                if tool.status == ToolStatus::Running {
                    self.open.push(tool.clone());
                }
                emit(ChatEvent::Tool(tool));
            }
            event @ (ChatEvent::FileChange(_) | ChatEvent::ResponseHeaders(_)) => emit(event),
            // A subagent's calls are not the model's: its report is the `task` result.
            ChatEvent::ToolRound(_) => {}
            ChatEvent::CacheWrite { tokens } => {
                self.cache_write = self.cache_write.saturating_add(tokens);
            }
            event @ (ChatEvent::Usage { .. } | ChatEvent::RoutedUsage { .. }) => {
                self.add_usage(&event);
                let tokens = std::mem::take(&mut self.cache_write);
                if tokens > 0 {
                    emit(ChatEvent::CacheWrite { tokens });
                }
                emit(event);
                emit(ChatEvent::Tool(self.usage_row(ToolStatus::Running)));
            }
            // The subagent's end arrives as its result; the rest is not the turn's to show.
            _ => {}
        }
    }

    fn add_usage(&mut self, event: &ChatEvent) {
        let (model, input_tokens, output_tokens, cached_input_tokens, cost_usd) = match event {
            ChatEvent::Usage {
                input_tokens,
                output_tokens,
                cached_input_tokens,
                cost_usd,
            } => (
                &self.priced_as.1,
                *input_tokens,
                *output_tokens,
                *cached_input_tokens,
                *cost_usd,
            ),
            ChatEvent::RoutedUsage {
                model,
                input_tokens,
                output_tokens,
                cached_input_tokens,
                cost_usd,
                ..
            } => (
                model,
                *input_tokens,
                *output_tokens,
                *cached_input_tokens,
                *cost_usd,
            ),
            _ => return,
        };
        self.spent.cost += if cost_usd > 0.0 {
            cost_usd
        } else {
            crate::model_table::model_info(&self.priced_as.0, model)
                .pricing
                .cost_usd(input_tokens, cached_input_tokens, output_tokens)
        };
        self.spent.input = self.spent.input.saturating_add(input_tokens);
        self.spent.output = self.spent.output.saturating_add(output_tokens);
    }
}

/// Sends the end of a subagent even when its thread unwinds.
struct Finish {
    index: usize,
    reports: Sender<Report>,
    sent: bool,
}

impl Finish {
    fn send(&mut self, result: Result<String, String>) {
        self.sent = true;
        // Nobody listens once the turn gave up on this subagent.
        let _ = self.reports.send(Report::Finished(self.index, result));
    }
}

impl Drop for Finish {
    fn drop(&mut self) {
        if !self.sent {
            self.send(Err("subagent failed unexpectedly".to_string()));
        }
    }
}

/// Run one subagent to its report, on the turn's model again when a cheaper one failed.
fn run_escalating(
    transport: &Transport,
    mut request: ChatRequest,
    escalate_to: Option<String>,
    sibling: &Sibling,
    gates: &Arc<Gates>,
    reports: &Sender<Report>,
) -> Result<String, String> {
    let routed = escalate_to.is_some();
    let mut spent = 0;
    let first = run_child(
        transport, &request, routed, &mut spent, sibling, gates, reports,
    );
    let (Some(main), Err(failure)) = (escalate_to, &first) else {
        return first;
    };
    // A stop is the user's decision, not a failure of the model.
    if sibling.stopped() {
        return first;
    }
    // The second attempt gets what is left of the subagent's token budget, never a fresh one.
    if request.budget.own > 0 {
        request.budget.own = request.budget.own.saturating_sub(spent);
        if request.budget.own == 0 {
            return first;
        }
    }
    let note = format!(
        "[{} could not finish this ({}); {main} redid it]",
        request.model,
        truncate_chars(failure, 200)
    );
    request.model = main;
    run_child(
        transport, &request, false, &mut spent, sibling, gates, reports,
    )
    .map(|report| format!("{note}\n{report}"))
}

/// One attempt of a subagent. `spent` collects its input plus output tokens; `routed` marks a
/// model other than the turn's, so its usage is reported under its own name.
fn run_child(
    transport: &Transport,
    request: &ChatRequest,
    routed: bool,
    spent: &mut u64,
    sibling: &Sibling,
    gates: &Arc<Gates>,
    reports: &Sender<Report>,
) -> Result<String, String> {
    let mut text = String::new();
    let mut error: Option<crate::types::Failure> = None;
    let mut capped = false;
    let index = sibling.index;
    let result = super::agent_loop::send_native_depth(
        &transport.agent,
        &transport.base,
        &transport.key,
        request,
        &mut |event| match event {
            ChatEvent::Done { text: done } => text = done,
            ChatEvent::Error(message) => {
                error.get_or_insert(message);
            }
            ChatEvent::Usage {
                input_tokens,
                output_tokens,
                cached_input_tokens,
                cost_usd,
            } => {
                *spent = spent.saturating_add(input_tokens.saturating_add(output_tokens));
                let event = if routed {
                    ChatEvent::RoutedUsage {
                        model: request.model.clone(),
                        purpose: crate::Purpose::Explore,
                        input_tokens,
                        output_tokens,
                        cached_input_tokens,
                        cost_usd,
                    }
                } else {
                    ChatEvent::Usage {
                        input_tokens,
                        output_tokens,
                        cached_input_tokens,
                        cost_usd,
                    }
                };
                let _ = reports.send(Report::Event(index, event));
            }
            event => {
                capped |=
                    matches!(&event, ChatEvent::Tool(tool) if tool.name == crate::SUBAGENT_BUDGET);
                let _ = reports.send(Report::Event(index, event));
            }
        },
        1,
        Some((sibling, gates)),
    );
    if let Err(err) = result {
        return Err(format!("subagent failed: {err}"));
    }
    if let Some(error) = error {
        return Err(format!("subagent failed: {error}"));
    }
    if text.trim().is_empty() {
        return Err(if capped {
            "subagent reached its token budget before it wrote a report".to_string()
        } else {
            "subagent returned an empty report".to_string()
        });
    }
    let report = truncate_chars(&text, RESULT_CHARS);
    Ok(if capped {
        format!("{report}\n[stopped at the token budget; the work may be unfinished]")
    } else {
        report
    })
}

/// The state of one batch on the turn's thread.
struct Batch<'a> {
    request: &'a ChatRequest,
    calls: Vec<TaskCall>,
    running: Vec<Option<Running>>,
    results: Vec<Option<TaskResult>>,
    reports: Receiver<Report>,
}

impl Batch<'_> {
    fn finish(
        &mut self,
        index: usize,
        result: Result<String, String>,
        emit: &mut dyn FnMut(ChatEvent),
    ) {
        let Some(mut child) = self.running.get_mut(index).and_then(Option::take) else {
            return;
        };
        child.end_message(emit);
        for mut open in std::mem::take(&mut child.open) {
            open.status = ToolStatus::Error;
            open.result = STOPPED.to_string();
            emit(ChatEvent::Tool(open));
        }
        if child.spent.input > 0 || child.spent.output > 0 {
            emit(ChatEvent::Tool(child.usage_row(ToolStatus::Done)));
        }
        let (text, failed) = match result {
            Ok(text) => (text, false),
            Err(text) => (text, true),
        };
        let mut done = row(
            child.row_id.clone(),
            "",
            "task",
            child.detail,
            if failed {
                ToolStatus::Error
            } else {
                ToolStatus::Done
            },
        );
        done.result = super::agent_loop::bounded_tool_result(&text);
        emit(ChatEvent::Tool(done));
        if let Some(slot) = self.results.get_mut(index) {
            *slot = Some(TaskResult { text, failed });
        }
    }

    fn take(&mut self, report: Report, emit: &mut dyn FnMut(ChatEvent)) {
        match report {
            Report::Finished(index, result) => self.finish(index, result, emit),
            Report::Event(index, event) => match self.running.get_mut(index) {
                Some(Some(child)) => child.forward(event, emit),
                // A stopped subagent's last change and spend still count.
                _ => {
                    if matches!(
                        event,
                        ChatEvent::FileChange(_)
                            | ChatEvent::CacheWrite { .. }
                            | ChatEvent::Usage { .. }
                            | ChatEvent::RoutedUsage { .. }
                    ) {
                        emit(event);
                    }
                }
            },
        }
    }

    fn stop(&mut self, index: usize, emit: &mut dyn FnMut(ChatEvent)) {
        if let Some(Some(child)) = self.running.get(index) {
            child.cancel.store(true, Ordering::Relaxed);
            self.finish(index, Err(STOPPED.to_string()), emit);
        }
    }

    fn stop_requested(&mut self, emit: &mut dyn FnMut(ChatEvent)) {
        let Some(session) = &self.request.agent_session else {
            return;
        };
        for call in session.take_stops() {
            let index = self
                .running
                .iter()
                .position(|child| child.as_ref().is_some_and(|child| child.row_id == call));
            if let Some(index) = index {
                self.stop(index, emit);
            }
        }
    }
}

/// Run every `task` call of a model message, `cap` at a time, and return the results in call order.
pub(super) fn run_batch(
    calls: Vec<TaskCall>,
    request: &ChatRequest,
    root: &Path,
    transport: &Transport,
    gates: &Arc<Gates>,
    emit: &mut dyn FnMut(ChatEvent),
) -> Vec<TaskResult> {
    let cap = match request.budget.parallel {
        0 => crate::SUBAGENT_PARALLEL_DEFAULT,
        wanted => wanted.min(crate::SUBAGENT_PARALLEL_MAX),
    };
    let shared = Arc::new(Shared::default());
    let (tx, reports) = channel();
    let count = calls.len();
    let mut batch = Batch {
        request,
        calls,
        running: (0..count).map(|_| None).collect(),
        results: (0..count).map(|_| None).collect(),
        reports,
    };
    let mut next = 0;
    let cancelled = || request.cancel.load(Ordering::Relaxed);
    loop {
        while next < count && !cancelled() && batch.running.iter().flatten().count() < cap {
            start(
                &mut batch,
                next,
                &shared,
                (root, gates),
                transport,
                &tx,
                emit,
            );
            next += 1;
        }
        if cancelled() || batch.running.iter().all(Option::is_none) {
            break;
        }
        match batch.reports.recv_timeout(POLL) {
            Ok(report) => batch.take(report, emit),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        batch.stop_requested(emit);
    }
    for index in 0..count {
        batch.stop(index, emit);
    }
    // A stopped subagent may still be finishing a change; its record must not be lost.
    drop(lock(&shared.changes));
    while let Ok(report) = batch.reports.try_recv() {
        batch.take(report, emit);
    }
    batch
        .results
        .into_iter()
        .map(|result| {
            result.unwrap_or_else(|| TaskResult {
                text: STOPPED.to_string(),
                failed: true,
            })
        })
        .collect()
}

/// Announce call `index` and start its subagent, or answer it right away when it cannot start.
fn start(
    batch: &mut Batch<'_>,
    index: usize,
    shared: &Arc<Shared>,
    (root, gates): (&Path, &Arc<Gates>),
    transport: &Transport,
    reports: &Sender<Report>,
    emit: &mut dyn FnMut(ChatEvent),
) {
    let Some(call) = batch.calls.get(index) else {
        return;
    };
    let row_id = call.row_id.clone();
    let detail = call
        .args
        .as_ref()
        .map(|args| {
            let summary = tool_summary("task", args);
            summary
                .strip_prefix("task ")
                .map_or_else(|| summary.clone(), str::to_owned)
        })
        .unwrap_or_default();
    let job = call
        .args
        .clone()
        .and_then(|args| prepare(&args, batch.request, root, index + 1));
    emit(ChatEvent::Tool(row(
        row_id.clone(),
        "",
        "task",
        detail.clone(),
        ToolStatus::Running,
    )));
    let cancel = Arc::new(AtomicBool::new(false));
    if let Some(slot) = batch.running.get_mut(index) {
        *slot = Some(Running {
            row_id: row_id.clone(),
            detail,
            priced_as: (batch.request.provider.clone(), batch.request.model.clone()),
            cancel: Arc::clone(&cancel),
            spent: Spent::default(),
            cache_write: 0,
            said: String::new(),
            messages: 0,
            open: Vec::new(),
        });
    }
    let started = job.and_then(|job| {
        let sibling = Arc::new(Sibling {
            shared: Arc::clone(shared),
            index,
            cancel: Arc::clone(&cancel),
            turn_cancel: Arc::clone(&batch.request.cancel),
        });
        let escalate_to = job.escalate_to;
        let mut request = job.request;
        request.cancel = cancel;
        request.approval = request.approval.take().map(|hook| {
            sibling.approval(
                hook,
                SubagentRef {
                    call: row_id,
                    label: job.label,
                },
            )
        });
        let (transport, reports) = (transport.clone(), reports.clone());
        let gates = Arc::clone(gates);
        std::thread::Builder::new()
            .name(format!("lumen-{}-{index}", job.role))
            .spawn(super::user_input::carried(
                lumen_common::admin_policy::carried(move || {
                    let mut finish = Finish {
                        index,
                        reports: reports.clone(),
                        sent: false,
                    };
                    finish.send(run_escalating(
                        &transport,
                        request,
                        escalate_to,
                        &sibling,
                        &gates,
                        &reports,
                    ));
                }),
            ))
            .map(|_| ())
            .map_err(|err| format!("subagent failed to start: {err}"))
    });
    if let Err(message) = started {
        batch.finish(index, Err(message), emit);
    }
}
