//! The remote host dialog: find files and text, stage and commit, switch branches, open and
//! create worktrees, and choose the model of a remote chat.
//!
//! Every action opens its own `lumen remote --stdio` session on a worker thread (they share
//! the ssh connection), so the dialog never blocks the window or the host's file tree.

use std::time::Duration;

use lumen_provider::{Effort, ModelSpec};
use serde_json::{Value, json};

use super::setup::RemoteSetup;
use super::store::{HostKey, RemoteModel};
use super::{RemoteLink, RemoteStatus};
use crate::State;
use crate::status::StatusMessage;

/// Longest wait for a commit (hooks run) or a new worktree (files are checked out).
const LONG_TIMEOUT: Duration = Duration::from_secs(120);

/// Which page of the dialog shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RemoteTab {
    /// Files by name.
    #[default]
    Files,
    /// Lines by content.
    Text,
    /// Stage, commit and switch branches.
    Changes,
    Worktrees,
    /// Browse the host's folders and open one.
    Folders,
    /// The model the active remote chat uses.
    Model,
    /// Test the connection and install `lumen`.
    Setup,
}

/// One search result: a file, or a line of it (`line` is 0 for a file name).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteFound {
    pub path: String,
    pub line: u32,
    pub column: u32,
    pub text: String,
}

/// One changed file, with git's two status letters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteChange {
    pub code: String,
    /// Relative to the repository root.
    pub path: String,
    /// The old path of a rename or copy.
    pub from: Option<String>,
}

impl RemoteChange {
    /// Something of this file is in the index.
    #[must_use]
    pub fn staged(&self) -> bool {
        !matches!(self.code.chars().next(), None | Some(' ' | '?'))
    }

    /// Something of this file is not in the index yet.
    #[must_use]
    pub fn unstaged(&self) -> bool {
        !matches!(self.code.chars().nth(1), None | Some(' '))
    }
}

/// The host's repository as last read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RemoteRepo {
    pub is_repo: bool,
    /// The open folder below the repository root, empty at the root.
    pub prefix: String,
    pub files: Vec<RemoteChange>,
    pub truncated: bool,
    /// The checked-out branch, empty when detached.
    pub current: String,
    pub branches: Vec<String>,
}

/// One checkout of the host's repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteWorktree {
    pub path: String,
    pub branch: String,
    pub head: String,
    pub main: bool,
    pub active: bool,
}

/// The open dialog.
#[derive(Debug, Default)]
pub struct RemotePanel {
    pub index: usize,
    pub(super) key: HostKey,
    pub label: String,
    pub tab: RemoteTab,
    /// Folder the host works in; empty for the setup page of an unconnected host.
    pub workspace: String,
    pub query: String,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
    /// A search has answered for the current page.
    pub searched: bool,
    pub found: Vec<RemoteFound>,
    pub truncated: bool,
    /// The commit message being typed.
    pub message: String,
    /// The branch name being typed.
    pub branch: String,
    pub repo: Option<RemoteRepo>,
    pub worktrees: Option<Vec<RemoteWorktree>>,
    /// The folder being browsed and its subfolders.
    pub folder: String,
    pub folders: Option<Vec<String>>,
    pub models: Option<Vec<ModelSpec>>,
    pub setup: Option<RemoteSetup>,
    /// What the last action did.
    pub note: Option<String>,
    pub error: Option<String>,
    pub busy: bool,
    /// Identity of the newest request; answers to older ones are dropped.
    pub(super) seq: u64,
}

/// `/a/b` → `/a`; the root is its own parent.
#[must_use]
pub(crate) fn parent_folder(path: &str) -> &str {
    let path = path.trim_end_matches('/');
    match path.rsplit_once('/') {
        Some(("", _)) | None => "/",
        Some((parent, _)) => parent,
    }
}

fn text_of(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn items<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    value
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn flag(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool) == Some(true)
}

impl RemoteLink {
    /// A call that may take longer than the usual timeout.
    fn call_within(&mut self, op: &str, params: Value) -> Result<Value, String> {
        self.request(op, params, LONG_TIMEOUT)
            .map_err(|err| err.message)
    }

    /// Status, changed files and branches of the host's repository.
    pub(super) fn read_repo(&mut self) -> Result<RemoteRepo, String> {
        let status = self.call("git_status", json!({}))?;
        let mut repo = RemoteRepo {
            is_repo: flag(&status, "repo"),
            prefix: text_of(&status, "prefix"),
            truncated: flag(&status, "truncated"),
            files: items(&status, "files")
                .map(|file| RemoteChange {
                    code: text_of(file, "code"),
                    path: text_of(file, "path"),
                    from: file.get("from").and_then(Value::as_str).map(str::to_owned),
                })
                .collect(),
            ..RemoteRepo::default()
        };
        if repo.is_repo {
            let branches = self.call("git_branches", json!({}))?;
            repo.current = text_of(&branches, "current");
            repo.branches = items(&branches, "branches")
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
        }
        Ok(repo)
    }

    pub(super) fn read_worktrees(&mut self) -> Result<Vec<RemoteWorktree>, String> {
        let reply = self.call("worktrees", json!({}))?;
        Ok(items(&reply, "worktrees")
            .map(|entry| RemoteWorktree {
                path: text_of(entry, "path"),
                branch: text_of(entry, "branch"),
                head: text_of(entry, "head"),
                main: flag(entry, "main"),
                active: flag(entry, "active"),
            })
            .collect())
    }

    pub(super) fn search(
        &mut self,
        tab: RemoteTab,
        query: &str,
        [case_sensitive, whole_word, regex]: [bool; 3],
    ) -> Result<(Vec<RemoteFound>, bool), String> {
        if tab == RemoteTab::Files {
            let reply = self.call("search_files", json!({"query": query}))?;
            let found = items(&reply, "paths")
                .filter_map(Value::as_str)
                .map(|path| RemoteFound {
                    path: path.to_owned(),
                    line: 0,
                    column: 0,
                    text: String::new(),
                })
                .collect();
            return Ok((found, flag(&reply, "truncated")));
        }
        let reply = self.call(
            "search_text",
            json!({
                "query": query,
                "case_sensitive": case_sensitive,
                "whole_word": whole_word,
                "regex": regex,
            }),
        )?;
        let number = |value: &Value, key: &str| {
            value
                .get(key)
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok())
                .unwrap_or(0)
        };
        let found = items(&reply, "matches")
            .map(|hit| RemoteFound {
                path: text_of(hit, "path"),
                line: number(hit, "line"),
                column: number(hit, "column"),
                text: text_of(hit, "text"),
            })
            .collect();
        Ok((found, flag(&reply, "truncated")))
    }
}

/// The wording of a failed request; a host without the operation runs an older `lumen`.
fn explain(error: String) -> String {
    if error.starts_with("unknown op") {
        crate::i18n::tr("terminal_browser.remote.host_old")
    } else {
        crate::error_text::localize(&error)
    }
}

impl State {
    /// The open remote host dialog.
    #[must_use]
    pub fn remote_panel(&self) -> Option<&RemotePanel> {
        self.app.settings_ui.remote.panel.as_ref()
    }

    fn remote_panel_mut(&mut self) -> Option<&mut RemotePanel> {
        self.app.settings_ui.remote.panel.as_mut()
    }

    /// Open the dialog of saved host `index` on `tab`. Every page but [`RemoteTab::Setup`]
    /// needs a connected host.
    pub fn remote_panel_open(&mut self, index: usize, tab: RemoteTab) {
        let Some(host) = self.remote_hosts().get(index).cloned() else {
            self.status = StatusMessage::error(crate::i18n::tr("settings_a.remote.host_gone"));
            return;
        };
        let workspace = self
            .remote_session(index)
            .filter(|session| session.status == RemoteStatus::Connected)
            .and_then(|session| session.workspace.clone());
        if workspace.is_none() && tab != RemoteTab::Setup {
            self.status = StatusMessage::error(crate::i18n::tr_with(
                "terminal_browser.remote.connect_first",
                &[("host", &host.label)],
            ));
            return;
        }
        self.app.settings_ui.remote.panel = Some(RemotePanel {
            index,
            key: HostKey::of(&host),
            label: host.label,
            tab,
            workspace: workspace.unwrap_or_default(),
            ..RemotePanel::default()
        });
        self.remote_panel_load();
    }

    pub fn remote_panel_close(&mut self) {
        self.app.settings_ui.remote.panel = None;
        self.mark_dirty();
    }

    /// Switch the dialog to `tab` and read what that page shows.
    pub fn remote_panel_select(&mut self, tab: RemoteTab) {
        let Some(panel) = self.remote_panel_mut() else {
            return;
        };
        if panel.tab != tab {
            panel.found.clear();
            panel.searched = false;
        }
        panel.tab = tab;
        panel.note = None;
        panel.error = None;
        panel.busy = false;
        panel.seq += 1;
        self.remote_panel_load();
    }

    fn remote_panel_load(&mut self) {
        let Some(panel) = self.remote_panel() else {
            return;
        };
        let search = !panel.query.trim().is_empty();
        match panel.tab {
            RemoteTab::Files => {
                self.layout.pending_focus_key = Some("remote.panel.query".to_owned());
                if search {
                    self.remote_panel_search();
                }
            }
            RemoteTab::Text => {
                self.layout.pending_focus_key = Some("remote.panel.query".to_owned());
                if search {
                    self.remote_panel_search();
                }
            }
            RemoteTab::Folders => self.remote_panel_browse(None),
            RemoteTab::Changes => self.remote_panel_refresh_repo(),
            RemoteTab::Worktrees => {
                self.remote_panel_run(RemoteLink::read_worktrees, |state, worktrees| {
                    if let Some(panel) = state.remote_panel_mut() {
                        panel.worktrees = Some(worktrees);
                    }
                })
            }
            RemoteTab::Model => self.remote_panel_run(
                |link| {
                    let reply = link.call("models", json!({}))?;
                    Ok(items(&reply, "models")
                        .filter_map(|model| serde_json::from_value(model.clone()).ok())
                        .collect::<Vec<ModelSpec>>())
                },
                |state, models| {
                    if let Some(panel) = state.remote_panel_mut() {
                        panel.models = Some(models);
                    }
                },
            ),
            RemoteTab::Setup => self.remote_test_connection(),
        }
        self.mark_dirty();
    }

    /// List the folders below `path`, or below the one shown now.
    pub fn remote_panel_browse(&mut self, path: Option<String>) {
        let Some(panel) = self.remote_panel() else {
            return;
        };
        let root = path.unwrap_or_else(|| {
            if panel.folder.is_empty() {
                panel.workspace.clone()
            } else {
                panel.folder.clone()
            }
        });
        self.remote_panel_run(
            move |link| link.call("list_workspaces", json!({"root": root})),
            |state, reply| {
                let Some(panel) = state.remote_panel_mut() else {
                    return;
                };
                let root = text_of(&reply, "root");
                // The open folder is listed too; keep only the direct children.
                let folders = items(&reply, "workspaces")
                    .map(|item| text_of(item, "path"))
                    .filter(|path| *path != root && parent_folder(path) == root)
                    .collect();
                panel.query.clone_from(&root);
                panel.folder = root;
                panel.folders = Some(folders);
            },
        );
    }

    /// Browse the folder above the one shown.
    pub fn remote_panel_browse_up(&mut self) {
        if let Some(panel) = self.remote_panel() {
            let parent = parent_folder(&panel.folder).to_owned();
            self.remote_panel_browse(Some(parent));
        }
    }

    /// Browse the folder typed in the path field.
    pub fn remote_panel_browse_typed(&mut self) {
        if let Some(panel) = self.remote_panel() {
            let typed = panel.query.trim().to_owned();
            if !typed.is_empty() {
                self.remote_panel_browse(Some(typed));
            }
        }
    }

    /// Make `path` the host's open folder and close the dialog.
    pub fn remote_panel_open_folder(&mut self, path: &str) {
        let Some(index) = self.remote_panel().map(|panel| panel.index) else {
            return;
        };
        self.remote_panel_close();
        self.settings_remote_open_workspace(index, path);
    }

    /// Run `work` against the host's open folder, then `done` while the dialog still asks for it.
    fn remote_panel_run<T: Send + 'static>(
        &mut self,
        work: impl FnOnce(&mut RemoteLink) -> Result<T, String> + Send + 'static,
        done: impl FnOnce(&mut State, T) + 'static,
    ) {
        let Some(panel) = self.remote_panel() else {
            return;
        };
        let (index, key, workspace) = (panel.index, panel.key.clone(), panel.workspace.clone());
        // The saved list may have changed under the dialog.
        if self.remote_hosts().get(index).map(HostKey::of) != Some(key) {
            self.remote_panel_close();
            return;
        }
        if !self.can_spawn_task() {
            return;
        }
        let Some(connect) = self.remote_connect_for(index) else {
            return;
        };
        let Some(panel) = self.remote_panel_mut() else {
            return;
        };
        panel.seq += 1;
        panel.busy = true;
        panel.error = None;
        let seq = panel.seq;
        self.spawn_task(
            "ssh",
            move || work(&mut connect.open(Some(&workspace))?),
            move |state, result| {
                let Some(panel) = state.remote_panel_mut().filter(|panel| panel.seq == seq) else {
                    return;
                };
                panel.busy = false;
                match result {
                    Ok(value) => done(state, value),
                    Err(error) => panel.error = Some(explain(error)),
                }
            },
        );
    }

    /// True while an action runs: a second change is not started on top of it.
    fn remote_panel_busy(&self) -> bool {
        self.remote_panel().is_none_or(|panel| panel.busy)
    }

    pub fn remote_panel_set_query(&mut self, text: &str) {
        if let Some(panel) = self.remote_panel_mut() {
            text.clone_into(&mut panel.query);
            panel.searched = false;
        }
    }

    /// Toggle case-sensitive (`regex` false) or regular-expression (`regex` true) text search.
    pub fn remote_panel_toggle_option(&mut self, regex: bool) {
        if let Some(panel) = self.remote_panel_mut() {
            if regex {
                panel.regex = !panel.regex;
            } else {
                panel.case_sensitive = !panel.case_sensitive;
            }
        }
        if self
            .remote_panel()
            .is_some_and(|panel| !panel.query.trim().is_empty())
        {
            self.remote_panel_search();
        }
    }

    /// Match only whole words in the text search.
    pub fn remote_panel_toggle_word(&mut self) {
        if let Some(panel) = self.remote_panel_mut() {
            panel.whole_word = !panel.whole_word;
        }
        if self
            .remote_panel()
            .is_some_and(|panel| !panel.query.trim().is_empty())
        {
            self.remote_panel_search();
        }
    }

    pub fn remote_panel_search(&mut self) {
        let Some(panel) = self.remote_panel() else {
            return;
        };
        let (tab, query, options) = (
            panel.tab,
            panel.query.trim().to_owned(),
            [panel.case_sensitive, panel.whole_word, panel.regex],
        );
        if query.is_empty() {
            return;
        }
        self.remote_panel_run(
            move |link| link.search(tab, &query, options),
            |state, (found, truncated)| {
                if let Some(panel) = state.remote_panel_mut() {
                    panel.found = found;
                    panel.truncated = truncated;
                    panel.searched = true;
                }
            },
        );
    }

    /// Open search result `at` in the editor, at its line.
    pub fn remote_panel_open_found(&mut self, at: usize) {
        let Some((index, found)) = self
            .remote_panel()
            .and_then(|panel| Some((panel.index, panel.found.get(at)?.clone())))
        else {
            return;
        };
        self.remote_panel_close();
        let position = (found.line > 0).then_some((found.line, found.column));
        self.remote_open_file_at(index, &found.path, position);
    }

    /// Open changed file `at` in the editor, when it is inside the open folder.
    pub fn remote_panel_open_change(&mut self, at: usize) {
        let Some((index, path)) = self.remote_panel().and_then(|panel| {
            let repo = panel.repo.as_ref()?;
            let file = repo.files.get(at)?;
            // A deleted file has nothing to open.
            if file.code.contains('D') {
                return None;
            }
            let path = file.path.strip_prefix(repo.prefix.as_str())?;
            Some((panel.index, path.to_owned()))
        }) else {
            return;
        };
        self.remote_panel_close();
        self.remote_open_file_at(index, &path, None);
    }

    /// Show the whole diff in the editor or the remote chat.
    pub fn remote_panel_show_diff(&mut self) {
        let Some((index, workspace)) = self
            .remote_panel()
            .map(|panel| (panel.index, panel.workspace.clone()))
        else {
            return;
        };
        self.remote_panel_close();
        self.remote_show_changes(index, Some(workspace));
    }

    pub fn remote_panel_refresh_repo(&mut self) {
        self.remote_panel_run(RemoteLink::read_repo, |state, repo| {
            if let Some(panel) = state.remote_panel_mut() {
                panel.repo = Some(repo);
            }
        });
    }

    /// Run a source control request, then read the repository again. `after` sees the reply.
    fn remote_panel_git(
        &mut self,
        op: &'static str,
        params: Value,
        after: impl FnOnce(&mut State, &Value) + 'static,
    ) {
        if self.remote_panel_busy() {
            return;
        }
        self.remote_panel_run(
            move |link| {
                let reply = link.call_within(op, params)?;
                Ok((reply, link.read_repo()?))
            },
            move |state, (reply, repo)| {
                if let Some(panel) = state.remote_panel_mut() {
                    panel.repo = Some(repo);
                }
                after(state, &reply);
            },
        );
    }

    /// Stage (or with `unstage`, unstage) changed file `at`, or every file without one.
    pub fn remote_panel_stage(&mut self, at: Option<usize>, unstage: bool) {
        let op = if unstage { "git_unstage" } else { "git_stage" };
        let params = match at {
            Some(at) => {
                let Some(file) = self
                    .remote_panel()
                    .and_then(|panel| panel.repo.as_ref()?.files.get(at))
                else {
                    return;
                };
                let paths: Vec<&String> = std::iter::once(&file.path).chain(&file.from).collect();
                json!({"paths": paths})
            }
            None => json!({"all": true}),
        };
        self.remote_panel_git(op, params, |_, _| {});
    }

    pub fn remote_panel_set_message(&mut self, text: &str) {
        if let Some(panel) = self.remote_panel_mut() {
            text.clone_into(&mut panel.message);
        }
    }

    /// Commit what is staged with the typed message.
    pub fn remote_panel_commit(&mut self) {
        let Some(message) = self
            .remote_panel()
            .map(|panel| panel.message.trim().to_owned())
            .filter(|message| !message.is_empty())
        else {
            return;
        };
        self.remote_panel_git("git_commit", json!({"message": message}), |state, reply| {
            let note = crate::i18n::tr_with(
                "terminal_browser.remote.committed",
                &[
                    ("commit", &text_of(reply, "commit")),
                    ("subject", &text_of(reply, "subject")),
                ],
            );
            if let Some(panel) = state.remote_panel_mut() {
                panel.message.clear();
                panel.note = Some(note);
            }
        });
    }

    pub fn remote_panel_set_branch(&mut self, text: &str) {
        if let Some(panel) = self.remote_panel_mut() {
            text.clone_into(&mut panel.branch);
        }
    }

    /// Check out `branch` on the host; with `create`, make it first.
    pub fn remote_panel_switch(&mut self, branch: &str, create: bool) {
        let branch = branch.trim().to_owned();
        if branch.is_empty() {
            return;
        }
        let params = json!({"branch": branch, "create": create});
        self.remote_panel_git("git_switch", params, |state, reply| {
            let note = crate::i18n::tr_with(
                "terminal_browser.remote.switched",
                &[("branch", &text_of(reply, "branch"))],
            );
            let index = state.remote_panel_mut().map(|panel| {
                panel.branch.clear();
                panel.note = Some(note);
                panel.index
            });
            if let Some(index) = index {
                state.settings_remote_refresh_tree(index);
            }
        });
    }

    /// Make worktree `at` the folder the host works in.
    pub fn remote_panel_open_worktree(&mut self, at: usize) {
        if self.remote_panel_busy() {
            return;
        }
        let Some((index, path)) = self.remote_panel().and_then(|panel| {
            let worktree = panel.worktrees.as_ref()?.get(at)?;
            Some((panel.index, worktree.path.clone()))
        }) else {
            return;
        };
        self.remote_panel_enter(index, path);
    }

    fn remote_panel_enter(&mut self, index: usize, path: String) {
        self.settings_remote_open_workspace(index, &path);
        if let Some(panel) = self.remote_panel_mut() {
            panel.workspace = path;
            panel.repo = None;
            panel.found.clear();
            panel.searched = false;
        }
        self.remote_panel_load();
    }

    /// Create a worktree on the typed branch and open it.
    pub fn remote_panel_create_worktree(&mut self) {
        if self.remote_panel_busy() {
            return;
        }
        let Some(branch) = self
            .remote_panel()
            .map(|panel| panel.branch.trim().to_owned())
            .filter(|branch| !branch.is_empty())
        else {
            return;
        };
        self.remote_panel_run(
            move |link| {
                let reply = link.call_within("worktree_create", json!({"branch": branch}))?;
                Ok(text_of(&reply, "path"))
            },
            |state, path| {
                let Some(panel) = state.remote_panel_mut() else {
                    return;
                };
                panel.branch.clear();
                let index = panel.index;
                state.remote_panel_enter(index, path);
            },
        );
    }

    /// The model the active remote chat runs with, `None` for the host's own choice.
    #[must_use]
    pub fn remote_chat_model(&self) -> Option<&RemoteModel> {
        self.active_remote_chat()?.model.as_ref()
    }

    /// What the composer's model pill says in a remote chat; `None` in a local one.
    #[must_use]
    pub(crate) fn remote_model_label(&self) -> Option<String> {
        let chat = self.active_remote_chat()?;
        Some(match &chat.model {
            Some(model) => match model.effort {
                Some(effort) => format!(
                    "{} · {}",
                    model.label,
                    crate::i18n::tr_source(effort.label())
                ),
                None => model.label.clone(),
            },
            None => crate::i18n::tr("terminal_browser.remote.host_model"),
        })
    }

    /// Open the model page for the host of the active remote chat; false in a local chat.
    pub(crate) fn remote_open_model_picker(&mut self) -> bool {
        let Some(chat) = self.active_remote_chat() else {
            return false;
        };
        let Some(index) = self.remote_host_index(&chat.host) else {
            return false;
        };
        self.remote_panel_open(index, RemoteTab::Model);
        true
    }

    /// Whether the dialog's host is the one the active chat runs on.
    #[must_use]
    pub fn remote_panel_has_chat(&self) -> bool {
        self.remote_panel().is_some_and(|panel| {
            self.active_remote_chat()
                .is_some_and(|chat| chat.host == panel.key)
        })
    }

    fn set_remote_chat_model(&mut self, model: Option<RemoteModel>) {
        if !self.remote_panel_has_chat() {
            return;
        }
        let Some(session) = self.active_session().map(|session| session.id.clone()) else {
            return;
        };
        self.edit_remote_store(|store| {
            if let Some(chat) = store.chats.get_mut(&session) {
                chat.model = model;
            }
        });
        self.mark_dirty();
    }

    /// Use model `at` of the host's list for this chat, or the host's own choice without one.
    pub fn remote_panel_pick_model(&mut self, at: Option<usize>) {
        let model = match at {
            Some(at) => {
                let Some(spec) = self
                    .remote_panel()
                    .and_then(|panel| panel.models.as_ref()?.get(at))
                else {
                    return;
                };
                Some(RemoteModel {
                    provider: spec.provider.clone(),
                    id: spec.id.clone(),
                    label: spec.label.clone(),
                    effort: None,
                })
            }
            None => None,
        };
        self.set_remote_chat_model(model);
    }

    /// Set the effort of the chosen remote model.
    pub fn remote_panel_pick_effort(&mut self, effort: Effort) {
        let Some(mut model) = self.remote_chat_model().cloned() else {
            return;
        };
        model.effort = (model.effort != Some(effort)).then_some(effort);
        self.set_remote_chat_model(Some(model));
    }
}
