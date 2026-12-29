//! File-explorer context menu rows: row menu (`file.<path>` / `dir.<path>`) and the
//! toolbar menu (`files.toolbar`).

use crate::State;
use crate::git::shell_quote;
use crate::status::StatusMessage;

use super::file_ops::reveal_label;
use super::{MenuAction, MenuEntry, after_separator, disabled_unless, entry};

fn open_in_submenu(state: &State, path: &str) -> Vec<MenuEntry> {
    state
        .open_in_apps()
        .into_iter()
        .map(|app| MenuEntry {
            label: app.label,
            action: MenuAction::OpenIn {
                app: app.id,
                path: path.to_owned(),
            },
            separator_before: false,
            destructive: false,
            enabled: true,
            checked: false,
            submenu: Vec::new(),
        })
        .collect()
}

pub(super) fn path_menu_entries(state: &State, path: &str, is_dir: bool) -> Vec<MenuEntry> {
    let path = path.replace('\\', "/");
    let targets = state.file_menu_targets(&path);
    let multi = targets.len() > 1;
    let parent = if is_dir {
        path.clone()
    } else {
        path.rsplit_once('/')
            .map(|(dir, _)| dir.to_owned())
            .unwrap_or_default()
    };
    let mut rows = vec![
        entry("New File", MenuAction::NewFile(parent.clone())),
        entry("New Folder", MenuAction::NewFolder(parent)),
        after_separator(entry(
            if multi { "Copy Paths" } else { "Copy Path" },
            MenuAction::CopyPath(path.clone()),
        )),
        entry(
            if multi {
                "Copy Relative Paths"
            } else {
                "Copy Relative Path"
            },
            MenuAction::CopyRelativePath(path.clone()),
        ),
    ];
    if !is_dir {
        rows.push(entry(
            "Copy File to Clipboard",
            MenuAction::CopyFileToClipboard(path.clone()),
        ));
    }
    if !is_dir {
        rows.push(entry("Duplicate", MenuAction::DuplicateFile(path.clone())));
        rows.push(entry("View File", MenuAction::ViewFile(path.clone())));
        if path.ends_with(".md") || path.ends_with(".markdown") {
            rows.push(entry(
                "Open Markdown Preview",
                MenuAction::OpenMarkdownPreview(path.clone()),
            ));
        }
    } else {
        rows.push(entry(
            "Open in Terminal",
            MenuAction::OpenInTerminal(path.clone()),
        ));
        if state.expanded_dirs_contains(&path) {
            rows.push(entry(
                "Collapse Folder",
                MenuAction::CollapseFolder(path.clone()),
            ));
        }
    }
    rows.push(MenuEntry {
        checked: false,
        submenu: open_in_submenu(state, &path),
        ..entry("Open in", MenuAction::OpenSubmenu)
    });
    rows.push(entry(
        "Find in Folder",
        MenuAction::FindInFolder(path.clone()),
    ));
    rows.push(entry(
        reveal_label(),
        MenuAction::RevealInFileManager(path.clone()),
    ));
    rows.push(after_separator(entry(
        "Rename",
        MenuAction::RenamePath(path.clone()),
    )));
    rows.push(MenuEntry {
        destructive: true,
        ..entry(
            if multi { "Delete Items" } else { "Delete" },
            MenuAction::DeleteTargets { path, is_dir },
        )
    });
    rows
}

pub(super) fn toolbar_menu_entries(state: &State) -> Vec<MenuEntry> {
    let dotfiles = state.file_show_dotfiles();
    let ignored = state.file_show_ignored();
    let rows = vec![
        entry(
            if dotfiles {
                "Hide Dotfiles"
            } else {
                "Show Dotfiles"
            },
            MenuAction::ToggleFileDotfiles,
        ),
        entry(
            if ignored {
                "Hide Git Ignored Files"
            } else {
                "Show Git Ignored Files"
            },
            MenuAction::ToggleFileIgnored,
        ),
        after_separator(disabled_unless(
            entry("Undo File Operation", MenuAction::UndoFileOp),
            state.can_undo_file_op(),
        )),
        disabled_unless(
            entry("Redo File Operation", MenuAction::RedoFileOp),
            state.can_redo_file_op(),
        ),
        after_separator(MenuEntry {
            checked: false,
            submenu: open_in_submenu(state, ""),
            ..entry("Open in", MenuAction::OpenSubmenu)
        }),
    ];
    rows
}

/// Run the file-menu actions; hands back actions owned by other menus.
pub(super) fn run_action(state: &mut State, action: MenuAction) -> Result<(), MenuAction> {
    match action {
        MenuAction::NewFile(dir) => state.start_inline_new(&dir, false),
        MenuAction::NewFolder(dir) => state.start_inline_new(&dir, true),
        MenuAction::CopyPath(rel) => {
            let targets = state.file_menu_targets(&rel);
            let paths: Vec<String> = targets
                .iter()
                .map(|item| state.ws.cwd.join(item).display().to_string())
                .collect();
            let what = if paths.len() == 1 { "path" } else { "paths" };
            state.copy_text(&paths.join("\n"), what);
        }
        MenuAction::CopyRelativePath(rel) => {
            let targets = state.file_menu_targets(&rel);
            let what = if targets.len() == 1 {
                "relative path"
            } else {
                "relative paths"
            };
            state.copy_text(&targets.join("\n"), what);
        }
        MenuAction::CopyFileToClipboard(rel) => {
            let targets = state.file_menu_targets(&rel);
            state.copy_files_to_os_clipboard(&targets);
        }
        MenuAction::DuplicateFile(rel) => state.duplicate_path(&rel),
        MenuAction::OpenInTerminal(rel) => {
            state.open_terminal();
            state.terminal_leave_remote();
            let abs = state.ws.cwd.join(&rel);
            state.terminal_send(format!("cd {}\r", shell_quote(&abs.to_string_lossy())).as_bytes());
        }
        MenuAction::ViewFile(rel) => state.open_file(&rel),
        MenuAction::OpenMarkdownPreview(rel) => {
            state.open_file(&rel);
            state.files.tree.pending_preview = true;
        }
        MenuAction::CollapseFolder(rel) => {
            if state.expanded_dirs_contains(&rel) {
                state.toggle_dir(&rel);
            }
        }
        MenuAction::RevealInFileManager(rel) => {
            let abs = state.ws.cwd.join(&rel);
            state.status = StatusMessage::from(if super::file_ops::reveal_in_file_manager(&abs) {
                crate::i18n::tr_args(
                    "state.msg.revealed_rel",
                    &[(
                        "rel",
                        crate::i18n::Arg::Str(&crate::i18n::display_arg(&rel)),
                    )],
                )
            } else {
                crate::i18n::tr("state.msg.could_not_open_the_file_manager")
            });
        }
        MenuAction::FindInFolder(rel) => state.find_in_folder(&rel),
        MenuAction::RenamePath(rel) => state.start_inline_rename(&rel),
        MenuAction::RenameNote(file) => state.rename_note(&file),
        MenuAction::DeletePath { path, is_dir } => {
            // Slash command path kept for callers that still send `/rm` to the composer.
            let flag = if is_dir { "-r " } else { "" };
            state.prefill_composer(&format!("/rm {flag}{path}"));
        }
        MenuAction::DeleteTargets { path, .. } => {
            let targets = state.file_menu_targets(&path);
            state.delete_file_paths(&targets);
        }
        MenuAction::OpenIn { app, path } => state.open_in_registry_app(&app, &path),
        MenuAction::ToggleFileDotfiles => state.toggle_file_dotfiles(),
        MenuAction::ToggleFileIgnored => state.toggle_file_ignored(),
        MenuAction::UndoFileOp => state.undo_file_op(),
        MenuAction::RedoFileOp => state.redo_file_op(),
        other => return Err(other),
    }
    Ok(())
}
