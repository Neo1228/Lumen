//! What the Integrations pane shows.

use super::*;

/// The status word on a provider row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chip {
    /// A check is running.
    Checking,
    /// The provider's CLI is missing and no account is saved.
    NotInstalled,
    /// Nothing saved for a provider that needs setup.
    NotConfigured,
    /// Nothing saved for a provider that works without setup.
    OptionalSetup,
    /// Nothing saved.
    NotConnected,
    /// The credential works.
    Connected,
    /// The host rejected the saved credential.
    Rejected,
    /// The host could not be reached or answered unexpectedly.
    Unreachable,
}

impl Chip {
    /// English label (catalogued for Korean in the view).
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Checking => "Checking",
            Self::NotInstalled => "Not installed",
            Self::NotConfigured => "Not configured",
            Self::OptionalSetup => "Optional setup",
            Self::NotConnected => "Not connected",
            Self::Connected => "Connected",
            Self::Rejected => "Token rejected",
            Self::Unreachable => "Can't reach host",
        }
    }
}

/// What the pane knows about one provider.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProviderState {
    /// Result of the last check, if any ran.
    pub checked: Option<Chip>,
    /// Signed-in user or workspace.
    pub user: String,
    /// Scopes the token carries.
    pub scopes: Vec<String>,
    /// Rate-limit line.
    pub rate: String,
    /// One-line detail (API version, `via gh`, failure text).
    pub detail: String,
    /// The provider's CLI answered (`gh`, `glab`).
    pub cli_present: Option<bool>,
    /// The provider's CLI is signed in.
    pub cli_authed: bool,
}

/// A device sign-in in progress.
#[derive(Clone, Debug)]
pub struct DeviceUi {
    /// Provider being signed in.
    pub provider: Provider,
    /// Code the user types.
    pub user_code: String,
    /// Page to open.
    pub uri: String,
    /// Set to stop polling.
    pub cancel: Arc<AtomicBool>,
}

/// One saved account as the pane lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountRow {
    /// Account id.
    pub id: String,
    /// Label.
    pub label: String,
    /// `host · user` detail.
    pub detail: String,
    /// The account requests use.
    pub selected: bool,
}

/// State of the Integrations pane.
#[derive(Debug, Default)]
pub struct IntegrationsUi {
    pub(crate) loaded: bool,
    pub(crate) expanded: Option<Provider>,
    pub(crate) book: AccountBook,
    pub(crate) providers: HashMap<Provider, ProviderState>,
    pub(crate) busy: Option<Provider>,
    pub(crate) note: String,
    pub(crate) device: Option<DeviceUi>,
    pub(crate) store: Option<Arc<SecretStore>>,
    /// Account id being edited (`None`: adding).
    pub(crate) editing: Option<String>,
    /// Pages Lumen asked the browser to open (a browser is never launched under test).
    pub(crate) opened: Vec<String>,
}

impl IntegrationsUi {
    /// The provider whose setup form is open.
    #[must_use]
    pub const fn expanded(&self) -> Option<Provider> {
        self.expanded
    }

    /// A provider is being checked or saved.
    #[must_use]
    pub const fn busy(&self) -> Option<Provider> {
        self.busy
    }

    /// Last message of the pane.
    #[must_use]
    pub fn note(&self) -> &str {
        &self.note
    }

    /// The device sign-in in progress.
    #[must_use]
    pub const fn device(&self) -> Option<&DeviceUi> {
        self.device.as_ref()
    }

    /// Saved accounts of `provider`.
    #[must_use]
    pub fn accounts(&self, provider: Provider) -> Vec<AccountRow> {
        let selected = self.book.selected(provider).map(|a| a.id.clone());
        self.book
            .of(provider)
            .map(|account| {
                let mut detail = Vec::new();
                for part in [
                    account.host(),
                    account.user.clone(),
                    account.workspace.clone(),
                ] {
                    if !part.is_empty() {
                        detail.push(part);
                    }
                }
                AccountRow {
                    id: account.id.clone(),
                    label: account.label.clone(),
                    detail: detail.join(" · "),
                    selected: Some(&account.id) == selected.as_ref(),
                }
            })
            .collect()
    }

    /// The pane's knowledge of `provider`.
    #[must_use]
    pub fn provider(&self, provider: Provider) -> ProviderState {
        self.providers.get(&provider).cloned().unwrap_or_default()
    }

    /// The status word for `provider`.
    #[must_use]
    pub fn chip(&self, provider: Provider) -> Chip {
        if self.busy == Some(provider) {
            return Chip::Checking;
        }
        let state = self.provider(provider);
        let has_account = self.book.of(provider).next().is_some();
        if let Some(chip) = state.checked.filter(|_| has_account) {
            return chip;
        }
        if has_account {
            return Chip::Checking;
        }
        match provider.spec().unconnected {
            Unconnected::CliSignIn => {
                if state.cli_authed {
                    Chip::Connected
                } else if state.cli_present == Some(true) {
                    Chip::NotConnected
                } else {
                    Chip::NotInstalled
                }
            }
            Unconnected::NotConfigured => Chip::NotConfigured,
            Unconnected::OptionalSetup => Chip::OptionalSetup,
            Unconnected::NotConnected => Chip::NotConnected,
        }
    }
}

/// Result of a save or test worker.
pub(super) struct Outcome {
    pub(super) provider: Provider,
    pub(super) book: Option<AccountBook>,
    pub(super) store: Arc<SecretStore>,
    pub(super) status: Result<AuthStatus, String>,
    /// The credential was refused: nothing was saved.
    pub(super) discarded: bool,
}
