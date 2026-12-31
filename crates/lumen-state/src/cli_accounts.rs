//! Managed sign-ins for agent CLIs that can keep their login in a folder of their own.
//!
//! Claude Code reads its login from `CLAUDE_CONFIG_DIR` and Codex from `CODEX_HOME`, so each
//! account here owns one private folder under `<data dir>/cli-accounts/<cli>/<id>`. Signing in
//! runs the CLI's own login command in a terminal tab with that variable set; choosing the
//! account makes every later launch of that CLI (new run, resume, sign-in card) carry the
//! variable. "System default" is no account: the CLI keeps using the user's own login. Other
//! CLIs offer no per-account folder, so they get no managed accounts.
//!
//! Only the sign-in folder and a small index (`cli_accounts.json`: names and the active choice)
//! are kept by Lumen. Credentials stay inside the CLI's folder and are never read, except the
//! signed-in marker and the account's email address that Claude writes in plain text.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::State;
use crate::status::StatusMessage;
use crate::util::split_tokens;
use lumen_core::fsutil::Loaded;
use lumen_i18n::{Arg, display_arg, tr, tr_args};

/// Index file in the data directory.
pub(crate) const CLI_ACCOUNTS_FILE: &str = "cli_accounts.json";
/// Folder in the data directory that holds one sub folder per CLI.
const HOMES_DIR: &str = "cli-accounts";
/// Largest index or CLI state file read.
const MAX_BYTES: u64 = 4 * 1024 * 1024;
/// Most accounts kept per CLI.
const MAX_PER_CLI: usize = 16;
/// How often a running sign-in is checked.
const CHECK_EVERY: Duration = Duration::from_millis(1500);
/// A sign-in left open longer than this is no longer watched.
const WATCH_FOR: Duration = Duration::from_secs(15 * 60);

/// A CLI that supports one login folder per account.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CliKind {
    Claude,
    Codex,
}

impl CliKind {
    pub const ALL: [Self; 2] = [Self::Claude, Self::Codex];

    /// Catalog id of the agent, also the key in the index file.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
        }
    }

    /// Product name shown beside the accounts.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::Codex => "Codex",
        }
    }

    /// Environment variable that moves the CLI's login folder.
    pub const fn env_var(self) -> &'static str {
        match self {
            Self::Claude => "CLAUDE_CONFIG_DIR",
            Self::Codex => "CODEX_HOME",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct CliAccount {
    #[serde(default)]
    id: String,
    #[serde(default)]
    cli: String,
    #[serde(default)]
    name: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Index {
    #[serde(default)]
    accounts: Vec<CliAccount>,
    /// CLI id to the active account id; a CLI without an entry uses the system default.
    #[serde(default)]
    active: BTreeMap<String, String>,
}

/// What the account's folder says about its login.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct SignIn {
    signed_in: bool,
    email: Option<String>,
}

#[derive(Debug)]
struct Watch {
    cli: CliKind,
    id: String,
    started: Instant,
    next_check: Instant,
}

#[derive(Debug, Default)]
pub(crate) struct CliAccountsState {
    loaded: bool,
    /// The index on disk could not be read: nothing is written.
    unreadable: bool,
    index: Index,
    sign_in: BTreeMap<String, SignIn>,
    watch: Option<Watch>,
}

/// A CLI's login command: `(program, arguments, environment)`.
pub type LoginCommand = (String, Vec<String>, Vec<(String, String)>);

/// One managed account as the Accounts pane draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CliAccountRow {
    pub id: String,
    pub name: String,
    pub active: bool,
    pub signed_in: bool,
    /// Email the CLI recorded for the login, when it shows one.
    pub email: String,
    /// A sign-in terminal for this account is still being watched.
    pub pending: bool,
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 40
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn read_sign_in(kind: CliKind, home: &Path) -> SignIn {
    match kind {
        CliKind::Claude => {
            let state = crate::persist::read_capped_at(&home.join(".claude.json"), MAX_BYTES)
                .ok()
                .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok());
            let account = state
                .as_ref()
                .and_then(|value| value.get("oauthAccount"))
                .and_then(serde_json::Value::as_object);
            let email = account
                .and_then(|map| map.get("emailAddress"))
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|email| !email.is_empty())
                .map(str::to_owned);
            let credentials = home.join(".credentials.json").is_file();
            SignIn {
                signed_in: account.is_some() || credentials,
                email,
            }
        }
        CliKind::Codex => SignIn {
            signed_in: std::fs::metadata(home.join("auth.json"))
                .is_ok_and(|meta| meta.is_file() && meta.len() > 2),
            email: None,
        },
    }
}

/// Whether the CLI left a login in `home`.
pub(crate) fn signed_in_at(kind: CliKind, home: &Path) -> bool {
    read_sign_in(kind, home).signed_in
}

impl State {
    fn cli_accounts_root(&self) -> PathBuf {
        self.host.data_dir.join(HOMES_DIR)
    }

    /// Folder owned by account `id` of `kind`; `None` for an id that could escape the root.
    fn cli_account_home(&self, kind: CliKind, id: &str) -> Option<PathBuf> {
        valid_id(id).then(|| self.cli_accounts_root().join(kind.id()).join(id))
    }

    pub(crate) fn cli_accounts_ensure_loaded(&mut self) {
        if self.pages.cli_accounts.loaded {
            return;
        }
        self.pages.cli_accounts.loaded = true;
        let path = self.host.data_dir.join(CLI_ACCOUNTS_FILE);
        let loaded = lumen_core::fsutil::load_store(&path, MAX_BYTES, |bytes| {
            serde_json::from_slice::<Index>(bytes).ok()
        });
        self.pages.cli_accounts.unreadable = matches!(loaded, Loaded::Corrupt);
        if self.pages.cli_accounts.unreadable {
            self.cli_accounts_report_unreadable();
        }
        let mut index = loaded.or_default();
        index
            .accounts
            .retain(|account| CliKind::from_id(&account.cli).is_some() && valid_id(&account.id));
        let known = index.accounts.clone();
        index.active.retain(|cli, id| {
            known
                .iter()
                .any(|account| &account.cli == cli && &account.id == id)
        });
        self.pages.cli_accounts.index = index;
        self.cli_accounts_refresh();
    }

    /// An index that could not be read stays untouched: saving would forget its accounts, and
    /// a new account could reuse the folder of one of them.
    fn cli_accounts_report_unreadable(&mut self) {
        let path = self.host.data_dir.join(CLI_ACCOUNTS_FILE);
        self.status = StatusMessage::error(tr_args(
            "settings_a.accounts.cli_unreadable",
            &[("path", Arg::Str(&display_arg(&path.display())))],
        ));
    }

    /// Whether the index may be written: it was readable at load and still is.
    fn cli_accounts_writable(&mut self) -> bool {
        let path = self.host.data_dir.join(CLI_ACCOUNTS_FILE);
        let readable = |bytes: &[u8]| serde_json::from_slice::<Index>(bytes).ok();
        self.pages.cli_accounts.unreadable |= matches!(
            lumen_core::fsutil::load_store(&path, MAX_BYTES, readable),
            Loaded::Corrupt
        );
        if self.pages.cli_accounts.unreadable {
            self.cli_accounts_report_unreadable();
        }
        !self.pages.cli_accounts.unreadable
    }

    fn cli_accounts_refresh(&mut self) {
        let mut found = BTreeMap::new();
        for account in &self.pages.cli_accounts.index.accounts {
            let Some(kind) = CliKind::from_id(&account.cli) else {
                continue;
            };
            if let Some(home) = self.cli_account_home(kind, &account.id) {
                found.insert(account.id.clone(), read_sign_in(kind, &home));
            }
        }
        self.pages.cli_accounts.sign_in = found;
    }

    fn cli_accounts_persist(&mut self) -> bool {
        let fail = |state: &mut Self, err: &str| {
            state.status = StatusMessage::error(tr_args(
                "settings_a.accounts.cli_error",
                &[("err", Arg::Str(&display_arg(&err)))],
            ));
            false
        };
        if !self.cli_accounts_writable() {
            return false;
        }
        let Ok(text) = serde_json::to_string_pretty(&self.pages.cli_accounts.index) else {
            return fail(self, "serialize");
        };
        if let Err(err) = lumen_core::fsutil::ensure_private_dir(&self.host.data_dir) {
            return fail(self, &lumen_i18n::error_text::localize(&err.to_string()));
        }
        match lumen_core::fsutil::write_private(&self.host.data_dir.join(CLI_ACCOUNTS_FILE), text) {
            Ok(()) => true,
            Err(err) => fail(self, &lumen_i18n::error_text::localize(&err.to_string())),
        }
    }

    /// Managed accounts of `kind` for the Accounts pane (view; reads only loaded state).
    pub fn cli_accounts_view(&self, kind: CliKind) -> Vec<CliAccountRow> {
        let cli = &self.pages.cli_accounts;
        let active = cli.index.active.get(kind.id());
        cli.index
            .accounts
            .iter()
            .filter(|account| account.cli == kind.id())
            .map(|account| {
                let sign_in = cli.sign_in.get(&account.id).cloned().unwrap_or_default();
                CliAccountRow {
                    id: account.id.clone(),
                    name: account.name.clone(),
                    active: active == Some(&account.id),
                    signed_in: sign_in.signed_in,
                    email: sign_in.email.unwrap_or_default(),
                    pending: cli
                        .watch
                        .as_ref()
                        .is_some_and(|watch| watch.cli == kind && watch.id == account.id),
                }
            })
            .collect()
    }

    /// True when `kind` runs with the system default login (no managed account chosen).
    pub fn cli_accounts_default_active(&self, kind: CliKind) -> bool {
        !self.pages.cli_accounts.index.active.contains_key(kind.id())
    }

    /// The variable that points agent `agent` at its active managed account, or nothing for the
    /// system default and for CLIs without managed accounts.
    pub(crate) fn cli_account_env(&mut self, agent: &str) -> Vec<(String, String)> {
        let Some(kind) = CliKind::from_id(agent) else {
            return Vec::new();
        };
        self.cli_accounts_ensure_loaded();
        let Some(id) = self.pages.cli_accounts.index.active.get(kind.id()).cloned() else {
            return Vec::new();
        };
        let Some(home) = self.cli_account_home(kind, &id) else {
            return Vec::new();
        };
        if lumen_core::fsutil::ensure_private_dir(&home).is_err() {
            return Vec::new();
        }
        vec![(
            kind.env_var().to_owned(),
            home.to_string_lossy().into_owned(),
        )]
    }

    /// The folder of the managed account chosen for `agent`, from the loaded list (no disk).
    pub(crate) fn cli_account_dir(&self, agent: &str) -> Option<PathBuf> {
        let kind = CliKind::from_id(agent)?;
        let id = self.pages.cli_accounts.index.active.get(kind.id())?;
        self.cli_account_home(kind, id)
    }

    /// Choose the account new launches of `kind` use; `None` returns to the system default.
    pub fn cli_account_select(&mut self, kind: CliKind, id: Option<&str>) {
        self.cli_accounts_ensure_loaded();
        let name = match id {
            Some(id) => {
                let Some(account) = self
                    .pages
                    .cli_accounts
                    .index
                    .accounts
                    .iter()
                    .find(|account| account.cli == kind.id() && account.id == id)
                else {
                    return;
                };
                self.pages
                    .cli_accounts
                    .index
                    .active
                    .insert(kind.id().to_owned(), account.id.clone());
                account.name.clone()
            }
            None => {
                self.pages.cli_accounts.index.active.remove(kind.id());
                tr("settings_a.accounts.cli_default_name")
            }
        };
        if self.cli_accounts_persist() {
            self.status = StatusMessage::info(tr_args(
                "settings_a.accounts.cli_in_use",
                &[
                    ("name", Arg::Str(&display_arg(&name))),
                    ("cli", Arg::Str(kind.label())),
                ],
            ));
        }
    }

    /// Load the index and every account's sign-in state, then list the accounts of `kind`.
    pub fn cli_accounts_list(&mut self, kind: CliKind) -> Vec<CliAccountRow> {
        self.cli_accounts_ensure_loaded();
        self.cli_accounts_refresh();
        self.cli_accounts_view(kind)
    }

    /// Add an account that is not signed in yet and return its id (`lumen account add`).
    pub fn cli_account_create(&mut self, kind: CliKind) -> Option<String> {
        let (id, _, _) = self.cli_account_insert(kind)?;
        self.cli_accounts_persist().then_some(id)
    }

    /// Index a new account of `kind` with its own private folder: `(id, name, folder)`.
    fn cli_account_insert(&mut self, kind: CliKind) -> Option<(String, String, PathBuf)> {
        self.cli_accounts_ensure_loaded();
        if !self.cli_accounts_writable() {
            return None;
        }
        let count = self
            .pages
            .cli_accounts
            .index
            .accounts
            .iter()
            .filter(|account| account.cli == kind.id())
            .count();
        if count >= MAX_PER_CLI {
            self.status = StatusMessage::error(tr_args(
                "settings_a.accounts.cli_error",
                &[("err", Arg::Str(&tr("settings_a.accounts.cli_limit")))],
            ));
            return None;
        }
        let mut number = count + 1;
        let taken = |number: usize, state: &Self| {
            state
                .pages
                .cli_accounts
                .index
                .accounts
                .iter()
                .any(|account| account.id == format!("{}-{number}", kind.id()))
        };
        while taken(number, self) {
            number += 1;
        }
        let id = format!("{}-{number}", kind.id());
        let home = self.cli_account_home(kind, &id)?;
        if let Err(err) = lumen_core::fsutil::ensure_private_dir(&home) {
            self.status = StatusMessage::error(tr_args(
                "settings_a.accounts.cli_error",
                &[("err", Arg::Str(&display_arg(&err)))],
            ));
            return None;
        }
        let name = format!("{} {number}", kind.label());
        self.pages.cli_accounts.index.accounts.push(CliAccount {
            id: id.clone(),
            cli: kind.id().to_owned(),
            name: name.clone(),
        });
        Some((id, name, home))
    }

    /// The CLI's own login command for account `id`, with the account's folder selected:
    /// `(program, arguments, environment)`. `None` when the CLI is not installed.
    pub fn cli_account_login_command(&mut self, kind: CliKind, id: &str) -> Option<LoginCommand> {
        self.cli_accounts_ensure_loaded();
        let home = self.cli_account_home(kind, id)?;
        let (row, program, mut env) = self.launch_target(kind.id())?;
        if let Err(err) = lumen_core::fsutil::ensure_private_dir(&home) {
            self.status = StatusMessage::error(tr_args(
                "settings_a.accounts.cli_error",
                &[("err", Arg::Str(&display_arg(&err)))],
            ));
            return None;
        }
        env.retain(|(key, _)| key != kind.env_var());
        env.push((
            kind.env_var().to_owned(),
            home.to_string_lossy().into_owned(),
        ));
        let mut args: Vec<String> = split_tokens(&row.command).into_iter().skip(1).collect();
        args.extend(row.spec.login.iter().skip(1).map(|arg| (*arg).to_owned()));
        Some((program, args, env))
    }

    /// Create an account for `kind` and run the CLI's login for it in the terminal tab. The
    /// account becomes the active one once the login shows up in its folder.
    pub fn cli_account_add(&mut self, kind: CliKind) -> bool {
        self.cli_accounts_ensure_loaded();
        let Some((id, name, home)) = self.cli_account_insert(kind) else {
            return false;
        };
        if !self.cli_accounts_persist() || !self.cli_account_sign_in(kind, &id) {
            // Nothing signed in and nothing started: do not keep an empty folder around.
            self.pages
                .cli_accounts
                .index
                .accounts
                .retain(|account| account.id != id);
            let _ = self.cli_accounts_persist();
            let _ = std::fs::remove_dir_all(&home);
            // Parents go only while empty.
            if let Some(parent) = home.parent() {
                let _ = std::fs::remove_dir(parent);
            }
            let _ = std::fs::remove_dir(self.cli_accounts_root());
            return false;
        }
        self.status = StatusMessage::info(tr_args(
            "settings_a.accounts.cli_added",
            &[("name", Arg::Str(&display_arg(&name)))],
        ));
        true
    }

    /// Run the CLI's login for account `id` in the terminal tab, with its folder selected.
    pub fn cli_account_sign_in(&mut self, kind: CliKind, id: &str) -> bool {
        self.cli_accounts_ensure_loaded();
        let known = self
            .pages
            .cli_accounts
            .index
            .accounts
            .iter()
            .any(|account| account.cli == kind.id() && account.id == id);
        if !known {
            return false;
        }
        let Some((program, args, env)) = self.cli_account_login_command(kind, id) else {
            return false;
        };
        let title = lumen_i18n::tr_with("korean.msg.sign_in", &[("a1", &kind.label())]);
        self.fleet.agent_launch.failure = None;
        if self
            .open_terminal_program(&program, &args, &env, &title)
            .is_err()
        {
            return false;
        }
        let now = Instant::now();
        self.pages.cli_accounts.watch = Some(Watch {
            cli: kind,
            id: id.to_owned(),
            started: now,
            next_check: now,
        });
        true
    }

    /// Forget account `id` and delete its sign-in folder.
    #[cfg(test)]
    pub fn cli_account_remove(&mut self, kind: CliKind, id: &str) {
        self.cli_accounts_ensure_loaded();
        let known = self
            .pages
            .cli_accounts
            .index
            .accounts
            .iter()
            .any(|account| account.cli == kind.id() && account.id == id);
        if !known {
            return;
        }
        if !self.settings_confirm(crate::Confirm::CliAccountRemove(format!(
            "{}/{id}",
            kind.id()
        ))) {
            return;
        }
        self.cli_account_forget(kind, id);
    }

    /// Delete account `id` and its sign-in folder without asking; `false` when there is no such
    /// account or its data could not be removed. Headless callers only: the app confirms first.
    pub fn cli_account_forget(&mut self, kind: CliKind, id: &str) -> bool {
        self.cli_accounts_ensure_loaded();
        let Some(home) = self.cli_account_home(kind, id) else {
            return false;
        };
        let Some(position) = self
            .pages
            .cli_accounts
            .index
            .accounts
            .iter()
            .position(|account| account.cli == kind.id() && account.id == id)
        else {
            return false;
        };
        let accounts = &mut self.pages.cli_accounts.index.accounts;
        let removed = accounts.remove(position);
        let index = &mut self.pages.cli_accounts.index;
        if index
            .active
            .get(kind.id())
            .is_some_and(|active| active == id)
        {
            index.active.remove(kind.id());
        }
        if self
            .pages
            .cli_accounts
            .watch
            .as_ref()
            .is_some_and(|watch| watch.id == id)
        {
            self.pages.cli_accounts.watch = None;
        }
        self.pages.cli_accounts.sign_in.remove(id);
        let mut deleted = true;
        if home.exists()
            && let Err(err) = std::fs::remove_dir_all(&home)
        {
            self.status = StatusMessage::error(tr_args(
                "settings_a.accounts.cli_error",
                &[("err", Arg::Str(&display_arg(&err)))],
            ));
            deleted = false;
        }
        let saved = self.cli_accounts_persist();
        if saved && deleted {
            self.status = StatusMessage::info(tr_args(
                "settings_a.accounts.cli_removed",
                &[("name", Arg::Str(&display_arg(&removed.name)))],
            ));
        }
        saved && deleted
    }

    /// Watch a running sign-in: once the account's folder holds a login, make it the active one.
    pub(crate) fn cli_accounts_tick(&mut self) -> bool {
        let now = Instant::now();
        let (kind, id) = match self.pages.cli_accounts.watch.as_mut() {
            None => return false,
            Some(watch) if now.duration_since(watch.started) > WATCH_FOR => {
                self.pages.cli_accounts.watch = None;
                return true;
            }
            Some(watch) if now < watch.next_check => return false,
            Some(watch) => {
                watch.next_check = now + CHECK_EVERY;
                (watch.cli, watch.id.clone())
            }
        };
        let Some(home) = self.cli_account_home(kind, &id) else {
            self.pages.cli_accounts.watch = None;
            return true;
        };
        let found = read_sign_in(kind, &home);
        let was = self.pages.cli_accounts.sign_in.get(&id).cloned();
        let signed_in = found.signed_in;
        self.pages.cli_accounts.sign_in.insert(id.clone(), found);
        if !signed_in {
            return was.is_some_and(|was| was.signed_in);
        }
        self.pages.cli_accounts.watch = None;
        self.cli_account_select(kind, Some(&id));
        true
    }
}
