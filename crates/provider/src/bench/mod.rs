//! Cost per successful task: run a fixed task set through the built-in agent, repeatedly, and
//! report what each success cost, failed runs included.
//!
//! The comparison is only meaningful next to its noise, so the baseline arm always runs twice
//! under two names (an A/A test). Every run starts from a fresh copy of the task's files. A cold
//! run changes the start of the system prompt so the provider's prompt cache cannot match it; a
//! warm run repeats an identical request after one unmeasured priming run. The report shows the
//! cached tokens the provider counted, which tells whether either worked.
//!
//! Runs are isolated: no MCP servers or hooks start, file edits are allowed only inside the run's
//! workspace, and commands are refused unless [`Options::allow_commands`] is set.

mod fake;
mod report;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

pub use fake::serve as serve_fake;
pub use report::{markdown, summarize};

use crate::types::{
    ApprovalDecision, ApprovalHook, ApprovalKind, ChatEvent, ChatMessage, ChatRequest, Effort,
    HarnessMode, Role,
};

/// The tasks used when no task file is given: small edits and one question, checked without
/// running any command.
pub const BUILTIN_TASKS: &str = include_str!("tasks.json");

/// How a task's result is judged. Every check must hold.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Check {
    /// The file contains this text.
    FileContains { path: String, text: String },
    /// The file no longer contains this text.
    FileLacks { path: String, text: String },
    /// The final reply contains this text, ignoring case.
    ReplyContains(String),
    /// This shell command succeeds in the workspace. It may run code the model wrote.
    Command(String),
}

/// One reply of the fake model.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FakeStep {
    Say(String),
    Tool {
        name: String,
        arguments: serde_json::Value,
    },
}

#[derive(Clone, Debug, Deserialize)]
pub struct Task {
    pub id: String,
    pub prompt: String,
    /// Further prompts of the same chat, each sent after the reply to the one before, with the
    /// earlier prompts and replies as history. The checks read the last reply.
    #[serde(default)]
    pub followups: Vec<String>,
    /// Files of the fresh workspace, by relative path.
    #[serde(default)]
    pub files: BTreeMap<String, String>,
    pub checks: Vec<Check>,
    /// What the fake model does, one step per model request.
    #[serde(default)]
    pub fake: Vec<FakeStep>,
    /// The fake model gives up on every n-th run of this task; zero never.
    #[serde(default)]
    pub fake_fails_every: usize,
}

/// A named model setup to measure.
#[derive(Clone, Debug)]
pub struct Arm {
    pub name: String,
    pub model: String,
    /// Cheaper model for exploration subagents.
    pub explore_model: Option<String>,
}

/// US dollars per million tokens.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Price {
    pub input: f64,
    pub cached_input: f64,
    pub output: f64,
}

impl Price {
    fn cost(self, input: u64, cached: u64, output: u64) -> f64 {
        let fresh = input.saturating_sub(cached);
        (fresh as f64 * self.input
            + cached as f64 * self.cached_input
            + output as f64 * self.output)
            / 1_000_000.0
    }
}

/// Whether the provider's prompt cache could help a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Cache {
    Cold,
    Warm,
}

impl Cache {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Cold => "cold",
            Self::Warm => "warm",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Options {
    /// OpenAI-compatible endpoint.
    pub base: String,
    pub key: String,
    /// Catalog provider used to look up prices.
    pub provider: String,
    /// The first arm is the baseline; it also runs a second time for the A/A comparison.
    pub arms: Vec<Arm>,
    pub repeats: usize,
    pub caches: Vec<Cache>,
    pub timeout: Duration,
    pub allow_commands: bool,
    /// Overrides the catalog for every model.
    pub price: Option<Price>,
    /// Stop starting runs once this much was spent, in US dollars; zero means no limit.
    pub max_spend: f64,
    /// Folder for the workspaces.
    pub work_dir: PathBuf,
}

/// One measured (or priming) run.
#[derive(Clone, Debug, Serialize)]
pub struct RunRecord {
    pub arm: String,
    pub task: String,
    pub cache: Cache,
    pub repeat: usize,
    /// A warm cache's first run: paid for, not measured.
    pub priming: bool,
    pub success: bool,
    /// Why it failed.
    pub failure: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_tokens: u64,
    /// `None` when a model's price is unknown.
    pub cost_usd: Option<f64>,
    pub seconds: f64,
}

/// The name of the baseline's second run.
#[must_use]
pub(crate) fn repeat_name(baseline: &str) -> String {
    format!("{baseline} (A/A)")
}

/// Parse a task file and refuse one that reaches outside its workspace.
///
/// # Errors
///
/// When the text is not a task list, a task has no checks, ids repeat or a path is not a plain
/// relative path.
pub fn parse_tasks(text: &str) -> Result<Vec<Task>, String> {
    let tasks: Vec<Task> =
        serde_json::from_str(text).map_err(|err| format!("invalid task file: {err}"))?;
    let mut ids = std::collections::HashSet::new();
    for task in &tasks {
        let plain = |id: &str| {
            !id.is_empty()
                && id
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
        };
        if !plain(&task.id) || !ids.insert(task.id.as_str()) {
            return Err(format!(
                "task id '{}' is empty, unusual or repeated",
                task.id
            ));
        }
        if task.checks.is_empty() {
            return Err(format!("task '{}' has no checks", task.id));
        }
        let paths = task
            .files
            .keys()
            .chain(task.checks.iter().filter_map(|check| match check {
                Check::FileContains { path, .. } | Check::FileLacks { path, .. } => Some(path),
                Check::ReplyContains(_) | Check::Command(_) => None,
            }));
        for path in paths {
            let inside = Path::new(path)
                .components()
                .all(|part| matches!(part, Component::Normal(_)));
            if path.is_empty() || !inside {
                return Err(format!(
                    "task '{}': '{path}' is not a relative path",
                    task.id
                ));
            }
        }
    }
    if tasks.is_empty() {
        return Err("the task file holds no tasks".to_owned());
    }
    Ok(tasks)
}

/// Edits are allowed, commands only when asked for, everything else refused.
fn approval(allow_commands: bool) -> ApprovalHook {
    Arc::new(move |asked| {
        let allowed = asked.kind == ApprovalKind::Tool
            && !asked.context.explicit
            && match asked.tool.as_str() {
                "write_file" | "replace_in_file" | "apply_patch" | "edit" | "task" => true,
                "run_command" => allow_commands,
                _ => false,
            };
        if allowed {
            ApprovalDecision::Approve
        } else {
            ApprovalDecision::Deny
        }
    })
}

fn fresh_workspace(dir: &Path, task: &Task) -> std::io::Result<()> {
    if dir.exists() {
        std::fs::remove_dir_all(dir)?;
    }
    std::fs::create_dir_all(dir)?;
    for (path, content) in &task.files {
        let path = dir.join(path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, content)?;
    }
    Ok(())
}

/// What one turn reported.
#[derive(Default)]
struct Observed {
    reply: String,
    error: Option<String>,
    input: u64,
    output: u64,
    cached: u64,
    cost: f64,
    unpriced: bool,
}

impl Observed {
    /// The chat after one more turn: its reply, and what both cost.
    fn then(self, next: Self) -> Self {
        Self {
            reply: next.reply,
            error: next.error,
            input: self.input + next.input,
            output: self.output + next.output,
            cached: self.cached + next.cached,
            cost: self.cost + next.cost,
            unpriced: self.unpriced || next.unpriced,
        }
    }

    fn add(&mut self, options: &Options, model: &str, usage: (u64, u64, u64, f64)) {
        let (input, output, cached, reported) = usage;
        self.input += input;
        self.output += output;
        self.cached += cached;
        if reported > 0.0 {
            self.cost += reported;
            return;
        }
        let catalog = || {
            let pricing = crate::model_table::model_info(&options.provider, model).pricing;
            let cost = pricing.cost_usd(input, cached, output);
            (cost > 0.0).then_some(cost)
        };
        match options
            .price
            .map(|price| price.cost(input, cached, output))
            .or_else(catalog)
        {
            Some(cost) => self.cost += cost,
            None => self.unpriced |= input > 0 || output > 0,
        }
    }
}

fn turn(options: &Options, arm: &Arm, request: ChatRequest) -> Observed {
    let (tx, rx) = channel();
    let cancel = Arc::clone(&request.cancel);
    let (base, key) = (options.base.clone(), options.key.clone());
    let routing = crate::Routing {
        explore_model: arm.explore_model.clone().unwrap_or_default(),
        isolated: true,
    };
    let worker = std::thread::spawn(move || {
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(20)))
            .build()
            .new_agent();
        crate::routing::scope(routing, || {
            let _ = crate::native::send_native(&agent, &base, &key, &request, &mut |event| {
                let _ = tx.send(event);
            });
        });
    });
    let deadline = Instant::now() + options.timeout;
    let mut seen = Observed::default();
    let mut timed_out = false;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() && !timed_out {
            timed_out = true;
            cancel.store(true, Ordering::SeqCst);
        }
        let wait = if timed_out {
            Duration::from_millis(200)
        } else {
            left
        };
        match rx.recv_timeout(wait) {
            Ok(ChatEvent::Done { text }) => seen.reply = text,
            Ok(ChatEvent::Error(failure)) => seen.error = Some(failure.message),
            Ok(ChatEvent::Usage {
                input_tokens,
                output_tokens,
                cached_input_tokens,
                cost_usd,
            }) => seen.add(
                options,
                &arm.model,
                (input_tokens, output_tokens, cached_input_tokens, cost_usd),
            ),
            Ok(ChatEvent::RoutedUsage {
                model,
                input_tokens,
                output_tokens,
                cached_input_tokens,
                cost_usd,
                ..
            }) => seen.add(
                options,
                &model,
                (input_tokens, output_tokens, cached_input_tokens, cost_usd),
            ),
            Ok(_) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    if worker.join().is_err() {
        seen.error = Some("the agent thread failed".to_owned());
    }
    if timed_out {
        seen.error = Some(format!("timed out after {} s", options.timeout.as_secs()));
    }
    seen
}

/// The first check that does not hold.
fn failed_check(options: &Options, task: &Task, dir: &Path, reply: &str) -> Option<String> {
    // lossy-read: a bench check.
    let read = |path: &str| std::fs::read_to_string(dir.join(path)).unwrap_or_default();
    task.checks.iter().find_map(|check| match check {
        Check::FileContains { path, text } => (!read(path).contains(text))
            .then(|| format!("{path} does not contain the expected text")),
        Check::FileLacks { path, text } => read(path)
            .contains(text)
            .then(|| format!("{path} still contains the old text")),
        Check::ReplyContains(text) => (!reply.to_lowercase().contains(&text.to_lowercase()))
            .then(|| "the reply lacks the expected answer".to_owned()),
        Check::Command(_) if !options.allow_commands => {
            Some("a command check needs --allow-commands".to_owned())
        }
        Check::Command(command) => {
            match crate::native::run_shell_bounded(dir, command, options.timeout) {
                Ok((Some(0), _, _)) => None,
                Ok((code, _, _)) => Some(format!("check command ended with {code:?}")),
                Err(err) => Some(err),
            }
        }
    })
}

struct Job<'a> {
    arm: &'a Arm,
    name: &'a str,
    task: &'a Task,
    cache: Cache,
    repeat: usize,
    priming: bool,
}

fn run_one(options: &Options, job: &Job<'_>, nonce: u64) -> Result<RunRecord, String> {
    let dir = options.work_dir.join(&job.task.id);
    fresh_workspace(&dir, job.task).map_err(|err| format!("workspace: {err}"))?;
    let mut system = String::new();
    if job.cache == Cache::Cold {
        system.push_str(&format!("Session {nonce}.\n"));
    }
    system.push_str(&format!(
        "You are a coding agent. Working directory: {}. Do the task with the fewest steps, then \
         answer briefly.",
        dir.display()
    ));
    let user = |content: &str| ChatMessage {
        role: Role::User,
        content: content.to_owned(),
        images: Vec::new(),
        rounds: Vec::new(),
    };
    let mut request = ChatRequest {
        provider: options.provider.clone(),
        model: job.arm.model.clone(),
        effort: Effort::Medium,
        mode: HarnessMode::AcceptEdits,
        cwd: dir.clone(),
        extra_roots: Vec::new(),
        system,
        messages: vec![user(&job.task.prompt)],
        cancel: Arc::new(AtomicBool::new(false)),
        approval: Some(approval(options.allow_commands)),
        agent_session: None,
        diagnostics: None,
        mcp_servers: Vec::new(),
        budget: Default::default(),
        side: false,
        env: Default::default(),
    };
    let started = Instant::now();
    let mut seen = turn(options, job.arm, request.clone());
    for followup in &job.task.followups {
        if seen.error.is_some() {
            break;
        }
        request.messages.push(ChatMessage {
            role: Role::Assistant,
            content: seen.reply.clone(),
            images: Vec::new(),
            rounds: Vec::new(),
        });
        request.messages.push(user(followup));
        request.cancel = Arc::new(AtomicBool::new(false));
        seen = seen.then(turn(options, job.arm, request.clone()));
    }
    let seconds = started.elapsed().as_secs_f64();
    let failure = seen
        .error
        .clone()
        .or_else(|| failed_check(options, job.task, &dir, &seen.reply));
    Ok(RunRecord {
        arm: job.name.to_owned(),
        task: job.task.id.clone(),
        cache: job.cache,
        repeat: job.repeat,
        priming: job.priming,
        success: failure.is_none(),
        failure: failure.unwrap_or_default(),
        input_tokens: seen.input,
        output_tokens: seen.output,
        cached_tokens: seen.cached,
        cost_usd: (!seen.unpriced).then_some(seen.cost),
        seconds,
    })
}

/// Run every task under every arm. Arms alternate order between repeats so that drift in the
/// provider's behaviour does not favour one of them. `progress` sees each run as it ends.
///
/// # Errors
///
/// When there is no arm or a workspace cannot be written. A failing run is a result, not an error.
pub fn run(
    options: &Options,
    tasks: &[Task],
    progress: &mut dyn FnMut(&RunRecord),
) -> Result<Vec<RunRecord>, String> {
    let Some(baseline) = options.arms.first() else {
        return Err("no model to measure".to_owned());
    };
    let repeated = repeat_name(&baseline.name);
    let mut arms: Vec<(&Arm, &str)> = vec![(baseline, &baseline.name), (baseline, &repeated)];
    arms.extend(options.arms[1..].iter().map(|arm| (arm, arm.name.as_str())));
    // Distinct for every run of this invocation and of earlier ones.
    let mut nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos() as u64);
    let mut records = Vec::new();
    let mut spent = 0.0;
    for &cache in &options.caches {
        for repeat in 0..options.repeats.max(1) {
            for task in tasks {
                let mut order = arms.clone();
                order.rotate_left(repeat % arms.len());
                for (arm, name) in order {
                    let passes: &[bool] = if cache == Cache::Warm && repeat == 0 {
                        &[true, false]
                    } else {
                        &[false]
                    };
                    for &priming in passes {
                        if options.max_spend > 0.0 && spent >= options.max_spend {
                            return Ok(records);
                        }
                        nonce = nonce.wrapping_add(1);
                        let job = Job {
                            arm,
                            name,
                            task,
                            cache,
                            repeat,
                            priming,
                        };
                        let record = run_one(options, &job, nonce)?;
                        spent += record.cost_usd.unwrap_or_default();
                        progress(&record);
                        records.push(record);
                    }
                }
            }
        }
    }
    Ok(records)
}
