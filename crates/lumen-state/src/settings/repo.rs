//! Repository settings pane: default base branch, setup script and timeout, include globs and
//! trust for `.lumen/repo.json` of the repository the workspace belongs to.

use std::path::PathBuf;

use lumen_workspace::repo_config::{self, RepoSettings, TrustState};
use lumen_workspace::worktree_env;

use super::system::RepoEnvRow;
use super::{SettingsField, WorkspaceMcpTrust};
use crate::State;
use crate::status::StatusMessage;

/// Split an include-glob field into patterns; commas inside `{a,b}` stay in one pattern.
fn split_globs(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut brace = 0usize;
    let mut class = false;
    for ch in raw.chars() {
        match ch {
            '{' if !class => {
                brace += 1;
                current.push(ch);
            }
            '}' if !class => {
                brace = brace.saturating_sub(1);
                current.push(ch);
            }
            '[' if !class => {
                class = true;
                current.push(ch);
            }
            ']' if class => {
                class = false;
                current.push(ch);
            }
            ',' if !class && brace == 0 => {
                let trimmed = current.trim();
                if !trimmed.is_empty() {
                    out.push(trimmed.to_owned());
                }
                current.clear();
            }
            _ => current.push(ch),
        }
    }
    let trimmed = current.trim();
    if !trimmed.is_empty() {
        out.push(trimmed.to_owned());
    }
    out
}

impl State {
    /// Repository root whose `.lumen/repo.json` the Repository pane shows.
    #[must_use]
    pub fn settings_repo_root(&self) -> PathBuf {
        repo_config::main_root(&self.cwd)
    }

    /// Trust state of the repository settings file.
    pub fn settings_repo_trust(&self) -> WorkspaceMcpTrust {
        self.settings_ui.git.repo_trust()
    }

    /// Load `.lumen/repo.json` facts and fill the fields unless the user is editing one.
    pub(crate) fn refresh_repo_settings(&mut self) {
        let root = self.settings_repo_root();
        let settings = repo_config::load(&root);
        let trust = match repo_config::trust_state(&self.data_dir, &root) {
            Ok(TrustState::NoFile) => WorkspaceMcpTrust::NoFile,
            Ok(TrustState::Trusted) => WorkspaceMcpTrust::Trusted,
            Ok(TrustState::Pending { changed }) => WorkspaceMcpTrust::Pending { changed },
            Err(_) => WorkspaceMcpTrust::NoFile,
        };
        let env = settings
            .env
            .iter()
            .map(|(name, value)| RepoEnvRow {
                name: name.clone(),
                value: value.clone(),
                shared: true,
            })
            .chain(
                worktree_env::local_env(&self.data_dir, &root)
                    .into_keys()
                    .map(|name| RepoEnvRow {
                        name,
                        value: String::new(),
                        shared: false,
                    }),
            )
            .collect();
        let git = &mut self.settings_ui.git;
        git.repo_env = env;
        git.repo_root = root.to_string_lossy().into_owned();
        git.repo_trust = Some(trust);
        let editing = self
            .settings_ui
            .focus()
            .is_some_and(|field| SettingsField::REPO_FORM.contains(&field));
        if editing {
            return;
        }
        self.settings_set_text(SettingsField::RepoBase, &settings.default_base);
        self.settings_set_text(SettingsField::RepoScript, &settings.setup_script);
        self.settings_set_text(
            SettingsField::RepoTimeout,
            &settings.setup_timeout_seconds.to_string(),
        );
        self.settings_set_text(SettingsField::RepoGlobs, &settings.include_globs.join(", "));
        self.settings_set_text(SettingsField::RepoRun, &settings.run_script);
    }

    /// Save the repository settings fields into `.lumen/repo.json`.
    pub fn settings_repo_save(&mut self) {
        let root = self.settings_repo_root();
        let base = self
            .settings_ui
            .text(SettingsField::RepoBase)
            .trim()
            .to_owned();
        let script = self
            .settings_ui
            .text(SettingsField::RepoScript)
            .trim()
            .to_owned();
        let timeout_raw = self
            .settings_ui
            .text(SettingsField::RepoTimeout)
            .trim()
            .to_owned();
        let timeout = if timeout_raw.is_empty() {
            RepoSettings::default().setup_timeout_seconds
        } else {
            match timeout_raw.parse::<u32>() {
                Ok(value) => value,
                Err(_) => {
                    self.status = StatusMessage::error(crate::i18n::tr(
                        "state.msg.setup_timeout_must_be_a_whole_number_of_seconds",
                    ));
                    return;
                }
            }
        };
        let globs = split_globs(self.settings_ui.text(SettingsField::RepoGlobs));
        let run_script = self
            .settings_ui
            .text(SettingsField::RepoRun)
            .trim()
            .to_owned();
        let existing = repo_config::load(&root);
        let settings = RepoSettings {
            env: existing.env,
            run_script,
            default_base: base,
            setup_script: script,
            setup_timeout_seconds: timeout,
            include_globs: globs,
            sparse_presets: existing.sparse_presets,
            archive_script: existing.archive_script,
        };
        match repo_config::save(&root, &settings) {
            Ok(()) => {
                self.settings_blur();
                self.refresh_git_facts();
                self.settings_note(crate::i18n::tr(
                    "state.msg.repository_settings_saved_to_lumen_repo_json",
                ));
            }
            Err(err) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.could_not_save_repository_settings_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ));
            }
        }
    }

    /// Add the `NAME=value` typed into the variable field, to the committed repository settings
    /// (`shared`) or to the list kept only on this computer.
    pub fn settings_repo_env_add(&mut self, shared: bool) {
        let line = self.settings_ui.text(SettingsField::RepoEnv).to_owned();
        let Some((name, value)) = worktree_env::parse_assignment(&line) else {
            self.status = StatusMessage::error(crate::i18n::tr("review_loop.env.invalid"));
            return;
        };
        if self.settings_repo_env_store(shared, &name, Some(&value)) {
            self.settings_set_text(SettingsField::RepoEnv, "");
            self.settings_blur();
            self.refresh_repo_settings();
        }
    }

    /// Remove the project variable `name`.
    pub fn settings_repo_env_remove(&mut self, shared: bool, name: &str) {
        if self.settings_repo_env_store(shared, name, None) {
            self.refresh_repo_settings();
        }
    }

    fn settings_repo_env_store(&mut self, shared: bool, name: &str, value: Option<&str>) -> bool {
        let root = self.settings_repo_root();
        let result = if shared {
            // Editing a file the user trusts keeps it trusted: the change is their own.
            let trusted = repo_config::trust_state(&self.data_dir, &root)
                .is_ok_and(|state| matches!(state, TrustState::Trusted | TrustState::NoFile));
            let mut settings = repo_config::load(&root);
            match value {
                Some(value) => settings.env.insert(name.to_owned(), value.to_owned()),
                None => settings.env.remove(name),
            };
            repo_config::save(&root, &settings).and_then(|()| {
                match repo_config::pending_trust(&self.data_dir, &root) {
                    Some(pending) if trusted => repo_config::trust(&self.data_dir, &pending),
                    _ => Ok(()),
                }
            })
        } else {
            worktree_env::set_local_env(&self.data_dir, &root, name, value)
        };
        match result {
            Ok(()) => true,
            Err(err) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.could_not_save_repository_settings_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ));
                false
            }
        }
    }

    /// Trust `.lumen/repo.json` as it is on disk now.
    pub fn repo_settings_trust_workspace(&mut self) {
        let root = self.settings_repo_root();
        let Some(pending) = repo_config::pending_trust(&self.data_dir, &root) else {
            match repo_config::trust_state(&self.data_dir, &root) {
                Ok(TrustState::Trusted) => {
                    self.settings_note(crate::i18n::tr(
                        "state.msg.repository_settings_are_already_trusted",
                    ));
                }
                _ => self.settings_note(crate::i18n::tr(
                    "state.msg.there_is_no_lumen_repo_json_to_trust",
                )),
            }
            return;
        };
        match repo_config::trust(&self.data_dir, &pending) {
            Ok(()) => {
                self.refresh_git_facts();
                self.settings_note(crate::i18n::tr(
                    "state.msg.repository_settings_trusted_the_setup_script_runs_in_new_d8a37fc",
                ));
            }
            Err(err) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.could_not_trust_repository_settings_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ));
            }
        }
    }

    /// Withdraw trust from the repository settings file.
    pub fn repo_settings_untrust_workspace(&mut self) {
        let root = self.settings_repo_root();
        match repo_config::untrust(&self.data_dir, &root) {
            Ok(()) => {
                self.refresh_git_facts();
                self.settings_note(crate::i18n::tr(
                    "state.msg.repository_settings_are_no_longer_trusted",
                ));
            }
            Err(err) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.could_not_withdraw_repository_settings_trust_err",
                    &[(
                        "err",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                    )],
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::split_globs;

    #[test]
    fn include_globs_keep_brace_groups_together() {
        assert_eq!(
            split_globs("*.env, config/{a,b}.toml , [xy].md,"),
            ["*.env", "config/{a,b}.toml", "[xy].md"]
        );
        assert!(split_globs("  ").is_empty());
    }
}
