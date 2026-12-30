//! Menus of editor tabs and the editor body.

use super::*;

/// `dock.<n>.rest` -> `rest`; any other key unchanged.
pub(super) fn strip_dock_prefix(key: &str) -> &str {
    key.strip_prefix("dock.")
        .and_then(|rest| rest.split_once('.'))
        .filter(|(group, _)| group.parse::<u32>().is_ok())
        .map_or(key, |(_, rest)| rest)
}

/// "Open in split horizontally / vertically" for the tab keyed `key`.
pub(super) fn split_rows(key: &str) -> [MenuEntry; 2] {
    [
        entry(
            "Open in split horizontally",
            MenuAction::SplitTab {
                key: key.to_owned(),
                axis: SplitAxis::Horizontal,
            },
        ),
        entry(
            "Open in split vertically",
            MenuAction::SplitTab {
                key: key.to_owned(),
                axis: SplitAxis::Vertical,
            },
        ),
    ]
}

impl State {
    /// Context menu of an editor tab (`editor.tab.N`): pin/unpin, close, close others, reopen.
    pub(super) fn editor_tab_menu_entries(&self, key: &str) -> Option<Vec<MenuEntry>> {
        let index: usize = key.strip_prefix("editor.tab.")?.parse().ok()?;
        let tabs = self.editor_tabs();
        let tab = tabs.iter().find(|tab| tab.index == index)?;
        let pinned = tab.pinned;
        let count = tabs.len();
        let mut rows = vec![entry(
            if pinned { "Unpin Tab" } else { "Pin Tab" },
            MenuAction::TogglePinEditorTab(index),
        )];
        rows.push(after_separator(entry(
            "Close",
            MenuAction::CloseEditorTab(index),
        )));
        rows.push(disabled_unless(
            entry("Close other tabs", MenuAction::CloseOtherEditorTabs(index)),
            count > 1,
        ));
        rows.push(disabled_unless(
            entry("Reopen closed tab", MenuAction::ReopenClosedEditorTab),
            self.can_reopen_editor_buffer(),
        ));
        Some(rows)
    }

    /// The rows that name, colour, identify and fork the tab `kind`.
    pub(super) fn push_tab_identity_rows(
        &self,
        rows: &mut Vec<MenuEntry>,
        group: u32,
        kind: &TabKind,
    ) {
        let tab = |action| MenuAction::Tab(action);
        rows.push(entry(
            "Rename",
            tab(TabAction::Rename {
                group,
                kind: kind.clone(),
            }),
        ));
        let current_color = self
            .layout
            .bench
            .group(group)
            .and_then(|m| m.color_of(kind));
        let mut color_rows = vec![disabled_unless(
            entry(
                "No Colour",
                tab(TabAction::SetColor {
                    group,
                    kind: kind.clone(),
                    color: None,
                }),
            ),
            current_color.is_some(),
        )];
        for (index, name) in crate::terminal::TAB_COLOR_NAMES.iter().enumerate() {
            color_rows.push(disabled_unless(
                entry(
                    name,
                    tab(TabAction::SetColor {
                        group,
                        kind: kind.clone(),
                        color: u8::try_from(index).ok(),
                    }),
                ),
                u8::try_from(index).ok() != current_color,
            ));
        }
        rows.push(MenuEntry {
            submenu: color_rows,
            ..entry("Tab Colour", MenuAction::OpenSubmenu)
        });
        rows.push(entry(
            "Copy Tab ID",
            tab(TabAction::CopyId { kind: kind.clone() }),
        ));
        if let TabKind::Session(id) = kind
            && let Some(index) = self
                .chats
                .sessions
                .iter()
                .position(|session| &session.id == id)
        {
            rows.push(entry("Fork", MenuAction::ForkSession(index)));
            if self.chat_has_agent_session(id) {
                rows.push(entry(
                    "Continue in Terminal",
                    MenuAction::ContinueInTerminal(index),
                ));
            }
        }
        if *kind == TabKind::Terminal && self.terms.term.group == group && self.terminal_has_agent()
        {
            if self.terminal_agent_can_fork() {
                rows.push(entry(
                    "Continue in Chat",
                    MenuAction::Terminal(crate::terminal::TerminalAction::ContinueInChat),
                ));
            }
            rows.push(disabled_unless(
                entry(
                    "Fork Agent Session",
                    MenuAction::Terminal(crate::terminal::TerminalAction::ForkAgentSession),
                ),
                self.terminal_agent_can_fork(),
            ));
        }
    }

    /// The tab menu of the tab keyed `key`: close, the strip actions (rename, move, close
    /// others, close all, reopen), splits and, in a split pane, the pane rows.
    pub(super) fn tab_menu_entries(&self, key: &str) -> Option<Vec<MenuEntry>> {
        let (group, kind) = parse_dock_tab_key(key)?;
        let close = if key.starts_with("dock.") {
            MenuAction::CloseGroupTab {
                group,
                kind: kind.clone(),
            }
        } else {
            MenuAction::CloseTab(tab_id_from_kind(&kind))
        };
        let (index, count) = self.tab_position(group, &kind).unwrap_or((0, 1));
        let tab = |action| MenuAction::Tab(action);
        let mut rows = Vec::new();
        let is_pinned = self
            .layout
            .bench
            .group(group)
            .is_some_and(|model| model.is_pinned(&kind));
        rows.push(entry(
            if is_pinned { "Unpin Tab" } else { "Pin Tab" },
            tab(TabAction::Pin {
                group,
                kind: kind.clone(),
            }),
        ));
        self.push_tab_identity_rows(&mut rows, group, &kind);
        rows.push(entry("Close tab", close));
        rows.push(disabled_unless(
            entry(
                "Close other tabs",
                tab(TabAction::CloseOthers {
                    group,
                    kind: kind.clone(),
                }),
            ),
            count > 1,
        ));
        rows.push(disabled_unless(
            entry(
                "Close tabs to the left",
                tab(TabAction::CloseBefore {
                    group,
                    kind: kind.clone(),
                }),
            ),
            index > 0,
        ));
        rows.push(disabled_unless(
            entry(
                "Close tabs to the right",
                tab(TabAction::CloseAfter {
                    group,
                    kind: kind.clone(),
                }),
            ),
            index + 1 < count,
        ));
        rows.push(entry("Close all tabs", tab(TabAction::CloseAll { group })));
        rows.push(after_separator(disabled_unless(
            entry(
                "Move left",
                tab(TabAction::Move {
                    group,
                    kind: kind.clone(),
                    delta: -1,
                }),
            ),
            index > 0,
        )));
        rows.push(disabled_unless(
            entry(
                "Move right",
                tab(TabAction::Move {
                    group,
                    kind: kind.clone(),
                    delta: 1,
                }),
            ),
            index + 1 < count,
        ));
        rows.push(disabled_unless(
            entry("Reopen closed tab", tab(TabAction::Reopen)),
            self.can_reopen_closed_tab(),
        ));
        let [horizontal, vertical] = split_rows(key);
        rows.push(after_separator(horizontal));
        rows.push(vertical);
        if !key.starts_with("dock.") && self.feature_enabled(crate::FeatureFlag::MultiWindow) {
            rows.push(after_separator(entry(
                "Move to new window",
                tab(TabAction::TearOff { kind: kind.clone() }),
            )));
        }
        if key.starts_with("dock.") {
            rows.push(entry(
                "Move to primary pane",
                MenuAction::MoveTabToPrimary(kind),
            ));
            rows.push(entry("Close pane", MenuAction::CloseDockGroup(group)));
        } else {
            rows.push(entry("Split with terminal", MenuAction::SplitWithTerminal));
            rows.push(entry(
                crate::model::NEW_SESSION_TITLE,
                MenuAction::NewSession,
            ));
        }
        Some(rows)
    }
}

/// The edit menu of a text field.
pub(super) fn text_menu_entries() -> Vec<MenuEntry> {
    use super::super::EditorMenuAction;
    vec![
        entry("Cut", MenuAction::TextField(EditorMenuAction::Cut)),
        entry("Copy", MenuAction::TextField(EditorMenuAction::Copy)),
        entry("Paste", MenuAction::TextField(EditorMenuAction::Paste)),
        after_separator(entry(
            "Select All",
            MenuAction::TextField(EditorMenuAction::SelectAll),
        )),
    ]
}

/// Right-click menu of the file editor body: clipboard, formatting, find, definition and the
/// command palette.
pub(super) fn editor_body_menu_entries() -> Vec<MenuEntry> {
    use super::super::{EditorMenuAction, MenuAction};
    vec![
        entry("Cut", MenuAction::Editor(EditorMenuAction::Cut)),
        entry("Copy", MenuAction::Editor(EditorMenuAction::Copy)),
        entry("Paste", MenuAction::Editor(EditorMenuAction::Paste)),
        entry(
            "Select All",
            MenuAction::Editor(EditorMenuAction::SelectAll),
        ),
        entry("Add to Chat", MenuAction::AddSelectionToChat { line: None }),
        after_separator(entry(
            "Format Document",
            MenuAction::Editor(EditorMenuAction::Format),
        )),
        after_separator(entry("Find", MenuAction::Editor(EditorMenuAction::Find))),
        entry(
            "Go to Definition",
            MenuAction::Editor(EditorMenuAction::GoToDefinition),
        ),
        entry(
            &lumen_i18n::tr("editor_files.editor.copy_remote_url"),
            MenuAction::Editor(EditorMenuAction::CopyRemoteUrl),
        ),
        after_separator(entry(
            "Command Palette",
            MenuAction::Editor(EditorMenuAction::CommandPalette),
        )),
    ]
}

/// Run or Stop for a card whose repository has a run script.
pub(super) fn run_menu_entry(row: &crate::workspaces::WorkspaceRowView) -> Option<MenuEntry> {
    let label = if row.running {
        "review_loop.run.stop"
    } else {
        "review_loop.run.start"
    };
    row.runnable.then(|| {
        entry(
            &lumen_i18n::tr(label),
            MenuAction::ToggleWorkspaceRun(row.path.clone()),
        )
    })
}
