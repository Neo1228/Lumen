//! What the Integrations pane shows for each provider, one row per [`Provider`]. Strings are
//! source text; the view translates them.

use super::Provider;

/// One row of the provider table.
#[derive(Debug)]
pub struct ProviderSpec {
    /// How the provider authenticates, shown on its row.
    pub description: &'static str,
    /// The setup form, top to bottom.
    pub fields: &'static [Field],
    /// The provider's own CLI, when it has one.
    pub cli: Option<&'static str>,
    /// Sign-in buttons offered besides saving a token, left to right.
    pub sign_in: &'static [SignIn],
    /// Status while no account is saved.
    pub unconnected: Unconnected,
    /// List the account row even when it is the only account.
    pub lone_account_row: bool,
    /// Said when a signed-in token reports no scopes.
    pub unreported_scopes: Option<&'static str>,
}

/// One input of the setup form.
#[derive(Debug)]
pub struct Field {
    pub kind: FieldKind,
    pub label: &'static str,
    pub help: &'static str,
    pub placeholder: &'static str,
}

/// Which account setting a [`Field`] edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Url,
    Token,
    ClientId,
    Workspace,
    User,
    Project,
}

/// A way to sign in besides pasting a token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignIn {
    /// Take the token of the `gh` CLI.
    CliToken,
    /// The OAuth device flow.
    DeviceCode,
    /// The Linear browser flow.
    LinearOAuth,
}

/// What an unconnected provider means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unconnected {
    /// The CLI's own sign-in counts: connected, signed out, or not installed.
    CliSignIn,
    NotConfigured,
    OptionalSetup,
    NotConnected,
}

const fn field(
    kind: FieldKind,
    label: &'static str,
    help: &'static str,
    placeholder: &'static str,
) -> Field {
    Field {
        kind,
        label,
        help,
        placeholder,
    }
}

const GITHUB: ProviderSpec = ProviderSpec {
    description: "GitHub authentication via the gh CLI.",
    fields: &[
        field(
            FieldKind::Url,
            "Enterprise URL",
            "Leave empty for github.com, or enter your enterprise host.",
            "https://github.internal",
        ),
        field(
            FieldKind::Token,
            "Personal access token",
            "Stored in the secret store. Optional when the gh CLI is signed in.",
            "Paste the token",
        ),
        field(
            FieldKind::ClientId,
            "OAuth app client id",
            "For device sign-in without a token: your OAuth app (device flow enabled).",
            "Iv1.…",
        ),
    ],
    cli: Some("gh"),
    sign_in: &[SignIn::CliToken, SignIn::DeviceCode],
    unconnected: Unconnected::CliSignIn,
    lone_account_row: false,
    unreported_scopes: Some("Scopes: not reported (fine-grained token)"),
};

const GITLAB: ProviderSpec = ProviderSpec {
    description: "GitLab authentication via the glab CLI.",
    fields: &[
        field(
            FieldKind::Url,
            "GitLab URL",
            "Leave empty for gitlab.com, or enter your self-managed host.",
            "https://gitlab.internal",
        ),
        field(
            FieldKind::Token,
            "Personal access token",
            "Scope api. Stored in the secret store. The glab CLI keeps working on its own.",
            "Paste the token",
        ),
        field(
            FieldKind::ClientId,
            "OAuth application id",
            "For device sign-in (GitLab 17.2+): an application with the device flow enabled.",
            "application id",
        ),
    ],
    cli: Some("glab"),
    sign_in: &[SignIn::DeviceCode],
    unconnected: Unconnected::CliSignIn,
    lone_account_row: true,
    unreported_scopes: None,
};

const LINEAR: ProviderSpec = ProviderSpec {
    description: "Connect Linear to browse and link issues.",
    fields: &[
        field(
            FieldKind::Token,
            "API key",
            "Create one under Linear settings, API. Stored in the secret store.",
            "Paste the token",
        ),
        field(
            FieldKind::ClientId,
            "OAuth client id",
            "Optional: sign in through the browser with your own Linear OAuth app instead.",
            "client id",
        ),
    ],
    cli: None,
    sign_in: &[SignIn::LinearOAuth],
    unconnected: Unconnected::NotConnected,
    lone_account_row: true,
    unreported_scopes: None,
};

const JIRA: ProviderSpec = ProviderSpec {
    description: "Sign in to Jira Cloud, or replace the API token saved for Jira.",
    fields: &[
        field(
            FieldKind::Url,
            "Site URL",
            "Jira Cloud (https://you.atlassian.net) or your own server.",
            "https://you.atlassian.net",
        ),
        field(
            FieldKind::User,
            "Email",
            "Atlassian account email. Leave empty on Server/Data Center, which uses a personal access token.",
            "you@company.internal",
        ),
        field(
            FieldKind::Token,
            "API token",
            "From id.atlassian.com, security, API tokens.",
            "Paste the token",
        ),
    ],
    cli: None,
    sign_in: &[],
    unconnected: Unconnected::NotConnected,
    lone_account_row: true,
    unreported_scopes: None,
};

const BITBUCKET: ProviderSpec = ProviderSpec {
    description: "Signs in to Bitbucket Cloud with an API token, saved here or taken from the environment.",
    fields: &[
        field(
            FieldKind::Workspace,
            "Workspace",
            "The workspace slug in bitbucket.org/<workspace>/<repository>.",
            "my-workspace",
        ),
        field(
            FieldKind::User,
            "Email or username",
            "Needed for an API token or app password. Leave empty for a bearer access token.",
            "you@company.internal",
        ),
        field(
            FieldKind::Token,
            "API token or access token",
            "Needs read and write access to pull requests.",
            "Paste the token",
        ),
    ],
    cli: None,
    sign_in: &[],
    unconnected: Unconnected::NotConfigured,
    lone_account_row: true,
    unreported_scopes: None,
};

const GITEA: ProviderSpec = ProviderSpec {
    description: "Gitea authentication via API token environment variables.",
    fields: &[
        field(
            FieldKind::Url,
            "Server URL",
            "Your Gitea or Forgejo host. Remotes on this host use it for pull requests.",
            "https://git.internal",
        ),
        field(
            FieldKind::Token,
            "Access token",
            "Needs repository read and write. Sent only to this host.",
            "Paste the token",
        ),
    ],
    cli: None,
    sign_in: &[],
    unconnected: Unconnected::OptionalSetup,
    lone_account_row: true,
    unreported_scopes: None,
};

const AZURE_DEVOPS: ProviderSpec = ProviderSpec {
    description: "Signs in to Azure DevOps Repos with a token from the environment.",
    fields: &[
        field(
            FieldKind::Workspace,
            "Organization",
            "The organization in dev.azure.com/<organization>.",
            "my-org",
        ),
        field(
            FieldKind::Project,
            "Project",
            "Default project when a remote does not name one.",
            "my-project",
        ),
        field(
            FieldKind::Token,
            "Personal access token",
            "Needs Code (read and write). The API version is negotiated automatically.",
            "Paste the token",
        ),
    ],
    cli: None,
    sign_in: &[],
    unconnected: Unconnected::NotConfigured,
    lone_account_row: true,
    unreported_scopes: None,
};

impl Provider {
    /// The provider's row of the Integrations pane.
    #[must_use]
    pub const fn spec(self) -> &'static ProviderSpec {
        match self {
            Self::GitHub => &GITHUB,
            Self::GitLab => &GITLAB,
            Self::Linear => &LINEAR,
            Self::Jira => &JIRA,
            Self::Bitbucket => &BITBUCKET,
            Self::Gitea => &GITEA,
            Self::AzureDevOps => &AZURE_DEVOPS,
        }
    }
}
