//! The state side of `lumen-agents`: build the launch plan from the row and the user's settings,
//! pre-accept folder trust when the user opted in, and drive the post-start paste of a prompt
//! into a TUI that cannot take it on argv.

use std::time::{Duration, Instant};

use lumen_agents::Platform;
use lumen_agents::launch::{
    LaunchPlan, LaunchRequest, Permission, PlanNote, PostStart, ResumeTarget, plan, running_as_root,
};
use lumen_agents::ready::{Readiness, Screen, check};
use lumen_agents::trust::{self, Outcome, TrustContext};

use crate::State;
use crate::agent_launch::AgentCli;
use crate::pane_prefs::AgentPermission;
use crate::status::StatusMessage;
use crate::util::home_dir;

/// Output kept for the failure card's Copy button.
const FULL_OUTPUT_LINES: usize = 200;
const FULL_OUTPUT_BYTES: usize = 16 * 1024;

/// Environment variables that move an agent's config folder; read from the process and the
/// launch environment so folder trust lands where the agent will look.
const TRUST_ENV: [&str; 8] = [
    "CLAUDE_CONFIG_DIR",
    "CLAUDE_CODE_CUSTOM_OAUTH_URL",
    "CODEX_HOME",
    "COPILOT_HOME",
    "QWEN_CONFIG_DIR",
    "QWEN_CLI_HOME",
    "QWEN_HOME",
    "KIMI_CODE_HOME",
];

/// What one launch is made of, besides the catalog row.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LaunchChoices<'a> {
    /// The resolved executable.
    pub(crate) program: &'a str,
    /// Arguments that follow an overridden program (`npx @openai/codex`).
    pub(crate) prefix_args: &'a [String],
    pub(crate) user_args: &'a [String],
    pub(crate) env: &'a [(String, String)],
    pub(crate) model: Option<&'a str>,
    pub(crate) prompt: Option<&'a str>,
    pub(crate) resume: Option<ResumeTarget<'a>>,
    /// A preset's permission mode; `None` uses the agent's saved mode.
    pub(crate) permission: Option<AgentPermission>,
}

/// A prompt waiting to be typed into a started TUI.
#[derive(Clone, Debug)]
pub(crate) struct PostStartRun {
    post: PostStart,
    started: Instant,
    /// The terminal process the paste is for; a different one cancels it.
    process_id: Option<u32>,
    /// Set for a launch off screen: the paste follows this agent run's tab instead.
    hidden_run: Option<u64>,
    phase: Phase,
}

#[derive(Clone, Copy, Debug)]
enum Phase {
    /// Waiting for the composer.
    Waiting,
    /// Pasted; Enter (and one blind retry) still to send.
    Pasted {
        submit_at: Option<Instant>,
        retry_at: Option<Instant>,
    },
}

impl PostStartRun {
    pub(crate) fn new(post: PostStart, process_id: Option<u32>, hidden_run: Option<u64>) -> Self {
        Self {
            post,
            started: Instant::now(),
            process_id,
            hidden_run,
            phase: Phase::Waiting,
        }
    }
}

pub(crate) const fn permission_of(mode: AgentPermission) -> Permission {
    match mode {
        AgentPermission::Ask => Permission::Manual,
        AgentPermission::Auto => Permission::Auto,
        AgentPermission::Full => Permission::Yolo,
    }
}

impl State {
    /// The exact program, arguments, environment and post-start paste for one launch.
    pub(crate) fn plan_agent_launch(
        &mut self,
        row: &AgentCli,
        choices: &LaunchChoices<'_>,
    ) -> LaunchPlan {
        let LaunchChoices {
            program,
            prefix_args,
            user_args,
            env,
            model,
            prompt,
            resume,
            permission,
        } = *choices;
        let permission = permission_of(
            permission.unwrap_or_else(|| self.fleet.agent_launch.prefs.permission_for(row.id)),
        );
        let mut req = LaunchRequest::new(row.spec, Platform::current());
        req.program = Some(program);
        req.prefix_args = prefix_args;
        req.user_args = user_args;
        req.user_env = env;
        req.model = model;
        req.permission = permission;
        req.prompt = prompt;
        req.resume = resume;
        req.is_root = permission == Permission::Yolo && running_as_root();
        let planned = plan(&req);
        if planned.notes.contains(&PlanNote::RestrictedByAdmin) {
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "admin.launch_limited",
                &[("name", crate::i18n::Arg::Str(row.name))],
            ));
        }
        if planned.notes.contains(&PlanNote::RootBypassDropped) {
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "state.msg.name_does_not_use_full_access_as_root",
                &[("name", crate::i18n::Arg::Str(row.name))],
            ));
        }
        planned
    }

    /// With "trust folders automatically" on, pre-accept the trust prompt of the agent for the
    /// folder it starts in. Refusals (a home folder, a damaged config, an explicit "untrusted")
    /// leave the agent to ask.
    pub(crate) fn pre_trust_for_launch(&mut self, row: &AgentCli, user_env: &[(String, String)]) {
        if !self.fleet.agent_launch.prefs.trust_folders || row.spec.trust.is_none() {
            return;
        }
        let Some(home) = self.fleet.agent_launch.sessions_home().or_else(home_dir) else {
            return;
        };
        let mut env: Vec<(String, String)> = TRUST_ENV
            .iter()
            .filter_map(|name| {
                lumen_common::proc::login_env::var(name)
                    .ok()
                    .map(|value| ((*name).to_owned(), value))
            })
            .collect();
        env.extend(user_env.iter().cloned());
        let ctx = TrustContext {
            home: &home,
            env: &env,
            platform: Platform::current(),
            now_secs: lumen_core::timeutil::now_secs(),
        };
        match trust::grant_for(row.spec, &self.ws.cwd, &ctx) {
            Ok(Outcome::Granted(_) | Outcome::Unchanged | Outcome::Skipped(_)) => {}
            Err(err) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.could_not_mark_the_folder_trusted_for_name_err",
                    &[
                        ("name", crate::i18n::Arg::Str(row.name)),
                        (
                            "err",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                        ),
                    ],
                ));
            }
        }
    }

    /// The terminal output at the moment of a failure, bounded for the card.
    pub(crate) fn terminal_output_full(&self) -> String {
        let Some(session) = self.terms.term.session.as_ref() else {
            return String::new();
        };
        let text = session.transcript(FULL_OUTPUT_LINES).join("\n");
        if text.len() <= FULL_OUTPUT_BYTES {
            return text;
        }
        let mut start = text.len() - FULL_OUTPUT_BYTES;
        while !text.is_char_boundary(start) {
            start += 1;
        }
        text[start..].to_owned()
    }

    /// Drive the post-start paste: wait for the composer signal (or its timeout), paste the
    /// prompt, press Enter after the settle time, and once more after the agent's retry delay.
    /// True when something happened.
    pub(crate) fn poll_post_start(&mut self) -> bool {
        let Some(run) = self.fleet.agent_launch.post_start.as_mut() else {
            return false;
        };
        let session = match run.hidden_run {
            None => self
                .terms
                .term
                .session
                .as_mut()
                .filter(|session| session.process_id() == run.process_id),
            Some(id) => std::iter::once(&mut self.terms.term)
                .chain(
                    self.terms
                        .parked_terminals
                        .workspaces
                        .values_mut()
                        .flat_map(std::collections::BTreeMap::values_mut),
                )
                .find_map(|pane| pane.agent_session_mut(id)),
        };
        let Some(session) = session else {
            self.fleet.agent_launch.post_start = None;
            return true;
        };
        if session.exit_info().is_some() {
            self.fleet.agent_launch.post_start = None;
            return true;
        }
        let now = Instant::now();
        match run.phase {
            Phase::Waiting => {
                let rows = session.lines();
                let modes = session.modes();
                let screen = Screen {
                    bracketed_paste: modes.bracketed_paste,
                    alt_screen: modes.alt_screen,
                    cursor_visible: session.cursor_visible(),
                    rows: &rows,
                    quiet_ms: u64::try_from(session.quiet_for().as_millis()).unwrap_or(u64::MAX),
                    elapsed_ms: u64::try_from(run.started.elapsed().as_millis())
                        .unwrap_or(u64::MAX),
                };
                if check(run.post.signal, &screen, run.post.timeout_ms) == Readiness::Waiting {
                    return false;
                }
                session.write(&run.post.paste_bytes());
                if run.post.submit {
                    let delay = Duration::from_millis(u64::from(
                        run.post.submit_delay_ms(Platform::current()),
                    ));
                    let retry = Duration::from_millis(u64::from(run.post.submit_retry_delay_ms));
                    run.phase = Phase::Pasted {
                        submit_at: Some(now + delay),
                        retry_at: (!retry.is_zero()).then_some(now + delay + retry),
                    };
                    true
                } else {
                    self.fleet.agent_launch.post_start = None;
                    true
                }
            }
            Phase::Pasted {
                mut submit_at,
                mut retry_at,
            } => {
                let mut acted = false;
                if submit_at.is_some_and(|at| now >= at) {
                    session.write(b"\r");
                    submit_at = None;
                    acted = true;
                }
                if submit_at.is_none() && retry_at.is_some_and(|at| now >= at) {
                    session.write(b"\r");
                    retry_at = None;
                    acted = true;
                }
                if submit_at.is_none() && retry_at.is_none() {
                    self.fleet.agent_launch.post_start = None;
                    return true;
                }
                run.phase = Phase::Pasted {
                    submit_at,
                    retry_at,
                };
                acted
            }
        }
    }
}

impl State {
    /// Carry out one follow-up action of the failure card (`index` into its action list).
    pub fn agent_failure_act(&mut self, index: usize) {
        use lumen_agents::failure::FailureAction;
        let Some(failure) = self.fleet.agent_launch.failure.clone() else {
            return;
        };
        let Some(action) = failure.actions.get(index) else {
            return;
        };
        match action {
            FailureAction::Install(_) => self.copy_agent_install_hint(&failure.agent_id),
            FailureAction::OpenHomepage(_) => self.open_agent_homepage(&failure.agent_id),
            FailureAction::SignIn(argv) => self.run_agent_sign_in(&failure.agent_id, &argv.clone()),
            FailureAction::SignInSlash(slash) => {
                self.status = StatusMessage::info(crate::i18n::tr_args(
                    "a11y_i18n.josa.type_slash_to_sign_in",
                    &[
                        ("slash", crate::i18n::Arg::Str(slash)),
                        ("name", crate::i18n::Arg::Str(&failure.name)),
                    ],
                ));
            }
            FailureAction::EnableFolderTrust => {
                self.set_trust_folders(true);
                self.retry_agent_launch();
            }
            FailureAction::Retry => {
                self.retry_agent_launch();
            }
            FailureAction::CopyOutput => {
                let text = if failure.full_output.is_empty() {
                    failure.output
                } else {
                    failure.full_output
                };
                let ok = self.clipboard_set(&text);
                self.status = StatusMessage::from(if ok {
                    crate::i18n::tr("state.msg.copied_the_agent_output")
                } else {
                    crate::status::copy_failed().to_owned()
                });
            }
        }
    }

    /// Run the agent's sign-in command in a terminal tab, where the user sees and answers it.
    pub(crate) fn run_agent_sign_in(&mut self, id: &str, argv: &[String]) {
        let Some((program, rest)) = argv.split_first() else {
            return;
        };
        let row = self.agent_cli(id).cloned();
        let program = row
            .as_ref()
            .and_then(|row| row.status.path())
            .filter(|_| {
                row.as_ref()
                    .is_some_and(|r| r.spec.launch_program() == program)
            })
            .unwrap_or(program)
            .to_owned();
        let mut env = row
            .as_ref()
            .and_then(|row| crate::agent_launch::parse_env(&row.env).ok())
            .unwrap_or_default();
        for (key, value) in self.cli_account_env(id) {
            if !env.iter().any(|(existing, _)| *existing == key) {
                env.push((key, value));
            }
        }
        let title = row
            .as_ref()
            .map_or_else(|| program.clone(), |row| format!("{} sign in", row.name));
        self.fleet.agent_launch.failure = None;
        let _ = self.open_terminal_program(&program, rest, &env, &title);
    }
}
