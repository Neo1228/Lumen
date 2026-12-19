//! Launch planning: the exact program, argv and environment that start an agent for a prompt,
//! and what to type into the terminal after it started.
//!
//! No shell is involved anywhere: the plan is an argv vector, so a prompt such as `- [ ] fix`,
//! `help` or `$(rm -rf ~)` is data, never syntax. Modes that cannot carry the prompt on argv
//! (or whose prompt is too large for it) produce a [`PostStart`] that pastes it once the TUI is
//! ready (see [`crate::ready`]).

use serde::{Deserialize, Serialize};

use crate::spec::{AgentSpec, Platform, PromptInjection, ReadySignal};

/// Windows caps the whole command line; larger prompts are pasted after start instead.
const WINDOWS_INLINE_LIMIT: usize = 24_000;
/// One argv entry is capped at 128 KiB on Linux; stay well below.
const UNIX_INLINE_LIMIT: usize = 100_000;
/// Fixed settle time after a paste before Enter, on top of host ingest time.
const SUBMIT_SETTLE_MS: u32 = 500;
/// Default wait for a composer-ready signal before pasting anyway.
pub const DEFAULT_READY_TIMEOUT_MS: u32 = 8_000;
const PASTE_START: &str = "\x1b[200~";
const PASTE_END: &str = "\x1b[201~";

/// What the agent may do without asking.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Permission {
    /// The CLI's own prompts (no flag).
    #[default]
    Manual,
    /// Approve what is safe.
    Auto,
    /// Never ask.
    Yolo,
}

/// Whether the prompt is sent or only placed in the input.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Delivery {
    #[default]
    Submit,
    /// Seed the input without pressing Enter.
    Draft,
}

/// A past session to continue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResumeTarget<'a> {
    pub id: &'a str,
    /// The agent's transcript file, for agents that resume from a path.
    pub transcript_path: Option<&'a str>,
}

/// Everything the planner needs.
#[derive(Clone, Debug)]
pub struct LaunchRequest<'a> {
    pub spec: &'a AgentSpec,
    /// Resolved executable replacing the spec's program (detected path or a user override).
    pub program: Option<&'a str>,
    /// Arguments that follow an overridden program (`npx @openai/codex`).
    pub prefix_args: &'a [String],
    pub platform: Platform,
    /// The user's own extra arguments, already split into tokens.
    pub user_args: &'a [String],
    /// The user's extra environment.
    pub user_env: &'a [(String, String)],
    pub model: Option<&'a str>,
    pub permission: Permission,
    pub prompt: Option<&'a str>,
    pub delivery: Delivery,
    pub resume: Option<ResumeTarget<'a>>,
    /// The process runs as root (Claude refuses its bypass flag then).
    pub is_root: bool,
    /// Typed line that precedes a pasted brief, for agents that need one.
    pub lead_line: Option<&'a str>,
}

impl<'a> LaunchRequest<'a> {
    /// A request with nothing but the agent.
    #[must_use]
    pub fn new(spec: &'a AgentSpec, platform: Platform) -> Self {
        Self {
            spec,
            program: None,
            prefix_args: &[],
            platform,
            user_args: &[],
            user_env: &[],
            model: None,
            permission: Permission::Manual,
            prompt: None,
            delivery: Delivery::Submit,
            resume: None,
            is_root: false,
            lead_line: None,
        }
    }
}

/// Why the plan differs from what was asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanNote {
    /// The user's own arguments already set the permission flag; the preset was not added.
    PermissionSetByUserArgs,
    /// Claude does not accept its bypass flag as root; it started without it.
    RootBypassDropped,
    /// The agent has no preset for the requested permission.
    PermissionUnsupported,
    /// The prompt is too large for argv; it is pasted after start.
    PromptTooLargeForArgv,
    /// Resume was asked but the agent has no resume form (or no transcript path was given).
    ResumeUnavailable,
    /// Draft delivery asked for a prompt of an agent that can only paste; Enter is withheld.
    DraftByPaste,
}

/// What to type into the terminal once the TUI is ready.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostStart {
    /// The prompt with escape bytes made inert.
    pub text: String,
    /// Typed (not pasted) words that come first.
    pub lead_line: Option<String>,
    pub signal: ReadySignal,
    pub timeout_ms: u32,
    /// Press Enter after the paste.
    pub submit: bool,
    pub submit_retry_delay_ms: u32,
    pub submit_retry_budget_ms: u32,
    pub line_settle_ms_per_line: u32,
    /// Windows hosts read console input records, so paste newlines are Alt+Enter.
    pub windows_paste_alt_enter: bool,
}

impl PostStart {
    /// The bytes to write: the lead line, then the prompt in a bracketed paste.
    #[must_use]
    pub fn paste_bytes(&self) -> Vec<u8> {
        let mut out = String::new();
        if let Some(lead) = &self.lead_line {
            out.extend(lead.chars().map(|c| if c.is_control() { ' ' } else { c }));
            out.push(' ');
        }
        out.push_str(PASTE_START);
        out.push_str(&self.text);
        out.push_str(PASTE_END);
        out.into_bytes()
    }

    /// Milliseconds to wait between the paste and Enter: a settle time, host ingest time and a
    /// per-line allowance.
    #[must_use]
    pub fn submit_delay_ms(&self, platform: Platform) -> u32 {
        let bytes = self.paste_bytes().len() as u64;
        let per_ms: u64 = if platform == Platform::Windows {
            64
        } else {
            4_096
        };
        let ingest = u32::try_from(bytes.div_ceil(per_ms)).unwrap_or(u32::MAX);
        let lines = u32::try_from(self.text.lines().count().max(1)).unwrap_or(u32::MAX);
        SUBMIT_SETTLE_MS
            .saturating_add(ingest)
            .saturating_add(lines.saturating_mul(self.line_settle_ms_per_line))
    }
}

/// The result of planning.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchPlan {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub post_start: Option<PostStart>,
    pub notes: Vec<PlanNote>,
}

impl LaunchPlan {
    /// Deterministic multi-line text of the plan, for golden files and diagnostics. Prompt text
    /// is shown JSON-escaped.
    #[must_use]
    pub fn describe(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("program: {}\n", self.program));
        out.push_str("args:\n");
        for arg in &self.args {
            out.push_str(&format!("  - {}\n", json_escape(arg)));
        }
        if !self.env.is_empty() {
            out.push_str("env:\n");
            for (key, value) in &self.env {
                out.push_str(&format!("  {key}={}\n", json_escape(value)));
            }
        }
        if let Some(post) = &self.post_start {
            out.push_str(&format!(
                "post-start: signal={:?} timeout={}ms submit={} retry-delay={}ms retry-budget={}ms line-settle={}ms alt-enter={}\n",
                post.signal,
                post.timeout_ms,
                post.submit,
                post.submit_retry_delay_ms,
                post.submit_retry_budget_ms,
                post.line_settle_ms_per_line,
                post.windows_paste_alt_enter,
            ));
            if let Some(lead) = &post.lead_line {
                out.push_str(&format!("  lead: {}\n", json_escape(lead)));
            }
            out.push_str(&format!("  paste: {}\n", json_escape(&post.text)));
        }
        if !self.notes.is_empty() {
            out.push_str(&format!("notes: {:?}\n", self.notes));
        }
        out
    }
}

fn json_escape(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_default()
}

/// Make escape bytes inert so a prompt cannot drive the TUI (`ESC` becomes `<ESC>`); NUL is dropped.
#[must_use]
pub fn sanitize_prompt(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\x1b' => out.push_str("<ESC>"),
            '\0' => {}
            other => out.push(other),
        }
    }
    out
}

/// The arguments and environment of `mode` for `spec`. Empty when the CLI has no such preset.
#[must_use]
pub fn permission_preset(
    spec: &AgentSpec,
    mode: Permission,
) -> (
    &'static [&'static str],
    &'static [(&'static str, &'static str)],
) {
    match mode {
        Permission::Manual => (&[], &[]),
        Permission::Auto => (spec.auto_args, spec.auto_env),
        Permission::Yolo => (spec.yolo_args, spec.yolo_env),
    }
}

/// True when the agent has a preset for `mode` (Manual is always available).
#[must_use]
pub fn supports_permission(spec: &AgentSpec, mode: Permission) -> bool {
    let (args, env) = permission_preset(spec, mode);
    mode == Permission::Manual || !args.is_empty() || !env.is_empty()
}

/// Claude and its Agent Teams mode refuse the bypass flag as root.
fn refuses_root_bypass(spec: &AgentSpec) -> bool {
    matches!(spec.id, "claude" | "claude-agent-teams")
}

/// Claude lets bypass run as root inside a declared sandbox.
fn declares_sandbox(env: &[(String, String)]) -> bool {
    env.iter().any(|(key, value)| {
        matches!(key.as_str(), "IS_SANDBOX" | "CLAUDE_CODE_BUBBLEWRAP") && !value.is_empty()
    })
}

fn has_option(args: &[String], flag: &str) -> bool {
    let prefix = format!("{flag}=");
    args.iter()
        .take_while(|arg| arg.as_str() != "--")
        .any(|arg| arg == flag || arg.starts_with(&prefix))
}

fn inline_limit(platform: Platform) -> usize {
    if platform == Platform::Windows {
        WINDOWS_INLINE_LIMIT
    } else {
        UNIX_INLINE_LIMIT
    }
}

fn merge_env(layers: &[Vec<(String, String)>]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for layer in layers {
        for (key, value) in layer {
            out.retain(|(k, _)| k != key);
            out.push((key.clone(), value.clone()));
        }
    }
    out
}

/// Plan one launch.
#[must_use]
pub fn plan(req: &LaunchRequest<'_>) -> LaunchPlan {
    let spec = req.spec;
    let mut notes: Vec<PlanNote> = Vec::new();
    let program = req.program.unwrap_or(spec.launch_program()).to_owned();

    // Layer 1: the arguments before the prompt.
    let mut args: Vec<String> = req.prefix_args.to_vec();
    let resume_form = req.resume.and_then(|target| {
        let resume = spec.resume?;
        let value = if resume.transcript_path {
            target.transcript_path?
        } else {
            target.id
        };
        Some((resume, value.to_owned()))
    });
    if req.resume.is_some() && resume_form.is_none() {
        notes.push(PlanNote::ResumeUnavailable);
    }
    let mut program = program;
    if let Some((resume, value)) = &resume_form {
        if let Some(over) = resume.program
            && req.program.is_none()
        {
            over.clone_into(&mut program);
        }
        let mut forms: Vec<String> = resume.args.iter().map(|a| (*a).to_owned()).collect();
        if resume.joined {
            if let Some(last) = forms.last_mut() {
                last.push_str(value);
            }
        } else {
            forms.push(value.clone());
        }
        args.extend(forms);
    } else {
        args.extend(spec.launch.iter().skip(1).map(|a| (*a).to_owned()));
    }
    args.extend(req.user_args.iter().cloned());

    // Permission preset.
    let (preset_args, preset_env) = permission_preset(spec, req.permission);
    if req.permission != Permission::Manual && preset_args.is_empty() && preset_env.is_empty() {
        notes.push(PlanNote::PermissionUnsupported);
    }
    let mut preset_args: Vec<String> = preset_args.iter().map(|a| (*a).to_owned()).collect();
    if req.permission == Permission::Yolo
        && req.is_root
        && refuses_root_bypass(spec)
        && !declares_sandbox(req.user_env)
        && preset_args
            .iter()
            .any(|arg| arg == "--dangerously-skip-permissions")
    {
        preset_args.clear();
        notes.push(PlanNote::RootBypassDropped);
    }
    let set_by_user = preset_args
        .iter()
        .filter(|arg| arg.starts_with("--"))
        .any(|flag| has_option(req.user_args, flag));
    if set_by_user {
        preset_args.clear();
        notes.push(PlanNote::PermissionSetByUserArgs);
    }
    args.extend(preset_args);

    // Model.
    if let (Some(flag), Some(model)) = (
        spec.model_flag,
        req.model.map(str::trim).filter(|m| !m.is_empty()),
    ) && !has_option(&args, flag)
    {
        args.push(flag.to_owned());
        args.push(model.to_owned());
    }

    // Environment layers: spec, permission preset, user (later wins).
    let spec_env: Vec<(String, String)> = spec
        .env
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    let preset_env: Vec<(String, String)> = preset_env
        .iter()
        .filter(|(k, _)| !req.user_env.iter().any(|(uk, _)| uk == k))
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    let mut env = merge_env(&[spec_env, preset_env, req.user_env.to_vec()]);

    // Prompt.
    let prompt = req
        .prompt
        .map(str::trim)
        .filter(|p| !p.is_empty() && req.resume.is_none())
        .map(sanitize_prompt)
        .filter(|p| !p.is_empty());
    let mut post_start: Option<PostStart> = None;
    if let Some(prompt) = prompt {
        let submit = req.delivery == Delivery::Submit;
        let fits = prompt.len() <= inline_limit(req.platform);
        let make_post = |prompt: String| PostStart {
            text: prompt,
            lead_line: spec
                .paste_needs_typed_request
                .then(|| req.lead_line.map(str::to_owned))
                .flatten(),
            signal: if submit {
                spec.submit_ready.or(spec.ready)
            } else {
                spec.ready
            }
            .unwrap_or(ReadySignal::RenderQuietAfterBracketedPaste),
            timeout_ms: if spec.ready_timeout_ms == 0 {
                DEFAULT_READY_TIMEOUT_MS
            } else {
                spec.ready_timeout_ms
            },
            submit,
            submit_retry_delay_ms: spec.submit_retry_delay_ms,
            submit_retry_budget_ms: spec.submit_retry_budget_ms,
            line_settle_ms_per_line: spec.line_settle_ms,
            windows_paste_alt_enter: spec.keys.windows_paste_alt_enter,
        };
        if submit {
            match spec.injection {
                PromptInjection::Argv if fits => {
                    push_argv_prompt(spec, &mut args, req.user_args, &prompt);
                }
                PromptInjection::FlagPrompt if fits => {
                    // `opencode run` takes a positional message; `--prompt` belongs to its TUI.
                    if req.user_args.first().is_some_and(|a| a == "run") {
                        if !args.iter().any(|a| a == "--") {
                            args.push("--".to_owned());
                        }
                    } else {
                        args.push("--prompt".to_owned());
                    }
                    args.push(prompt);
                }
                PromptInjection::FlagPromptInteractive if fits => {
                    args.push("--prompt-interactive".to_owned());
                    args.push(prompt);
                }
                PromptInjection::FlagInteractive if fits => {
                    args.push("-i".to_owned());
                    args.push(prompt);
                }
                PromptInjection::HermesQuery if fits => {
                    args = hermes_query_args(&args, &prompt);
                }
                PromptInjection::StdinAfterStart => post_start = Some(make_post(prompt)),
                _ => {
                    notes.push(PlanNote::PromptTooLargeForArgv);
                    post_start = Some(make_post(prompt));
                }
            }
        } else if let (Some(flag), true) = (spec.draft_flag, fits) {
            args.push(flag.to_owned());
            args.push(prompt);
        } else if let (Some(var), true) = (spec.draft_env, fits) {
            env = merge_env(&[env, vec![(var.to_owned(), prompt)]]);
        } else {
            notes.push(PlanNote::DraftByPaste);
            post_start = Some(make_post(prompt));
        }
    }

    LaunchPlan {
        program,
        args,
        env,
        post_start,
        notes,
    }
}

fn push_argv_prompt(spec: &AgentSpec, args: &mut Vec<String>, user_args: &[String], prompt: &str) {
    // Once options ended with `--`, a second one would become the prompt.
    let ended = user_args.iter().any(|a| a == "--");
    if spec.separator && !ended {
        args.push("--".to_owned());
    }
    // A prompt that is exactly a subcommand name keeps a trailing space so it stays a prompt.
    if spec.reserved_prompts.contains(&prompt) {
        args.push(format!("{prompt} "));
    } else {
        args.push(prompt.to_owned());
    }
}

/// `chat --query=<prompt> <args without the owned flags> --tui`.
fn hermes_query_args(args: &[String], prompt: &str) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    let mut iter = args.iter().peekable();
    let mut chat_removed = false;
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "chat" if !chat_removed => chat_removed = true,
            "--query" | "-q" => {
                iter.next();
            }
            "--tui" | "--cli" => {}
            other if other.starts_with("--query=") || other.starts_with("-q=") => {}
            other => kept.push(other.to_owned()),
        }
    }
    let mut out = vec!["chat".to_owned(), format!("--query={prompt}")];
    out.extend(kept);
    out.push("--tui".to_owned());
    out
}

/// True when the process runs as root (Unix only). Asked lazily: only a Yolo launch of an agent
/// that refuses bypass as root needs it.
#[must_use]
pub fn running_as_root() -> bool {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata("/proc/self").is_ok_and(|meta| meta.uid() == 0)
    }
    #[cfg(all(unix, not(target_os = "linux")))]
    {
        std::process::Command::new("id")
            .arg("-u")
            .output()
            .is_ok_and(|out| String::from_utf8_lossy(&out.stdout).trim() == "0")
    }
    #[cfg(not(unix))]
    {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::spec as lookup;

    fn spec(id: &str) -> &'static AgentSpec {
        lookup(id).expect("catalog entry")
    }

    fn argv(id: &str, prompt: &str) -> Vec<String> {
        let mut req = LaunchRequest::new(spec(id), Platform::Linux);
        req.prompt = Some(prompt);
        plan(&req).args
    }

    #[test]
    fn dash_prompts_stay_positional_after_the_separator() {
        for prompt in ["- [ ] fix the build", "-zz", "help", "--version", "exec"] {
            assert_eq!(argv("codex", prompt), ["--", prompt]);
            assert_eq!(argv("claude", prompt), ["--", prompt]);
        }
    }

    #[test]
    fn agents_without_a_separator_get_the_bare_positional() {
        // Droid takes the prompt as the last argument, no `--`.
        assert_eq!(argv("droid", "fix it"), ["fix it"]);
    }

    #[test]
    fn a_user_terminator_is_not_doubled() {
        let user = vec!["--debug".to_owned(), "--".to_owned()];
        let mut req = LaunchRequest::new(spec("claude"), Platform::Linux);
        req.user_args = &user;
        req.prompt = Some("--help");
        assert_eq!(plan(&req).args, ["--debug", "--", "--help"]);
    }

    #[test]
    fn reserved_prompts_keep_a_trailing_space() {
        assert_eq!(argv("minimax-code", "update"), ["--", "update "]);
        assert_eq!(
            argv("minimax-code", "update the deps"),
            ["--", "update the deps"]
        );
    }

    #[test]
    fn flag_modes_use_their_flag() {
        assert_eq!(argv("opencode", "hi"), ["--prompt", "hi"]);
        assert_eq!(argv("gemini", "hi"), ["--prompt-interactive", "hi"]);
        assert_eq!(argv("copilot", "hi"), ["-i", "hi"]);
    }

    #[test]
    fn opencode_run_uses_a_positional_message() {
        let user = vec!["run".to_owned()];
        let mut req = LaunchRequest::new(spec("opencode"), Platform::Linux);
        req.user_args = &user;
        req.prompt = Some("hi");
        assert_eq!(plan(&req).args, ["run", "--", "hi"]);
    }

    #[test]
    fn stdin_agents_paste_after_start() {
        let mut req = LaunchRequest::new(spec("aider"), Platform::Linux);
        req.prompt = Some("do the thing\nsecond line");
        let planned = plan(&req);
        assert!(planned.args.is_empty());
        let post = planned.post_start.expect("post start");
        assert!(post.submit);
        assert_eq!(post.signal, ReadySignal::RenderQuietAfterBracketedPaste);
        assert_eq!(
            post.paste_bytes(),
            b"\x1b[200~do the thing\nsecond line\x1b[201~"
        );
    }

    #[test]
    fn escape_bytes_in_a_prompt_are_inert() {
        let mut req = LaunchRequest::new(spec("aider"), Platform::Linux);
        req.prompt = Some("a\x1b[201~b\0c");
        let post = plan(&req).post_start.expect("post start");
        assert_eq!(post.text, "a<ESC>[201~bc");
    }

    #[test]
    fn hermes_query_rebuilds_the_command() {
        let user = vec![
            "--model".to_owned(),
            "x".to_owned(),
            "--query".to_owned(),
            "old".to_owned(),
        ];
        let mut req = LaunchRequest::new(spec("hermes"), Platform::Linux);
        req.user_args = &user;
        req.prompt = Some("do it");
        assert_eq!(
            plan(&req).args,
            ["chat", "--query=do it", "--model", "x", "--tui"]
        );
    }

    #[test]
    fn drafts_use_the_native_flag_then_the_env_var_then_a_paste() {
        let mut req = LaunchRequest::new(spec("claude"), Platform::Linux);
        req.prompt = Some("hello");
        req.delivery = Delivery::Draft;
        assert_eq!(plan(&req).args, ["--prefill", "hello"]);
        // An agent that seeds its input from an environment variable.
        let mut seeded = *spec("pi");
        seeded.draft_env = Some("LUMEN_SEED");
        let mut req = LaunchRequest::new(&seeded, Platform::Linux);
        req.prompt = Some("hello");
        req.delivery = Delivery::Draft;
        let planned = plan(&req);
        assert!(planned.args.is_empty());
        assert_eq!(planned.env, [("LUMEN_SEED".to_owned(), "hello".to_owned())]);
        let mut req = LaunchRequest::new(spec("aider"), Platform::Linux);
        req.prompt = Some("hello");
        req.delivery = Delivery::Draft;
        let planned = plan(&req);
        assert!(!planned.post_start.expect("paste").submit);
        assert!(planned.notes.contains(&PlanNote::DraftByPaste));
    }

    #[test]
    fn a_huge_prompt_falls_back_to_a_paste() {
        let big = "x".repeat(UNIX_INLINE_LIMIT + 1);
        let mut req = LaunchRequest::new(spec("codex"), Platform::Linux);
        req.prompt = Some(&big);
        let planned = plan(&req);
        assert!(planned.args.is_empty());
        assert!(planned.post_start.is_some());
        assert!(planned.notes.contains(&PlanNote::PromptTooLargeForArgv));
        // Windows has a much lower ceiling.
        let mid = "x".repeat(WINDOWS_INLINE_LIMIT + 1);
        let mut req = LaunchRequest::new(spec("codex"), Platform::Windows);
        req.prompt = Some(&mid);
        assert!(plan(&req).post_start.is_some());
    }

    #[test]
    fn permission_presets_apply_unless_the_user_set_them() {
        let mut req = LaunchRequest::new(spec("claude"), Platform::Linux);
        req.permission = Permission::Yolo;
        assert_eq!(plan(&req).args, ["--dangerously-skip-permissions"]);
        let user = vec!["--dangerously-skip-permissions".to_owned()];
        req.user_args = &user;
        let planned = plan(&req);
        assert_eq!(planned.args, ["--dangerously-skip-permissions"]);
        assert!(planned.notes.contains(&PlanNote::PermissionSetByUserArgs));
    }

    #[test]
    fn claude_drops_bypass_as_root_unless_sandboxed() {
        let mut req = LaunchRequest::new(spec("claude"), Platform::Linux);
        req.permission = Permission::Yolo;
        req.is_root = true;
        let planned = plan(&req);
        assert!(planned.args.is_empty());
        assert!(planned.notes.contains(&PlanNote::RootBypassDropped));
        let env = vec![("IS_SANDBOX".to_owned(), "1".to_owned())];
        req.user_env = &env;
        assert_eq!(plan(&req).args, ["--dangerously-skip-permissions"]);
    }

    #[test]
    fn env_presets_defer_to_the_users_env() {
        let mut req = LaunchRequest::new(spec("goose"), Platform::Linux);
        req.permission = Permission::Yolo;
        assert_eq!(
            plan(&req).env,
            [("GOOSE_MODE".to_owned(), "auto".to_owned())]
        );
        let env = vec![("GOOSE_MODE".to_owned(), "chat".to_owned())];
        req.user_env = &env;
        assert_eq!(plan(&req).env, env);
    }

    #[test]
    fn unsupported_presets_are_reported() {
        let mut req = LaunchRequest::new(spec("opencode"), Platform::Linux);
        req.permission = Permission::Yolo;
        let planned = plan(&req);
        assert!(planned.args.is_empty());
        assert!(planned.notes.contains(&PlanNote::PermissionUnsupported));
    }

    #[test]
    fn resume_builds_each_form() {
        let target = |id| ResumeTarget {
            id,
            transcript_path: Some("/t/x.jsonl"),
        };
        let go = |agent: &str| {
            let mut req = LaunchRequest::new(spec(agent), Platform::Linux);
            req.resume = Some(target("abc"));
            plan(&req)
        };
        assert_eq!(go("claude").args, ["--resume", "abc"]);
        assert_eq!(go("codex").args, ["resume", "abc"]);
        assert_eq!(go("copilot").args, ["--resume=abc"]);
        assert_eq!(go("pi").args, ["--session", "/t/x.jsonl"]);
        assert_eq!(go("antigravity").args, ["--conversation", "abc"]);
        assert_eq!(go("muse").args, ["resume", "abc"]);
        assert_eq!(go("dsh").args, ["--backend=dsh", "--resume", "abc"]);
        assert_eq!(go("dsh").program, "dsh-tui");
        // No resume form: reported, plain launch.
        let planned = go("aider");
        assert!(planned.notes.contains(&PlanNote::ResumeUnavailable));
    }

    #[test]
    fn model_is_added_once() {
        let mut req = LaunchRequest::new(spec("claude"), Platform::Linux);
        req.model = Some("opus");
        assert_eq!(plan(&req).args, ["--model", "opus"]);
        let user = vec!["--model=sonnet".to_owned()];
        req.user_args = &user;
        assert_eq!(plan(&req).args, ["--model=sonnet"]);
    }

    #[test]
    fn spec_env_and_overrides_are_layered() {
        let mut req = LaunchRequest::new(spec("claude-agent-teams"), Platform::Linux);
        assert_eq!(
            plan(&req).env,
            [(
                "CLAUDE_CODE_EXPERIMENTAL_AGENT_TEAMS".to_owned(),
                "1".to_owned()
            )]
        );
        let env = vec![(
            "CLAUDE_CODE_EXPERIMENTAL_AGENT_TEAMS".to_owned(),
            "0".to_owned(),
        )];
        req.user_env = &env;
        req.program = Some("/opt/bin/claude");
        let planned = plan(&req);
        assert_eq!(planned.env, env);
        assert_eq!(planned.program, "/opt/bin/claude");
    }

    #[test]
    fn submit_delay_grows_with_the_paste() {
        let post = PostStart {
            text: "x".repeat(40_960),
            lead_line: None,
            signal: ReadySignal::RenderQuietAfterBracketedPaste,
            timeout_ms: 8_000,
            submit: true,
            submit_retry_delay_ms: 0,
            submit_retry_budget_ms: 0,
            line_settle_ms_per_line: 45,
            windows_paste_alt_enter: false,
        };
        // 500 settle + ceil(40_978 / 4096) = 11 ingest + 1 line * 45.
        assert_eq!(post.submit_delay_ms(Platform::Linux), 556);
        assert!(post.submit_delay_ms(Platform::Windows) > 1_000);
    }
}
