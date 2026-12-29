//! What can be chatted with here: agent CLIs found on this machine and providers that have what
//! they need. Nothing is picked in advance; a saved choice wins, else the first usable one.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use lumen_provider::ProviderRegistry;

use crate::State;
use crate::cli_accounts::{CliKind, signed_in_at};

/// Provider and model that scenes and seeded data show, so frames match on every machine.
pub(crate) const FIXTURE_PROVIDER: &str = "opengateway";
pub(crate) const FIXTURE_MODEL: &str = "deepseek/deepseek-v4.1-flash-eco";

/// How ready one connection is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionStatus {
    SignedIn,
    /// The CLI is installed but no login was found for it.
    NotSignedIn,
    /// A provider with a key or a running local server.
    Ready,
    NotInstalled,
    KeyNeeded,
}

/// What a provider row offers when it cannot take a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderFix {
    /// Run the CLI's catalog install command in a terminal, after the confirmation.
    Install,
    /// Run the CLI's own sign-in command in a terminal.
    SignIn,
    /// Open the key form of AI Accounts for this provider.
    AddKey,
}

impl ProviderFix {
    /// Catalog id of the button text.
    #[must_use]
    pub const fn label_id(self) -> &'static str {
        match self {
            Self::Install => "sidebar_home.fix.install",
            Self::SignIn => "sidebar_home.fix.sign_in",
            Self::AddKey => "sidebar_home.fix.add_key",
        }
    }
}

/// Providers that become usable once a key is entered, with the name their row shows. The
/// gateway's agent mode shares the gateway key, so it has no row of its own.
const KEY_PROVIDERS: [(&str, &str); 3] = [
    ("anthropic", "Anthropic API"),
    ("openai", "OpenAI"),
    ("gemini", "Gemini API"),
];

fn takes_key(provider: &str) -> bool {
    matches!(provider, FIXTURE_PROVIDER | "opengateway-agent")
        || KEY_PROVIDERS.iter().any(|(id, _)| *id == provider)
}

/// The CLI behind a chat provider id.
fn cli_kind(provider: &str) -> Option<CliKind> {
    CLIS.iter()
        .find(|(_, id, _)| *id == provider)
        .map(|(kind, ..)| *kind)
}

/// Where `provider` stands. `usable` says the registry has an available model for it,
/// `signed_in` what the login probe found (`None` before it ran). `None` for a provider Lumen
/// cannot help with (a local server or an ACP agent that is not running).
fn status_of(provider: &str, usable: bool, signed_in: Option<bool>) -> Option<ConnectionStatus> {
    if cli_kind(provider).is_some() {
        return Some(match (usable, signed_in) {
            (false, _) => ConnectionStatus::NotInstalled,
            (true, Some(false)) => ConnectionStatus::NotSignedIn,
            (true, _) => ConnectionStatus::SignedIn,
        });
    }
    if usable {
        Some(ConnectionStatus::Ready)
    } else {
        takes_key(provider).then_some(ConnectionStatus::KeyNeeded)
    }
}

impl ConnectionStatus {
    /// The action that resolves this status.
    #[must_use]
    pub const fn fix(self) -> Option<ProviderFix> {
        match self {
            Self::NotInstalled => Some(ProviderFix::Install),
            Self::NotSignedIn => Some(ProviderFix::SignIn),
            Self::KeyNeeded => Some(ProviderFix::AddKey),
            Self::SignedIn | Self::Ready => None,
        }
    }
    /// True when a message can be sent to it.
    #[must_use]
    pub const fn usable(self) -> bool {
        matches!(self, Self::SignedIn | Self::NotSignedIn | Self::Ready)
    }
}

/// One CLI or provider as the connect step draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connection {
    pub provider: String,
    pub label: String,
    pub status: ConnectionStatus,
    pub selected: bool,
}

const CLIS: [(CliKind, &str, &str); 2] = [
    (CliKind::Claude, "claude-cli", "Claude Code"),
    (CliKind::Codex, "codex-cli", "Codex CLI"),
];

/// The login folder the CLI uses without a managed account.
fn system_login_dir(kind: CliKind, home: &Path, moved: Option<PathBuf>) -> PathBuf {
    match (moved, kind) {
        (Some(dir), _) => dir,
        (None, CliKind::Claude) => home.to_path_buf(),
        (None, CliKind::Codex) => home.join(".codex"),
    }
}

impl State {
    /// Scenes and seeded data never look at the machine.
    pub(crate) fn connections_are_fixed(&self) -> bool {
        self.host.scene_fixed || self.host.sample_data
    }

    /// True when at least one CLI or provider can take a message.
    #[must_use]
    pub fn has_connection(&self) -> bool {
        self.connections_are_fixed()
            || self
                .models
                .providers
                .models()
                .iter()
                .any(|spec| spec.available)
    }

    /// Claude Code, Codex and OpenGateway first, then every other usable provider, then the API
    /// providers that still need a key.
    #[must_use]
    pub fn connections(&self) -> Vec<Connection> {
        let row = |provider: &str, label: &str, status| Connection {
            provider: provider.to_owned(),
            label: label.to_owned(),
            status,
            selected: provider == self.models.provider,
        };
        if self.connections_are_fixed() {
            return vec![
                row("claude-cli", "Claude Code", ConnectionStatus::SignedIn),
                row("codex-cli", "Codex CLI", ConnectionStatus::NotSignedIn),
                row(FIXTURE_PROVIDER, "OpenGateway", ConnectionStatus::Ready),
            ];
        }
        let models = self.models.providers.models();
        let mut out: Vec<Connection> = CLIS
            .iter()
            .map(|&(_, provider, label)| (provider, label))
            .chain([(FIXTURE_PROVIDER, "OpenGateway")])
            .filter_map(|(provider, label)| {
                Some(row(provider, label, self.provider_status(provider)?))
            })
            .collect();
        for spec in models.iter().filter(|spec| spec.available) {
            if out.iter().all(|known| known.provider != spec.provider) {
                out.push(row(
                    &spec.provider,
                    &spec.provider_label,
                    ConnectionStatus::Ready,
                ));
            }
        }
        for (provider, label) in KEY_PROVIDERS {
            if out.iter().all(|known| known.provider != provider) {
                out.push(row(provider, label, ConnectionStatus::KeyNeeded));
            }
        }
        out
    }

    fn provider_status(&self, provider: &str) -> Option<ConnectionStatus> {
        let usable = self
            .models
            .providers
            .models()
            .iter()
            .any(|spec| spec.provider == provider && spec.available);
        let signed_in = cli_kind(provider).and_then(|kind| self.app.onboarding.cli_signed_in(kind));
        status_of(provider, usable, signed_in)
    }

    /// The action the rows of `provider` offer now; `None` when it can take a message or when
    /// Lumen has no way to set it up.
    #[must_use]
    pub fn provider_fix(&self, provider: &str) -> Option<ProviderFix> {
        if self.connections_are_fixed() {
            return self
                .connections()
                .into_iter()
                .find(|row| row.provider == provider)
                .and_then(|row| row.status.fix());
        }
        self.provider_status(provider)
            .and_then(ConnectionStatus::fix)
    }

    /// Do what `provider` needs; false when it needs nothing.
    pub fn run_provider_fix(&mut self, provider: &str) -> bool {
        let Some(fix) = self.provider_fix(provider) else {
            return false;
        };
        self.apply_provider_fix(provider, fix);
        true
    }

    /// Carry out `fix` for `provider`. The first-run card steps aside so the terminal or the
    /// form it opens can be used.
    pub fn apply_provider_fix(&mut self, provider: &str, fix: ProviderFix) {
        if self.palette.picker == crate::types::PickerKind::Models {
            self.set_picker(crate::types::PickerKind::None);
        }
        match fix {
            // The confirmation is drawn above the first-run card; confirming steps it aside.
            ProviderFix::Install => {
                if let Some(kind) = cli_kind(provider)
                    && !self.request_agent_install(kind.id())
                {
                    self.open_agent_homepage(kind.id());
                }
            }
            ProviderFix::SignIn => {
                if let Some(kind) = cli_kind(provider) {
                    self.onboarding_step_aside();
                    self.provider_sign_in(kind);
                }
            }
            ProviderFix::AddKey => {
                self.onboarding_step_aside();
                self.accounts_open_key_form(provider);
            }
        }
    }

    /// Why `provider` has no usable model although a key is set ("Key rejected (401)").
    #[must_use]
    pub fn provider_problem(&self, provider: &str) -> Option<String> {
        if provider != "openai" || self.connections_are_fixed() {
            return None;
        }
        Some(match lumen_provider::endpoint_error()? {
            lumen_provider::EndpointError::KeyRejected(code) => lumen_i18n::tr_args(
                "onboarding.provider.key_rejected",
                &[("code", lumen_i18n::Arg::Str(&code.to_string()))],
            ),
            lumen_provider::EndpointError::Unreachable(base) => lumen_i18n::tr_args(
                "onboarding.provider.unreachable",
                &[("url", lumen_i18n::Arg::Str(&base))],
            ),
        })
    }

    /// "Sign in" on a turn that failed for want of a login.
    pub fn sign_in_selected_provider(&mut self) {
        if let Some(kind) = cli_kind(&self.models.provider) {
            self.provider_sign_in(kind);
        }
    }

    /// Run the CLI's login command: into the chosen managed account, else its own.
    fn provider_sign_in(&mut self, kind: CliKind) {
        self.cli_accounts_ensure_loaded();
        if let Some(account) = self
            .cli_accounts_view(kind)
            .into_iter()
            .find(|account| account.active)
        {
            self.cli_account_sign_in(kind, &account.id);
            return;
        }
        let Some(spec) = lumen_agents::spec(kind.id()) else {
            return;
        };
        let argv: Vec<String> = spec.login.iter().map(|arg| (*arg).to_owned()).collect();
        self.run_agent_sign_in(kind.id(), &argv);
    }

    /// Use `provider`, starting with its first usable model.
    pub fn connect_provider(&mut self, provider: &str) {
        let model = self
            .models
            .providers
            .models()
            .iter()
            .find(|spec| spec.provider == provider && spec.available)
            .map(|spec| spec.id.clone());
        if let Some(model) = model {
            self.select_model(provider, &model);
        }
    }

    /// Look for CLIs, keys and logins again (after the user installed or signed in).
    pub fn connections_check_again(&mut self) {
        self.models.providers = Arc::new(ProviderRegistry::discover());
        self.ensure_valid_model();
        self.connections_probe();
    }

    /// Read whether each CLI has a login, from its marker files only.
    pub(crate) fn connections_probe(&mut self) {
        if self.connections_are_fixed() {
            return;
        }
        let Some(home) = lumen_common::host::home_dir() else {
            return;
        };
        self.cli_accounts_ensure_loaded();
        for (kind, ..) in CLIS {
            // A key in the environment signs the CLI in without a login file.
            let env_key = match kind {
                CliKind::Claude => "ANTHROPIC_API_KEY",
                CliKind::Codex => "OPENAI_API_KEY",
            };
            let dir = self
                .cli_account_env(kind.id())
                .into_iter()
                .next()
                .map(|(_, dir)| PathBuf::from(dir))
                .unwrap_or_else(|| {
                    let moved = lumen_common::proc::login_env::var_os(kind.env_var())
                        .filter(|value| !value.is_empty())
                        .map(PathBuf::from);
                    system_login_dir(kind, &home, moved)
                });
            let signed_in = signed_in_at(kind, &dir)
                || (kind == CliKind::Claude && signed_in_at(kind, &dir.join(".claude")))
                || lumen_common::proc::login_env::var_os(env_key)
                    .is_some_and(|value| !value.is_empty());
            self.app.onboarding.set_cli_signed_in(kind, signed_in);
        }
        self.leave_signed_out_default();
    }

    /// A default nobody picked moves off a CLI that has no login onto something that can answer.
    pub(crate) fn leave_signed_out_default(&mut self) {
        if !self.models.model_auto
            || self.provider_status(&self.models.provider) != Some(ConnectionStatus::NotSignedIn)
        {
            return;
        }
        let better = self
            .models
            .providers
            .models()
            .iter()
            .filter(|spec| {
                spec.available
                    && self.provider_status(&spec.provider) != Some(ConnectionStatus::NotSignedIn)
            })
            .max_by_key(|spec| (cli_kind(&spec.provider).is_some(), spec.agentic))
            .map(|spec| (spec.provider.clone(), spec.id.clone()));
        if let Some((provider, model)) = better {
            self.models.provider = provider;
            self.models.model = model;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(name: &str) -> (lumen_common::testutil::TestDir, State) {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-connections", name);
        let state = State::new_with_data_dir(dir.join("data"));
        (dir, state)
    }

    #[test]
    fn saved_choice_survives_a_restart_while_its_provider_is_away() {
        let (dir, mut first) = state("saved");
        first.models.provider = "away-provider".into();
        first.models.model = "local-model".into();
        first.save();
        first.flush_saves();
        let again = State::new_with_data_dir(dir.join("data"));
        assert_eq!(
            (again.models.provider.as_str(), again.models.model.as_str()),
            ("away-provider", "local-model")
        );
    }

    #[test]
    fn nothing_usable_lists_no_models_and_marks_clis_missing() {
        let (_dir, mut state) = state("empty");
        state.forget_connections();
        state.ensure_valid_model();
        assert!(!state.has_connection());
        assert!(state.models.provider.is_empty() && state.filtered_models().is_empty());
        assert!(
            state
                .connections()
                .iter()
                .all(|connection| !connection.status.usable())
        );
    }

    #[test]
    fn every_unusable_provider_offers_the_action_that_fixes_it() {
        let cases = [
            ("claude-cli", false, None, Some(ProviderFix::Install)),
            ("codex-cli", false, Some(false), Some(ProviderFix::Install)),
            ("claude-cli", true, Some(false), Some(ProviderFix::SignIn)),
            ("codex-cli", true, Some(true), None),
            // Before the login probe nothing is claimed about the login.
            ("codex-cli", true, None, None),
            ("opengateway", false, None, Some(ProviderFix::AddKey)),
            ("opengateway-agent", false, None, Some(ProviderFix::AddKey)),
            ("anthropic", false, None, Some(ProviderFix::AddKey)),
            ("openai", false, None, Some(ProviderFix::AddKey)),
            ("gemini", false, None, Some(ProviderFix::AddKey)),
            ("gemini", true, None, None),
            ("ollama", false, None, None),
        ];
        for (provider, usable, signed_in, fix) in cases {
            let got = status_of(provider, usable, signed_in).and_then(ConnectionStatus::fix);
            assert_eq!(got, fix, "{provider} usable={usable} login={signed_in:?}");
        }
    }

    #[test]
    fn add_key_opens_the_key_form_and_install_asks_first() {
        let (_dir, mut state) = state("fixes");
        state.open_onboarding();
        state.apply_provider_fix("anthropic", ProviderFix::AddKey);
        assert_eq!(state.settings_ui().pane(), crate::SettingsPane::Accounts);
        assert!(!state.onboarding_visible() && state.onboarding_away());
        state.onboarding_return();
        assert!(state.onboarding_visible());
        state.apply_provider_fix("claude-cli", ProviderFix::Install);
        let prompt = state.agent_command_prompt().expect("confirmation");
        assert_eq!(prompt.agent, "claude");
        // Nothing has run, and the card is still there behind the confirmation.
        assert!(state.onboarding_visible());
        state.agent_command_cancel();
        assert!(state.onboarding_visible());
    }

    /// The sign-in button runs the CLI's login command in a terminal tab.
    #[cfg(unix)]
    #[test]
    fn sign_in_runs_the_login_command_in_a_terminal() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, mut state) = state("sign-in");
        std::fs::create_dir_all(&*dir).expect("dir");
        state.set_workspace(&dir);
        let marker = dir.join("args");
        let cli = dir.join("codex");
        std::fs::write(
            &cli,
            format!("#!/bin/sh\necho \"$@\" > '{}'\n", marker.display()),
        )
        .expect("script");
        std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while state.fleet.agent_launch.detecting && std::time::Instant::now() < deadline {
            state.tick();
            std::thread::yield_now();
        }
        state.set_agent_cli_status_for_test(
            "codex",
            crate::AgentCliStatus::Installed {
                path: cli.to_string_lossy().into_owned(),
                version: None,
            },
        );
        state.apply_provider_fix("codex-cli", ProviderFix::SignIn);
        // The shell creates the file before it writes into it: wait for the words, not the file.
        let written = || std::fs::read_to_string(&marker).unwrap_or_default();
        while written().trim().is_empty() && std::time::Instant::now() < deadline {
            state.tick();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(written().trim(), "login");
    }

    #[test]
    fn login_folder_follows_the_cli_variable() {
        let home = Path::new("/h");
        assert_eq!(
            system_login_dir(CliKind::Codex, home, None),
            Path::new("/h/.codex")
        );
        assert_eq!(
            system_login_dir(CliKind::Claude, home, Some("/c".into())),
            Path::new("/c")
        );
    }
}
