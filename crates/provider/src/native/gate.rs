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

use lumen_common::admin_policy::AdminPolicy;
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use lumen_common::ToolStatus;
use lumen_workspace::command_binding::bind_with;

use crate::decide::{Decision, decide};
use crate::native::paths::resolve_tool_path;
use crate::native::subagents::{file_key, targets};
use lumen_workspace::hook_gate::{
    GATE_STORE, GATE_STORE_BACKUP, GateCall, POST_TOOL_EVENT, PRE_TOOL_EVENT, STOP_EVENT, Verdict,
};
use lumen_workspace::tool_pipeline::{
    FailedCheck, Feedback, GateSet, Guard, Pipeline, Reverted, ToolCall, Watching, shown_paths,
};
use serde_json::{Map, Value};

use crate::native::approval::requires_approval;
use crate::native::user_input::Vault;
use crate::types::{
    ApprovalContext, ApprovalDecision, ApprovalHook, ApprovalKind, ApprovalRequest, ChatEvent,
    ChatRequest, HarnessMode, ProviderError, ToolActivity,
};

/// Time beyond the hooks' own limits a CLI waits for a hook answer (a person may be asked).
const ANSWER_GRACE: Duration = Duration::from_secs(330);
/// How the built-in agent is named in hook payloads.
pub(crate) const BUILTIN_AGENT: &str = "lumen";
/// Largest guarded file that is compared and restored.
const MAX_GUARDED_BYTES: u64 = 16 * 1024 * 1024;
/// Guarded files of the data directory. `content-pins.json` says which skills and instruction
/// files the user approved, `tool-oauth-hosts.json` which addresses of an MCP sign-in.
const GUARDED_DATA: [&str; 6] = [
    "approval-rules.json",
    "workspace-trust.json",
    "content-pins.json",
    lumen_core::paths::SIGN_IN_HOSTS_FILE,
    GATE_STORE,
    GATE_STORE_BACKUP,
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
    /// The hooks, shared with the tool pipelines of the turn.
    set: Arc<GateSet>,
    data_dir: PathBuf,
}

impl Gates {
    /// Read the trusted gates of `cwd` and the extra folders.
    pub(crate) fn load(cwd: &Path, extra: &[PathBuf]) -> Self {
        let data_dir = crate::mcp::config_dir();
        Self {
            set: Arc::new(GateSet::load(&data_dir, cwd, extra)),
            data_dir,
        }
    }

    /// The gates of an external agent's turn: a side request has no tools.
    pub(crate) fn for_turn(request: &ChatRequest) -> Self {
        if request.side {
            Self::default()
        } else {
            Self::load(&request.cwd, &request.extra_roots)
        }
    }

    /// The tool pipeline of a turn of the external agent `agent`.
    pub(crate) fn pipeline(&self, request: &ChatRequest, agent: &str) -> Pipeline {
        let pipeline = Pipeline::new(Arc::clone(&self.set), agent, Arc::clone(&request.cancel));
        // Nothing can be fixed in Plan mode.
        if request.mode == HarnessMode::Plan || request.side {
            pipeline.without_stop_checks()
        } else {
            pipeline
        }
    }

    /// The gates as the `hooks` of Claude Code's `initialize` request; `None` without any.
    pub(crate) fn cli_hooks(&self) -> Option<Value> {
        let mut hooks = Map::new();
        for (event, name) in [
            ("PreToolUse", PRE_TOOL_EVENT),
            ("PostToolUse", POST_TOOL_EVENT),
            // A call that failed may still have written: its checks run too.
            ("PostToolUseFailure", POST_TOOL_EVENT),
            ("Stop", STOP_EVENT),
        ] {
            let needed = self.set.iter().any(|(_, gate)| gate.has(name));
            if needed {
                // The CLI waits this long for the answer; a gate that asks the user takes as
                // long as the approval card allows.
                let timeout: Duration = self
                    .set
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
        self.set.screens_calls()
    }

    /// Deny wins over ask, ask over allow.
    pub(crate) fn before(&self, call: GateCall<'_>, root: &Path, cancel: &AtomicBool) -> Verdict {
        self.set.before(call, root, cancel)
    }

    fn guarded_files(&self) -> Vec<PathBuf> {
        let mut files: Vec<PathBuf> = GUARDED_DATA
            .iter()
            .map(|name| self.data_dir.join(name))
            .collect();
        for root in self.set.roots() {
            files.extend(GUARDED_WORKSPACE.iter().map(|name| root.join(name)));
        }
        // The scripts the gates run are part of the gates.
        for (folder, gate) in self.set.iter() {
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

impl Watch {
    /// Keep the changes `what` made to guarded files only if the user approves them. `written`
    /// limits the look to the files a file tool named.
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
                Ok(backup) => {
                    lumen_common::guarded::wrote(&file.path);
                    restored.push(file.path.clone());
                    if let Some(error) = backup {
                        problems.push(format!(
                            "{}: restored, but the replaced content could not be kept: {error}",
                            file.path.display()
                        ));
                    }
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

    /// Keep a copy of what is there now.
    fn keep_replaced(&self, file: &Snapshot, vault: &Vault) -> std::io::Result<()> {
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
        Ok(())
    }

    /// Put the file back. A backup that cannot be written does not keep a refused change in
    /// place; its error is returned beside the success.
    fn restore(&self, file: &Snapshot, vault: &Vault) -> std::io::Result<Option<std::io::Error>> {
        let backup = self.keep_replaced(file, vault).err();
        let remove = || match std::fs::remove_file(&file.path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
        #[cfg(unix)]
        if let Some(target) = &file.state.link {
            remove()?;
            std::os::unix::fs::symlink(target, &file.path)?;
            return Ok(backup);
        }
        match &file.state.bytes {
            Some(bytes) => {
                if let Some(parent) = file.path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                // Removed first when it is a link: writing through it would change its target.
                if std::fs::symlink_metadata(&file.path).is_ok_and(|meta| meta.is_symlink()) {
                    remove()?;
                }
                write_whole(&file.path, bytes)?;
            }
            None => remove()?,
        }
        Ok(backup)
    }
}

/// Replace the file at `path` through a synced temporary file, so a crash or a full disk leaves
/// the old or the new content and never a torn one.
pub(crate) fn write_whole(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    crate::native::fs_tools::write_atomic(path, contents)
}

/// The files a built-in call writes that its arguments do not name: those of a patch. Only looked
/// up when gates screen calls.
pub(crate) fn patched_files(gates: &Gates, root: &Path, name: &str, args: &Value) -> Vec<String> {
    if !gates.screens_calls() || !matches!(name, "apply_patch" | "edit") {
        return Vec::new();
    }
    crate::native::subagents::written_files(root, name, args)
}

/// The protected files as a pipeline [`Guard`]: a call that can change something is watched, and
/// what it did to them without the user's say is taken back.
struct FileGuard {
    gates: Arc<Gates>,
    hook: Option<ApprovalHook>,
    vault: Vault,
}

impl Guard for FileGuard {
    fn watch(&self, call: &ToolCall<'_>) -> Option<Box<dyn Watching>> {
        // Only a call that can change something can touch the protected files.
        if !requires_approval(call.name, call.args) {
            return None;
        }
        let watch = self.gates.watch();
        // A file tool names its files; a command or a tool server can write anything.
        let targets = (!crate::mcp::runs_on_mcp(call.name))
            .then(|| file_tool_targets(call.root, call.name, call.args))
            .flatten();
        Some(Box::new(WatchedCall {
            watch,
            what: call.name.to_owned(),
            root: call.root.to_path_buf(),
            targets,
            hook: self.hook.clone(),
            vault: self.vault.clone(),
        }))
    }
}

struct WatchedCall {
    watch: Watch,
    what: String,
    root: PathBuf,
    targets: Option<Vec<String>>,
    hook: Option<ApprovalHook>,
    vault: Vault,
}

impl Watching for WatchedCall {
    fn settle(self: Box<Self>, changed: &[String]) -> Option<Reverted> {
        // A patch may move a file: what the call reports it changed counts too.
        let written = self.targets.map(|mut files| {
            files.extend(changed.iter().map(|path| identity(&self.root.join(path))));
            files
        });
        self.watch.settle(
            &self.what,
            written.as_deref(),
            self.hook.as_ref(),
            &self.vault,
        )
    }
}

/// The tool pipeline of a turn of the built-in agent or of a direct model loop: the gate hooks,
/// the protected files, and the secrets typed this turn masked in everything that leaves.
pub(crate) fn builtin_pipeline(
    gates: &Arc<Gates>,
    request: &ChatRequest,
    subagent: bool,
    vault: &Vault,
) -> Pipeline {
    let masked = vault.clone();
    gates
        .pipeline(request, BUILTIN_AGENT)
        .for_subagent(subagent)
        .with_guard(Box::new(FileGuard {
            gates: Arc::clone(gates),
            hook: request.approval.clone(),
            vault: vault.clone(),
        }))
        .with_scrub(Box::new(move |text| masked.scrub(text)))
}

/// Run the stop checks when a model of the built-in agent wants to finish. `Ok(Some(text))` sends
/// it back with `text`; an error ends the turn because the retries are used up.
pub(crate) fn finish_turn(
    pipeline: &mut Pipeline,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<Option<String>, ProviderError> {
    // Nothing can be fixed in Plan mode.
    if request.mode == HarnessMode::Plan || request.side {
        return Ok(None);
    }
    let feedback = pipeline.finish_turn();
    if request.cancel.load(Ordering::SeqCst) {
        return Err(ProviderError::Cancelled);
    }
    stop_prompt(feedback, emit)
}

/// The error of a turn that ran out of steps while a stop check still failed.
pub(crate) fn unmet_stop(pipeline: &Pipeline) -> Option<ProviderError> {
    pipeline.unmet().map(|check| unmet_error(&check))
}

/// What the pipeline says about a turn that wants to end: `Ok(Some(text))` sends the agent back
/// with `text`, an error fails the turn. A failing stop check gets its row in the transcript.
pub(crate) fn stop_prompt(
    feedback: Option<Feedback>,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<Option<String>, ProviderError> {
    let mut row = |check: &FailedCheck| {
        emit(ChatEvent::Tool(ToolActivity {
            id: format!("stop-check-{}", check.attempts),
            parent: String::new(),
            name: "stop_check".to_owned(),
            detail: check.message.lines().next().unwrap_or_default().to_owned(),
            status: ToolStatus::Error,
            result: super::agent_loop::bounded_tool_result(&check.message),
        }));
    };
    match feedback {
        None => Ok(None),
        Some(Feedback::Retry { prompt, check }) => {
            if let Some(check) = &check {
                row(check);
            }
            Ok(Some(prompt))
        }
        Some(Feedback::Unmet(check)) => {
            row(&check);
            Err(unmet_error(&check))
        }
    }
}

fn unmet_error(check: &FailedCheck) -> ProviderError {
    ProviderError::Api(format!(
        "the stop check still fails after {} retries, so the task is not finished: {}",
        check.attempts, check.message
    ))
}

thread_local! {
    /// Set while a backend asks about a call the gates have already seen with its arguments.
    static PRESCREENED: Cell<bool> = const { Cell::new(false) };
}

/// The approval hook for a call the backend put through its pipeline: [`screening`] does not ask
/// the gates about it a second time.
pub(crate) fn already_screened(hook: &ApprovalHook) -> ApprovalHook {
    let hook = Arc::clone(hook);
    Arc::new(move |asked| {
        let before = PRESCREENED.replace(true);
        let decision = hook(asked);
        PRESCREENED.set(before);
        decision
    })
}

/// A tool call of an external agent with the argument object its hooks are given: `path`,
/// `paths`, `command`, `raw` (what the agent sent) and `detail` (the line the user sees).
#[derive(Debug)]
pub(crate) struct ExternalCall {
    name: String,
    paths: Vec<String>,
    arguments: Value,
    subagent: bool,
}

impl ExternalCall {
    /// `files` are the files the call writes, as the agent names them; `cwd` is the turn's
    /// working directory.
    pub(crate) fn new(
        cwd: &Path,
        name: &str,
        files: &[String],
        command: Option<&str>,
        detail: &str,
        raw: Value,
    ) -> Self {
        let mut paths: Vec<String> = Vec::new();
        for path in files.iter().flat_map(|file| shown_paths(cwd, file)) {
            if !paths.contains(&path) {
                paths.push(path);
            }
        }
        let mut arguments = Map::new();
        if let Some(path) = paths.first() {
            arguments.insert("path".to_owned(), Value::String(path.clone()));
            arguments.insert("paths".to_owned(), serde_json::json!(paths));
        }
        if let Some(command) = command {
            arguments.insert("command".to_owned(), Value::String(command.to_owned()));
        }
        arguments.insert("detail".to_owned(), Value::String(detail.to_owned()));
        arguments.insert("raw".to_owned(), raw);
        Self {
            name: name.to_owned(),
            paths,
            arguments: Value::Object(arguments),
            subagent: false,
        }
    }

    pub(crate) fn subagent(mut self, subagent: bool) -> Self {
        self.subagent = subagent;
        self
    }

    /// Whether the files the call writes are told.
    pub(crate) fn names_files(&self) -> bool {
        !self.paths.is_empty()
    }

    pub(crate) fn call<'a>(&'a self, agent: &'a str, root: &'a Path) -> ToolCall<'a> {
        ToolCall {
            agent,
            subagent: self.subagent,
            name: &self.name,
            args: &self.arguments,
            paths: &self.paths,
            root,
        }
    }
}

/// A copy of an agent CLI's request whose approval hook screens each call before anyone is
/// asked: the pre-tool `gates` first ("ask" takes the decision away from unattended modes), then
/// the administrator `policy`. Deny wins, and the CLI cannot grant itself "always allow" past
/// either. Only the calls such a CLI asks about are seen. A backend that screens a call with its
/// real arguments marks the request ([`already_screened`]); any other one is screened by what it
/// says.
pub(crate) fn screening(
    request: &ChatRequest,
    gates: Option<Arc<Gates>>,
    policy: Option<Arc<AdminPolicy>>,
) -> ChatRequest {
    let inner = request.approval.clone();
    let root = lumen_common::paths::canonicalize(&request.cwd).unwrap_or(request.cwd.clone());
    let agent = request.provider.clone();
    let cancel = Arc::clone(&request.cancel);
    let mode = request.mode;
    let hook: ApprovalHook = Arc::new(move |mut asked| {
        let tool_call = matches!(asked.kind, ApprovalKind::Tool);
        // An agent CLI's commit or push that would carry a key is named on its card.
        if tool_call
            && let Some(reason) =
                crate::approval_risk::secret_reason_for_request(&asked.tool, &asked.detail, &root)
        {
            asked.context.explicit = true;
            asked.context.reason = Some(reason);
        }
        // A question about a protected file already belongs to a person: no gate answers it.
        if tool_call
            && !asked.context.explicit
            && !PRESCREENED.get()
            && let Some(gates) = &gates
        {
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
        if tool_call
            && let Some(policy) = &policy
            && let Err(reason) = policy.check_tool(&asked.tool, Some(&asked.detail))
        {
            return ApprovalDecision::DenyWith(reason);
        }
        match &inner {
            // The CLI must not remember a choice that has to be screened again.
            Some(hook) => match hook(asked) {
                ApprovalDecision::ApproveAlways => ApprovalDecision::Approve,
                other => other,
            },
            None if tool_call
                && decide(mode, asked.context.explicit, false, false) == Decision::Run =>
            {
                ApprovalDecision::Approve
            }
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
