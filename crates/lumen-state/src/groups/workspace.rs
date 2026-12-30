//! The open folder, the other workspaces and their lists.

use std::collections::HashMap;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use crate::git;
use crate::notes;
use crate::persist;
use crate::remote_hosts::ssh_dialog::SshForm;
use crate::settings::quick_commands;
use crate::types::WorkspaceMeta;
use crate::workspace_info;
use crate::workspaces::{self, port_forward};
use lumen_companion::window_registry;

/// The open folder, the other workspaces and their lists.
pub(crate) struct WorkspaceState {
    pub(crate) info: workspace_info::WorkspaceInfo,
    pub(crate) projects: lumen_workspace::projects::ProjectStore,
    /// The project whose delete button was pressed once and waits for the second press.
    project_delete_armed: Option<String>,
    /// Markdown notes in the workspace `.lumen/notes` folder.
    pub(crate) notes: notes::NotesState,
    pub(crate) recent_files: Vec<String>,
    pub(crate) recent_workspaces: Vec<String>,
    pub(crate) workspace_meta: HashMap<String, WorkspaceMeta>,
    /// Saved sessions of workspaces that are not open right now.
    pub(crate) workspace_sessions: HashMap<String, persist::WorkspaceSession>,
    /// A workspace was explicitly entered (or restored): leaving it saves a snapshot.
    pub(crate) workspace_attached: bool,
    pub(crate) restore_scroll: Option<f32>,
    /// Workspace list, new-workspace and cleanup dialogs, ports, quick commands, blame.
    pub(crate) nav: workspaces::NavState,
    /// Port forwards and the dialogs over them.
    pub(crate) forward: port_forward::ForwardState,
    /// The add-host form of the SSH popover.
    pub(crate) ssh_form: Option<SshForm>,
    /// The quick commands menu: its search, editor and pending delete.
    pub(crate) quick: quick_commands::QuickMenuState,
    /// Bound for git and worktree helper commands run in the workspace ([`git::WORKSPACE_SHELL_TIMEOUT`]).
    pub(crate) shell_timeout: Duration,
    pub(crate) windows: window_registry::WindowsState,
    pub(crate) cwd: PathBuf,
}

impl WorkspaceState {
    pub(crate) fn new(data_dir: &Path) -> Self {
        Self {
            info: workspace_info::WorkspaceInfo::default(),
            projects: lumen_workspace::projects::ProjectStore::default(),
            project_delete_armed: None,
            notes: notes::NotesState::default(),
            recent_files: Vec::new(),
            recent_workspaces: Vec::new(),
            workspace_meta: HashMap::new(),
            workspace_sessions: HashMap::new(),
            workspace_attached: false,
            restore_scroll: None,
            nav: workspaces::NavState::new(data_dir),
            forward: Default::default(),
            ssh_form: None,
            quick: Default::default(),
            shell_timeout: git::WORKSPACE_SHELL_TIMEOUT,
            windows: window_registry::WindowsState::new(data_dir),
            cwd: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
        }
    }

    /// True on the second press for project `id`; the first arms it.
    pub(crate) fn confirm_project_delete(&mut self, id: &str) -> bool {
        if self.project_delete_armed(id) {
            self.project_delete_armed = None;
            return true;
        }
        self.project_delete_armed = Some(id.to_owned());
        false
    }

    pub(crate) fn project_delete_armed(&self, id: &str) -> bool {
        self.project_delete_armed.as_deref() == Some(id)
    }
}
