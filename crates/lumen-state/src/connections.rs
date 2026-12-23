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

impl ConnectionStatus {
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
    fn connections_are_fixed(&self) -> bool {
        self.scene_fixed || self.sample_data
    }

    /// True when at least one CLI or provider can take a message.
    #[must_use]
    pub fn has_connection(&self) -> bool {
        self.connections_are_fixed() || self.providers.models().iter().any(|spec| spec.available)
    }

    /// Claude Code, Codex and OpenGateway always; other providers only once they are usable.
    #[must_use]
    pub fn connections(&self) -> Vec<Connection> {
        let row = |provider: &str, label: &str, status| Connection {
            provider: provider.to_owned(),
            label: label.to_owned(),
            status,
            selected: provider == self.provider,
        };
        if self.connections_are_fixed() {
            return vec![
                row("claude-cli", "Claude Code", ConnectionStatus::SignedIn),
                row("codex-cli", "Codex CLI", ConnectionStatus::NotSignedIn),
                row(FIXTURE_PROVIDER, "OpenGateway", ConnectionStatus::Ready),
            ];
        }
        let models = self.providers.models();
        let usable = |provider: &str| {
            models
                .iter()
                .any(|spec| spec.provider == provider && spec.available)
        };
        let mut out: Vec<Connection> = CLIS
            .iter()
            .map(|&(kind, provider, label)| {
                let status = if !usable(provider) {
                    ConnectionStatus::NotInstalled
                } else if self.onboarding.cli_signed_in(kind) {
                    ConnectionStatus::SignedIn
                } else {
                    ConnectionStatus::NotSignedIn
                };
                row(provider, label, status)
            })
            .collect();
        let gateway = if usable(FIXTURE_PROVIDER) {
            ConnectionStatus::Ready
        } else {
            ConnectionStatus::KeyNeeded
        };
        out.push(row(FIXTURE_PROVIDER, "OpenGateway", gateway));
        for spec in models.iter().filter(|spec| spec.available) {
            if out.iter().all(|known| known.provider != spec.provider) {
                out.push(row(
                    &spec.provider,
                    &spec.provider_label,
                    ConnectionStatus::Ready,
                ));
            }
        }
        out
    }

    /// Use `provider`, starting with its first usable model.
    pub fn connect_provider(&mut self, provider: &str) {
        let model = self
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
        self.providers = Arc::new(ProviderRegistry::discover());
        self.ensure_valid_model();
        self.connections_probe();
    }

    /// Read whether each CLI has a login, from its marker files only.
    pub(crate) fn connections_probe(&mut self) {
        if self.connections_are_fixed() {
            return;
        }
        let Some(home) = crate::util::home_dir() else {
            return;
        };
        self.cli_accounts_ensure_loaded();
        for (kind, ..) in CLIS {
            let dir = self
                .cli_account_env(kind.id())
                .into_iter()
                .next()
                .map(|(_, dir)| PathBuf::from(dir))
                .unwrap_or_else(|| {
                    let moved = std::env::var_os(kind.env_var())
                        .filter(|value| !value.is_empty())
                        .map(PathBuf::from);
                    system_login_dir(kind, &home, moved)
                });
            let signed_in = signed_in_at(kind, &dir)
                || (kind == CliKind::Claude && signed_in_at(kind, &dir.join(".claude")));
            self.onboarding.set_cli_signed_in(kind, signed_in);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(name: &str) -> (lumen_core::testutil::TestDir, State) {
        let dir = lumen_core::testutil::TestDir::with_prefix("lumen-connections", name);
        let state = State::new_with_data_dir(dir.join("data"));
        (dir, state)
    }

    #[test]
    fn saved_choice_survives_a_restart_while_its_provider_is_away() {
        let (dir, mut first) = state("saved");
        first.provider = "away-provider".into();
        first.model = "local-model".into();
        first.save();
        first.flush_saves();
        let again = State::new_with_data_dir(dir.join("data"));
        assert_eq!(
            (again.provider.as_str(), again.model.as_str()),
            ("away-provider", "local-model")
        );
    }

    #[test]
    fn nothing_usable_lists_no_models_and_marks_clis_missing() {
        let (_dir, mut state) = state("empty");
        state.forget_connections();
        state.ensure_valid_model();
        assert!(!state.has_connection());
        assert!(state.provider.is_empty() && state.filtered_models().is_empty());
        assert!(
            state
                .connections()
                .iter()
                .all(|connection| !connection.status.usable())
        );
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
