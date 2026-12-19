//! Integration accounts: which providers are connected, with what non-secret settings. Tokens never
//! live here; they are filed in the secret store under [`secret_account`]. Several accounts per provider
//! are allowed; one per provider is "selected" and used when a remote does not name a host.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, OnceLock, RwLock};

use serde::{Deserialize, Serialize};

use lumen_common::secrets::SecretStore;

/// Name of the account book inside the data directory.
pub const BOOK_FILE: &str = "integrations.json";
/// Most accounts kept.
const MAX_ACCOUNTS: usize = 64;
/// Largest account book read, in bytes.
const MAX_BOOK_BYTES: u64 = 256 * 1024;

/// A hosted service Lumen can connect to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Provider {
    /// GitHub (github.com or Enterprise).
    GitHub,
    /// GitLab (gitlab.com or self-managed).
    GitLab,
    /// Linear.
    Linear,
    /// Jira (Cloud, Server or Data Center).
    Jira,
    /// Bitbucket Cloud.
    Bitbucket,
    /// Gitea or Forgejo.
    Gitea,
    /// Azure DevOps.
    AzureDevOps,
}

impl Provider {
    /// Every provider in pane order: review providers, then task providers.
    pub const ALL: [Self; 7] = [
        Self::GitHub,
        Self::GitLab,
        Self::Bitbucket,
        Self::AzureDevOps,
        Self::Gitea,
        Self::Linear,
        Self::Jira,
    ];

    /// Stable id used in files and secret names.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::GitHub => "github",
            Self::GitLab => "gitlab",
            Self::Linear => "linear",
            Self::Jira => "jira",
            Self::Bitbucket => "bitbucket",
            Self::Gitea => "gitea",
            Self::AzureDevOps => "azure-devops",
        }
    }

    /// Display name.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::GitHub => "GitHub",
            Self::GitLab => "GitLab",
            Self::Linear => "Linear",
            Self::Jira => "Jira",
            Self::Bitbucket => "Bitbucket",
            Self::Gitea => "Gitea",
            Self::AzureDevOps => "Azure DevOps",
        }
    }

    /// Parse [`Provider::id`].
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|provider| provider.id() == id)
    }

    /// Hosts of pull/merge requests (the pane's "Review providers"); the rest are task providers.
    #[must_use]
    pub const fn is_review(self) -> bool {
        !matches!(self, Self::Linear | Self::Jira)
    }

    /// Default API/web base URL, when the provider has a single public host.
    #[must_use]
    pub const fn default_base(self) -> &'static str {
        match self {
            Self::GitHub => "https://github.com",
            Self::GitLab => "https://gitlab.com",
            Self::Linear => "https://api.linear.app",
            Self::Bitbucket => "https://api.bitbucket.org/2.0",
            Self::AzureDevOps => "https://dev.azure.com",
            Self::Gitea | Self::Jira => "",
        }
    }

    /// Token scopes the integration needs, shown next to the token field.
    #[must_use]
    pub const fn scopes_hint(self) -> &'static str {
        match self {
            Self::GitHub => {
                "repo, read:org (classic) or Pull requests + Checks + Contents (fine-grained)"
            }
            Self::GitLab => "api (or read_api for read-only)",
            Self::Linear => "read, write (API key: full access)",
            Self::Jira => "read:jira-work, write:jira-work (API token: your permissions)",
            Self::Bitbucket => "read:repository, read:pullrequest, write:pullrequest",
            Self::Gitea => "read:repository, write:repository, read:user",
            Self::AzureDevOps => "Code (read & write), Build (read)",
        }
    }
}

/// How an account authenticates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AuthKind {
    /// A personal access token or API key.
    #[default]
    Token,
    /// Username/email plus a token or app password (HTTP Basic).
    Basic,
    /// An OAuth access token obtained through a device or code flow.
    OAuth,
    /// The provider's own CLI (`gh`, `glab`) holds the credentials.
    Cli,
}

/// One connected account (no secret).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// Unique id within its provider (`default`, `work`, ...).
    pub id: String,
    /// The provider's [`Provider::id`].
    pub provider: String,
    /// Name shown in the pane.
    pub label: String,
    /// Host or API base URL (Gitea, Jira, self-managed GitLab, GitHub Enterprise); empty means the default.
    #[serde(default)]
    pub base_url: String,
    /// Email or username for Basic auth.
    #[serde(default)]
    pub user: String,
    /// Bitbucket workspace, Azure DevOps organization or Linear workspace key.
    #[serde(default)]
    pub workspace: String,
    /// Azure DevOps project.
    #[serde(default)]
    pub project: String,
    /// OAuth client id supplied by the user (device flow).
    #[serde(default)]
    pub client_id: String,
    /// How the account authenticates.
    #[serde(default)]
    pub auth: AuthKind,
}

impl Account {
    /// The provider of this account.
    #[must_use]
    pub fn provider(&self) -> Option<Provider> {
        Provider::from_id(&self.provider)
    }

    /// Host part of [`Account::base_url`], lower-cased, without port.
    #[must_use]
    pub fn host(&self) -> String {
        host_of(&self.base_url)
    }
}

/// Lower-cased host of a URL or bare host name, without credentials, port or path.
#[must_use]
pub fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    authority
        .split(':')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// Name of the secret holding `account`'s token.
#[must_use]
pub fn secret_account(account: &Account) -> String {
    format!("integration:{}:{}", account.provider, account.id)
}

/// Whether `id` is a legal account id: `[a-z0-9_-]`, 1..=32 characters.
#[must_use]
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 32
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
}

/// The set of accounts and the selected one per provider.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountBook {
    /// Connected accounts.
    #[serde(default)]
    pub accounts: Vec<Account>,
    /// Selected account id per provider id.
    #[serde(default)]
    pub selected: BTreeMap<String, String>,
}

impl AccountBook {
    /// Read `<dir>/integrations.json`; a missing or unreadable file is an empty book.
    #[must_use]
    pub fn load(dir: &Path) -> Self {
        let path = dir.join(BOOK_FILE);
        let Ok(meta) = std::fs::metadata(&path) else {
            return Self::default();
        };
        if meta.len() > MAX_BOOK_BYTES {
            return Self::default();
        }
        std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Write `<dir>/integrations.json` (owner-only; it holds no secrets but does hold hosts and emails).
    ///
    /// # Errors
    /// The file could not be written.
    pub fn save(&self, dir: &Path) -> Result<(), String> {
        std::fs::create_dir_all(dir).map_err(|err| err.to_string())?;
        let text = serde_json::to_string_pretty(self).map_err(|err| err.to_string())?;
        let path = dir.join(BOOK_FILE);
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, text).map_err(|err| err.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))
                .map_err(|err| err.to_string())?;
        }
        std::fs::rename(&tmp, &path).map_err(|err| err.to_string())
    }

    /// Accounts of `provider`.
    pub fn of(&self, provider: Provider) -> impl Iterator<Item = &Account> {
        self.accounts
            .iter()
            .filter(move |account| account.provider == provider.id())
    }

    /// The selected account of `provider`, or its first one.
    #[must_use]
    pub fn selected(&self, provider: Provider) -> Option<&Account> {
        let wanted = self.selected.get(provider.id());
        self.of(provider)
            .find(|account| Some(&account.id) == wanted)
            .or_else(|| self.of(provider).next())
    }

    /// The account of `provider` whose host equals `host` (a remote's host).
    #[must_use]
    pub fn for_host(&self, provider: Provider, host: &str) -> Option<&Account> {
        let host = host.to_ascii_lowercase();
        self.of(provider).find(|account| {
            let configured = account.host();
            !configured.is_empty() && configured == host
        })
    }

    /// Add `account` (replacing one with the same provider and id) and select it when it is the
    /// provider's first. Returns `false` when the book is full or the id is invalid.
    pub fn upsert(&mut self, account: Account) -> bool {
        if !valid_id(&account.id) || account.provider().is_none() {
            return false;
        }
        if let Some(slot) = self
            .accounts
            .iter_mut()
            .find(|a| a.provider == account.provider && a.id == account.id)
        {
            *slot = account;
            return true;
        }
        if self.accounts.len() >= MAX_ACCOUNTS {
            return false;
        }
        let first = self
            .of(account.provider().unwrap_or(Provider::GitHub))
            .next()
            .is_none();
        if first {
            self.selected
                .insert(account.provider.clone(), account.id.clone());
        }
        self.accounts.push(account);
        true
    }

    /// Remove an account and move the selection to a remaining one.
    pub fn remove(&mut self, provider: Provider, id: &str) {
        self.accounts
            .retain(|a| !(a.provider == provider.id() && a.id == id));
        if self.selected.get(provider.id()).map(String::as_str) == Some(id) {
            self.selected.remove(provider.id());
            let next = self.of(provider).next().map(|a| a.id.clone());
            if let Some(next) = next {
                self.selected.insert(provider.id().to_owned(), next);
            }
        }
    }

    /// Select `id` for `provider` (ignored when no such account exists).
    pub fn select(&mut self, provider: Provider, id: &str) {
        if self.of(provider).any(|a| a.id == id) {
            self.selected
                .insert(provider.id().to_owned(), id.to_owned());
        }
    }

    /// An unused id derived from `base` for `provider`.
    #[must_use]
    pub fn fresh_id(&self, provider: Provider, base: &str) -> String {
        let base: String = base
            .to_ascii_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .take(24)
            .collect();
        let base = if base.trim_matches('-').is_empty() {
            "account".to_owned()
        } else {
            base.trim_matches('-').to_owned()
        };
        let mut candidate = base.clone();
        let mut n = 2;
        while self.of(provider).any(|a| a.id == candidate) {
            candidate = format!("{base}-{n}");
            n += 1;
        }
        candidate
    }
}

/// An account plus its token, resolved for one request. `Debug` hides the token.
#[derive(Clone)]
pub struct Credential {
    /// The account the token belongs to.
    pub account: Account,
    /// The token or password.
    pub secret: String,
}

impl std::fmt::Debug for Credential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credential")
            .field("account", &self.account.id)
            .field("secret", &"<hidden>")
            .finish()
    }
}

/// Where clients get credentials at request time.
pub trait CredentialSource: Send + Sync {
    /// The credential for `provider`, preferring the account whose host is `host` (empty: selected).
    fn credential(&self, provider: Provider, host: &str) -> Option<Credential>;
}

/// Credentials from the account book plus the secret store.
#[derive(Debug)]
pub struct StoredCredentials {
    dir: std::path::PathBuf,
    store: OnceLock<Arc<SecretStore>>,
}

impl StoredCredentials {
    /// Source reading the book in `dir` fresh on every call (so edits apply at once).
    #[must_use]
    pub fn new(dir: &Path, store: Arc<SecretStore>) -> Self {
        let slot = OnceLock::new();
        let _ = slot.set(store);
        Self {
            dir: dir.to_path_buf(),
            store: slot,
        }
    }

    /// Source that opens the secret store of `dir` on first use (the probe runs on the calling
    /// thread, which for a credential lookup is a worker).
    #[must_use]
    pub fn lazy(dir: &Path) -> Self {
        Self {
            dir: dir.to_path_buf(),
            store: OnceLock::new(),
        }
    }
}

impl CredentialSource for StoredCredentials {
    fn credential(&self, provider: Provider, host: &str) -> Option<Credential> {
        let book = AccountBook::load(&self.dir);
        let account = if host.is_empty() {
            book.selected(provider)
        } else {
            book.for_host(provider, host)
                .or_else(|| book.selected(provider).filter(|a| a.base_url.is_empty()))
        }?
        .clone();
        let store = self
            .store
            .get_or_init(|| Arc::new(SecretStore::open(&self.dir)));
        let secret = store.get(&secret_account(&account)).ok().flatten()?;
        Some(Credential { account, secret })
    }
}

static SOURCE: OnceLock<RwLock<Option<Arc<dyn CredentialSource>>>> = OnceLock::new();

/// Install the process-wide credential source (the app does this at startup; replaces any earlier one).
pub fn install_source(source: Arc<dyn CredentialSource>) {
    let slot = SOURCE.get_or_init(|| RwLock::new(None));
    if let Ok(mut guard) = slot.write() {
        *guard = Some(source);
    }
}

/// Credential for `provider` from the installed source.
#[must_use]
pub fn credential(provider: Provider, host: &str) -> Option<Credential> {
    let guard = SOURCE.get()?.read().ok()?;
    guard.as_ref()?.credential(provider, host)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acct(provider: Provider, id: &str, base: &str) -> Account {
        Account {
            id: id.into(),
            provider: provider.id().into(),
            label: id.into(),
            base_url: base.into(),
            ..Account::default()
        }
    }

    fn dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("lumen-acct-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn multi_account_selection_and_removal() {
        let mut book = AccountBook::default();
        assert!(book.upsert(acct(Provider::Gitea, "home", "https://git.home.test")));
        assert!(book.upsert(acct(Provider::Gitea, "work", "https://git.work.test")));
        assert_eq!(book.selected(Provider::Gitea).unwrap().id, "home");
        book.select(Provider::Gitea, "work");
        assert_eq!(book.selected(Provider::Gitea).unwrap().id, "work");
        assert_eq!(
            book.for_host(Provider::Gitea, "GIT.HOME.TEST").unwrap().id,
            "home"
        );
        book.remove(Provider::Gitea, "work");
        assert_eq!(book.selected(Provider::Gitea).unwrap().id, "home");
        assert!(!book.upsert(acct(Provider::Gitea, "Bad Id", "")));
    }

    #[test]
    fn book_round_trips_and_holds_no_token() {
        let dir = dir("book");
        let mut book = AccountBook::default();
        let mut account = acct(Provider::Jira, "acme", "https://acme.atlassian.net");
        account.user = "me@acme.test".into();
        book.upsert(account);
        book.save(&dir).unwrap();
        let text = std::fs::read_to_string(dir.join(BOOK_FILE)).unwrap();
        assert!(text.contains("me@acme.test") && !text.contains("secret"));
        assert_eq!(AccountBook::load(&dir), book);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stored_credentials_pick_by_host_and_hide_the_secret_in_debug() {
        let dir = dir("cred");
        let store = Arc::new(SecretStore::file_only(&dir));
        let mut book = AccountBook::default();
        let a = acct(Provider::Gitea, "home", "https://git.home.test");
        let b = acct(Provider::Gitea, "work", "https://git.work.test");
        store.put(&secret_account(&a), "tok-home").unwrap();
        store.put(&secret_account(&b), "tok-work").unwrap();
        book.upsert(a);
        book.upsert(b);
        book.save(&dir).unwrap();
        let source = StoredCredentials::new(&dir, store);
        let cred = source.credential(Provider::Gitea, "git.work.test").unwrap();
        assert_eq!(cred.secret, "tok-work");
        assert!(!format!("{cred:?}").contains("tok-work"));
        assert_eq!(
            source.credential(Provider::Gitea, "").unwrap().secret,
            "tok-home"
        );
        assert!(source.credential(Provider::Gitea, "other.test").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fresh_ids_avoid_collisions() {
        let mut book = AccountBook::default();
        book.upsert(acct(Provider::Linear, "acme", ""));
        assert_eq!(book.fresh_id(Provider::Linear, "Acme"), "acme-2");
        assert_eq!(book.fresh_id(Provider::Linear, "***"), "account");
    }

    #[test]
    fn host_of_strips_scheme_port_and_credentials() {
        assert_eq!(host_of("https://u:p@Git.Test:8443/x"), "git.test");
        assert_eq!(host_of("git.test"), "git.test");
    }
}
