//! System-facing Settings: the environment doctor, repository facts, the privacy actions and the
//! data directory size. Every probe that touches a process or walks a directory runs on a worker
//! (`State::spawn_task`); the UI thread only keeps the result.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::mcp::WorkspaceMcpTrust;
use super::nav::Confirm;
use crate::State;
use crate::status::StatusMessage;

/// Longest the whole doctor run may take.
const DOCTOR_TIMEOUT: Duration = Duration::from_secs(20);
const FACTS_TIMEOUT: Duration = Duration::from_secs(10);
/// A data directory with more entries than this is reported as "large" instead of walked on.
const WALK_LIMIT: usize = 50_000;

/// One tool the doctor looks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolProbe {
    pub name: &'static str,
    /// What Lumen uses the tool for.
    pub purpose: &'static str,
    /// Where the tool was found; `None` when it is not on the PATH.
    pub path: Option<String>,
    /// First line of the tool's version output.
    pub version: String,
}

impl ToolProbe {
    pub const fn found(&self) -> bool {
        self.path.is_some()
    }
}

#[derive(Debug, Default)]
pub struct DoctorState {
    pub(crate) results: Vec<ToolProbe>,
    pub(crate) running: bool,
    pub(crate) ran: bool,
}

impl DoctorState {
    pub fn results(&self) -> &[ToolProbe] {
        &self.results
    }

    pub const fn running(&self) -> bool {
        self.running
    }

    pub const fn ran(&self) -> bool {
        self.ran
    }
}

/// What the doctor checks: `(name, purpose, version argument)`.
const TOOLS: [(&str, &str, &str); 5] = [
    ("git", "version control, worktrees", "--version"),
    ("gh", "GitHub pull requests and checks", "--version"),
    ("rust-analyzer", "Rust language server", "--version"),
    ("lldb-dap", "debug adapter for Rust and C", "--version"),
    ("ssh", "remote shells and git over SSH", "-V"),
];

/// Single-quote `text` for a POSIX shell.
fn sh_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// Shell script that prints one `name|path|version` line per tool, `path` empty when missing.
/// `shell` is the program the terminal starts (checked by path, not by name).
pub(crate) fn doctor_script(shell: &str) -> String {
    let mut script = String::new();
    for (name, _, arg) in TOOLS {
        script.push_str(&format!(
            "p=$(command -v {name}) && v=$({name} {arg} 2>&1 | head -n 1) && echo \"{name}|$p|$v\" || echo \"{name}||\"\n",
        ));
    }
    let quoted = sh_quote(shell);
    script.push_str(&format!(
        "if [ -x {quoted} ]; then v=$({quoted} --version 2>&1 | head -n 1); printf 'shell|%s|%s\\n' {quoted} \"$v\"; else echo \"shell||\"; fi\n"
    ));
    script
}

/// The doctor's lines back into probes, in the order the script printed them.
pub(crate) fn parse_doctor(output: &str) -> Vec<ToolProbe> {
    let mut probes = Vec::new();
    for line in output.lines() {
        let mut parts = line.splitn(3, '|');
        let (Some(name), Some(path), Some(version)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let (name, purpose) = if name == "shell" {
            ("shell", "terminal shell")
        } else if let Some((tool, purpose, _)) = TOOLS.iter().find(|(tool, _, _)| *tool == name) {
            (*tool, *purpose)
        } else {
            continue;
        };
        probes.push(ToolProbe {
            name,
            purpose,
            path: (!path.trim().is_empty()).then(|| path.trim().to_owned()),
            version: version.trim().to_owned(),
        });
    }
    probes
}

fn probe_environment(cwd: &Path, shell: &str) -> Vec<ToolProbe> {
    if cfg!(windows) {
        return TOOLS
            .iter()
            .map(|(name, purpose, _)| ToolProbe {
                name,
                purpose,
                path: crate::os::find_program(name).map(|path| path.display().to_string()),
                version: String::new(),
            })
            .collect();
    }
    match lumen_provider::run_user_shell_bounded(cwd, &doctor_script(shell), DOCTOR_TIMEOUT) {
        Ok((_, stdout, _)) => parse_doctor(&stdout),
        Err(_) => Vec::new(),
    }
}

/// Repository facts the Git and Repository panes show, read off the UI thread.
#[derive(Debug, Default)]
pub struct GitFacts {
    pub(crate) loading: bool,
    pub(crate) loaded: bool,
    pub(crate) root: String,
    pub(crate) remote: String,
    pub(crate) user: String,
    pub(crate) email: String,
    pub(crate) worktrees: usize,
    pub(crate) changed: usize,
    pub(crate) hooks: Option<WorkspaceMcpTrust>,
    /// Commands the user chose to always allow in this workspace.
    pub(crate) approvals: Vec<SavedApproval>,
    /// Entries of the workspace's `.worktreeinclude`; `None` when there is no such file.
    pub(crate) include_entries: Option<usize>,
    /// Trust state of the repository's `.lumen/repo.json`.
    pub(crate) repo_trust: Option<WorkspaceMcpTrust>,
    /// Repository root the repository settings belong to.
    pub(crate) repo_root: String,
    /// Project variables: the shared ones, then the ones kept on this computer.
    pub(crate) repo_env: Vec<RepoEnvRow>,
}

/// One remembered command as the Repository pane lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedApproval {
    pub command: String,
    /// The scripts, variables and destinations it is bound to; empty for the text alone.
    pub bound_to: String,
}

/// One project variable as the Repository pane lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoEnvRow {
    pub name: String,
    /// The value of a shared variable; private values are not shown.
    pub value: String,
    /// Stored in `.lumen/repo.json` (committed), not only on this computer.
    pub shared: bool,
}

impl GitFacts {
    pub const fn loading(&self) -> bool {
        self.loading
    }

    pub const fn loaded(&self) -> bool {
        self.loaded
    }

    /// Repository root; empty outside a repository.
    pub fn root(&self) -> &str {
        &self.root
    }

    pub fn remote(&self) -> &str {
        &self.remote
    }

    pub fn user(&self) -> &str {
        &self.user
    }

    pub fn email(&self) -> &str {
        &self.email
    }

    pub const fn worktrees(&self) -> usize {
        self.worktrees
    }

    pub const fn changed(&self) -> usize {
        self.changed
    }

    pub fn hooks(&self) -> WorkspaceMcpTrust {
        self.hooks.unwrap_or(WorkspaceMcpTrust::NoFile)
    }

    /// Commands remembered for this workspace, in revoke order.
    pub fn approvals(&self) -> &[SavedApproval] {
        &self.approvals
    }

    pub const fn include_entries(&self) -> Option<usize> {
        self.include_entries
    }

    /// Trust state of `.lumen/repo.json` in the repository.
    pub fn repo_trust(&self) -> WorkspaceMcpTrust {
        self.repo_trust.unwrap_or(WorkspaceMcpTrust::NoFile)
    }

    /// Project variables of the repository.
    pub fn repo_env(&self) -> &[RepoEnvRow] {
        &self.repo_env
    }

    /// Main checkout of the repository whose settings are shown.
    pub fn repo_root(&self) -> &str {
        &self.repo_root
    }
}

const GIT_FACTS_SCRIPT: &str = "\
echo \"root=$(git rev-parse --show-toplevel 2>/dev/null)\"
echo \"remote=$(git remote get-url origin 2>/dev/null)\"
echo \"name=$(git config user.name 2>/dev/null)\"
echo \"email=$(git config user.email 2>/dev/null)\"
echo \"worktrees=$(git worktree list --porcelain 2>/dev/null | grep -c '^worktree ')\"
echo \"changed=$(git status --porcelain 2>/dev/null | wc -l | tr -d ' ')\"
";

/// `https://user:token@host/x.git` as `https://host/x.git` (a remote can carry a credential).
fn strip_credentials(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_owned();
    };
    let end = rest.find('/').unwrap_or(rest.len());
    match rest[..end].rsplit_once('@') {
        Some((_, host)) => format!("{scheme}://{host}{}", &rest[end..]),
        None => url.to_owned(),
    }
}

fn parse_git_facts(output: &str, facts: &mut GitFacts) {
    for line in output.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key {
            "root" => value.clone_into(&mut facts.root),
            "remote" => facts.remote = strip_credentials(value),
            "name" => value.clone_into(&mut facts.user),
            "email" => value.clone_into(&mut facts.email),
            "worktrees" => facts.worktrees = value.parse().unwrap_or(0),
            "changed" => facts.changed = value.parse().unwrap_or(0),
            _ => {}
        }
    }
}

/// Size of the data directory, as the privacy pane shows it.
#[derive(Debug, Default)]
pub struct PrivacyUi {
    pub(crate) bytes: Option<u64>,
    pub(crate) loading: bool,
    /// The walk stopped at [`WALK_LIMIT`] entries; `bytes` is a lower bound.
    pub(crate) truncated: bool,
    /// Secret storage status (loaded off the UI thread when the pane opens).
    pub(crate) secrets: Option<lumen_common::secrets::StoreStatus>,
    /// Plaintext provider keys that could move into the secret store.
    pub(crate) plaintext_keys: usize,
    pub(crate) secrets_loading: bool,
}

impl PrivacyUi {
    pub const fn bytes(&self) -> Option<u64> {
        self.bytes
    }

    pub const fn loading(&self) -> bool {
        self.loading
    }

    pub const fn truncated(&self) -> bool {
        self.truncated
    }
}

/// Total bytes under `dir` (files only, no symlink following) and whether the walk was cut short.
fn dir_size(dir: &Path) -> (u64, bool) {
    let mut total = 0u64;
    let mut seen = 0usize;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > WALK_LIMIT {
                return (total, true);
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() {
                stack.push(entry.path());
            } else if meta.is_file() {
                total = total.saturating_add(meta.len());
            }
        }
    }
    (total, false)
}

impl State {
    /// Run the environment doctor on a worker.
    pub fn run_doctor(&mut self) {
        self.run_doctor_with(probe_environment);
    }

    pub(crate) fn run_doctor_with(
        &mut self,
        probe: impl FnOnce(&Path, &str) -> Vec<ToolProbe> + Send + 'static,
    ) {
        if self.app.settings_ui.doctor.running {
            return;
        }
        self.app.settings_ui.doctor.running = true;
        let cwd = self.ws.cwd.clone();
        let shell = if self.pane_prefs().terminal_shell_mode != "custom"
            || self.app.settings_ui.prefs.terminal_shell.trim().is_empty()
        {
            lumen_terminal::terminal::shell::default_shell().program
        } else {
            self.app.settings_ui.prefs.terminal_shell.trim().to_owned()
        };
        self.spawn_task(
            crate::i18n::tr("korean.msg.checking_tools"),
            move || probe(&cwd, &shell),
            |state, results| {
                let doctor = &mut state.app.settings_ui.doctor;
                doctor.results = results;
                doctor.running = false;
                doctor.ran = true;
                let missing = doctor.results.iter().filter(|probe| !probe.found()).count();
                state.status = StatusMessage::info(if missing == 0 {
                    crate::i18n::tr("state.msg.environment_doctor_every_tool_found")
                } else {
                    crate::i18n::tr_args(
                        "state.msg.environment_doctor_n_not_found",
                        &[(
                            "n",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&missing)),
                        )],
                    )
                });
            },
        );
    }

    /// Read the repository facts on a worker; the trust and `.worktreeinclude` checks are two
    /// small file reads and stay inline.
    pub(crate) fn refresh_git_facts(&mut self) {
        self.refresh_repo_settings();
        let hooks = if lumen_workspace::hooks::hooks_file(&self.ws.cwd).is_file() {
            match lumen_workspace::hooks::pending_trust(&self.host.data_dir, &self.ws.cwd) {
                Some(pending) => WorkspaceMcpTrust::Pending {
                    changed: pending.changed,
                },
                None => WorkspaceMcpTrust::Trusted,
            }
        } else {
            WorkspaceMcpTrust::NoFile
        };
        self.app.settings_ui.git.hooks = Some(hooks);
        self.refresh_saved_approvals();
        self.app.settings_ui.git.include_entries =
            std::fs::read_to_string(self.ws.cwd.join(lumen_core::paths::WORKTREE_INCLUDE_FILE))
                .ok()
                .map(|text| {
                    text.lines()
                        .map(str::trim)
                        .filter(|line| !line.is_empty() && !line.starts_with('#'))
                        .count()
                });
        if self.app.settings_ui.git.loading {
            return;
        }
        self.app.settings_ui.git.loading = true;
        let cwd = self.ws.cwd.clone();
        self.spawn_task(
            crate::i18n::tr("korean.msg.reading_repository"),
            move || {
                crate::git::run_posix_bounded(&cwd, GIT_FACTS_SCRIPT, FACTS_TIMEOUT)
                    .map(|(_, stdout, _)| stdout)
                    .unwrap_or_default()
            },
            |state, output| {
                let git = &mut state.app.settings_ui.git;
                git.root.clear();
                git.remote.clear();
                git.user.clear();
                git.email.clear();
                parse_git_facts(&output, git);
                git.loading = false;
                git.loaded = true;
            },
        );
    }

    fn refresh_saved_approvals(&mut self) {
        self.app.settings_ui.git.approvals =
            crate::approval_rules::list(&self.host.data_dir, &self.ws.cwd)
                .into_iter()
                .map(|rule| SavedApproval {
                    bound_to: crate::approval_rules::bound_to(&rule.binding),
                    command: rule.command,
                })
                .collect();
    }

    /// Revoke the remembered command at `index` of [`GitFacts::approvals`].
    pub fn revoke_saved_approval(&mut self, index: usize) {
        if crate::approval_rules::forget(&self.host.data_dir, &self.ws.cwd, index) {
            self.settings_note(crate::i18n::tr("chat_agents.approval.forgot"));
        }
        self.refresh_saved_approvals();
    }

    /// Hooks trust for the Repository pane.
    pub fn hooks_trust_workspace(&mut self) {
        match lumen_workspace::hooks::pending_trust(&self.host.data_dir, &self.ws.cwd) {
            None => self.settings_note(crate::i18n::tr(
                "state.msg.there_are_no_workspace_hooks_to_trust",
            )),
            // This button shows no file text, so a sandbox opt-out goes to the review screen.
            Some(pending)
                if pending
                    .files
                    .iter()
                    .any(|(_, text)| crate::hooks_trust::review_note(text).is_some()) =>
            {
                self.open_trust_workspace_dialog();
            }
            Some(pending) => match lumen_workspace::hooks::trust(&self.host.data_dir, &pending) {
                Ok(()) => {
                    self.ext.forget_hooks_announcement();
                    self.refresh_git_facts();
                    self.settings_note(crate::i18n::tr(
                        "state.msg.workspace_hooks_trusted_they_run_on_the_events_they_name",
                    ));
                }
                Err(err) => {
                    self.status = StatusMessage::error(crate::i18n::tr_args(
                        "state.msg.could_not_trust_the_hooks_err",
                        &[(
                            "err",
                            crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                        )],
                    ));
                }
            },
        }
    }

    pub fn hooks_untrust_workspace(&mut self) {
        match lumen_workspace::hooks::untrust(&self.host.data_dir, &self.ws.cwd) {
            Ok(()) => {
                self.ext.forget_hooks_announcement();
                self.refresh_git_facts();
                self.settings_note(crate::i18n::tr(
                    "state.msg.workspace_hooks_are_no_longer_trusted",
                ));
            }
            Err(err) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.could_not_withdraw_trust_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ));
            }
        }
    }

    /// Whether desktop notifications are silenced for the active workspace.
    pub fn workspace_muted(&self) -> bool {
        self.is_workspace_muted(&self.ws.cwd)
    }

    pub fn set_workspace_muted(&mut self, muted: bool) {
        let key = self.ws.cwd.to_string_lossy().into_owned();
        self.attention.set_muted(&key, muted);
        self.settings_note(if muted {
            crate::i18n::tr("state.settings.workspace_muted")
        } else {
            crate::i18n::tr("state.settings.workspace_unmuted")
        });
        self.save();
    }

    /// Workspaces whose notifications are silenced, as stored.
    pub fn muted_workspace_paths(&self) -> &[String] {
        self.attention.muted_workspaces()
    }

    pub fn unmute_workspace_path(&mut self, path: &str) {
        self.attention.set_muted(path, false);
        self.save();
    }

    /// Open the macOS Notifications pane. Lumen posts banners through `osascript`, so macOS
    /// files them under Script Editor and drops them silently until that entry is allowed.
    pub fn open_notification_settings(&mut self) {
        let url = "x-apple.systempreferences:com.apple.Notifications-Settings.extension";
        if cfg!(target_os = "macos")
            && !self.host.headless
            && !crate::os_ui::open_settings_page(url)
        {
            self.status =
                StatusMessage::error(crate::i18n::tr("settings_a.notify.open_system_failed"));
        }
    }

    /// Send a notification through the same path a finished turn uses, so the user sees what a
    /// real one looks like: an inbox entry, an in-app toast and, when desktop notifications are on,
    /// a banner. The explicit test ignores the foreground rule so it can be checked from Settings;
    /// it still honours the master switch.
    pub fn send_test_notification(&mut self) {
        let session_id = self
            .active_session()
            .map(|session| session.id.clone())
            .unwrap_or_default();
        let title = crate::i18n::tr("state.msg.test_notification");
        let body = crate::i18n::tr("state.msg.notifications_from_lumen_look_like_this");
        self.push_inbox(&title, &body, "test", &session_id);
        self.push_toast(
            crate::notify::ToastKind::Test,
            &title,
            &body,
            &session_id,
            None,
        );
        let cwd = self.ws.cwd.clone();
        let decision = self.dispatch_desktop("test", &cwd, &title, &body, true);
        self.settings_note(if decision.desktop {
            crate::i18n::tr("settings_a.notify.handed_off")
        } else if decision.blocked == Some(crate::DeliveryBlock::GlobalOff) {
            crate::i18n::tr(
                "state.msg.test_notification_added_to_the_inbox_desktop_notificatio_b6b49c3",
            )
        } else {
            let reason = decision.blocked.map_or_else(
                || crate::i18n::tr("state.msg.desktop_notifications_are_off"),
                |block| crate::i18n::tr_source(block.label()),
            );
            crate::i18n::tr_args(
                "state.msg.test_notification_added_to_the_inbox_reason",
                &[(
                    "reason",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&reason)),
                )],
            )
        });
        self.save();
    }

    /// Silence (or unsilence) notifications from any workspace path, not only the active one.
    pub fn set_workspace_muted_path(&mut self, path: &str, muted: bool) {
        let path = path.trim();
        if path.is_empty() {
            return;
        }
        self.attention.set_muted(path, muted);
        self.settings_note(if muted {
            crate::i18n::tr_args(
                "state.msg.workspace_muted_path",
                &[(
                    "path",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&path)),
                )],
            )
        } else {
            crate::i18n::tr_args(
                "state.msg.workspace_unmuted_path",
                &[(
                    "path",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&path)),
                )],
            )
        });
        self.save();
    }

    pub(crate) fn refresh_data_size(&mut self) {
        if self.app.settings_ui.privacy.loading {
            return;
        }
        self.app.settings_ui.privacy.loading = true;
        let dir = self.host.data_dir.clone();
        self.spawn_task(
            crate::i18n::tr("korean.msg.measuring_data"),
            move || dir_size(&dir),
            |state, (bytes, truncated)| {
                let privacy = &mut state.app.settings_ui.privacy;
                privacy.bytes = Some(bytes);
                privacy.truncated = truncated;
                privacy.loading = false;
            },
        );
    }

    /// The directory Lumen keeps sessions, settings and trust grants in.
    pub fn data_dir(&self) -> &Path {
        &self.host.data_dir
    }

    /// Delete every session, leaving one empty one (asks for a second press).
    pub fn clear_session_history(&mut self) {
        if !self.settings_confirm(Confirm::ClearHistory) {
            return;
        }
        while self.chats.sessions.len() > 1 {
            let last = self.chats.sessions.len() - 1;
            self.delete_session_now(last, true);
        }
        self.delete_current_now(true);
        self.settings_note(crate::i18n::tr("state.msg.session_history_cleared"));
    }

    pub fn clear_notification_inbox(&mut self) {
        if !self.settings_confirm(Confirm::ClearInbox) {
            return;
        }
        self.attention.inbox.clear();
        self.settings_note(crate::i18n::tr("state.msg.notifications_cleared"));
        self.save();
    }

    pub fn clear_recent_history(&mut self) {
        if !self.settings_confirm(Confirm::ClearRecents) {
            return;
        }
        self.ws.recent_files.clear();
        self.ws.recent_workspaces.clear();
        self.settings_note(crate::i18n::tr(
            "state.msg.recent_files_and_workspaces_cleared",
        ));
        self.save();
    }

    /// Withdraw every workspace-trust grant (hooks and MCP) by deleting the grant store.
    pub fn forget_workspace_trust(&mut self) {
        if !self.settings_confirm(Confirm::ForgetTrust) {
            return;
        }
        let path = self
            .host
            .data_dir
            .join(lumen_core::paths::WORKSPACE_TRUST_FILE);
        match std::fs::remove_file(&path) {
            Ok(()) => self.settings_note(crate::i18n::tr("state.msg.workspace_trust_forgotten")),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                self.settings_note(crate::i18n::tr("state.msg.no_workspace_was_trusted"));
            }
            Err(err) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.could_not_forget_trust_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ));
                return;
            }
        }
        self.ext.forget_hooks_announcement();
        self.ext.forget_mcp_announcement();
        self.mcp_reload();
        self.refresh_git_facts();
    }
}

/// SetPanesC43: where secrets live and whether the files are owner-only.
#[derive(Debug)]
pub struct PrivacySecrets {
    pub path: String,
    pub exists: bool,
    pub owner_only: bool,
    pub key_count: usize,
    pub dotenv_path: String,
    pub dotenv_exists: bool,
    pub env_configured: Vec<&'static str>,
    pub keychain: bool,
    /// Secret store status, once loaded.
    pub store: Option<lumen_common::secrets::StoreStatus>,
    /// Plaintext provider keys that could move into the secret store.
    pub plaintext_keys: usize,
    pub store_loading: bool,
}

/// True when only the owner can read or write `path` (or on a platform without POSIX modes).
fn owner_only(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .map(|meta| meta.permissions().mode() & 0o077 == 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        true
    }
}

impl State {
    /// SetPanesC43: open the OS privacy pane for notifications or the microphone.
    pub fn open_os_privacy(&mut self, microphone: bool) {
        self.open_os_privacy_pane(if microphone {
            "microphone"
        } else {
            "notifications"
        });
    }

    /// Open the system settings page for `pane` (see [`crate::settings_page`]). Systems without
    /// one do nothing; the panes hide the button there.
    pub fn open_os_privacy_pane(&mut self, pane: &str) {
        if let Some(url) = crate::os_ui::settings_page(crate::os_ui::DesktopOs::current(), pane)
            && !crate::os_ui::open_settings_page(url)
        {
            self.settings_note(crate::i18n::tr(
                "state.settings.open_privacy_settings_failed",
            ));
        }
    }

    /// Write a small diagnostics report to `diagnostics.txt` in the data folder for the user to
    /// review before sharing. Nothing is uploaded.
    fn diagnostics_report(&self) -> String {
        let mut report = String::new();
        report.push_str(&format!(
            "Lumen {}\n{}\n\n",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS
        ));
        report.push_str("Environment doctor:\n");
        for probe in self.app.settings_ui.doctor.results() {
            report.push_str(&format!(
                "  {}: {}\n",
                probe.name,
                if probe.found() {
                    probe.version.as_str()
                } else {
                    "not found"
                }
            ));
        }
        report.push_str("\nSettings:\n");
        report.push_str(&format!(
            "  telemetry: {}\n",
            if self.telemetry_pane().enabled {
                "on"
            } else {
                "off"
            }
        ));
        report.push_str(&format!(
            "  diagnostics findings: {}\n",
            self.inspector().diagnostics.len()
        ));
        report
    }

    pub fn settings_create_diagnostics(&mut self) {
        let report = self.diagnostics_report();
        let path = self.data_dir().join("diagnostics.txt");
        match std::fs::write(&path, report) {
            Ok(()) => self.settings_note(format!(
                "{} {}",
                crate::i18n::tr("settings_b.privacy.diagnostics_saved"),
                path.display()
            )),
            Err(_) => self.settings_note(crate::i18n::tr("settings_b.privacy.diagnostics_failed")),
        }
    }

    /// Write diagnostics.txt and open it in the file viewer.
    pub fn settings_view_diagnostics(&mut self) {
        self.settings_create_diagnostics();
        let path = self.data_dir().join("diagnostics.txt");
        if path.is_file() {
            self.open_file(&path.to_string_lossy());
        }
    }

    /// Re-evaluate OS permission statuses for the Privacy pane.
    pub fn privacy_refresh_permissions(&mut self) {
        let _ = self.notification_status();
        self.settings_note(crate::i18n::tr("settings_a.privacy.refreshed"));
    }

    /// SetPanesC43: endpoints the configured model providers contact.
    pub fn provider_endpoints(&self) -> Vec<(&'static str, String, bool)> {
        let mut out = self.models.providers.network_endpoints();
        let custom = self.app.settings_ui.prefs.dictation_endpoint.trim();
        if !custom.is_empty() {
            out.push(("Dictation", custom.to_owned(), true));
        }
        out
    }

    /// SetPanesC43: key storage status for Settings > Privacy.
    pub fn privacy_secrets(&self) -> PrivacySecrets {
        let path = self.accounts_path();
        let exists = path.is_file();
        let key_count = self.accounts_profile_count();
        let env_names = [
            "LUMEN_PROVIDER_CONFIG",
            "OPENGATEWAY_API_KEY",
            "OPENGATEWAY_API_KEYS",
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_API_KEYS",
            "GEMINI_API_KEY",
            "GEMINI_API_KEYS",
        ];
        let env_configured: Vec<&'static str> = env_names
            .into_iter()
            .filter(|name| {
                lumen_common::proc::login_env::var_os(name).is_some_and(|value| !value.is_empty())
            })
            .collect();
        let home = lumen_core::proc::home_dir();
        let dotenv_path = home
            .map(|dir| dir.join(".omp").join("agent").join(".env"))
            .unwrap_or_else(|| PathBuf::from("~/.omp/agent/.env"));
        let dotenv_exists = dotenv_path.is_file();
        PrivacySecrets {
            path: path.display().to_string(),
            exists,
            owner_only: if exists { owner_only(&path) } else { true },
            key_count,
            dotenv_path: dotenv_path.display().to_string(),
            dotenv_exists,
            env_configured,
            keychain: self
                .app
                .settings_ui
                .privacy
                .secrets
                .as_ref()
                .is_some_and(|status| status.native.is_some()),
            store: self.app.settings_ui.privacy.secrets.clone(),
            plaintext_keys: self.app.settings_ui.privacy.plaintext_keys,
            store_loading: self.app.settings_ui.privacy.secrets_loading,
        }
    }
}
