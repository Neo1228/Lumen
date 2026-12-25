//! Worktree creation and `/worktree` commands.

use crate::WorkspaceMeta;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use super::*;
use crate::State;
use crate::status::StatusMessage;
use crate::util::{expand_tilde, shorten, split_tokens};
use lumen_core::timeutil::now_secs;
use lumen_workspace::hooks::{self, HookStream};
use lumen_workspace::placement::Placement;
use lumen_workspace::worktree_scan::{self, CreateSpec};

/// Why a worktree could not be created.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum WorktreeError {
    /// The workspace is not inside a git repository.
    NotRepo,
    /// The repository root has no usable folder name.
    NoRepoName,
    /// The destination path already exists.
    Exists(String),
    /// The branch name is not valid.
    Branch,
    /// The shared worktree creation reported this message.
    Failed(String),
}

impl std::fmt::Display for WorktreeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotRepo => f.write_str(&crate::i18n::tr("settings.not_inside_a_git_repository")),
            Self::NoRepoName => f.write_str(&crate::i18n::tr(
                "korean.msg.cannot_determine_repository_name",
            )),
            Self::Exists(path) => f.write_str(&crate::i18n::tr_with(
                "korean.msg.worktree_path_already_exists",
                &[("path", &path)],
            )),
            Self::Branch => {
                f.write_str(&crate::i18n::tr("korean.msg.invalid_worktree_branch_name"))
            }
            Self::Failed(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for WorktreeError {}

/// Worker half of `/worktree new`: returns the new worktree path and setup output, or the
/// message to show.
pub(super) fn create_worktree(
    cwd: &Path,
    name: &str,
    branch: &str,
    timeout: Duration,
    location: Option<&Path>,
    base: &str,
    data_dir: &Path,
) -> Result<(String, Vec<String>), WorktreeError> {
    let root_text = run_shell_in(
        cwd,
        &git_command(lumen_core::git::REV_PARSE_TOPLEVEL),
        timeout,
    )
    // The message is the contract; git's own stderr adds nothing the user can act on here.
    .map_err(|_not_a_repo| WorktreeError::NotRepo)?;
    let root = PathBuf::from(root_text.trim());
    if root.file_name().and_then(|name| name.to_str()).is_none() {
        return Err(WorktreeError::NoRepoName);
    }
    lumen_core::branch::BranchName::parse(branch).map_err(|_invalid| WorktreeError::Branch)?;
    let placement = match location {
        Some(dir) => Placement {
            dir: dir.to_string_lossy().into_owned(),
            per_project: false,
        },
        None => Placement::default(),
    };
    let settings = lumen_workspace::repo_config::load(&root);
    let spec = CreateSpec {
        name: name.to_owned(),
        branch: branch.to_owned(),
        base: base.to_owned(),
        fetch: false,
        sparse: Vec::new(),
        include_globs: settings.include_globs.clone(),
        placement,
        home: crate::util::home_dir(),
    };
    if let Some(dest) = spec.destination(&root)
        && dest.exists()
    {
        return Err(WorktreeError::Exists(dest.display().to_string()));
    }
    let dest = worktree_scan::create(&root, &spec)
        .map_err(|err| WorktreeError::Failed(err.to_string()))?;
    let mut log = Vec::new();
    let cancel = AtomicBool::new(false);
    let payload = serde_json::json!({
        "event": hooks::SETUP_EVENT,
        "workspace": dest.to_string_lossy(),
        "repository": root.to_string_lossy(),
        "branch": branch,
    })
    .to_string();
    let env = lumen_workspace::worktree_env::env_for(data_dir, &dest);
    let event_hooks = hooks::event_hooks(data_dir, &root, hooks::SETUP_EVENT);
    if !event_hooks.is_empty() {
        let mut sink = |stream: HookStream, line: &str| {
            if stream == HookStream::Stderr {
                log.push(format!("! {line}"));
            } else {
                log.push(line.to_owned());
            }
        };
        for outcome in hooks::run_commands_streaming(
            &dest,
            hooks::SETUP_EVENT,
            &payload,
            &env,
            &event_hooks,
            &cancel,
            &mut sink,
        ) {
            if !outcome.ok {
                log.push(format!("hook `{}` failed", outcome.command));
            }
        }
    }
    let script = settings.setup_script.trim().to_owned();
    if !script.is_empty()
        && let Some(trusted) = lumen_workspace::repo_config::load_trusted(data_dir, &root)
    {
        let script = trusted.setup_script.trim().to_owned();
        if !script.is_empty() {
            let mut sink = |_stream: HookStream, line: &str| log.push(line.to_owned());
            let outcome = hooks::run_shell_streaming(
                &hooks::Script {
                    cwd: &dest,
                    command: &script,
                    env: &env,
                },
                hooks::SETUP_EVENT,
                &payload,
                trusted.setup_timeout(),
                &cancel,
                &mut sink,
            );
            if !outcome.ok {
                log.push(crate::i18n::tr_with(
                    "korean.msg.setup_script_failed",
                    &[("a1", &outcome.command)],
                ));
            }
        }
    }
    Ok((dest.to_string_lossy().into_owned(), log))
}

/// Longest `--workspace-status` value accepted, in characters.
const MAX_WORKSPACE_STATUS_CHARS: usize = 32;

const WORKTREE_USAGE: &str = "Usage: /worktree new <name> [branch] · list · open <path> · remove <path> · rename <name> · current · board · set --comment <text> --workspace-status <status>";

impl State {
    pub(crate) fn handle_worktree_command(&mut self, rest: &str) {
        let rest = rest.trim_start();
        let parts: Vec<&str> = rest.split_whitespace().collect();
        let Some(action) = parts.first().copied() else {
            self.push_system(crate::i18n::tr_source(WORKTREE_USAGE));
            return;
        };
        self.note_feature("git");
        match action {
            "current" => self.worktree_current(),
            "set" | "checkpoint" => self.handle_worktree_set(&rest[action.len()..]),
            "list" | "ls" => self.git_task(&["worktree", "list"], |s, result| match result {
                Ok(text) => s.push_system(text),
                Err(err) => s.push_system(crate::i18n::tr_with(
                    "korean.msg.git_worktree_list_failed",
                    &[("err", &err)],
                )),
            }),
            "open" | "switch" | "use" => self.worktree_open(rest[action.len()..].trim()),
            "remove" | "rm" => self.worktree_remove(rest[action.len()..].trim()),
            "rename" | "title" => self.worktree_rename(rest[action.len()..].trim()),
            "board" | "dashboard" => self.open_board(),
            "new" | "create" | "add" => self.worktree_new(&parts),
            other => {
                if let Ok(path) = lumen_common::paths::canonicalize(expand_tilde(other))
                    && path.is_dir()
                {
                    self.set_workspace(&path);
                } else {
                    self.push_system(crate::i18n::tr_source(WORKTREE_USAGE));
                }
            }
        }
    }

    fn worktree_current(&mut self) {
        let key = self.cwd.to_string_lossy().into_owned();
        let meta = self.workspace_meta.get(&key).cloned().unwrap_or_default();
        self.push_system(format!(
            "Worktree: {}\nStatus: {}\nComment: {}",
            key,
            if meta.status.is_empty() {
                "todo"
            } else {
                meta.status.as_str()
            },
            if meta.comment.is_empty() {
                "(none)"
            } else {
                meta.comment.as_str()
            }
        ));
    }

    /// `path` as typed, resolved against the workspace when relative.
    fn worktree_target(&self, raw_path: &str) -> PathBuf {
        let target = expand_tilde(raw_path.trim_matches(['"', '\'']));
        if target.is_absolute() {
            target
        } else {
            self.cwd.join(target)
        }
    }

    fn worktree_open(&mut self, raw_path: &str) {
        if raw_path.trim_matches(['"', '\'']).is_empty() {
            self.push_system(crate::i18n::tr("korean.msg.usage_worktree_open_path"));
            return;
        }
        let target = self.worktree_target(raw_path);
        match lumen_common::paths::canonicalize(&target) {
            Ok(path) if path.is_dir() => {
                self.set_workspace(&path);
            }
            Ok(_) => self.push_system(crate::i18n::tr_with(
                "korean.msg.not_a_directory_2",
                &[("target", &target.display())],
            )),
            Err(err) => self.push_system(crate::i18n::tr_with(
                "korean.msg.could_not_open",
                &[("target", &target.display()), ("err", &err)],
            )),
        }
    }

    fn worktree_rename(&mut self, raw_title: &str) {
        let title = raw_title.trim().trim_matches(['"', '\'']);
        if title.is_empty() {
            self.push_system("Usage: /worktree rename <name>");
            return;
        }
        let key = lumen_common::paths::canonicalize(&self.cwd)
            .unwrap_or_else(|_| self.cwd.clone())
            .to_string_lossy()
            .into_owned();
        self.set_workspace_title(&key, title);
    }

    fn worktree_remove(&mut self, raw_path: &str) {
        let (path_text, flags) = split_remove_args(raw_path);
        let force = flags.iter().any(|t| *t == "--force" || *t == "-f");
        let delete_branch = flags
            .iter()
            .any(|t| *t == "--delete-branch" || *t == "--prune-branch");
        let delete_ignored = flags.contains(&"--delete-ignored");
        if path_text.trim_matches(['"', '\'']).is_empty() {
            self.push_system(crate::i18n::tr(
                "korean.msg.usage_worktree_remove_path_force_delete",
            ));
            return;
        }
        let target = self.worktree_target(path_text);
        let canonical =
            lumen_common::paths::canonicalize(&target).unwrap_or_else(|_| target.clone());
        if canonical.starts_with(
            lumen_common::paths::canonicalize(&self.cwd).unwrap_or_else(|_| self.cwd.clone()),
        ) {
            self.push_system(crate::i18n::tr(
                "korean.msg.cannot_remove_the_active_workspace_switc",
            ));
            return;
        }
        if self.refuse_removal_of_chat_work(&[canonical.to_string_lossy().into_owned()]) {
            self.push_system(self.status.to_string());
            return;
        }
        let cwd = self.cwd.clone();
        let data_dir = self.data_dir.clone();
        self.spawn_task(
            format!("git worktree remove {}", target.display()),
            move || -> Result<String, String> {
                let root = worktree_scan::main_checkout(&cwd).unwrap_or(cwd);
                let entries = worktree_scan::list(&root).map_err(|err| err.to_string())?;
                let canonical_target =
                    lumen_common::paths::canonicalize(&target).unwrap_or_else(|_| target.clone());
                let entry = entries.iter().find(|entry| {
                    lumen_common::paths::canonicalize(&entry.path)
                        .unwrap_or_else(|_| entry.path.clone())
                        == canonical_target
                });
                let branch = entry.and_then(|entry| entry.branch.clone());
                if !force && target.exists() {
                    let base = worktree_scan::default_base(&root);
                    let evidence = worktree_scan::evidence(&target, &base);
                    if evidence.dirty > 0 {
                        return Err(crate::i18n::tr_with(
                            "korean.msg.worktree_has_uncommitted_change_s_commit",
                            &[("a1", &evidence.dirty)],
                        ));
                    }
                    if entry.is_none() {
                        return Err(crate::i18n::tr(
                            "korean.msg.path_is_not_a_registered_worktree_of_thi",
                        ));
                    }
                    if !delete_ignored {
                        let lost = worktree_scan::ignored_losses(&target)
                            .map_err(|err| err.to_string())?;
                        if !lost.is_empty() {
                            let name = target.file_name().map_or_else(String::new, |name| {
                                name.to_string_lossy().into_owned()
                            });
                            return Err(crate::i18n::tr_with(
                                "git.ignored.slash",
                                &[
                                    ("name", &name),
                                    ("files", &lost.join(", ")),
                                    ("path", &target.display()),
                                ],
                            ));
                        }
                    }
                }
                if !force {
                    lumen_workspace::repo_config::run_archive(&data_dir, &root, &target)?;
                }
                worktree_scan::remove_with_branch(
                    &root,
                    &target,
                    branch.as_deref(),
                    force,
                    delete_branch,
                )
                .map_err(|err| err.to_string())?;
                let kept = if delete_branch {
                    branch
                        .filter(|name| worktree_scan::branches(&root).iter().any(|b| b == name))
                        .map(|name| {
                            crate::i18n::tr_with(
                                "korean.msg.branch_kept_not_merged",
                                &[("name", &name)],
                            )
                        })
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                Ok(crate::i18n::tr_with(
                    "korean.msg.removed_worktree",
                    &[("target", &target.display()), ("kept", &kept)],
                ))
            },
            move |s, result| match result {
                Ok(message) => {
                    s.push_system(message);
                    s.save();
                }
                Err(err) => s.push_system(crate::error_text::localize(&err)),
            },
        );
    }

    /// `/worktree new <name> [branch]`: everything that touches git or copies files runs off the
    /// UI thread; the task's result is the new worktree's path, or the message to report.
    fn worktree_new(&mut self, parts: &[&str]) {
        let Some(name) = parts.get(1).copied() else {
            self.push_system(crate::i18n::tr("korean.msg.usage_worktree_new_name_branch"));
            return;
        };
        if !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        {
            self.push_system(crate::i18n::tr(
                "korean.msg.worktree_name_may_only_contain_letters_d",
            ));
            return;
        }
        let branch = parts.get(2).map(|b| (*b).to_owned()).unwrap_or_else(|| {
            let date = now_secs();
            let user = self
                .settings_ui()
                .git()
                .user()
                .to_lowercase()
                .replace(' ', "-");
            self.pane_prefs()
                .branch_from_template(name, &crate::pane_prefs::ymd(date), &user)
                .unwrap_or_else(|| {
                    format!(
                        "{}{name}",
                        self.settings_ui().workflow().branch_prefix_for(&user)
                    )
                })
        });
        let location = self.worktree_location_dir();
        // The repository's own base (`.lumen/repo.json`) wins over the Git settings one.
        let repo_base = worktree_scan::main_checkout(&self.cwd)
            .map(|root| lumen_workspace::repo_config::load(&root).default_base)
            .unwrap_or_default();
        let base = if repo_base.trim().is_empty() {
            self.settings_ui().workflow().default_base.clone()
        } else {
            repo_base.trim().to_owned()
        };
        let cwd = self.cwd.clone();
        let timeout = self.shell_timeout;
        let data_dir = self.data_dir.clone();
        let update_base = self.settings_ui().workflow().update_local_base_branch;
        let name = name.to_owned();
        let work_name = name.clone();
        let work_branch = branch.clone();
        self.spawn_task(
            format!("git worktree add {name}"),
            move || {
                // Best effort: the worktree is still created when the base cannot be refreshed.
                let stale = update_base
                    .then(|| worktree_scan::update_local_base(&cwd, &base).err())
                    .flatten();
                create_worktree(
                    &cwd,
                    &work_name,
                    &work_branch,
                    timeout,
                    location.as_deref(),
                    &base,
                    &data_dir,
                )
                .map(|(dest, mut log)| {
                    log.extend(stale.map(|err| err.to_string()));
                    (dest, log)
                })
            },
            move |s, result| match result {
                Ok((dest, log)) => {
                    s.new_session();
                    let dest = PathBuf::from(dest);
                    let path = lumen_common::paths::canonicalize(&dest).unwrap_or(dest);
                    s.set_workspace(&path);
                    if let Some(session) = s.active_session_mut() {
                        session.title = format!("Worktree {name}");
                        session.updated = now_secs();
                    }
                    s.status = StatusMessage::info(crate::i18n::tr_args(
                        "state.msg.worktree_name_branch",
                        &[
                            (
                                "name",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&name)),
                            ),
                            (
                                "branch",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&branch)),
                            ),
                        ],
                    ));
                    s.push_system(crate::i18n::tr_with(
                        "korean.msg.created_worktree_on_branch_2",
                        &[("a1", &s.cwd.display()), ("branch", &branch)],
                    ));
                    if !log.is_empty() {
                        s.push_system(log.join("\n"));
                    }
                    s.save();
                }
                Err(err) => s.push_system(crate::error_text::localize(&err.to_string())),
            },
        );
    }

    /// Record the comment and status of `workspace`, run its checkpoint hook and save.
    pub(crate) fn set_checkpoint(
        &mut self,
        workspace: &Path,
        comment: Option<String>,
        status: Option<String>,
    ) -> WorkspaceMeta {
        let key = workspace.to_string_lossy().into_owned();
        let meta = self.workspace_meta.entry(key.clone()).or_default();
        if let Some(text) = comment {
            meta.comment = shorten(&text, 500);
        }
        if let Some(value) = status {
            meta.status = clean_status(&value);
        }
        let meta = meta.clone();
        let payload = serde_json::json!({
            "event": "on_worktree_checkpoint",
            "workspace": key,
            "status": meta.status,
            "comment": meta.comment,
        })
        .to_string();
        self.run_event_hooks(workspace, "on_worktree_checkpoint", payload);
        self.save();
        meta
    }

    pub(crate) fn handle_worktree_set(&mut self, rest: &str) {
        let tokens = split_tokens(rest);
        let mut comment: Option<String> = None;
        let mut status: Option<String> = None;
        let mut free: Vec<String> = Vec::new();
        let mut index = 0usize;
        while index < tokens.len() {
            match tokens[index].as_str() {
                "--comment" | "-c" => {
                    if let Some(value) = tokens.get(index + 1) {
                        comment = Some(value.clone());
                        index += 2;
                        continue;
                    }
                    self.push_system(crate::i18n::tr(
                        "korean.msg.usage_worktree_set_comment_text_workspac",
                    ));
                    return;
                }
                "--workspace-status" | "--status" | "-s" => {
                    if let Some(value) = tokens.get(index + 1) {
                        let clean = clean_status(value);
                        if clean.is_empty() {
                            self.push_system(crate::i18n::tr(
                                "korean.msg.workspace_status_must_be_letters_digits",
                            ));
                            return;
                        }
                        status = Some(clean);
                        index += 2;
                        continue;
                    }
                    self.push_system(crate::i18n::tr(
                        "korean.msg.usage_worktree_set_comment_text_workspac_2",
                    ));
                    return;
                }
                other => {
                    free.push(other.to_owned());
                    index += 1;
                }
            }
        }
        if comment.is_none() && !free.is_empty() {
            comment = Some(free.join(" "));
        }
        if comment.is_none() && status.is_none() {
            self.push_system(crate::i18n::tr(
                "korean.msg.usage_worktree_set_comment_text_workspac",
            ));
            return;
        }
        let current = self.cwd.clone();
        let meta = self.set_checkpoint(&current, comment, status);
        self.status = StatusMessage::success(crate::i18n::tr_args(
            "state.msg.checkpoint_arg0_arg1",
            &[
                (
                    "arg0",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(
                        &(if meta.status.is_empty() {
                            "todo"
                        } else {
                            meta.status.as_str()
                        }),
                    )),
                ),
                (
                    "arg1",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(shorten(&meta.comment, 48)))),
                ),
            ],
        ));
        self.push_system(crate::i18n::tr_with(
            "korean.msg.checkpoint_saved",
            &[
                (
                    "a1",
                    &(if meta.status.is_empty() {
                        "todo"
                    } else {
                        meta.status.as_str()
                    }),
                ),
                ("a2", &meta.comment),
            ],
        ));
    }
}

/// A status token: lower-case letters, digits, `-` and `_`.
fn clean_status(value: &str) -> String {
    value
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .take(MAX_WORKSPACE_STATUS_CHARS)
        .collect()
}

/// The folder and the flags of `/worktree remove`. The folder may hold spaces, so flags are
/// taken only from the two ends of the argument.
fn split_remove_args(raw: &str) -> (&str, Vec<&str>) {
    let mut rest = raw.trim();
    let mut flags = Vec::new();
    loop {
        let (first, tail) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        if first.starts_with('-') {
            flags.push(first);
            rest = tail.trim_start();
            continue;
        }
        let (head, last) = rest.rsplit_once(char::is_whitespace).unwrap_or(("", rest));
        if last.starts_with('-') {
            flags.push(last);
            rest = head.trim_end();
            continue;
        }
        let quoted = ['"', '\'']
            .iter()
            .find_map(|quote| rest.strip_prefix(*quote)?.strip_suffix(*quote));
        return (quoted.unwrap_or(rest), flags);
    }
}

#[cfg(test)]
mod remove_args_tests {
    use super::split_remove_args;

    #[test]
    fn a_folder_with_spaces_stays_whole() {
        assert_eq!(
            split_remove_args("--force /a b/c  d --delete-branch"),
            ("/a b/c  d", vec!["--force", "--delete-branch"])
        );
        assert_eq!(split_remove_args("\"/a b\" -f"), ("/a b", vec!["-f"]));
        assert_eq!(split_remove_args("--force"), ("", vec!["--force"]));
    }
}
