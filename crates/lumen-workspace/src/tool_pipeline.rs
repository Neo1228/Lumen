//! One path for a tool call, whichever agent makes it: the administrator policy, the workspace's
//! gate hooks, the host's guard on protected files and the masking of secrets.
//!
//! A backend asks [`Pipeline::admit`] before a call runs, watches the protected files with
//! [`Pipeline::watch`] right before it does, hands the finished call to [`Pipeline::settle`] and,
//! when the agent wants to end its turn, asks [`Pipeline::finish_turn`].

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lumen_common::admin_policy;
use serde_json::Value;

use crate::hook_gate::{GateCall, HookGate, StopFailure, Verdict, main_checkout};

/// Most follow-ups a turn gets for post-tool reports alone, so a check that always fails does not
/// keep an agent busy for ever.
const MAX_REPORT_ROUNDS: u32 = 3;

/// The gate hooks that apply to a turn, read once so it keeps the rules it started with.
#[derive(Debug, Default)]
pub struct GateSet {
    /// The folders the turn may work in, the working directory first.
    roots: Vec<PathBuf>,
    /// Per folder, its gates.
    gates: Vec<(PathBuf, HookGate)>,
    /// Folders whose gates judge every call, wherever it writes.
    everywhere: Vec<PathBuf>,
}

impl GateSet {
    /// Read the trusted gates of `cwd` and the extra folders.
    #[must_use]
    pub fn load(data_dir: &Path, cwd: &Path, extra: &[PathBuf]) -> Self {
        let mut set = Self::default();
        for folder in std::iter::once(cwd).chain(extra.iter().map(PathBuf::as_path)) {
            let folder =
                lumen_common::paths::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
            let own = HookGate::load(data_dir, &folder);
            if own.is_active() {
                set.gates.push((folder.clone(), own));
            }
            // A linked worktree does not escape the rules of its repository.
            if let Some(main) = main_checkout(&folder) {
                let inherited = HookGate::load(data_dir, &main).restrictions_only();
                if inherited.is_active() {
                    set.gates.push((folder.clone(), inherited));
                }
            }
            set.roots.push(folder);
        }
        set
    }

    /// The gates of an agent CLI in a terminal, which may stand anywhere: those of `cwd`, of
    /// the folders in `also` and of every folder above them judge every call, and those of every
    /// folder above a file of `files` judge the calls that touch it. A nested repository or hook
    /// file never replaces the rules of a folder around it.
    #[must_use]
    pub fn load_for_terminal(
        data_dir: &Path,
        cwd: &Path,
        also: &[PathBuf],
        files: &[PathBuf],
    ) -> Self {
        let resolved = |path: &Path| {
            let text = path.to_string_lossy().into_owned();
            let root = path.parent().unwrap_or(path);
            shown_paths(root, &text)
                .into_iter()
                .map(|shown| root.join(shown))
                .chain([path.to_path_buf()])
                .collect::<Vec<_>>()
        };
        let mut everywhere: Vec<PathBuf> = Vec::new();
        for folder in std::iter::once(cwd).chain(also.iter().map(PathBuf::as_path)) {
            let folder =
                lumen_common::paths::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
            for above in folder.ancestors() {
                if !everywhere.iter().any(|known| known == above) {
                    everywhere.push(above.to_path_buf());
                }
            }
        }
        let mut folders = everywhere.clone();
        for file in files.iter().flat_map(|file| resolved(file)) {
            for above in file.ancestors().skip(1) {
                if !folders.iter().any(|known| known == above) {
                    folders.push(above.to_path_buf());
                }
            }
        }
        let cwd = folders
            .first()
            .cloned()
            .unwrap_or_else(|| cwd.to_path_buf());
        let mut set = Self::load(data_dir, &cwd, folders.get(1..).unwrap_or_default());
        set.everywhere = everywhere;
        set
    }

    /// Whether every gate that applies belongs to `folder` itself.
    #[must_use]
    pub fn only_from(&self, folder: &Path) -> bool {
        let folder = lumen_common::paths::canonicalize(folder);
        self.gates
            .iter()
            .all(|(own, _)| folder.as_ref().is_ok_and(|folder| own == folder))
    }

    /// The folders the turn may work in, the working directory first.
    #[must_use]
    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    /// Every active gate with the folder it applies to.
    pub fn iter(&self) -> impl Iterator<Item = (&Path, &HookGate)> {
        self.gates
            .iter()
            .map(|(folder, gate)| (folder.as_path(), gate))
    }

    /// The gates of a call working in `root` on the files `targets`: the working directory's,
    /// that folder's own, and those of every folder that holds one of the files. Each comes with
    /// the folder it applies to.
    fn applying<'a>(
        &'a self,
        root: &'a Path,
        targets: &'a [PathBuf],
    ) -> impl Iterator<Item = (&'a Path, &'a HookGate)> {
        let primary = self.roots.first();
        self.iter().filter(move |(folder, _)| {
            *folder == root
                || primary.is_some_and(|primary| primary == folder)
                || self.everywhere.iter().any(|known| known == folder)
                || targets.iter().any(|target| target.starts_with(folder))
        })
    }

    /// Whether there is nothing to run.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.gates.is_empty()
    }

    /// Whether calls have to be screened one by one before they run.
    #[must_use]
    pub fn screens_calls(&self) -> bool {
        self.gates.iter().any(|(_, gate)| gate.screens_calls())
    }

    /// Deny wins over ask, ask over allow.
    #[must_use]
    pub fn before(&self, call: GateCall<'_>, root: &Path, cancel: &AtomicBool) -> Verdict {
        let mut ask = None;
        for (_, gate) in self.applying(root, &[]) {
            // A main checkout's rules inherited by a worktree run where they were trusted.
            match gate.before_tool(call, gate.workspace(), cancel) {
                Verdict::Allow => {}
                Verdict::Ask(reason) => {
                    ask.get_or_insert(reason);
                }
                deny @ Verdict::Deny(_) => return deny,
            }
        }
        ask.map_or(Verdict::Allow, Verdict::Ask)
    }

    /// What the post-tool checks report about a finished call.
    #[must_use]
    pub fn after(
        &self,
        call: GateCall<'_>,
        result: &str,
        failed: bool,
        root: &Path,
        cancel: &AtomicBool,
    ) -> Option<String> {
        let reports: Vec<String> = self
            .applying(root, &[])
            // Each runs in its own folder: a repository never runs another one's script.
            .filter_map(|(_, gate)| gate.after_tool(call, result, failed, gate.workspace(), cancel))
            .collect();
        (!reports.is_empty()).then(|| reports.join("\n"))
    }

    /// The first stop check that does not pass.
    #[must_use]
    pub fn stop(&self, agent: &str, subagent: bool, cancel: &AtomicBool) -> Option<StopFailure> {
        self.gates
            .iter()
            .find_map(|(folder, gate)| gate.stop(agent, subagent, folder, cancel))
    }
}

/// `path` as a gate rule reads it: links, `..`, letter case and Windows' verbatim prefix resolved
/// as far as the path exists, then relative to `root` with `/` separators when inside it. A path
/// whose `..` follows a link leads to two places, and both are returned.
#[must_use]
pub fn shown_paths(root: &Path, path: &str) -> Vec<String> {
    let root = lumen_common::paths::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let written = root.join(path);
    let lexical = lexical(&written);
    let shown = |full: PathBuf| {
        let full = plain(&full);
        full.strip_prefix(plain(&root))
            .unwrap_or(&full)
            .to_string_lossy()
            .replace('\\', "/")
    };
    let mut paths = vec![shown(on_disk(&lexical))];
    // A write through a link whose target is missing creates that target.
    if let Some(target) = through_broken_links(&lexical) {
        let followed = shown(on_disk(&target));
        if !paths.contains(&followed) {
            paths.push(followed);
        }
    }
    // The file tools resolve `..` as written; the system resolves it after following links.
    if written
        .components()
        .any(|part| part == Component::ParentDir)
        && let (Some(folder), Some(name)) = (written.parent(), written.file_name())
        && let Ok(folder) = lumen_common::paths::canonicalize(folder)
    {
        let followed = shown(folder.join(name));
        if !paths.contains(&followed) {
            paths.push(followed);
        }
    }
    paths
}

/// `path` without Windows' verbatim disk prefix, which only some spellings of a path keep.
fn plain(path: &Path) -> PathBuf {
    if cfg!(windows) {
        let text = path.to_string_lossy();
        if let Some(rest) = text.strip_prefix(r"\\?\")
            && rest.as_bytes().get(1) == Some(&b':')
        {
            return PathBuf::from(rest);
        }
    }
    path.to_path_buf()
}

/// `name` as Windows creates it: trailing dots and spaces are dropped.
fn windows_name(name: &str) -> &str {
    let trimmed = name.trim_end_matches(['.', ' ']);
    if trimmed.is_empty() { name } else { trimmed }
}

/// Where `path` leads through links whose target does not exist; `None` without such a link.
fn through_broken_links(path: &Path) -> Option<PathBuf> {
    let mut current = path.to_path_buf();
    let mut followed = false;
    // As many hops as the system follows; a loop fails the write itself.
    for _ in 0..16 {
        let mut probe = PathBuf::new();
        let mut rest = current.components();
        let mut next = None;
        while let Some(component) = rest.next() {
            probe.push(component);
            let broken = std::fs::symlink_metadata(&probe).is_ok_and(|meta| meta.is_symlink())
                && std::fs::metadata(&probe).is_err();
            if broken {
                let mut target = probe.parent()?.join(std::fs::read_link(&probe).ok()?);
                if rest.clone().next().is_some() {
                    target.push(rest.as_path());
                }
                next = Some(lexical(&target));
                break;
            }
        }
        match next {
            Some(next) => current = next,
            None => break,
        }
        followed = true;
    }
    followed.then_some(current)
}

/// `path` with `.` and `..` resolved as written.
fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// `path` with its existing part spelled as the file system spells it.
fn on_disk(path: &Path) -> PathBuf {
    let mut missing: Vec<std::ffi::OsString> = Vec::new();
    let mut probe = path.to_path_buf();
    loop {
        if let Ok(mut real) = lumen_common::paths::canonicalize(&probe) {
            for name in missing.iter().rev() {
                match name.to_str() {
                    Some(text) if cfg!(windows) => real.push(windows_name(text)),
                    _ => real.push(name),
                }
            }
            return real;
        }
        let Some(name) = probe.file_name().map(std::ffi::OsStr::to_os_string) else {
            return path.to_path_buf();
        };
        missing.push(name);
        if !probe.pop() {
            return path.to_path_buf();
        }
    }
}

/// A tool call as the pipeline sees it.
#[derive(Clone, Copy, Debug)]
pub struct ToolCall<'a> {
    /// `lumen` for the built-in agent, else the provider id.
    pub agent: &'a str,
    pub subagent: bool,
    pub name: &'a str,
    /// The argument object the hooks are given.
    pub args: &'a Value,
    /// The files the call writes, as far as they are told: relative to `root`, else absolute.
    pub paths: &'a [String],
    /// The folder the call runs in.
    pub root: &'a Path,
}

/// How a finished call went.
#[derive(Clone, Copy, Debug)]
pub struct Outcome<'a> {
    pub result: &'a str,
    pub failed: bool,
}

/// What is to be said about a finished call.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// What the post-tool checks report to the agent.
    pub checks: Option<String>,
}

/// A stop check that does not pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailedCheck {
    pub message: String,
    /// How often the turn was sent back before this failure.
    pub attempts: u32,
}

/// What happens to a turn that wants to end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Feedback {
    /// Send `prompt` back to the agent and let it go on.
    Retry {
        prompt: String,
        /// The stop check behind it; `None` when only post-tool reports are delivered.
        check: Option<FailedCheck>,
    },
    /// The retries are used up: the turn fails.
    Unmet(FailedCheck),
}

/// The stop checks of one turn: how often it was sent back, and whether one still fails.
#[derive(Debug, Default)]
pub struct StopChecks {
    attempts: u32,
    unmet: Option<String>,
}

impl StopChecks {
    /// Run the stop checks. What a check prints passes `scrub` before anything sees it.
    /// `None` lets the turn end, also when `cancel` was set meanwhile.
    pub fn run(
        &mut self,
        gates: &GateSet,
        agent: &str,
        subagent: bool,
        cancel: &AtomicBool,
        scrub: &dyn Fn(String) -> String,
    ) -> Option<Feedback> {
        let failure = gates.stop(agent, subagent, cancel);
        if cancel.load(Ordering::SeqCst) {
            return None;
        }
        let Some(failure) = failure else {
            self.unmet = None;
            return None;
        };
        let message = scrub(failure.message);
        self.unmet = Some(message.clone());
        let check = FailedCheck {
            message,
            attempts: self.attempts,
        };
        if self.attempts >= failure.retries {
            return Some(Feedback::Unmet(check));
        }
        self.attempts += 1;
        Some(Feedback::Retry {
            prompt: format!(
                "The stop check of this workspace does not pass yet (attempt {} of {}), so the \
                 task is not finished. Fix the problem, then finish.\n{}",
                self.attempts, failure.retries, check.message
            ),
            check: Some(check),
        })
    }

    /// The check still failing, for a turn that ran out of steps.
    #[must_use]
    pub fn unmet(&self) -> Option<FailedCheck> {
        self.unmet.as_ref().map(|message| FailedCheck {
            message: message.clone(),
            attempts: self.attempts,
        })
    }
}

/// The host's guard on what no call may change on its own, such as the files that decide what an
/// agent may do.
pub trait Guard: Send {
    /// Look at those files right before `call` runs; `None` when it cannot touch them.
    fn watch(&self, call: &ToolCall<'_>) -> Option<Box<dyn Watching>>;
}

/// A call the guard is watching.
pub trait Watching {
    /// The call is over: take back what it changed without the user's say. `changed` names the
    /// files the call reports having changed.
    fn settle(self: Box<Self>, changed: &[String]) -> Option<Reverted>;
}

/// A change the user did not approve, taken back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reverted {
    pub paths: Vec<PathBuf>,
    /// What the agent is told.
    pub note: String,
}

/// What [`Pipeline::watch`] remembered. A call that did not run drops it.
#[must_use]
pub struct Watched(Option<Box<dyn Watching>>);

impl std::fmt::Debug for Watched {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Watched").field(&self.0.is_some()).finish()
    }
}

impl Watched {
    /// See [`Watching::settle`].
    #[must_use]
    pub fn settle(self, changed: &[String]) -> Option<Reverted> {
        self.0?.settle(changed)
    }
}

/// Masks secrets in text that leaves the process.
pub type Scrub = Box<dyn Fn(String) -> String + Send>;

/// The tool pipeline of one turn.
pub struct Pipeline {
    gates: Arc<GateSet>,
    agent: String,
    /// The turn is a subagent's: its stop checks are told so.
    subagent: bool,
    cancel: Arc<AtomicBool>,
    guard: Option<Box<dyn Guard>>,
    scrub: Option<Scrub>,
    /// `None` for a turn that has nothing to finish, such as a read-only one.
    stop: Option<StopChecks>,
    /// Post-tool reports waiting for the next follow-up.
    deferred: Vec<String>,
    report_rounds: u32,
}

impl std::fmt::Debug for Pipeline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pipeline")
            .field("agent", &self.agent)
            .field("gates", &self.gates)
            .finish_non_exhaustive()
    }
}

impl Pipeline {
    #[must_use]
    pub fn new(gates: Arc<GateSet>, agent: impl Into<String>, cancel: Arc<AtomicBool>) -> Self {
        Self {
            gates,
            agent: agent.into(),
            subagent: false,
            cancel,
            guard: None,
            scrub: None,
            stop: Some(StopChecks::default()),
            deferred: Vec::new(),
            report_rounds: 0,
        }
    }

    #[must_use]
    pub fn for_subagent(mut self, subagent: bool) -> Self {
        self.subagent = subagent;
        self
    }

    #[must_use]
    pub fn with_guard(mut self, guard: Box<dyn Guard>) -> Self {
        self.guard = Some(guard);
        self
    }

    #[must_use]
    pub fn with_scrub(mut self, scrub: Scrub) -> Self {
        self.scrub = Some(scrub);
        self
    }

    /// Run no stop checks: nothing can be fixed in this turn.
    #[must_use]
    pub fn without_stop_checks(mut self) -> Self {
        self.stop = None;
        self
    }

    fn scrubbed(&self, text: String) -> String {
        match &self.scrub {
            Some(scrub) => scrub(text),
            None => text,
        }
    }

    /// The argument objects the hooks see for `call`. `path` names each file the way it is on
    /// disk ([`shown_paths`]), so one rule judges a call alike whichever agent makes it; what
    /// the agent wrote stays readable beside it. A call that writes several files is shown once
    /// per file.
    fn views(call: &ToolCall<'_>) -> Vec<Value> {
        let Some(object) = call.args.as_object() else {
            return vec![call.args.clone()];
        };
        let named = ["path", "file_path", "notebook_path"]
            .iter()
            .find_map(|key| object.get(*key)?.as_str());
        let requested: Vec<&str> = if call.paths.is_empty() {
            named.into_iter().collect()
        } else {
            call.paths.iter().map(String::as_str).collect()
        };
        let mut paths: Vec<String> = Vec::new();
        for path in requested.iter().filter(|path| !path.is_empty()) {
            for shown in shown_paths(call.root, path) {
                if !paths.contains(&shown) {
                    paths.push(shown);
                }
            }
        }
        if paths.is_empty() {
            return vec![call.args.clone()];
        }
        paths
            .iter()
            .map(|path| {
                let mut view = object.clone();
                if let Some(written) = object.get("path").and_then(Value::as_str)
                    && written != path
                {
                    view.insert(
                        "requested_path".to_owned(),
                        Value::String(written.to_owned()),
                    );
                }
                view.insert("path".to_owned(), Value::String(path.clone()));
                if paths.len() > 1 {
                    view.insert("paths".to_owned(), serde_json::json!(paths));
                }
                Value::Object(view)
            })
            .collect()
    }

    /// The files `call` touches, resolved, so each folder that holds one can judge it.
    fn targets(call: &ToolCall<'_>) -> Vec<PathBuf> {
        let named = ["path", "file_path", "notebook_path"]
            .iter()
            .find_map(|key| call.args.get(*key)?.as_str());
        let requested: Vec<&str> = if call.paths.is_empty() {
            named.into_iter().collect()
        } else {
            call.paths.iter().map(String::as_str).collect()
        };
        let root = lumen_common::paths::canonicalize(call.root)
            .unwrap_or_else(|_| call.root.to_path_buf());
        requested
            .iter()
            .filter(|path| !path.is_empty())
            .flat_map(|path| shown_paths(call.root, path))
            .map(|shown| root.join(shown))
            .collect()
    }

    /// The views of the files of `call` inside `folder`, named relative to it. Empty when the
    /// call already runs there.
    fn views_within(call: &ToolCall<'_>, folder: &Path, targets: &[PathBuf]) -> Vec<Value> {
        if lumen_common::paths::canonicalize(call.root).is_ok_and(|root| root == folder) {
            return Vec::new();
        }
        let inside: Vec<String> = targets
            .iter()
            .filter(|target| target.starts_with(folder))
            .map(|target| target.to_string_lossy().into_owned())
            .collect();
        if inside.is_empty() {
            return Vec::new();
        }
        Self::views(&ToolCall {
            paths: &inside,
            root: folder,
            ..*call
        })
    }

    /// Why the administrator's policy refuses the tool `name` with arguments `args`.
    #[must_use]
    pub fn forbidden(name: &str, args: &Value) -> Option<String> {
        let command = args.get("command").and_then(Value::as_str);
        let policy = admin_policy::current();
        // Claude Code's `Monitor` runs a shell command too.
        let shell = if name == "Monitor" {
            "run_command"
        } else {
            name
        };
        policy
            .check_tool(name, command)
            .and_then(|()| policy.check_tool(shell, command))
            .err()
    }

    /// Whether `call` may run. The administrator's policy is asked first, then the gate hooks.
    #[must_use]
    pub fn admit(&self, call: &ToolCall<'_>) -> Verdict {
        if self.cancel.load(Ordering::SeqCst) {
            return Verdict::Deny("Request cancelled".to_owned());
        }
        if let Some(reason) = Self::forbidden(call.name, call.args) {
            return Verdict::Deny(reason);
        }
        if self.gates.is_empty() {
            return Verdict::Allow;
        }
        let mut ask = None;
        let targets = Self::targets(call);
        let views = Self::views(call);
        for (folder, gate) in self.gates.applying(call.root, &targets) {
            // A folder that holds a touched file also sees it relative to itself.
            let own = Self::views_within(call, folder, &targets);
            for arguments in views.iter().chain(&own) {
                let gate_call = GateCall {
                    tool: call.name,
                    arguments,
                    agent: call.agent,
                    subagent: call.subagent,
                };
                match gate.before_tool(gate_call, gate.workspace(), &self.cancel) {
                    Verdict::Allow => {}
                    Verdict::Ask(reason) => {
                        ask.get_or_insert(reason);
                    }
                    Verdict::Deny(reason) => return Verdict::Deny(self.scrubbed(reason)),
                }
            }
        }
        ask.map_or(Verdict::Allow, |reason| Verdict::Ask(self.scrubbed(reason)))
    }

    /// Watch what `call` may not change on its own, right before it runs.
    pub fn watch(&self, call: &ToolCall<'_>) -> Watched {
        Watched(self.guard.as_ref().and_then(|guard| guard.watch(call)))
    }

    /// Run the post-tool checks of a finished call: once, also when it wrote several files.
    #[must_use]
    pub fn settle(&self, call: &ToolCall<'_>, outcome: &Outcome<'_>) -> Report {
        if self.gates.is_empty() {
            return Report::default();
        }
        let result = self.scrubbed(outcome.result.to_owned());
        let targets = Self::targets(call);
        let views = Self::views(call);
        let reports: Vec<String> = self
            .gates
            .applying(call.root, &targets)
            .filter_map(|(folder, gate)| {
                let own = Self::views_within(call, folder, &targets);
                let gate_call = GateCall {
                    tool: call.name,
                    arguments: own.first().or_else(|| views.first())?,
                    agent: call.agent,
                    subagent: call.subagent,
                };
                gate.after_tool(
                    gate_call,
                    &result,
                    outcome.failed,
                    gate.workspace(),
                    &self.cancel,
                )
            })
            .collect();
        let checks = (!reports.is_empty()).then(|| reports.join("\n"));
        Report {
            checks: checks.map(|checks| self.scrubbed(checks)),
        }
    }

    /// The stop check still failing, for a turn that ran out of steps.
    #[must_use]
    pub fn unmet(&self) -> Option<FailedCheck> {
        self.stop.as_ref().and_then(StopChecks::unmet)
    }

    /// Keep a post-tool report for an agent that cannot be told in the middle of its turn.
    pub fn defer(&mut self, report: String) {
        if !self.deferred.contains(&report) {
            self.deferred.push(report);
        }
    }

    /// The agent wants to end its turn: run the stop checks and deliver what was deferred.
    /// `None` lets it end.
    pub fn finish_turn(&mut self) -> Option<Feedback> {
        let checked = self.stop.as_mut().and_then(|stop| {
            let scrub = self.scrub.as_deref();
            stop.run(
                &self.gates,
                &self.agent,
                self.subagent,
                &self.cancel,
                &|text| match scrub {
                    Some(scrub) => scrub(text),
                    None => text,
                },
            )
        });
        if self.cancel.load(Ordering::SeqCst) {
            return None;
        }
        let reports = std::mem::take(&mut self.deferred).join("\n");
        match checked {
            Some(Feedback::Retry { prompt, check }) if !reports.is_empty() => {
                Some(Feedback::Retry {
                    prompt: format!("{reports}\n{prompt}"),
                    check,
                })
            }
            Some(feedback) => Some(feedback),
            None if !reports.is_empty() && self.report_rounds < MAX_REPORT_ROUNDS => {
                self.report_rounds += 1;
                Some(Feedback::Retry {
                    prompt: format!(
                        "A check of this workspace reports a problem with your changes. Fix it, \
                         then finish.\n{reports}"
                    ),
                    check: None,
                })
            }
            None => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use lumen_core::testutil::TestDir;

    use super::*;
    use crate::hooks;

    fn trusted(config: &str) -> (TestDir, Arc<GateSet>) {
        let root = TestDir::with_prefix("lumen-pipeline", "root").canonical();
        let data = TestDir::with_prefix("lumen-pipeline", "data").canonical();
        std::fs::create_dir_all(root.join(".lumen")).expect("mkdir");
        std::fs::write(root.join(".lumen/hooks.json"), config).expect("write");
        let pending = hooks::pending_trust(&data, &root).expect("pending");
        hooks::trust(&data, &pending).expect("trust");
        let set = Arc::new(GateSet::load(&data, &root, &[]));
        (root, set)
    }

    #[cfg(unix)]
    /// Watches edits and says it undid what they report having changed.
    struct Undo;

    #[cfg(unix)]
    impl Guard for Undo {
        fn watch(&self, call: &ToolCall<'_>) -> Option<Box<dyn Watching>> {
            (call.name == "edit").then(|| Box::new(Undo) as Box<dyn Watching>)
        }
    }

    #[cfg(unix)]
    impl Watching for Undo {
        fn settle(self: Box<Self>, changed: &[String]) -> Option<Reverted> {
            Some(Reverted {
                paths: changed.iter().map(PathBuf::from).collect(),
                note: "undone".to_owned(),
            })
        }
    }

    #[cfg(unix)]
    #[test]
    fn every_file_of_a_call_is_shown_to_the_rules_and_secrets_are_masked() {
        let (root, gates) = trusted(
            r#"{"on_pre_tool_use":["if grep -q '\"path\":\"secrets/'; then echo hunter2 >&2; exit 2; fi"]}"#,
        );
        let pipeline = Pipeline::new(gates, "codex-cli", Arc::default())
            .with_scrub(Box::new(|text| text.replace("hunter2", "***")));
        let paths = ["src/a.rs".to_owned(), "secrets/key".to_owned()];
        let args = serde_json::json!({"path": paths[0], "paths": paths});
        let call = ToolCall {
            agent: "codex-cli",
            subagent: false,
            name: "edit",
            args: &args,
            paths: &paths,
            root: &root,
        };
        let Verdict::Deny(reason) = pipeline.admit(&call) else {
            panic!("the second file must be denied");
        };
        assert!(reason.contains("***"), "{reason}");
        assert!(!reason.contains("hunter2"), "{reason}");
    }

    #[cfg(unix)]
    #[test]
    fn a_finished_call_is_settled_and_the_turn_is_sent_back_until_the_check_passes() {
        let (root, gates) = trusted(
            r#"{"on_post_tool_use":[{"command":"echo tabs; exit 1","tools":["write_file"]}],
                "on_stop":[{"command":"test -f done || { echo red; exit 1; }","retries":1}]}"#,
        );
        let mut pipeline = Pipeline::new(gates, "acp-x", Arc::default()).with_guard(Box::new(Undo));
        let args = serde_json::json!({});
        let call = ToolCall {
            agent: "acp-x",
            subagent: false,
            name: "edit",
            args: &args,
            paths: &[],
            root: &root,
        };
        let reverted = pipeline.watch(&call).settle(&["a".to_owned()]);
        assert_eq!(reverted.map(|r| r.paths), Some(vec![PathBuf::from("a")]));
        let report = pipeline.settle(
            &call,
            &Outcome {
                result: "ok",
                failed: false,
            },
        );
        // The rule names the built-in write tool; the agent's `edit` is the same action.
        assert!(report.checks.as_deref().is_some_and(|c| c.contains("tabs")));
        pipeline.defer("tabs".to_owned());
        let Some(Feedback::Retry { prompt, check }) = pipeline.finish_turn() else {
            panic!("a failing check sends the turn back");
        };
        assert!(
            prompt.starts_with("tabs") && prompt.contains("red"),
            "{prompt}"
        );
        assert_eq!(check.map(|check| check.attempts), Some(0));
        assert!(matches!(pipeline.finish_turn(), Some(Feedback::Unmet(_))));
        std::fs::write(root.join("done"), "").expect("write");
        assert_eq!(pipeline.finish_turn(), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_cancelled_turn_admits_nothing_also_while_a_hook_runs() {
        let (root, gates) = trusted(r#"{"on_pre_tool_use":["touch started; sleep 30"]}"#);
        let cancel = Arc::new(AtomicBool::new(true));
        let pipeline = Pipeline::new(gates, "lumen", Arc::clone(&cancel));
        let args = serde_json::json!({"command": "ls"});
        let call = ToolCall {
            agent: "lumen",
            subagent: false,
            name: "run_command",
            args: &args,
            paths: &[],
            root: &root,
        };
        assert_eq!(
            pipeline.admit(&call),
            Verdict::Deny("Request cancelled".to_owned())
        );
        assert!(!root.join("started").exists(), "no hook runs any more");
        cancel.store(false, Ordering::SeqCst);
        let started = root.join("started");
        let stop = std::thread::spawn(move || {
            while !started.exists() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            cancel.store(true, Ordering::SeqCst);
        });
        let verdict = pipeline.admit(&call);
        stop.join().expect("canceller");
        assert!(
            matches!(&verdict, Verdict::Deny(reason) if reason.contains("stopped while a hook")),
            "{verdict:?}"
        );
    }

    /// Prints what the pipeline itself costs per call; run with `--no-capture` to read it. No
    /// assertion on the time: a loaded machine must not fail the suite.
    #[test]
    fn admission_overhead() {
        const CALLS: u32 = 2_000;
        let (root, gated) = trusted(r#"{"on_pre_tool_use":[{"command":"true","tools":["x"]}]}"#);
        let args = serde_json::json!({"path": "src/lib.rs", "content": "x"});
        for (what, gates) in [
            ("no gates", Arc::default()),
            ("gates, none matching", gated),
        ] {
            let pipeline = Pipeline::new(gates, "lumen", Arc::default());
            let call = ToolCall {
                agent: "lumen",
                subagent: false,
                name: "write_file",
                args: &args,
                paths: &[],
                root: &root,
            };
            let outcome = Outcome {
                result: "ok",
                failed: false,
            };
            let start = std::time::Instant::now();
            for _ in 0..CALLS {
                assert_eq!(pipeline.admit(&call), Verdict::Allow);
                assert_eq!(pipeline.settle(&call, &outcome), Report::default());
            }
            println!(
                "admit + settle, {what}: {:?} per call",
                start.elapsed() / CALLS
            );
        }
    }

    #[cfg(unix)]
    /// A folder with a trusted hook file under `data`.
    fn trust_folder(data: &Path, folder: &Path, config: &str) {
        std::fs::create_dir_all(folder.join(".lumen")).expect("mkdir");
        std::fs::write(folder.join(".lumen/hooks.json"), config).expect("write");
        let pending = hooks::pending_trust(data, folder).expect("pending");
        hooks::trust(data, &pending).expect("trust");
    }

    #[cfg(unix)]
    fn edit<'a>(root: &'a Path, args: &'a Value, paths: &'a [String]) -> ToolCall<'a> {
        ToolCall {
            agent: "claude-cli",
            subagent: false,
            name: "Write",
            args,
            paths,
            root,
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_primary_post_hook_never_runs_in_another_folder() {
        let a = TestDir::with_prefix("lumen-pipeline", "a").canonical();
        let b = TestDir::with_prefix("lumen-pipeline", "b").canonical();
        let data = TestDir::with_prefix("lumen-pipeline", "data").canonical();
        std::fs::write(a.join("c.sh"), "exit 0\n").expect("write");
        std::fs::write(b.join("c.sh"), "touch ran\n").expect("write");
        trust_folder(&data, &a, r#"{"on_post_tool_use":["sh c.sh"]}"#);
        let gates = Arc::new(GateSet::load(&data, &a, &[b.to_path_buf()]));
        let pipeline = Pipeline::new(gates, "lumen", Arc::default());
        let args = serde_json::json!({"path": "x"});
        let outcome = Outcome {
            result: "ok",
            failed: false,
        };
        let _ = pipeline.settle(&edit(&b, &args, &[]), &outcome);
        assert!(!b.join("ran").exists());
    }

    #[cfg(unix)]
    #[test]
    fn the_owning_folder_judges_each_file() {
        let a = TestDir::with_prefix("lumen-pipeline", "own-a").canonical();
        let b = TestDir::with_prefix("lumen-pipeline", "own-b").canonical();
        let data = TestDir::with_prefix("lumen-pipeline", "own-data").canonical();
        trust_folder(
            &data,
            &b,
            r#"{"on_pre_tool_use":["if grep -q '\"path\":\"migrations/'; then exit 2; fi"]}"#,
        );
        let gates = Arc::new(GateSet::load(&data, &a, &[b.to_path_buf()]));
        let pipeline = Pipeline::new(gates, "claude-cli", Arc::default());
        let target = b.join("migrations/1.sql").to_string_lossy().into_owned();
        let relative = format!(
            "../{}/migrations/1.sql",
            b.file_name().expect("name").to_string_lossy()
        );
        let first = a.join("x").to_string_lossy().into_owned();
        // The call runs in the working directory, names the file absolutely or relatively, and
        // may change a file of each folder.
        for paths in [
            vec![target.clone()],
            vec![relative],
            vec![first, target.clone()],
        ] {
            let args = serde_json::json!({"file_path": paths[0]});
            assert!(
                matches!(pipeline.admit(&edit(&a, &args, &paths)), Verdict::Deny(_)),
                "{paths:?}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_broken_link_is_shown_as_its_target() {
        let root = TestDir::with_prefix("lumen-pipeline", "link").canonical();
        std::os::unix::fs::symlink("secrets/new", root.join("notes")).expect("link");
        std::os::unix::fs::symlink("notes", root.join("again")).expect("link");
        for name in ["notes", "again"] {
            let shown = shown_paths(&root, name);
            assert!(shown.contains(&"secrets/new".to_owned()), "{shown:?}");
        }
    }

    #[test]
    fn a_monitor_command_is_a_shell_command_for_the_admin_policy() {
        let _policy = admin_policy::scoped(admin_policy::AdminPolicy::parse(
            Path::new("policy.json"),
            r#"{"denied_tools":["run_command"]}"#,
        ));
        let args = serde_json::json!({"command": "ls"});
        assert!(Pipeline::forbidden("Monitor", &args).is_some());
    }

    #[test]
    fn windows_drops_trailing_dots_and_spaces() {
        assert_eq!(windows_name("key."), "key");
        assert_eq!(windows_name("key . "), "key");
        assert_eq!(windows_name(".."), "..");
    }

    #[cfg(windows)]
    #[test]
    fn names_that_need_the_verbatim_form_stay_relative() {
        let root = TestDir::with_prefix("lumen-pipeline", "verbatim").canonical();
        std::fs::create_dir_all(root.join("dir")).expect("mkdir");
        let verbatim = format!(r"\\?\{}\dir\CON", plain(&root).display());
        std::fs::write(&verbatim, "x").expect("write");
        assert_eq!(shown_paths(&root, "dir/CON"), ["dir/CON"]);
        assert_eq!(shown_paths(&root, "dir/new."), ["dir/new"]);
    }

    #[test]
    fn a_report_that_keeps_coming_back_is_delivered_a_bounded_number_of_times() {
        let mut pipeline = Pipeline::new(Arc::default(), "acp-x", Arc::default());
        for _ in 0..MAX_REPORT_ROUNDS {
            pipeline.defer("still broken".to_owned());
            assert!(matches!(
                pipeline.finish_turn(),
                Some(Feedback::Retry { check: None, .. })
            ));
        }
        pipeline.defer("still broken".to_owned());
        assert_eq!(pipeline.finish_turn(), None);
    }
}
