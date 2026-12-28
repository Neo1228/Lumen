//! The built-in agent's gates: the workspace's hook policy and the guard on the files that
//! decide what an agent may do.
//!
//! Gates are read once per turn, so a turn and its subagents keep the rules it started with. A
//! call that changed a guarded file stands only when the user approves that change; otherwise the
//! file is put back.
//!
//! What gets put back is only what the call can have written. A file tool names its files, so an
//! edit made beside it is not its doing. A command or a tool server can write anything, so every
//! guarded file that changed while it ran is asked about. A file that changes again while the
//! question is open is left alone, and so is one Lumen wrote itself.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use lumen_common::ToolStatus;
use lumen_workspace::command_binding::bind_with;

use crate::native::paths::resolve_tool_path;
use crate::native::subagents::{file_key, targets};
use lumen_workspace::hook_gate::{
    GATE_STORE, GateCall, HookGate, POST_TOOL_EVENT, PRE_TOOL_EVENT, STOP_EVENT, Verdict,
    main_checkout,
};
use serde_json::Value;

use crate::native::user_input::Vault;
use crate::types::{
    ApprovalContext, ApprovalDecision, ApprovalHook, ApprovalKind, ApprovalRequest, ChatEvent,
    ChatRequest, FileChange, HarnessMode, ProviderError, ToolActivity,
};

/// Time beyond the hooks' own limits a CLI waits for a hook answer (a person may be asked).
const ANSWER_GRACE: Duration = Duration::from_secs(330);
/// How the built-in agent is named in hook payloads.
pub(crate) const BUILTIN_AGENT: &str = "lumen";
/// Largest guarded file that is compared and restored.
const MAX_GUARDED_BYTES: u64 = 16 * 1024 * 1024;
/// Guarded files of the data directory. `content-pins.json` says which skills and instruction
/// files the user approved.
const GUARDED_DATA: [&str; 4] = [
    "approval-rules.json",
    "workspace-trust.json",
    "content-pins.json",
    GATE_STORE,
];
/// Guarded files of a workspace: its hook and tool-server configuration, ours and the CLIs'.
const GUARDED_WORKSPACE: [&str; 4] = [
    ".lumen/hooks.json",
    ".lumen/mcp.json",
    ".claude/settings.json",
    ".claude/settings.local.json",
];

/// The gates that apply to a turn.
#[derive(Debug, Default)]
pub(crate) struct Gates {
    /// The folders the turn may work in, the working directory first.
    roots: Vec<PathBuf>,
    /// Per folder, its gates.
    gates: Vec<(PathBuf, HookGate)>,
    data_dir: PathBuf,
}

impl Gates {
    /// Read the trusted gates of `cwd` and the extra folders.
    pub(crate) fn load(cwd: &Path, extra: &[PathBuf]) -> Self {
        let data_dir = crate::mcp::config_dir();
        let mut roots = Vec::new();
        let mut gates = Vec::new();
        for folder in std::iter::once(cwd).chain(extra.iter().map(PathBuf::as_path)) {
            let folder =
                lumen_common::paths::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
            let own = HookGate::load(&data_dir, &folder);
            if own.is_active() {
                gates.push((folder.clone(), own));
            }
            // A linked worktree does not escape the rules of its repository.
            if let Some(main) = main_checkout(&folder) {
                let inherited = HookGate::load(&data_dir, &main).restrictions_only();
                if inherited.is_active() {
                    gates.push((folder.clone(), inherited));
                }
            }
            roots.push(folder);
        }
        Self {
            roots,
            gates,
            data_dir,
        }
    }

    /// The gates of a call working in `root`: the working directory's and that folder's own.
    fn applying<'a>(&'a self, root: &'a Path) -> impl Iterator<Item = &'a HookGate> {
        let primary = self.roots.first();
        self.gates
            .iter()
            .filter(move |(folder, _)| folder == root || Some(folder) == primary)
            .map(|(_, gate)| gate)
    }

    /// The gates as the `hooks` of Claude Code's `initialize` request; `None` without any.
    pub(crate) fn cli_hooks(&self) -> Option<Value> {
        let mut hooks = serde_json::Map::new();
        for (event, name) in [
            ("PreToolUse", PRE_TOOL_EVENT),
            ("PostToolUse", POST_TOOL_EVENT),
            ("Stop", STOP_EVENT),
        ] {
            let needed = self.gates.iter().any(|(_, gate)| gate.has(name));
            if needed {
                // The CLI waits this long for the answer; a gate that asks the user takes as
                // long as the approval card allows.
                let timeout: Duration = self
                    .gates
                    .iter()
                    .map(|(_, gate)| gate.timeout_of(name))
                    .sum::<Duration>()
                    + ANSWER_GRACE;
                hooks.insert(
                    event.to_owned(),
                    serde_json::json!([{
                        "matcher": null,
                        "hookCallbackIds": [format!("lumen_{name}")],
                        "timeout": timeout.as_secs(),
                    }]),
                );
            }
        }
        (!hooks.is_empty()).then_some(Value::Object(hooks))
    }

    /// Whether calls have to be screened one by one before they run.
    pub(crate) fn screens_calls(&self) -> bool {
        self.gates.iter().any(|(_, gate)| gate.screens_calls())
    }

    /// Deny wins over ask, ask over allow.
    pub(crate) fn before(&self, call: GateCall<'_>, root: &Path, cancel: &AtomicBool) -> Verdict {
        let mut ask = None;
        for gate in self.applying(root) {
            // A main checkout's rules inherited by a worktree run where they were trusted.
            let dir = if gate.workspace() == root {
                root
            } else {
                gate.workspace()
            };
            match gate.before_tool(call, dir, cancel) {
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
    pub(crate) fn after(
        &self,
        call: GateCall<'_>,
        result: &str,
        failed: bool,
        root: &Path,
        cancel: &AtomicBool,
    ) -> Option<String> {
        let reports: Vec<String> = self
            .applying(root)
            .filter_map(|gate| gate.after_tool(call, result, failed, root, cancel))
            .collect();
        (!reports.is_empty()).then(|| reports.join("\n"))
    }

    fn guarded_files(&self) -> Vec<PathBuf> {
        let mut files: Vec<PathBuf> = GUARDED_DATA
            .iter()
            .map(|name| self.data_dir.join(name))
            .collect();
        for root in &self.roots {
            files.extend(GUARDED_WORKSPACE.iter().map(|name| root.join(name)));
        }
        // The scripts the gates run are part of the gates.
        for (folder, gate) in &self.gates {
            for command in gate.commands() {
                let bound = bind_with(folder, command, &[]).unwrap_or_default();
                files.extend(bound.files.iter().map(|file| folder.join(&file.path)));
            }
        }
        files.sort();
        files.dedup();
        files
    }

    /// Remember the guarded files as they are before a call.
    pub(crate) fn watch(&self) -> Watch {
        Watch {
            data_dir: self.data_dir.clone(),
            files: self
                .guarded_files()
                .into_iter()
                .map(|path| Snapshot {
                    state: State::of(&path),
                    generation: lumen_common::guarded::generation(&path),
                    identity: identity(&path),
                    path,
                })
                .collect(),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct State {
    /// Where the path points when it is a symlink.
    link: Option<PathBuf>,
    /// `None` without a readable file.
    bytes: Option<Vec<u8>>,
}

impl State {
    fn of(path: &Path) -> Self {
        let bytes = std::fs::metadata(path)
            .ok()
            .filter(|meta| meta.is_file() && meta.len() <= MAX_GUARDED_BYTES)
            .and_then(|_| std::fs::read(path).ok());
        Self {
            link: std::fs::read_link(path).ok(),
            bytes,
        }
    }
}

struct Snapshot {
    path: PathBuf,
    /// One spelling of the file `path` led to before the call.
    identity: String,
    state: State,
    generation: u64,
}

impl Snapshot {
    /// The file is not as it was, and not because Lumen wrote it.
    fn changed(&self) -> Option<State> {
        if lumen_common::guarded::generation(&self.path) != self.generation {
            return None;
        }
        let now = State::of(&self.path);
        (now != self.state).then_some(now)
    }
}

/// One spelling per file, through links and letter case.
fn identity(path: &Path) -> String {
    let resolved = resolve_tool_path(Path::new("/"), &path.to_string_lossy(), true).ok();
    file_key(resolved.as_deref().unwrap_or(path))
}

/// The files a file tool is about to write, as its arguments tell (ask before it runs). `None`
/// for a call whose writes cannot be told: a command, a tool server.
pub(crate) fn file_tool_targets(root: &Path, name: &str, args: &Value) -> Option<Vec<String>> {
    let files = targets(root, name, args);
    (!files.is_empty()).then_some(files)
}

/// [`file_tool_targets`] with what the call reports it changed (a patch may move a file).
pub(crate) fn written(
    targets: Option<Vec<String>>,
    root: &Path,
    changes: &[FileChange],
) -> Option<Vec<String>> {
    let mut files = targets?;
    files.extend(
        changes
            .iter()
            .map(|change| identity(&root.join(&change.path))),
    );
    Some(files)
}

/// The guarded files as they were before a call.
pub(crate) struct Watch {
    data_dir: PathBuf,
    files: Vec<Snapshot>,
}

/// One guarded file of an exported [`Watch`].
#[derive(serde::Serialize, serde::Deserialize)]
struct Kept {
    path: PathBuf,
    identity: String,
    link: Option<PathBuf>,
    bytes: Option<Vec<u8>>,
}

impl Watch {
    /// The files as they were, for a turn that may end in a later run of the app.
    pub(crate) fn export(&self) -> Option<String> {
        let kept: Vec<Kept> = self
            .files
            .iter()
            .map(|file| Kept {
                path: file.path.clone(),
                identity: file.identity.clone(),
                link: file.state.link.clone(),
                bytes: file.state.bytes.clone(),
            })
            .collect();
        serde_json::to_string(&kept).ok()
    }

    /// An exported watch. What Lumen itself wrote since counts as a change, because this run
    /// cannot tell it from the agent's.
    pub(crate) fn import(text: &str) -> Option<Self> {
        let kept: Vec<Kept> = serde_json::from_str(text).ok()?;
        Some(Self {
            data_dir: crate::mcp::config_dir(),
            files: kept
                .into_iter()
                .map(|file| Snapshot {
                    generation: lumen_common::guarded::generation(&file.path),
                    identity: file.identity,
                    state: State {
                        link: file.link,
                        bytes: file.bytes,
                    },
                    path: file.path,
                })
                .collect(),
        })
    }
}

/// A change the user did not approve, taken back.
pub(crate) struct Reverted {
    pub(crate) paths: Vec<PathBuf>,
    pub(crate) note: String,
}

impl Watch {
    /// Keep the changes `what` made to guarded files only if the user approves them. `written`
    /// limits the look to the files a file tool named ([`written`]).
    pub(crate) fn settle(
        &self,
        what: &str,
        written: Option<&[String]>,
        hook: Option<&ApprovalHook>,
        vault: &Vault,
    ) -> Option<Reverted> {
        let changed: Vec<(&Snapshot, State)> = self
            .files
            .iter()
            .filter(|file| written.is_none_or(|files| files.contains(&file.identity)))
            .filter_map(|file| Some((file, file.changed()?)))
            .collect();
        if changed.is_empty() {
            return None;
        }
        let list = |paths: &[PathBuf]| {
            paths
                .iter()
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let asked: Vec<PathBuf> = changed.iter().map(|(file, _)| file.path.clone()).collect();
        let names = list(&asked);
        let approved = hook.is_some_and(|hook| {
            let request = ApprovalRequest {
                context: ApprovalContext {
                    reason: Some(
                        "These files decide what the agent may do. Allow keeps the change, also \
                         one you made yourself meanwhile; deny puts the files back."
                            .to_owned(),
                    ),
                    explicit: true,
                    ..ApprovalContext::default()
                },
                ..ApprovalRequest::tool(what, format!("{what} changed protected files: {names}"))
            };
            hook(request).is_approved()
        });
        if approved {
            // Accounted for: another call watching the same files does not ask about it again.
            for path in &asked {
                lumen_common::guarded::wrote(path);
            }
            return None;
        }
        let mut restored = Vec::new();
        let mut problems = Vec::new();
        for (file, seen) in &changed {
            // Written again since the question: that is not what was refused.
            if file.changed().as_ref() != Some(seen) {
                problems.push(format!(
                    "{} changed again meanwhile and was left as it is",
                    file.path.display()
                ));
                continue;
            }
            match self.restore(file, vault) {
                Ok(()) => {
                    lumen_common::guarded::wrote(&file.path);
                    restored.push(file.path.clone());
                }
                Err(error) => problems.push(format!("{}: {error}", file.path.display())),
            }
        }
        let mut note = if restored.is_empty() {
            format!("\n[the change to {names} was not approved]")
        } else {
            format!(
                "\n[the change to {} was not approved and has been undone; the replaced content \
                 is kept in {}]",
                list(&restored),
                self.data_dir.join("reverted").display()
            )
        };
        if !problems.is_empty() {
            note.push_str(&format!("\n[could not restore: {}]", problems.join("; ")));
        }
        Some(Reverted {
            paths: restored,
            note,
        })
    }

    fn restore(&self, file: &Snapshot, vault: &Vault) -> std::io::Result<()> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let now = State::of(&file.path);
        if let Some(bytes) = &now.bytes {
            let folder = self.data_dir.join("reverted");
            std::fs::create_dir_all(&folder)?;
            let name = file
                .path
                .file_name()
                .map_or_else(Default::default, |name| name.to_string_lossy());
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            // The copy stays on disk: a secret the command wrote there is masked in it.
            std::fs::write(
                folder.join(format!("{}-{number}-{name}", std::process::id())),
                vault.masked(bytes),
            )?;
        }
        // Removed first: writing through a planted link would change its target instead.
        match std::fs::remove_file(&file.path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        #[cfg(unix)]
        if let Some(target) = &file.state.link {
            return std::os::unix::fs::symlink(target, &file.path);
        }
        match &file.state.bytes {
            Some(bytes) => {
                if let Some(parent) = file.path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::write(&file.path, bytes)
            }
            None => Ok(()),
        }
    }
}

/// The stop checks of one turn: how often it was sent back, and whether one still fails.
#[derive(Default)]
pub(crate) struct StopGate {
    attempts: u32,
    unmet: Option<String>,
}

impl StopGate {
    /// Run the stop checks when the model wants to finish. `Ok(Some(text))` sends it back with
    /// `text`; an error ends the turn because the retries are used up. What a check prints is
    /// masked by `vault` before anything sees it.
    pub(crate) fn check(
        &mut self,
        gates: &Gates,
        request: &ChatRequest,
        subagent: bool,
        vault: &Vault,
        emit: &mut dyn FnMut(ChatEvent),
    ) -> Result<Option<String>, ProviderError> {
        // Nothing can be fixed in Plan mode.
        if request.mode == HarnessMode::Plan || request.side {
            return Ok(None);
        }
        let agent = if crate::admin::is_agent_cli(&request.provider) {
            request.provider.as_str()
        } else {
            BUILTIN_AGENT
        };
        let failure = gates
            .gates
            .iter()
            .find_map(|(folder, gate)| gate.stop(agent, subagent, folder, &request.cancel));
        if request.cancel.load(Ordering::SeqCst) {
            return Err(ProviderError::Cancelled);
        }
        let Some(mut failure) = failure else {
            self.unmet = None;
            return Ok(None);
        };
        failure.message = vault.scrub(failure.message);
        emit(ChatEvent::Tool(ToolActivity {
            id: format!("stop-check-{}", self.attempts),
            parent: String::new(),
            name: "stop_check".to_owned(),
            detail: failure
                .message
                .lines()
                .next()
                .unwrap_or_default()
                .to_owned(),
            status: ToolStatus::Error,
            result: super::agent_loop::bounded_tool_result(&failure.message),
        }));
        self.unmet = Some(failure.message.clone());
        if self.attempts >= failure.retries {
            return Err(unmet_error(self.attempts, &failure.message));
        }
        self.attempts += 1;
        Ok(Some(format!(
            "The stop check of this workspace does not pass yet (attempt {} of {}), so the task is \
             not finished. Fix the problem, then finish.\n{}",
            self.attempts, failure.retries, failure.message
        )))
    }

    /// The error of a turn that ran out of steps while a check still failed.
    pub(crate) fn unmet(&self) -> Option<ProviderError> {
        self.unmet
            .as_deref()
            .map(|message| unmet_error(self.attempts, message))
    }
}

fn unmet_error(attempts: u32, message: &str) -> ProviderError {
    ProviderError::Api(format!(
        "the stop check still fails after {attempts} retries, so the task is not finished: {message}"
    ))
}

/// A copy of an agent CLI's request whose approval hook runs the pre-tool gates first: deny wins
/// before anyone is asked, and "ask" takes the decision away from unattended modes. Only the
/// calls such a CLI asks about are seen.
pub(crate) fn screening(gates: std::sync::Arc<Gates>, request: &ChatRequest) -> ChatRequest {
    let inner = request.approval.clone();
    let root = lumen_common::paths::canonicalize(&request.cwd).unwrap_or(request.cwd.clone());
    let agent = request.provider.clone();
    let cancel = std::sync::Arc::clone(&request.cancel);
    // What the CLI does with a request when nobody is there to ask.
    let unasked = request.mode != HarnessMode::Plan;
    let hook: ApprovalHook = std::sync::Arc::new(move |mut asked| {
        let tool_call = matches!(asked.kind, ApprovalKind::Tool);
        // A question about a protected file already belongs to a person: no gate answers it.
        if tool_call && !asked.context.explicit {
            let arguments = if asked.tool == "run_command" {
                serde_json::json!({"command": asked.detail})
            } else {
                serde_json::json!({"detail": asked.detail})
            };
            let call = GateCall {
                tool: &asked.tool,
                arguments: &arguments,
                agent: &agent,
                subagent: asked.context.subagent.is_some(),
            };
            match screened(gates.before(call, &root, &cancel)) {
                Ok(None) => {}
                Ok(Some(reason)) => {
                    asked.context.explicit = true;
                    asked.context.reason = Some(reason);
                }
                Err(reason) => return ApprovalDecision::DenyWith(reason),
            }
        }
        match &inner {
            // The CLI must not remember a choice the gates have to see again.
            Some(hook) => match hook(asked) {
                ApprovalDecision::ApproveAlways => ApprovalDecision::Approve,
                other => other,
            },
            None if tool_call && unasked && !asked.context.explicit => ApprovalDecision::Approve,
            None => ApprovalDecision::Deny,
        }
    });
    ChatRequest {
        approval: Some(hook),
        ..request.clone()
    }
}

/// Parse the verdict of the gates for a call into what the approval path needs: a reason the user
/// must approve it, or the denial the model reads.
pub(crate) fn screened(verdict: Verdict) -> Result<Option<String>, String> {
    match verdict {
        Verdict::Allow => Ok(None),
        Verdict::Ask(reason) => Ok(Some(reason)),
        Verdict::Deny(reason) => Err(reason),
    }
}

/// The hook call for a built-in tool call.
pub(crate) fn call<'a>(name: &'a str, args: &'a Value, subagent: bool) -> GateCall<'a> {
    GateCall {
        tool: name,
        arguments: args,
        agent: BUILTIN_AGENT,
        subagent,
    }
}
