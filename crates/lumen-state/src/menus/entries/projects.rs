//! Menus of the project headers in the sidebar.

use super::*;

impl State {
    /// Menu of a project header (`workspaces.repo.<n>`): new workspace, fold, settings.
    pub(super) fn repo_header_menu_entries(&self, key: &str) -> Option<Vec<MenuEntry>> {
        let index: usize = key.strip_prefix("workspaces.repo.")?.parse().ok()?;
        let group = self.workspace_list_view().groups.into_iter().nth(index)?;
        let root = group.root.clone();
        let groups = self.workspace_list_view().groups;
        let (first, last) = (index == 0, index + 1 >= groups.len());
        Some(vec![
            disabled_unless(
                entry(
                    "New workspace",
                    MenuAction::NewWorkspaceInProject(root.clone()),
                ),
                !self.is_folder_project(Path::new(&root)),
            ),
            entry(
                if group.collapsed {
                    "Expand"
                } else {
                    "Collapse"
                },
                MenuAction::ToggleWorkspaceGroup(group.root),
            ),
            disabled_unless(
                after_separator(entry(
                    "Move Project Up",
                    MenuAction::MoveProject {
                        root: root.clone(),
                        delta: -1,
                    },
                )),
                !first,
            ),
            disabled_unless(
                entry(
                    "Move Project Down",
                    MenuAction::MoveProject {
                        root: root.clone(),
                        delta: 1,
                    },
                ),
                !last,
            ),
            after_separator(entry(
                "Copy Path",
                MenuAction::CopyWorkspacePath(root.clone()),
            )),
            entry(
                super::super::file_ops::reveal_label(),
                MenuAction::RevealInFileManager(root.clone()),
            ),
            after_separator(entry("Settings", MenuAction::OpenSettings)),
            MenuEntry {
                destructive: true,
                ..entry("Remove Project", MenuAction::RemoveProject(root))
            },
        ])
    }

    /// Menu of the Projects section header: add a project, create a workspace and restore the
    /// projects removed from the sidebar.
    pub(super) fn projects_section_menu_entries(&self) -> Vec<MenuEntry> {
        let mut rows = vec![
            entry("Add project", MenuAction::AddProject),
            entry("New workspace", MenuAction::NewWorkspace),
        ];
        for (index, (root, name)) in self.removed_projects().into_iter().enumerate() {
            let label = lumen_i18n::tr_args(
                "sidebar_home.menu.restore_project",
                &[(
                    "name",
                    lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&name)),
                )],
            );
            let row = entry(&label, MenuAction::RestoreProject(root));
            rows.push(if index == 0 {
                after_separator(row)
            } else {
                row
            });
        }
        rows
    }
}
