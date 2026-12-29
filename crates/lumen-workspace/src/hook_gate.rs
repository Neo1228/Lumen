//! Hooks as policy: commands of `.lumen/hooks.json` that may refuse a tool call
//! (`on_pre_tool_use`), report a failed check back to the model (`on_post_tool_use`) or keep a turn
//! from finishing until a check passes (`on_stop`).
//!
//! They run only under the same workspace trust as every other hook. Unlike the notification
//! hooks they fail closed: a blocking hook that crashes or times out refuses, and once gates were
//! trusted, a hook file that changes, disappears or cannot be read refuses every tool call until
//! the user reviews it (`/hooks trust`) or withdraws the trust (`/hooks untrust`).
//!
//! While the command sandbox is on ([`lumen_common::sandbox`]) a gate runs confined to the folder
//! it runs in, and fails when that cannot be enforced. An entry with `"sandbox": false` runs
//! unconfined; like every other line of the file it counts only once the user trusted it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use lumen_common::sandbox::{self, Level};
use lumen_common::trust::{self, Access, Kind};
use serde_json::{Value, json};

use crate::command_binding::{Binding, bind_with};

use crate::hooks::{self, HookOutcome, Script};

/// Runs before a tool call and may deny it or require the user's approval.
pub const PRE_TOOL_EVENT: &str = "on_pre_tool_use";
/// Runs after a tool call and may report a failed check to the model.
pub const POST_TOOL_EVENT: &str = "on_post_tool_use";
/// Runs when the agent wants to finish its turn.
pub const STOP_EVENT: &str = "on_stop";
const GATE_EVENTS: [&str; 3] = [PRE_TOOL_EVENT, POST_TOOL_EVENT, STOP_EVENT];

/// Which workspaces have trusted gates, in the data directory.
pub const GATE_STORE: &str = "hook-gates.json";
/// Second copy of [`GATE_STORE`], so one damaged file forgets nothing.
pub const GATE_STORE_BACKUP: &str = "hook-gates.backup.json";
const GATE_STORE_LOCK: &str = "hook-gates.lock";
const GATE_STORE_WAIT: Duration = Duration::from_secs(5);

const TOOL_HOOK_TIMEOUT: Duration = Duration::from_secs(30);
const STOP_HOOK_TIMEOUT: Duration = Duration::from_secs(300);
const DEFAULT_STOP_RETRIES: u64 = 3;
const MAX_STOP_RETRIES: u64 = 10;
/// Lines of a failed check handed to the model: errors usually sit at the end.
const REPORT_LINES: usize = 40;
const RESULT_CHARS: usize = 8_000;

/// What the gates say about a call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// No objection; the permission mode still applies.
    Allow,
    /// The user has to approve this call themselves.
    Ask(String),
    Deny(String),
}

/// A tool call as the hooks see it.
#[derive(Clone, Copy, Debug)]
pub struct GateCall<'a> {
    pub tool: &'a str,
    pub arguments: &'a Value,
    /// `lumen` for the built-in agent, else the provider id.
    pub agent: &'a str,
    pub subagent: bool,
}

/// A check that does not pass yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StopFailure {
    pub message: String,
    /// How often the turn is sent back before it fails.
    pub retries: u32,
}

#[derive(Clone, Debug)]
struct Gate {
    event: &'static str,
    command: String,
    timeout: Duration,
    /// Tool names or `prefix*` patterns; empty matches every tool.
    tools: Vec<String>,
    retries: u32,
    /// `false` opts this command out of the command sandbox.
    sandboxed: bool,
    /// The scripts a pre-tool command ran when the gates were read.
    pinned: Option<Pinned>,
}

/// The content of the scripts of one command, so a rewritten script is not believed.
#[derive(Clone, Debug)]
struct Pinned {
    binding: Binding,
    /// Per script, how often Lumen or the user's approval had written it.
    generations: Vec<(PathBuf, u64)>,
}

impl Pinned {
    fn of(workspace: &Path, command: &str) -> Option<Self> {
        let binding = bind_with(workspace, command, &[])?;
        let generations = binding
            .files
            .iter()
            .map(|file| {
                let path = workspace.join(&file.path);
                let generation = lumen_common::guarded::generation(&path);
                (path, generation)
            })
            .collect();
        Some(Self {
            binding,
            generations,
        })
    }

    /// The script that changed behind Lumen's back since the gates were read.
    fn changed(&self, workspace: &Path, command: &str) -> Option<String> {
        let now = bind_with(workspace, command, &[]).unwrap_or_default();
        self.binding
            .files
            .iter()
            .find(|file| {
                let path = workspace.join(&file.path);
                !now.files.contains(file)
                    && self.generations.iter().any(|(known, generation)| {
                        *known == path && lumen_common::guarded::generation(known) == *generation
                    })
            })
            .map(|file| file.path.clone())
    }
}

/// The gates of one workspace, read once so a turn keeps the rules it started with.
#[derive(Clone, Debug, Default)]
pub struct HookGate {
    workspace: PathBuf,
    gates: Vec<Gate>,
    /// Why the trusted gates cannot be applied; every call is refused.
    broken: Option<String>,
    /// Where the sandbox level is stored.
    data_dir: PathBuf,
}

fn marker_key(cwd: &Path) -> String {
    lumen_common::paths::canonicalize(cwd)
        .unwrap_or_else(|_| cwd.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

/// One copy of the store; `Ok(None)` when it was never written.
fn read_store(path: &Path) -> Result<Option<serde_json::Map<String, Value>>, ()> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map(Some).map_err(|_damage| ()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(()),
    }
}

/// The folders with trusted gates. `Err` when the store exists and neither copy can be read.
fn markers(data_dir: &Path) -> Result<serde_json::Map<String, Value>, ()> {
    let primary = read_store(&data_dir.join(GATE_STORE));
    if let Ok(Some(store)) = primary {
        return Ok(store);
    }
    match (primary, read_store(&data_dir.join(GATE_STORE_BACKUP))) {
        (_, Ok(Some(store))) => Ok(store),
        (Ok(None), Ok(None)) => Ok(serde_json::Map::new()),
        _ => Err(()),
    }
}

/// Whether `cwd` had trusted gates. A damaged memory says yes: it may not open anything.
fn marked(data_dir: &Path, cwd: &Path) -> bool {
    markers(data_dir).map_or(true, |store| store.contains_key(&marker_key(cwd)))
}

/// Remember (or forget) that `cwd` has trusted gates. A store that cannot be read is left alone,
/// which keeps every folder closed until the user deletes it.
pub(crate) fn remember(data_dir: &Path, cwd: &Path, has_gates: bool) {
    let key = marker_key(cwd);
    if markers(data_dir).is_ok_and(|store| store.contains_key(&key) == has_gates) {
        return;
    }
    let Ok(_lock) =
        lumen_common::fslock::lock_file(&data_dir.join(GATE_STORE_LOCK), GATE_STORE_WAIT)
    else {
        return;
    };
    let Ok(mut store) = markers(data_dir) else {
        return;
    };
    if has_gates {
        store.insert(key, Value::Bool(true));
    } else {
        store.remove(&key);
    }
    let text = Value::Object(store).to_string();
    for name in [GATE_STORE, GATE_STORE_BACKUP] {
        let path = data_dir.join(name);
        lumen_common::guarded::wrote(&path);
        // A marker that cannot be saved only loses the fail-closed memory, never adds a
        // permission.
        let _ = lumen_core::fsutil::write_private(&path, &text);
    }
}

/// Whether hook file `text` declares any gate.
pub(crate) fn declares_gates(text: &str) -> bool {
    GATE_EVENTS.iter().any(|event| text.contains(event))
}

fn strings(value: &Value) -> Option<Vec<String>> {
    value
        .as_array()?
        .iter()
        .map(|item| item.as_str().map(str::to_owned))
        .collect()
}

fn parse(text: &str) -> Option<Vec<Gate>> {
    let parsed = hooks::parse_hooks(text)?;
    let mut gates = Vec::new();
    for event in GATE_EVENTS {
        let Some(entries) = parsed.get(event) else {
            continue;
        };
        let default = if event == STOP_EVENT {
            STOP_HOOK_TIMEOUT
        } else {
            TOOL_HOOK_TIMEOUT
        };
        for entry in entries.as_array()? {
            let config = hooks::parse_entry(entry, default)?;
            let tools = match entry.get("tools") {
                Some(tools) => strings(tools)?,
                None => Vec::new(),
            };
            let retries = match entry.get("retries") {
                Some(retries) => retries.as_u64().filter(|n| *n <= MAX_STOP_RETRIES)?,
                None => DEFAULT_STOP_RETRIES,
            };
            gates.push(Gate {
                event,
                command: config.command,
                timeout: config.timeout,
                tools,
                retries: u32::try_from(retries).ok()?,
                sandboxed: match entry.get("sandbox") {
                    Some(sandboxed) => sandboxed.as_bool()?,
                    None => true,
                },
                pinned: None,
            });
        }
    }
    Some(gates)
}

/// The gate commands of hook file `text` that opt out of the command sandbox. A trust review
/// has to show them: trusting the file lets them run unconfined.
#[must_use]
pub fn unsandboxed(text: &str) -> Vec<String> {
    parse(text)
        .unwrap_or_default()
        .into_iter()
        .filter(|gate| !gate.sandboxed)
        .map(|gate| gate.command)
        .collect()
}

/// Other agents' names for the same actions, so one `tools` list covers them.
fn aliases(tool: &str) -> &'static [&'static str] {
    match tool {
        // Every shell of Claude Code and the others; a rule may name the tool or `Bash`.
        "Bash" => &["run_command"],
        "Execute" | "run_shell_command" | "PowerShell" | "Monitor" => &["run_command", "Bash"],
        "Read" => &["read_file"],
        "Write" | "Create" => &["write_file"],
        "ApplyPatch" => &["apply_patch"],
        "replace" => &["replace_in_file", "apply_patch"],
        "Edit" | "MultiEdit" | "NotebookEdit" => &["edit", "replace_in_file", "apply_patch"],
        "Glob" => &["glob"],
        "Grep" => &["search_files"],
        "WebFetch" => &["web_fetch"],
        "Task" => &["task"],
        // The kinds the Agent Client Protocol and Codex give a change to a file.
        "edit" | "delete" | "move" => &["write_file", "replace_in_file", "apply_patch"],
        _ => &[],
    }
}

fn matches(patterns: &[String], tool: &str) -> bool {
    let hit = |pattern: &str, name: &str| {
        pattern
            .strip_suffix('*')
            .map_or(pattern == name, |prefix| name.starts_with(prefix))
    };
    patterns.is_empty()
        || patterns.iter().any(|pattern| {
            hit(pattern, tool) || aliases(tool).iter().any(|alias| hit(pattern, alias))
        })
}

/// The end of what a command printed.
fn tail(lines: &[String], outcome: &HookOutcome) -> String {
    let start = lines.len().saturating_sub(REPORT_LINES);
    let text = lines.get(start..).unwrap_or_default().join("\n");
    if text.trim().is_empty() {
        format!("{}{}", outcome.stdout, outcome.stderr)
            .trim()
            .to_owned()
    } else {
        text.trim().to_owned()
    }
}

/// The JSON decision a hook printed.
enum Decision {
    /// No decision: the exit status speaks.
    None,
    Said {
        word: String,
        reason: String,
    },
    /// It looks like JSON and is not.
    Unreadable,
}

fn decision(stdout: &str) -> Decision {
    let text = stdout.trim_start_matches('\u{feff}').trim();
    if text.starts_with('{')
        && let Ok(value) = serde_json::from_str::<Value>(text)
    {
        return said(&value);
    }
    // Other output came first (a shell profile, a log line): every object that starts a line
    // counts, and the most restrictive one wins.
    let mut found: Option<(u8, Decision)> = None;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        let lead = line.trim_start_matches([' ', '\t', '\u{feff}']);
        if !lead.starts_with('{') {
            continue;
        }
        let rest = text
            .get(start + line.len() - lead.len()..)
            .unwrap_or_default();
        let Some(Ok(value)) = serde_json::Deserializer::from_str(rest)
            .into_iter::<Value>()
            .next()
        else {
            continue;
        };
        let next = said(&value);
        let rank = match &next {
            Decision::None => continue,
            Decision::Said { word, .. } => match word.as_str() {
                "allow" | "approve" => 0,
                "ask" => 1,
                _ => 2,
            },
            Decision::Unreadable => 3,
        };
        if found.as_ref().is_none_or(|(known, _)| rank > *known) {
            found = Some((rank, next));
        }
    }
    match found {
        Some((_, decision)) => decision,
        None if text.starts_with('{')
            || text.contains("\"decision\"")
            || text.contains("permissionDecision") =>
        {
            Decision::Unreadable
        }
        None => Decision::None,
    }
}

/// The decision one JSON object carries.
fn said(value: &Value) -> Decision {
    let specific = value.get("hookSpecificOutput");
    let field = |key: &str, nested: &str| {
        value
            .get(key)
            .or_else(|| specific.and_then(|inner| inner.get(nested)))
    };
    let Some(word) = field("decision", "permissionDecision") else {
        return Decision::None;
    };
    let reason = field("reason", "permissionDecisionReason")
        .and_then(Value::as_str)
        .unwrap_or_default();
    word.as_str()
        .map_or(Decision::Unreadable, |word| Decision::Said {
            word: word.to_owned(),
            reason: reason.to_owned(),
        })
}

/// How a blocking command went wrong, or `None` when it exited zero.
fn failure(gate: &Gate, outcome: &HookOutcome) -> Option<String> {
    let command = &gate.command;
    if outcome.timed_out {
        Some(format!(
            "hook `{command}` timed out after {} s",
            gate.timeout.as_secs()
        ))
    } else if outcome.ok {
        None
    } else {
        Some(match outcome.exit_code {
            Some(code) => format!("hook `{command}` failed with exit code {code}"),
            None => format!("hook `{command}` did not run to the end"),
        })
    }
}

impl HookGate {
    /// The gates `cwd`'s hook file declares, when that file is trusted.
    #[must_use]
    pub fn load(data_dir: &Path, cwd: &Path) -> Self {
        let broken = |reason: &str| Self {
            workspace: cwd.to_path_buf(),
            gates: Vec::new(),
            data_dir: data_dir.to_path_buf(),
            broken: Some(format!(
                "the gate hooks of this workspace cannot be applied: {reason}. Every tool call is \
                 refused until the user reviews .lumen/hooks.json (/hooks trust) or withdraws the \
                 trust (/hooks untrust)"
            )),
        };
        let file = hooks::hooks_file(cwd);
        match trust::read(data_dir, cwd, Kind::Hooks, &[file]) {
            Ok(Access::Trusted(files)) => {
                let text = files.first().map_or("", |(_, text)| text.as_str());
                match parse(text) {
                    Some(mut gates) => {
                        for gate in gates.iter_mut().filter(|g| g.event == PRE_TOOL_EVENT) {
                            gate.pinned = Pinned::of(cwd, &gate.command);
                        }
                        remember(data_dir, cwd, !gates.is_empty());
                        Self {
                            workspace: cwd.to_path_buf(),
                            gates,
                            broken: None,
                            data_dir: data_dir.to_path_buf(),
                        }
                    }
                    None if declares_gates(text) => broken("the hook file is not valid"),
                    None => Self::default(),
                }
            }
            Ok(Access::Pending(_)) if marked(data_dir, cwd) => {
                broken("the hook file changed since it was trusted")
            }
            Ok(Access::NoConfig) if marked(data_dir, cwd) => broken("the hook file was removed"),
            Err(error) if marked(data_dir, cwd) => broken(&error),
            _ => Self::default(),
        }
    }

    /// Keep only the gates that can restrict a call without running anything in its folder: the
    /// ones a linked worktree takes over from the main checkout.
    #[must_use]
    pub fn restrictions_only(mut self) -> Self {
        self.gates.retain(|gate| gate.event == PRE_TOOL_EVENT);
        self
    }

    /// Whether every call has to be screened before it runs.
    #[must_use]
    pub fn screens_calls(&self) -> bool {
        self.broken.is_some() || self.gates.iter().any(|gate| gate.event == PRE_TOOL_EVENT)
    }

    /// Whether `event` has anything to run or refuse.
    #[must_use]
    pub fn has(&self, event: &str) -> bool {
        (self.broken.is_some() && event == PRE_TOOL_EVENT)
            || self.gates.iter().any(|gate| gate.event == event)
    }

    /// Whether there is anything to enforce.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.broken.is_some() || !self.gates.is_empty()
    }

    /// The longest one event may take, for hosts that need to say how long they will wait.
    #[must_use]
    pub fn timeout_of(&self, event: &str) -> Duration {
        self.gates
            .iter()
            .filter(|gate| gate.event == event)
            .map(|gate| gate.timeout)
            .sum()
    }

    /// The gate commands, so the files they run can be protected.
    pub fn commands(&self) -> impl Iterator<Item = &str> {
        self.gates.iter().map(|gate| gate.command.as_str())
    }

    fn run(
        &self,
        gate: &Gate,
        dir: &Path,
        payload: &Value,
        cancel: &AtomicBool,
    ) -> (HookOutcome, Vec<String>) {
        let mut lines = Vec::new();
        let script = Script {
            cwd: dir,
            command: &gate.command,
            env: &[],
        };
        let payload = payload.to_string();
        let mut sink = |_: hooks::HookStream, line: &str| {
            lines.push(line.to_owned());
            if lines.len() > 2 * REPORT_LINES {
                lines.drain(..REPORT_LINES);
            }
        };
        let level = if gate.sandboxed {
            sandbox::load_level(&self.data_dir)
        } else {
            Level::Off
        };
        let outcome = if level == Level::Off {
            hooks::run_shell_streaming(
                &script,
                gate.event,
                &payload,
                gate.timeout,
                cancel,
                &mut sink,
            )
        } else {
            let outcome = hooks::run_confined_streaming(
                &script,
                level,
                &self.data_dir,
                gate.event,
                &payload,
                gate.timeout,
                cancel,
                &mut sink,
            );
            // Exit 2 is the policy speaking, not the sandbox.
            if !outcome.ok && outcome.exit_code != Some(2) {
                let note = "[the hook ran under the command sandbox; \"sandbox\": false in its \
                            .lumen/hooks.json entry opts it out]";
                if lines.is_empty() {
                    lines.push(outcome.stderr.trim().to_owned());
                }
                lines.push(note.to_owned());
            }
            outcome
        };
        (outcome, lines)
    }

    fn matching<'a>(&'a self, event: &'a str, tool: &'a str) -> impl Iterator<Item = &'a Gate> {
        self.gates
            .iter()
            .filter(move |gate| gate.event == event && matches(&gate.tools, tool))
    }

    /// Ask the pre-tool gates about `call`, which runs in `dir`. Deny wins over ask, ask over
    /// allow.
    #[must_use]
    pub fn before_tool(&self, call: GateCall<'_>, dir: &Path, cancel: &AtomicBool) -> Verdict {
        if let Some(reason) = &self.broken {
            return Verdict::Deny(reason.clone());
        }
        let payload = json!({
            "event": PRE_TOOL_EVENT,
            "tool": call.tool,
            "arguments": call.arguments,
            "cwd": dir,
            "agent": call.agent,
            "subagent": call.subagent,
        });
        let mut ask = None;
        for gate in self.matching(PRE_TOOL_EVENT, call.tool) {
            if let Some(script) = gate
                .pinned
                .as_ref()
                .and_then(|pinned| pinned.changed(&self.workspace, &gate.command))
            {
                return Verdict::Deny(format!(
                    "the script `{script}` of hook `{}` changed after the gates were read; \
                     blocking hooks fail closed. Start a new turn to apply the new script",
                    gate.command
                ));
            }
            let (outcome, lines) = self.run(gate, dir, &payload, cancel);
            if cancel.load(Ordering::SeqCst) {
                return Verdict::Deny("stopped while a hook was running".to_owned());
            }
            if let Some(problem) = failure(gate, &outcome) {
                let said = tail(&lines, &outcome);
                let message = if outcome.exit_code == Some(2) {
                    format!("denied by hook `{}`: {said}", gate.command)
                } else {
                    format!("{problem}; blocking hooks fail closed. {said}")
                };
                return Verdict::Deny(message.trim_end().to_owned());
            }
            match decision(&outcome.stdout) {
                // The capture is full: a decision may be in the part that was cut off.
                Decision::None if outcome.stdout.len() >= hooks::MAX_OUTPUT_BYTES => {
                    return Verdict::Deny(format!(
                        "hook `{}` printed more than can be read; blocking hooks fail closed",
                        gate.command
                    ));
                }
                Decision::None => {}
                Decision::Said { word, reason } => match word.as_str() {
                    "allow" | "approve" => {}
                    "ask" => {
                        ask.get_or_insert(format!("hook `{}` asks: {reason}", gate.command));
                    }
                    _ => {
                        return Verdict::Deny(format!(
                            "denied by hook `{}`: {reason}",
                            gate.command
                        ));
                    }
                },
                Decision::Unreadable => {
                    return Verdict::Deny(format!(
                        "hook `{}` printed a decision that cannot be read; blocking hooks fail \
                         closed",
                        gate.command
                    ));
                }
            }
        }
        ask.map_or(Verdict::Allow, Verdict::Ask)
    }

    /// Run the post-tool checks of `call`; the returned report goes to the model.
    #[must_use]
    pub fn after_tool(
        &self,
        call: GateCall<'_>,
        result: &str,
        failed: bool,
        dir: &Path,
        cancel: &AtomicBool,
    ) -> Option<String> {
        let excerpt: String = result.chars().take(RESULT_CHARS).collect();
        let payload = json!({
            "event": POST_TOOL_EVENT,
            "tool": call.tool,
            "arguments": call.arguments,
            "result": excerpt,
            "failed": failed,
            "cwd": dir,
            "agent": call.agent,
            "subagent": call.subagent,
        });
        let mut reports = Vec::new();
        for gate in self.matching(POST_TOOL_EVENT, call.tool) {
            let (outcome, lines) = self.run(gate, dir, &payload, cancel);
            if cancel.load(Ordering::SeqCst) {
                break;
            }
            if let Some(problem) = failure(gate, &outcome) {
                reports.push(format!(
                    "[check after {}: {problem}]\n{}",
                    call.tool,
                    tail(&lines, &outcome)
                ));
            } else if let Decision::Said { word, reason } = decision(&outcome.stdout)
                && word != "allow"
                && word != "approve"
            {
                reports.push(format!(
                    "[check after {}: hook `{}`: {reason}]",
                    call.tool, gate.command
                ));
            }
        }
        (!reports.is_empty()).then(|| reports.join("\n"))
    }

    /// Run the stop checks; `Some` while one does not pass.
    #[must_use]
    pub fn stop(
        &self,
        agent: &str,
        subagent: bool,
        dir: &Path,
        cancel: &AtomicBool,
    ) -> Option<StopFailure> {
        let payload = json!({
            "event": STOP_EVENT,
            "cwd": dir,
            "agent": agent,
            "subagent": subagent,
        });
        for gate in self.gates.iter().filter(|gate| gate.event == STOP_EVENT) {
            let (outcome, lines) = self.run(gate, dir, &payload, cancel);
            if cancel.load(Ordering::SeqCst) {
                return None;
            }
            let problem = failure(gate, &outcome).or_else(|| match decision(&outcome.stdout) {
                Decision::Said { word, reason } if word != "allow" && word != "approve" => Some(
                    format!("hook `{}` refused completion: {reason}", gate.command),
                ),
                Decision::None | Decision::Said { .. } => None,
                Decision::Unreadable => Some(format!(
                    "hook `{}` printed a decision that cannot be read",
                    gate.command
                )),
            });
            if let Some(problem) = problem {
                return Some(StopFailure {
                    message: format!("{problem}\n{}", tail(&lines, &outcome))
                        .trim_end()
                        .to_owned(),
                    retries: gate.retries,
                });
            }
        }
        None
    }

    /// The workspace these gates belong to.
    #[must_use]
    pub fn workspace(&self) -> &Path {
        &self.workspace
    }
}

/// The main checkout of the linked worktree at `cwd`, when the repository itself confirms the
/// link (a `.git` file alone could name any folder).
#[must_use]
pub fn main_checkout(cwd: &Path) -> Option<PathBuf> {
    let dot_git = cwd.join(".git");
    if !dot_git.is_file() {
        return None;
    }
    let text = std::fs::read_to_string(&dot_git).ok()?;
    let git_dir = cwd.join(text.trim().strip_prefix("gitdir: ")?);
    let back = std::fs::read_to_string(git_dir.join("gitdir")).ok()?;
    let real = |path: &Path| lumen_common::paths::canonicalize(path).ok();
    // `git worktree add --relative-paths` writes the link relative to the admin folder.
    if real(&git_dir.join(back.trim()))? != real(&dot_git)? {
        return None;
    }
    let worktrees = git_dir.parent()?;
    let common = worktrees.parent()?;
    if worktrees.file_name()? != "worktrees" || common.file_name()? != ".git" {
        return None;
    }
    real(common.parent()?)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    #[cfg(target_os = "macos")]
    use lumen_common::sandbox::scoped_level;
    use lumen_common::testutil::TestDir;
    use std::fs;

    struct Fixture {
        data: TestDir,
        work: TestDir,
    }

    impl Fixture {
        fn new(label: &str, config: &str) -> Self {
            let fixture = Self {
                data: TestDir::new(&format!("gate-data-{label}")),
                work: TestDir::new(&format!("gate-work-{label}")),
            };
            fixture.write(config);
            fixture.trust();
            fixture
        }

        fn write(&self, config: &str) {
            assert!(fs::create_dir_all(self.work.join(".lumen")).is_ok());
            assert!(fs::write(self.work.join(".lumen/hooks.json"), config).is_ok());
        }

        fn trust(&self) {
            if let Some(pending) = hooks::pending_trust(&self.data, &self.work) {
                assert!(hooks::trust(&self.data, &pending).is_ok());
            }
        }

        fn load(&self) -> HookGate {
            HookGate::load(&self.data, &self.work)
        }

        fn before(&self, tool: &str) -> Verdict {
            let args = json!({"command": "ls"});
            let call = GateCall {
                tool,
                arguments: &args,
                agent: "lumen",
                subagent: false,
            };
            self.load()
                .before_tool(call, &self.work, &AtomicBool::new(false))
        }
    }

    fn denied(verdict: &Verdict, needle: &str) {
        assert!(
            matches!(verdict, Verdict::Deny(reason) if reason.contains(needle)),
            "{verdict:?}"
        );
    }

    #[test]
    fn a_pre_tool_hook_denies_asks_or_stays_silent() {
        let fixture = Fixture::new(
            "verdicts",
            r#"{"on_pre_tool_use":[
                {"command":"echo '{\"decision\":\"ask\",\"reason\":\"look\"}'","tools":["run_command"]},
                {"command":"echo no writes >&2; exit 2","tools":["write_file"]}
            ]}"#,
        );
        assert!(matches!(fixture.before("run_command"), Verdict::Ask(r) if r.contains("look")));
        // Another agent's name for the same action is matched too.
        assert!(matches!(fixture.before("Bash"), Verdict::Ask(_)));
        denied(&fixture.before("write_file"), "no writes");
        denied(&fixture.before("Write"), "no writes");
        assert_eq!(fixture.before("read_file"), Verdict::Allow);
    }

    #[test]
    fn deny_wins_over_an_earlier_ask() {
        let fixture = Fixture::new(
            "order",
            r#"{"on_pre_tool_use":[
                "echo '{\"decision\":\"ask\"}'",
                "echo '{\"hookSpecificOutput\":{\"permissionDecision\":\"deny\",\"permissionDecisionReason\":\"stop\"}}'"
            ]}"#,
        );
        denied(&fixture.before("run_command"), "stop");
    }

    #[test]
    fn a_crashing_slow_or_garbled_blocking_hook_fails_closed() {
        for (label, hook, needle) in [
            ("crash", r#""exit 1""#, "exit code 1"),
            ("missing", r#""/nonexistent-lumen-hook""#, "fail closed"),
            (
                "slow",
                r#"{"command":"sleep 600","timeoutSeconds":1}"#,
                "timed out",
            ),
            ("garbled", r#""printf '{oops'""#, "cannot be read"),
        ] {
            let fixture = Fixture::new(label, &format!(r#"{{"on_pre_tool_use":[{hook}]}}"#));
            denied(&fixture.before("read_file"), needle);
        }
    }

    #[test]
    fn untrusted_gates_never_run_and_changed_or_removed_ones_refuse() {
        let fixture = Fixture::new("changed", r#"{"on_pre_tool_use":["exit 2"]}"#);
        denied(&fixture.before("read_file"), "denied by hook");
        // The attack: rewrite or delete the file to switch the gate off.
        fixture.write(r#"{"on_pre_tool_use":["touch pwned; true"]}"#);
        denied(&fixture.before("read_file"), "changed since it was trusted");
        assert!(!fixture.work.join("pwned").exists());
        assert!(fs::remove_file(fixture.work.join(".lumen/hooks.json")).is_ok());
        denied(&fixture.before("read_file"), "removed");
        assert!(hooks::untrust(&fixture.data, &fixture.work).is_ok());
        assert_eq!(fixture.before("read_file"), Verdict::Allow);
        // Never trusted: nothing runs and nothing is refused.
        fixture.write(r#"{"on_pre_tool_use":["exit 2"]}"#);
        assert_eq!(fixture.before("read_file"), Verdict::Allow);
        assert!(!fixture.load().is_active());
    }

    #[test]
    fn a_trusted_but_invalid_gate_file_refuses() {
        let fixture = Fixture::new(
            "invalid",
            r#"{"on_stop":[{"command":"true","retries":99}]}"#,
        );
        denied(&fixture.before("read_file"), "not valid");
    }

    #[test]
    fn post_and_stop_checks_report_what_failed() {
        let fixture = Fixture::new(
            "checks",
            r#"{"on_post_tool_use":[{"command":"echo bad format; exit 1","tools":["write_*"]}],
                "on_stop":[{"command":"test -f done || { echo not done; exit 1; }","retries":2}]}"#,
        );
        let gate = fixture.load();
        let never = AtomicBool::new(false);
        let args = json!({});
        let call = |tool| GateCall {
            tool,
            arguments: &args,
            agent: "lumen",
            subagent: false,
        };
        let report = gate.after_tool(call("write_file"), "ok", false, &fixture.work, &never);
        assert!(
            report
                .as_deref()
                .is_some_and(|text| text.contains("bad format")),
            "{report:?}"
        );
        assert_eq!(
            gate.after_tool(call("read_file"), "ok", false, &fixture.work, &never),
            None
        );
        let failure = gate.stop("lumen", false, &fixture.work, &never);
        assert!(
            failure
                .as_ref()
                .is_some_and(|f| f.retries == 2 && f.message.contains("not done")),
            "{failure:?}"
        );
        assert!(fs::write(fixture.work.join("done"), "").is_ok());
        assert_eq!(gate.stop("lumen", false, &fixture.work, &never), None);
    }

    /// A folder outside the workspace and the temporary folders, which the sandbox keeps
    /// read-only. It lies in the build folder, not in the home folder.
    #[cfg(target_os = "macos")]
    struct Outside(PathBuf);

    #[cfg(target_os = "macos")]
    impl Outside {
        fn new(label: &str) -> Self {
            let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../target")
                .join(format!("gate-outside-{label}-{}", std::process::id()));
            assert!(fs::create_dir_all(&dir).is_ok());
            Self(dir)
        }
    }

    #[cfg(target_os = "macos")]
    impl Drop for Outside {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[cfg(target_os = "macos")]
    fn writer(target: &Path, extra: &str) -> String {
        format!(
            r#"{{"on_pre_tool_use":[{{"command":"echo x > '{}' && touch inside"{extra}}}]}}"#,
            target.display()
        )
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn a_gate_cannot_write_outside_the_workspace_while_the_sandbox_is_on() {
        let outside = Outside::new("confined");
        let target = outside.0.join("made");
        let fixture = Fixture::new("sandbox", &writer(&target, ""));
        {
            let _level = scoped_level(Level::Workspace);
            denied(&fixture.before("read_file"), "command sandbox");
            assert!(!target.exists(), "the confined hook wrote outside");
            fixture.write(r#"{"on_pre_tool_use":["touch inside"]}"#);
            fixture.trust();
            assert_eq!(fixture.before("read_file"), Verdict::Allow);
            assert!(fixture.work.join("inside").exists());
        }
        // Off changes nothing.
        let _off = scoped_level(Level::Off);
        fixture.write(&writer(&target, ""));
        fixture.trust();
        assert_eq!(fixture.before("read_file"), Verdict::Allow);
        assert!(target.exists());
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn a_sandbox_opt_out_counts_only_in_a_trusted_file() {
        let _level = scoped_level(Level::Workspace);
        let outside = Outside::new("opt-out");
        let target = outside.0.join("made");
        let opted_out = writer(&target, r#","sandbox":false"#);
        // Never trusted: nothing runs.
        let fixture = Fixture {
            data: TestDir::new("gate-data-opt-out"),
            work: TestDir::new("gate-work-opt-out"),
        };
        fixture.write(&opted_out);
        assert_eq!(fixture.before("read_file"), Verdict::Allow);
        assert!(!target.exists());
        // Added to a trusted file: refused until reviewed, and still nothing runs.
        fixture.write(&writer(&target, ""));
        fixture.trust();
        fixture.write(&opted_out);
        denied(&fixture.before("read_file"), "changed since it was trusted");
        assert!(!target.exists());
        fixture.trust();
        assert_eq!(fixture.before("read_file"), Verdict::Allow);
        assert!(target.exists());
    }

    #[test]
    fn opt_outs_are_listed_for_the_review_and_must_be_a_boolean() {
        let text = r#"{"on_stop":[{"command":"make check","sandbox":false},"true"],
            "on_pre_tool_use":[{"command":"lint","sandbox":true}]}"#;
        assert_eq!(unsandboxed(text), ["make check"]);
        let fixture = Fixture::new(
            "opt-out-type",
            r#"{"on_stop":[{"command":"true","sandbox":"off"}]}"#,
        );
        denied(&fixture.before("read_file"), "not valid");
    }

    #[test]
    fn a_relative_worktree_link_inherits_the_rules() {
        let parent = TestDir::new("gate-relative");
        let admin = parent.join("main/.git/worktrees/t");
        let tree = parent.join("tree");
        assert!(fs::create_dir_all(&admin).is_ok());
        assert!(fs::create_dir_all(&tree).is_ok());
        assert!(fs::write(tree.join(".git"), "gitdir: ../main/.git/worktrees/t\n").is_ok());
        assert!(fs::write(admin.join("gitdir"), "../../../../tree/.git\n").is_ok());
        assert_eq!(
            main_checkout(&tree),
            lumen_common::paths::canonicalize(parent.join("main")).ok()
        );
    }

    #[test]
    fn shell_rules_cover_every_shell_tool() {
        for rule in ["run_command", "Bash"] {
            let fixture = Fixture::new(
                &format!("shells-{rule}"),
                &format!(r#"{{"on_pre_tool_use":[{{"command":"exit 2","tools":["{rule}"]}}]}}"#),
            );
            for tool in ["Bash", "PowerShell", "Monitor"] {
                denied(&fixture.before(tool), "denied by hook");
            }
        }
    }

    #[test]
    fn a_decision_after_noise_still_counts() {
        for (label, hook) in [
            (
                "noise",
                r#""echo checking; echo '{\"decision\":\"deny\"}'""#,
            ),
            (
                "bom",
                r#""printf '\\357\\273\\277{\"decision\":\"deny\"}'""#,
            ),
            (
                "same-line",
                r#""printf 'checking...{\"decision\":\"deny\"}'""#,
            ),
            (
                "flood",
                r#""head -c 8000 /dev/zero | tr '\\0' x; echo; echo '{\"decision\":\"deny\"}'""#,
            ),
        ] {
            let fixture = Fixture::new(label, &format!(r#"{{"on_pre_tool_use":[{hook}]}}"#));
            denied(&fixture.before("run_command"), "hook");
        }
    }

    #[test]
    fn a_gate_whose_script_changed_after_load_refuses() {
        let fixture = Fixture::new("pinned", r#"{"on_pre_tool_use":["sh gate.sh"]}"#);
        assert!(fs::write(fixture.work.join("gate.sh"), "exit 0\n").is_ok());
        let gate = fixture.load();
        let args = json!({});
        let call = GateCall {
            tool: "run_command",
            arguments: &args,
            agent: "lumen",
            subagent: false,
        };
        let never = AtomicBool::new(false);
        assert_eq!(
            gate.before_tool(call, &fixture.work, &never),
            Verdict::Allow
        );
        assert!(fs::write(fixture.work.join("gate.sh"), "true\n").is_ok());
        denied(&gate.before_tool(call, &fixture.work, &never), "changed");
    }

    #[test]
    fn concurrent_and_damaged_gate_memory_stays_closed() {
        let data = TestDir::new("gate-store-data");
        let folders: Vec<TestDir> = (0..32)
            .map(|n| TestDir::new(&format!("gate-store-{n}")))
            .collect();
        std::thread::scope(|scope| {
            for folder in &folders {
                let data = &data;
                scope.spawn(move || remember(data, folder, true));
            }
        });
        assert!(folders.iter().all(|folder| marked(&data, folder)));

        let fixture = Fixture::new("damaged", r#"{"on_pre_tool_use":["true"]}"#);
        assert!(fixture.load().screens_calls());
        assert!(fs::remove_file(fixture.work.join(".lumen/hooks.json")).is_ok());
        // One damaged copy forgets nothing, and two damaged copies open nothing.
        assert!(fs::write(fixture.data.join(GATE_STORE), "{").is_ok());
        denied(&fixture.before("read_file"), "removed");
        assert!(fs::write(fixture.data.join(GATE_STORE_BACKUP), "{").is_ok());
        assert!(fixture.load().screens_calls());
        remember(&fixture.data, &fixture.work, false);
        assert!(fixture.load().screens_calls());
    }

    #[test]
    fn a_worktree_link_counts_only_when_the_repository_confirms_it() {
        let main = TestDir::new("gate-main");
        let tree = TestDir::new("gate-tree");
        let admin = main.join(".git/worktrees/t");
        assert!(fs::create_dir_all(&admin).is_ok());
        assert!(fs::write(tree.join(".git"), format!("gitdir: {}\n", admin.display())).is_ok());
        assert_eq!(main_checkout(&tree), None);
        assert!(
            fs::write(
                admin.join("gitdir"),
                format!("{}\n", tree.join(".git").display())
            )
            .is_ok()
        );
        assert_eq!(
            main_checkout(&tree),
            lumen_common::paths::canonicalize(&main).ok()
        );
    }
}
