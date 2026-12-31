//! Provider failures for people: one plain sentence per cause, the raw text behind "Details",
//! and the buttons that can get past it.

use lumen_core::session::{FailedOn, Msg};
use lumen_provider::{Failure, FailureCause};

use crate::State;
use crate::connections::ProviderFix;
use lumen_i18n::Arg;

/// What went wrong with a turn, as far as its text tells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ErrorKind {
    SignIn,
    UsageLimit,
    RateLimit,
    Network,
    ModelUnavailable,
    ContextTooLong,
    CliMissing,
    ServiceBusy,
    Other,
}

/// A way past a failure. The first one of a kind is the likelier fix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorAction {
    SignIn,
    OpenSettings,
    Retry,
    SwitchModel,
    Install,
    Compact,
    /// Go on past a spending pause.
    Continue,
}

// The codes and types providers document, then the words their CLIs use.
/// Spent allowances that arrive as 429 or 400, not only as 402.
const SPENT: &[&str] = &[
    "billing_error",
    "credit_balance_exhausted",
    "spend_limit",
    "usage_limit_exceeded",
    "insufficient_quota",
];
const BUSY: &[&str] = &["overloaded_error", "server_is_overloaded", "timeout_error"];
/// A refused permission is not a missing sign-in.
const FORBIDDEN: &[&str] = &["permission_error"];
const CLI_MISSING: &[&str] = &[
    "executable not found",
    "cannot start agent",
    "command not found",
    "cli is not installed",
];
const CONTEXT: &[&str] = &[
    "context_length",
    "context length",
    "context window",
    "prompt is too long",
    "input is too long",
    "maximum context",
    "request_too_large",
    "http 413",
];
const TLS: &[&str] = &["certificate", "tls handshake"];
const MODEL: &[&str] = &[
    "model_not_found",
    "model not found",
    "model_access_denied",
    "unknown model",
    "invalid model",
    "unsupported model",
    "model is not supported",
    "not_found_error: model",
];
const SIGN_IN: &[&str] = &[
    "/login",
    "not logged in",
    "not signed in",
    "not authenticated",
    "authentication_error",
    "authentication failed",
    "invalid api key",
    "invalid x-api-key",
    "missing api key",
];
const NETWORK: &[&str] = &[
    "could not connect",
    "connection refused",
    "connection reset",
    "connection closed",
    "network",
    "dns error",
    "failed to resolve",
    "error sending request",
    "timed out",
    "unreachable",
];

impl ErrorKind {
    /// The kind of the raw (English) provider text `raw`.
    #[must_use]
    pub(crate) fn of(raw: &str) -> Self {
        Self::of_failure(&Failure::from_text(raw))
    }

    fn of_failure(failure: &Failure) -> Self {
        let lower = failure.message.to_ascii_lowercase();
        let has = |phrases: &[&str]| phrases.iter().any(|phrase| lower.contains(phrase));
        if has(CLI_MISSING) {
            Self::CliMissing
        } else if has(CONTEXT) {
            Self::ContextTooLong
        } else if has(MODEL) || (lower.contains("model") && lower.contains("does not exist")) {
            Self::ModelUnavailable
        } else if has(SPENT) {
            Self::UsageLimit
        } else if has(BUSY) {
            Self::ServiceBusy
        } else {
            match failure.cause {
                FailureCause::UsageLimit => Self::UsageLimit,
                FailureCause::RateLimit => Self::RateLimit,
                FailureCause::Auth if has(FORBIDDEN) => Self::Other,
                FailureCause::Auth => Self::SignIn,
                FailureCause::Server => Self::ServiceBusy,
                FailureCause::Certificate => Self::Network,
                _ if has(SIGN_IN) => Self::SignIn,
                FailureCause::Other if has(NETWORK) || has(TLS) => Self::Network,
                FailureCause::Cancelled | FailureCause::Other => Self::Other,
            }
        }
    }
}

/// Longest unknown cause that reads as part of a sentence.
const SENTENCE_CHARS: usize = 160;

/// Text shown in an errored assistant message: the sentence, then the raw detail in its own
/// code span (see [`split_error_detail`]). `agent` is the provider label.
pub(crate) fn friendly_error(failure: &Failure, agent: &str) -> String {
    let language = lumen_i18n::current();
    friendly_error_in(language, failure, agent)
}

fn friendly_error_in(language: crate::Language, failure: &Failure, agent: &str) -> String {
    let raw = failure.message.as_str();
    if failure.cause == FailureCause::Cancelled {
        return lumen_i18n::error_text::localize_in(language, raw);
    }
    let raw_line = raw.replace('`', "'").replace(['\r', '\n'], " ");
    // The typed cause, not the words: a server's own text must not pose as a refusal.
    if failure.cause == FailureCause::Certificate
        && let Some(host) = lumen_common::net_tls::refused_host(raw)
    {
        let args = [("agent", Arg::Str(agent)), ("host", Arg::Str(host))];
        let lead = lumen_i18n::text_args(language, "ui_polish.error.certificate", &args);
        return format!("{lead}\n\n`{}`", raw_line.trim());
    }
    let key = match ErrorKind::of_failure(failure) {
        ErrorKind::UsageLimit => "state.status.usage_limit",
        ErrorKind::RateLimit => "state.status.rate_limited",
        ErrorKind::ServiceBusy => "state.status.service_busy",
        ErrorKind::SignIn => "ui_polish.error.sign_in",
        ErrorKind::Network => "ui_polish.error.network",
        ErrorKind::ModelUnavailable => "ui_polish.error.model",
        ErrorKind::ContextTooLong => "ui_polish.error.context",
        ErrorKind::CliMissing => "ui_polish.error.cli_missing",
        ErrorKind::Other => {
            // Localized before the trim: templates keep their closing period.
            let detail = lumen_i18n::error_text::localize_in(language, raw);
            if detail.chars().count() <= SENTENCE_CHARS && !detail.trim().contains('\n') {
                return lumen_i18n::text_args(
                    language,
                    "state.status.response_failed",
                    &[
                        ("agent", Arg::Str(agent)),
                        ("detail", Arg::Str(detail.trim_end_matches(['.', '。']))),
                    ],
                );
            }
            "ui_polish.error.unknown"
        }
    };
    let lead = lumen_i18n::text_args(language, key, &[("agent", Arg::Str(agent))]);
    format!("{lead}\n\n`{}`", raw_line.trim())
}

/// An errored reply in its three parts: what the model had said, the sentence about the failure
/// and the raw detail. `None` for text that carries no detail.
#[must_use]
pub fn split_error_detail(text: &str) -> Option<(&str, &str, &str)> {
    let (head, detail) = text.strip_suffix('`')?.rsplit_once("\n\n`")?;
    if detail.contains(['`', '\n']) {
        return None;
    }
    let (partial, lead) = head.rsplit_once("\n\n").unwrap_or(("", head));
    Some((partial, lead, detail))
}

impl State {
    /// The provider and model the picker holds.
    pub(crate) fn picked_provider(&self) -> FailedOn {
        FailedOn {
            provider: self.models.provider.clone(),
            model: self.models.model.clone(),
        }
    }

    /// Who the buttons of failed reply `msg` act on: whoever was answering when it failed, else
    /// the picker (a reply saved without it).
    #[must_use]
    pub fn failed_on(&self, msg: &Msg) -> FailedOn {
        msg.failed_on
            .as_deref()
            .cloned()
            .unwrap_or_else(|| self.picked_provider())
    }

    /// The buttons for failed reply `msg`: at most two. `latest` is the chat's last turn, the
    /// only one that can be sent again.
    #[must_use]
    pub fn error_recoveries(&self, msg: &Msg, latest: bool) -> Vec<ErrorAction> {
        // Nothing failed: sending again, another model or signing in would not get past it.
        if Self::is_spend_pause(msg) {
            return latest
                .then_some(ErrorAction::Continue)
                .into_iter()
                .collect();
        }
        let raw = split_error_detail(&msg.text).map_or(msg.text.as_str(), |(_, _, detail)| detail);
        let provider = self.failed_on(msg).provider;
        let traits = lumen_provider::provider_traits(&provider);
        let cli = traits.cli;
        let retry = latest && self.can_retry_last_turn();
        let installable = cli || traits.acp_agent;
        let wanted: &[ErrorAction] = match ErrorKind::of(raw) {
            ErrorKind::SignIn if cli => &[ErrorAction::SignIn, ErrorAction::Retry],
            ErrorKind::SignIn => &[ErrorAction::OpenSettings, ErrorAction::Retry],
            ErrorKind::UsageLimit => &[ErrorAction::SwitchModel, ErrorAction::OpenSettings],
            ErrorKind::ModelUnavailable => &[ErrorAction::SwitchModel],
            ErrorKind::ContextTooLong => &[ErrorAction::Compact, ErrorAction::SwitchModel],
            ErrorKind::CliMissing if installable => {
                &[ErrorAction::Install, ErrorAction::SwitchModel]
            }
            ErrorKind::CliMissing => &[ErrorAction::OpenSettings, ErrorAction::SwitchModel],
            ErrorKind::Network => &[ErrorAction::Retry],
            ErrorKind::RateLimit | ErrorKind::ServiceBusy | ErrorKind::Other => {
                &[ErrorAction::Retry, ErrorAction::SwitchModel]
            }
        };
        wanted
            .iter()
            .copied()
            .filter(|recovery| match recovery {
                ErrorAction::Retry => retry,
                // An older failure is history: only the way to sign in still helps.
                ErrorAction::SwitchModel | ErrorAction::Compact => latest,
                ErrorAction::SignIn | ErrorAction::OpenSettings | ErrorAction::Install => true,
                ErrorAction::Continue => false,
            })
            .collect()
    }

    /// Press a button of a failed reply that `on` was answering.
    pub fn run_error_recovery(&mut self, on: &FailedOn, recovery: ErrorAction) {
        match recovery {
            ErrorAction::Retry => self.with_provider(on, |state| {
                state.retry_last_turn();
            }),
            ErrorAction::SignIn => self.with_provider(on, Self::sign_in_selected_provider),
            ErrorAction::OpenSettings => {
                self.show_settings_pane(crate::settings::SettingsPane::Accounts);
            }
            ErrorAction::SwitchModel => {
                self.execute_palette_command("models");
            }
            ErrorAction::Install => match on.provider.strip_prefix(lumen_provider::ACP_PREFIX) {
                Some(agent) => {
                    if !self.request_agent_install(agent) {
                        self.open_agent_homepage(agent);
                    }
                }
                None => self.apply_provider_fix(&on.provider, ProviderFix::Install),
            },
            ErrorAction::Compact => self.with_provider(on, |state| {
                state.handle_command("/compact");
            }),
            ErrorAction::Continue => self.spend_continue(),
        }
    }

    /// Do `act` with `on` picked, then give the person their own pick back.
    fn with_provider(&mut self, on: &FailedOn, act: impl FnOnce(&mut Self)) {
        let picked = self.picked_provider();
        if picked == *on {
            return act(self);
        }
        self.models.provider.clone_from(&on.provider);
        self.models.model.clone_from(&on.model);
        act(self);
        self.models.provider = picked.provider;
        self.models.model = picked.model;
        self.save();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use lumen_provider::ChatEvent;

    use super::*;

    #[test]
    fn error_kinds_are_read_from_provider_text() {
        for (raw, kind) in [
            ("API error: HTTP 401: bad token", ErrorKind::SignIn),
            ("Please run /login", ErrorKind::SignIn),
            ("missing API key for openai", ErrorKind::SignIn),
            ("HTTP 429: slow down", ErrorKind::RateLimit),
            ("insufficient_quota", ErrorKind::UsageLimit),
            ("HTTP 429: credit_balance_exhausted", ErrorKind::UsageLimit),
            ("HTTP 402: billing_error", ErrorKind::UsageLimit),
            ("overloaded_error: Overloaded", ErrorKind::ServiceBusy),
            ("HTTP 403: permission_error", ErrorKind::Other),
            ("invalid peer certificate", ErrorKind::Network),
            ("HTTP 500: upstream boom", ErrorKind::ServiceBusy),
            ("HTTP 504: gateway timed out", ErrorKind::ServiceBusy),
            (
                "error sending request: connection refused",
                ErrorKind::Network,
            ),
            ("HTTP 404: model_not_found", ErrorKind::ModelUnavailable),
            ("The model `x` does not exist", ErrorKind::ModelUnavailable),
            ("HTTP 403: model_access_denied", ErrorKind::ModelUnavailable),
            ("HTTP 400: prompt is too long", ErrorKind::ContextTooLong),
            ("claude executable not found on PATH", ErrorKind::CliMissing),
            ("something odd", ErrorKind::Other),
        ] {
            assert_eq!(ErrorKind::of(raw), kind, "{raw}");
        }
    }

    #[test]
    fn a_refused_certificate_names_the_server_and_who_decides() {
        let cause = lumen_common::net_tls::Refused::new("api.test", &"UnknownIssuer");
        let io = std::io::Error::other(cause);
        let error = lumen_provider::ProviderError::Request(Box::new(ureq::Error::Io(io)));
        let failure = Failure::from(&error);
        assert_eq!(failure.cause, FailureCause::Certificate);
        assert_eq!(ErrorKind::of_failure(&failure), ErrorKind::Network);
        let shown = friendly_error_in(crate::Language::En, &failure, "Claude");
        let (_, lead, detail) = split_error_detail(&shown).expect("detail");
        assert!(lead.contains("certificate of api.test"), "{lead}");
        assert!(lead.contains("this computer"), "{lead}");
        assert!(detail.contains("UnknownIssuer"), "{detail}");

        // The same words from a server are only text.
        let posing = Failure::from_text(format!("API error: HTTP 400: {}", failure.message));
        let shown = friendly_error_in(crate::Language::En, &posing, "Claude");
        assert!(
            !shown.contains("was refused. The trust settings"),
            "{shown}"
        );
    }

    #[test]
    fn error_text_keeps_the_raw_detail_apart_from_the_sentence() {
        let failure = Failure::from_text("HTTP 429: slow `down`\nretry later");
        let shown = friendly_error_in(crate::Language::En, &failure, "Claude");
        let (partial, lead, detail) = split_error_detail(&shown).expect("detail");
        assert_eq!(partial, "");
        assert!(lead.starts_with("Claude is rate-limited"), "{lead}");
        assert_eq!(detail, "HTTP 429: slow 'down' retry later");

        let joined = format!("half an answer\n\n{shown}");
        assert_eq!(
            split_error_detail(&joined).map(|parts| parts.0),
            Some("half an answer")
        );
        assert_eq!(split_error_detail("an answer with `code`"), None);
    }

    fn failed(text: &str, provider: Option<&str>) -> Msg {
        let mut msg = Msg::assistant(text);
        msg.error = true;
        msg.failed_on = provider.map(|provider| Box::new(on(provider)));
        msg
    }

    fn on(provider: &str) -> FailedOn {
        FailedOn {
            provider: provider.into(),
            model: "m".into(),
        }
    }

    fn fresh(tag: &str) -> (State, lumen_common::testutil::TestDir) {
        let data = lumen_common::testutil::TestDir::with_prefix("lumen-errors", tag);
        let state = State::new_with_data_dir(data.to_path_buf());
        (state, data)
    }

    #[test]
    fn error_buttons_follow_the_cause_and_stay_at_two() {
        let (mut state, _data) = fresh("buttons");
        state.models.provider = "claude-cli".into();
        assert_eq!(
            state.error_recoveries(&failed("HTTP 401", None), false),
            [ErrorAction::SignIn]
        );
        assert_eq!(
            state.error_recoveries(&failed("claude executable not found on PATH", None), true),
            [ErrorAction::Install, ErrorAction::SwitchModel]
        );
        // The provider that failed decides, not the one picked since.
        state.models.provider = "openai".into();
        assert_eq!(
            state.error_recoveries(&failed("HTTP 401", Some("codex-cli")), false),
            [ErrorAction::SignIn]
        );
        assert_eq!(
            state.error_recoveries(&failed("HTTP 401", None), false),
            [ErrorAction::OpenSettings]
        );
        for raw in ["HTTP 429", "context_length_exceeded", "quota", "boom"] {
            assert!(
                state.error_recoveries(&failed(raw, None), true).len() <= 2,
                "{raw}"
            );
        }
    }

    /// Two in-process providers; `alpha` answers every request with an error. Returns the names
    /// of those asked, in order.
    fn two_providers(state: &mut State) -> Arc<Mutex<Vec<&'static str>>> {
        let asked = Arc::new(Mutex::new(Vec::new()));
        for name in ["alpha", "beta"] {
            let asked = Arc::clone(&asked);
            assert!(state.add_fake_model(name, "m", move |_, emit| {
                if let Ok(mut asked) = asked.lock() {
                    asked.push(name);
                }
                emit(ChatEvent::Error("HTTP 500: boom".into()));
            }));
        }
        asked
    }

    fn pick(state: &mut State, provider: &str) {
        state.models.provider = provider.into();
        state.models.model = "m".into();
    }

    fn settle(state: &mut State, asked: &Mutex<Vec<&'static str>>, count: usize) {
        lumen_common::testutil::wait_for("the provider to be asked", || {
            state.tick();
            asked.lock().is_ok_and(|asked| asked.len() >= count) && !state.turn_is_here()
        });
    }

    #[test]
    fn error_retry_goes_to_the_provider_that_failed_after_the_picker_moved() {
        let (mut state, _data) = fresh("retry");
        let asked = two_providers(&mut state);
        state.new_session();
        pick(&mut state, "alpha");
        state.composer.draft = "hello".into();
        state.submit();
        settle(&mut state, &asked, 1);
        let reply = state
            .active_session()
            .and_then(|session| session.messages.last().cloned())
            .expect("reply");
        assert_eq!(reply.failed_on.as_deref(), Some(&on("alpha")));

        pick(&mut state, "beta");
        let target = state.failed_on(&reply);
        state.run_error_recovery(&target, ErrorAction::Retry);
        settle(&mut state, &asked, 2);
        assert_eq!(asked.lock().expect("asked").as_slice(), ["alpha", "alpha"]);
        assert_eq!(state.models.provider, "beta", "the pick is the person's");
    }

    #[test]
    fn error_compact_summarises_with_the_provider_that_failed() {
        let (mut state, _data) = fresh("compact");
        let asked = two_providers(&mut state);
        state.new_session();
        if let Some(session) = state.active_session_mut() {
            session.messages = (0..10)
                .flat_map(|n| {
                    [
                        Msg::user(format!("ask {n}")),
                        Msg::assistant(format!("answer {n}")),
                    ]
                })
                .collect();
        }
        pick(&mut state, "beta");
        state.run_error_recovery(&on("alpha"), ErrorAction::Compact);
        lumen_common::testutil::wait_for("a summary request", || {
            state.tick();
            asked.lock().is_ok_and(|asked| !asked.is_empty())
        });
        assert_eq!(asked.lock().expect("asked").first(), Some(&"alpha"));
        assert_eq!(state.models.provider, "beta");
    }

    #[test]
    fn error_switch_model_opens_the_model_picker() {
        let (mut state, _data) = fresh("switch");
        state.run_error_recovery(&on("alpha"), ErrorAction::SwitchModel);
        assert_eq!(state.palette.picker, crate::types::PickerKind::Models);
    }

    #[test]
    fn error_install_asks_to_install_the_cli_that_failed() {
        let (mut state, _data) = fresh("install");
        state.models.provider = "codex-cli".into();
        state.run_error_recovery(&on("claude-cli"), ErrorAction::Install);
        assert_eq!(
            state.agent_command_prompt().map(|prompt| prompt.agent),
            Some("claude")
        );
    }

    #[cfg(unix)]
    #[test]
    fn error_sign_in_runs_the_login_of_the_cli_that_failed() {
        use std::os::unix::fs::PermissionsExt;
        let (mut state, data) = fresh("sign-in");
        let marker = data.join("args");
        let cli = data.join("codex");
        std::fs::write(
            &cli,
            format!("#!/bin/sh\necho \"$@\" > '{}'\n", marker.display()),
        )
        .expect("script");
        std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        lumen_common::testutil::wait_for("CLI detection", || {
            state.tick();
            !state.fleet.agent_launch.detecting
        });
        state.set_agent_cli_status_for_test(
            "codex",
            crate::AgentCliStatus::Installed {
                path: cli.to_string_lossy().into_owned(),
                version: None,
            },
        );
        // The person has moved on to another CLI: its login must not run.
        state.models.provider = "claude-cli".into();
        state.run_error_recovery(&on("codex-cli"), ErrorAction::SignIn);
        let written = || std::fs::read_to_string(&marker).unwrap_or_default();
        lumen_common::testutil::wait_for("the login command", || {
            state.tick();
            !written().trim().is_empty()
        });
        assert_eq!(written().trim(), "login");
        assert_eq!(state.models.provider, "claude-cli");
    }
}
