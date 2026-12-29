//! Product dialogs beyond onboarding: the keyboard shortcut sheet, what's new notes, update
//! availability, workspace trust, rename/delete/discard confirmations, session export, the
//! notification setup card, large paste handling.
//!
//! One modal owns the keyboard at a time. The view paints the active dialog over the same dim
//! scrim as the pickers; Esc and the scrim close it, except for a destructive confirmation whose
//! initial focus is Cancel and a busy export.

use std::fs;
use std::path::PathBuf;

use lumen_common::trust::Pending;
use lumen_workspace::folder_review::{self, Entry};
pub use lumen_workspace::folder_review::{
    Change as TrustChange, Gate as TrustGate, Source as TrustKind,
};
use lumen_workspace::repo_config::{self, PendingRepoTrust};

use lumen_input::{Chord, ChordKey, KeyInput};
use serde::{Deserialize, Serialize};

use crate::keymap::ShortcutGroup;
use crate::status::StatusMessage;
use crate::workspaces::attach::{LinkTab, WorkspaceLink, append_link, parse_reference};
use crate::{SettingsPane, State};
use lumen_i18n::{Arg, tr, tr_args};

/// Persisted small dialog state in the data directory.
pub const FILE: &str = "overlay_state.json";
const MAX_BYTES: u64 = 16 * 1024;
/// A paste longer than this is offered as a file instead of flooding the composer.
pub const LARGE_PASTE_CHARS: usize = 8_000;
/// Characters of the pasted text shown in the preview.
pub const LARGE_PASTE_PREVIEW_CHARS: usize = 420;

/// Confirmation dialog variants: session/workspace rename and delete, and discarding edits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfirmKind {
    /// By id: the list can change while the question is up.
    DeleteSession {
        id: String,
    },
    /// Close a pinned tab after asking: key is a tab strip element key (`editor.tab.N`,
    /// `tab.<id>`, `dock.<n>.tab.<kind>`), label the tab title shown in the dialog.
    PinnedTabClose {
        key: String,
        label: String,
    },
    /// Move the skill or command at `path` to the Trash.
    RemoveSkill {
        path: String,
    },
    /// Delete the MCP server `name` from the user's configuration.
    RemoveMcpServer {
        name: String,
    },
    /// Delete the provider profile `id` and its saved keys.
    RemoveAccount {
        id: String,
    },
    /// Forget a CLI sign-in and delete its folder.
    RemoveCliAccount {
        kind: crate::CliKind,
        id: String,
    },
    RenameSession {
        id: String,
    },
    /// Name a tab of a strip (an empty name restores the tab's own).
    RenameTab {
        group: u32,
        kind: lumen_core::tabs::TabKind,
    },
    DeleteWorkspace {
        path: String,
    },
    /// Delete a worktree together with every worktree nested below it.
    DeleteWorkspaceTree {
        path: String,
    },
    RenameWorkspace {
        path: String,
    },
    /// Deleting would destroy git-ignored files that exist nowhere else.
    DeleteWorkspaceIgnored {
        path: String,
        /// Delete the worktrees nested below `path` too.
        tree: bool,
        files: Vec<String>,
    },
    DiscardChanges {
        path: String,
    },
    /// Quit or window close with unsaved editor buffers: save all, discard, or stay.
    QuitUnsaved,
    /// Quit while a shell that would not survive runs a command.
    QuitBusy,
    /// Switching workspace with unsaved editor buffers: save all, discard, or stay.
    SwitchUnsaved {
        path: PathBuf,
    },
    /// The per-plugin consent dialog for a format-2 plugin.
    PluginConsent {
        id: String,
    },
}

impl ConfirmKind {
    /// Whether the dialog offers "Save all" beside its two buttons.
    pub fn has_save_all(&self) -> bool {
        matches!(self, Self::QuitUnsaved | Self::SwitchUnsaved { .. })
    }
}

/// Which footer/field control holds the confirmation's focus.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConfirmFocus {
    #[default]
    Cancel,
    Confirm,
    /// The second action of a three-way dialog (Save all, when quitting).
    Alt,
    Input,
    /// The notes field of the Edit Details dialog.
    Notes,
    /// The reference search field of the Edit Details dialog.
    Link,
    DontAsk,
    /// The emoji button of the Edit Details name field.
    Emoji,
    /// The remove button of one linked reference in the Edit Details dialog.
    Unlink(usize),
    /// The close button in the corner of the Edit Details dialog.
    Close,
}

/// One open confirmation dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfirmState {
    pub kind: ConfirmKind,
    pub title: String,
    pub body: String,
    pub confirm_label: String,
    pub destructive: bool,
    /// Editable text for the rename variants; `None` for delete/discard.
    pub input: Option<String>,
    pub input_cursor: usize,
    pub focus: ConfirmFocus,
    pub error: Option<String>,
    /// One-line warning above the footer (delete workspace).
    pub warning: Option<String>,
    /// "Don't ask again" checkbox state, when shown.
    pub dont_ask: bool,
    pub show_dont_ask: bool,
    /// Notes and accent colour of the Edit Details dialog; `None` for the other dialogs.
    pub details: Option<WorkspaceDetails>,
}

/// The extra fields of the workspace Edit Details dialog.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceDetails {
    pub notes: String,
    pub notes_cursor: usize,
    /// `#rrggbb`, or empty for no colour.
    pub color: String,
    /// Reviews and tasks attached to the workspace.
    pub links: Vec<WorkspaceLink>,
    /// Text of the reference search field and its caret.
    pub link_query: String,
    pub link_cursor: usize,
    pub link_tab: LinkTab,
    pub link_error: Option<String>,
    /// The emoji and colour popover beside the display name.
    pub emoji_open: bool,
}

/// Accent colours the Edit Details dialog offers (`#rrggbb`).
pub const WORKSPACE_COLORS: [&str; 8] = [
    "#ef4444", "#f97316", "#eab308", "#22c55e", "#14b8a6", "#3b82f6", "#8b5cf6", "#ec4899",
];

/// One row of the workspace trust screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustItem {
    pub kind: TrustKind,
    pub path: String,
    /// The contents, with secrets and home paths hidden.
    pub preview: String,
    /// Compared with the last time the user accepted this screen.
    pub change: TrustChange,
    /// Lumen keeps it off until Trust is pressed.
    pub pending: bool,
    /// The preview is shown.
    pub open: bool,
}

/// The workspace trust card state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrustState {
    pub open: bool,
    pub workspace: String,
    pub items: Vec<TrustItem>,
    pub focus: usize,
}

impl TrustState {
    /// True when accepting grants trust, not only records a review.
    #[must_use]
    pub fn needs_grant(&self) -> bool {
        self.items.iter().any(|item| item.pending)
    }
}

/// Exactly what the open trust screen showed: grants and the review record bind to these bytes.
#[derive(Debug, Default)]
struct TrustHeld {
    hooks: Option<Pending>,
    mcp: Option<Pending>,
    repo: Option<PendingRepoTrust>,
    entries: Vec<Entry>,
}

/// Update available / release notes dialog.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpdateDialog {
    pub open: bool,
    /// Opened as the 320px top/start popover from the sidebar pill instead of the full dialog.
    pub popover: bool,
    pub dismissed: String,
}

/// Session export dialog.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExportDialog {
    pub open: bool,
    pub title: String,
    pub messages: usize,
    pub characters: usize,
    pub path: String,
    /// Hide secrets and home paths in the written file (on whenever the dialog opens).
    pub redact: bool,
}

/// Notification permission / test card.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotificationCard {
    pub open: bool,
    pub result: Option<String>,
}

/// Large paste review card.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LargePaste {
    pub open: bool,
    pub text: String,
    pub focus: usize,
}

/// The shortcut cheat sheet state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShortcutsSheet {
    pub open: bool,
    pub query: String,
    /// 0 = every category; `n + 1` = category `n` of the shortcut groups.
    pub category: usize,
    pub scroll: usize,
}

/// Every product dialog owned by this module.
#[derive(Debug, Default)]
pub struct OverlayDialogs {
    pub shortcuts: ShortcutsSheet,
    pub whats_new: bool,
    pub update: UpdateDialog,
    pub trust: TrustState,
    trust_held: TrustHeld,
    pub confirm: Option<ConfirmState>,
    pub export: ExportDialog,
    pub notifications: NotificationCard,
    pub large_paste: LargePaste,
    state_file: PathBuf,
    persisted: Persisted,
    /// Horizontal swipe on a toast card: (toast id, press x, current x).
    toast_swipe: Option<(u64, f32, f32)>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Persisted {
    whats_new_seen: String,
    update_dismissed: String,
    skip_remove_workspace: bool,
}

impl OverlayDialogs {
    /// Load persisted dismissals from `data_dir`, ignoring missing or damaged files.
    pub(crate) fn load(data_dir: &std::path::Path) -> Self {
        let state_file = data_dir.join(FILE);
        let persisted = fs::metadata(&state_file)
            .ok()
            .filter(|meta| meta.len() <= MAX_BYTES)
            .and_then(|_| fs::read_to_string(&state_file).ok())
            .and_then(|text| serde_json::from_str::<Persisted>(&text).ok())
            .unwrap_or_default();
        let update = UpdateDialog {
            open: false,
            popover: false,
            dismissed: persisted.update_dismissed.clone(),
        };
        Self {
            update,
            state_file,
            persisted,
            ..Self::default()
        }
    }

    fn save(&self) {
        if let Some(parent) = self.state_file.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(&self.persisted) {
            let _ = lumen_core::fsutil::write_atomic(&self.state_file, text);
        }
    }

    pub const fn any_open(&self) -> bool {
        self.shortcuts.open
            || self.whats_new
            || self.update.open
            || self.trust.open
            || self.confirm.is_some()
            || self.export.open
            || self.notifications.open
            || self.large_paste.open
    }
}

/// Controls of the open dialog in Tab order.
fn confirm_focus_order(
    has_input: bool,
    links: Option<&[usize]>,
    has_dont_ask: bool,
) -> Vec<ConfirmFocus> {
    let mut order = Vec::with_capacity(5);
    if has_input {
        order.push(ConfirmFocus::Input);
    }
    if let Some(links) = links {
        order.push(ConfirmFocus::Emoji);
        order.push(ConfirmFocus::Link);
        order.extend(links.iter().copied().map(ConfirmFocus::Unlink));
        order.push(ConfirmFocus::Notes);
    }
    order.push(ConfirmFocus::Cancel);
    order.push(ConfirmFocus::Confirm);
    if links.is_some() {
        order.push(ConfirmFocus::Close);
    }
    if has_dont_ask {
        order.push(ConfirmFocus::DontAsk);
    }
    order
}

/// Tab and Shift+Tab: move to the next or previous control of the open dialog.
fn move_confirm_focus(confirm: &mut ConfirmState, forward: bool) {
    // Reviews are listed above issues and tasks.
    let links = confirm.details.as_ref().map(|details| {
        let mut links: Vec<usize> = (0..details.links.len()).collect();
        links.sort_by_key(|&index| !details.links[index].is_review());
        links
    });
    let has_input = confirm.input.is_some();
    let mut order = confirm_focus_order(has_input, links.as_deref(), confirm.show_dont_ask);
    if confirm.kind.has_save_all() {
        order.push(ConfirmFocus::Alt);
    }
    let at = order
        .iter()
        .position(|focus| *focus == confirm.focus)
        .unwrap_or(0);
    let step = if forward { 1 } else { order.len() - 1 };
    confirm.focus = order[(at + step) % order.len()];
}

fn fresh_field(text: &str) -> (String, usize) {
    let text = text.chars().take(120).collect::<String>();
    let cursor = text.len();
    (text, cursor)
}

fn previous_boundary(text: &str, cursor: usize) -> usize {
    text[..cursor.min(text.len())]
        .char_indices()
        .next_back()
        .map_or(0, |(index, _)| index)
}

fn next_boundary(text: &str, cursor: usize) -> usize {
    let cursor = cursor.min(text.len());
    text[cursor..]
        .char_indices()
        .nth(1)
        .map_or(text.len(), |(index, _)| cursor + index)
}

/// Edit a rename input by one key. Returns true when the key was an editing key.
fn edit_confirm_input(input: &mut String, cursor: &mut usize, key: &KeyInput) -> bool {
    let len = input.len();
    *cursor = (*cursor).min(len);
    match key {
        KeyInput::Backspace => {
            if *cursor > 0 {
                let start = previous_boundary(input, *cursor);
                input.replace_range(start..*cursor, "");
                *cursor = start;
            }
            true
        }
        KeyInput::Delete => {
            if *cursor < len {
                let end = next_boundary(input, *cursor);
                input.replace_range(*cursor..end, "");
            }
            true
        }
        KeyInput::Left => {
            *cursor = previous_boundary(input, *cursor);
            true
        }
        KeyInput::Right => {
            *cursor = next_boundary(input, *cursor);
            true
        }
        KeyInput::Home => {
            *cursor = 0;
            true
        }
        KeyInput::End => {
            *cursor = len;
            true
        }
        KeyInput::SelectAll => {
            *cursor = len;
            true
        }
        KeyInput::Text(text) if !text.chars().any(char::is_control) => {
            if len < 240 {
                input.insert_str(*cursor, text);
                *cursor += text.len();
            }
            true
        }
        _ => false,
    }
}

impl State {
    // ---- modal routing -------------------------------------------------------------

    /// Every product dialog's state, for the view.
    pub fn overlay_dialogs_state(&self) -> &OverlayDialogs {
        &self.app.overlay_dialogs
    }

    /// Handle Cmd+/ before any other chord; returns true when consumed.
    pub(crate) fn overlay_chord(&mut self, chord: Chord) -> bool {
        if chord.mods.cmd
            && !chord.mods.alt
            && !chord.mods.shift
            && chord.key == ChordKey::Char('/')
        {
            // The editor keeps Mod+/ for Toggle line comment while editing.
            if self.code.edit_mode && !self.app.overlay_dialogs.shortcuts.open {
                return false;
            }
            if self.app.overlay_dialogs.shortcuts.open {
                self.close_shortcuts_sheet();
            } else if !self.modal_open() {
                self.open_shortcuts_sheet();
            }
            return true;
        }
        false
    }

    /// Keys of the topmost product dialog. True when consumed.
    pub fn overlay_modal_key(&mut self, key: &KeyInput) -> bool {
        if self.app.overlay_dialogs.shortcuts.open {
            return self.shortcuts_sheet_key(key);
        }
        if self.app.overlay_dialogs.whats_new {
            return self.whats_new_key(key);
        }
        if self.app.overlay_dialogs.update.open {
            return self.update_dialog_key(key);
        }
        if self.app.overlay_dialogs.trust.open {
            return self.trust_key(key);
        }
        if self.app.overlay_dialogs.confirm.is_some() {
            return self.confirm_key(key);
        }
        if self.app.overlay_dialogs.export.open {
            return self.export_key(key);
        }
        if self.app.overlay_dialogs.notifications.open {
            return self.notifications_key(key);
        }
        if self.app.overlay_dialogs.large_paste.open {
            return self.large_paste_key(key);
        }
        false
    }

    // ---- toast swipe ---------------------------------------------------------------

    /// A press on a toast card starts a swipe candidate.
    pub(crate) fn toast_pointer_down(&mut self, key: Option<&str>, x: f32) {
        let Some(id) = key
            .and_then(|key| key.strip_prefix("toast.card."))
            .and_then(|rest| rest.parse::<u64>().ok())
        else {
            return;
        };
        self.app.overlay_dialogs.toast_swipe = Some((id, x, x));
    }

    /// Track a swipe in progress; true when the offset changed.
    pub(crate) fn toast_pointer_move(&mut self, x: f32) -> bool {
        let Some((_, _, current)) = self.app.overlay_dialogs.toast_swipe.as_mut() else {
            return false;
        };
        if (*current - x).abs() < 0.01 {
            return false;
        }
        *current = x;
        true
    }

    /// Finish a swipe: past the 72px threshold the card is dismissed.
    pub(crate) fn toast_pointer_up(&mut self) -> bool {
        let Some((id, start_x, current_x)) = self.app.overlay_dialogs.toast_swipe.take() else {
            return false;
        };
        if (current_x - start_x).abs() >= 72.0 {
            return self.dismiss_toast(id);
        }
        false
    }

    /// Toast whose card the pointer is over, from the hovered key (`toast.*.<id>`).
    pub fn hovered_toast(&self) -> Option<u64> {
        let key = self.frame.hovered.as_deref()?;
        let rest = key.strip_prefix("toast.")?;
        let (_, id) = rest.split_once('.')?;
        id.parse::<u64>().ok()
    }

    // ---- keyboard shortcut sheet ---------------------------------------------------

    pub fn open_shortcuts_sheet(&mut self) {
        self.close_other_modals();
        self.app.overlay_dialogs.shortcuts.open = true;
        self.app.overlay_dialogs.shortcuts.query.clear();
        self.app.overlay_dialogs.shortcuts.category = 0;
        self.app.overlay_dialogs.shortcuts.scroll = 0;
    }

    pub fn close_shortcuts_sheet(&mut self) {
        self.app.overlay_dialogs.shortcuts.open = false;
    }

    /// The shortcut groups after the category chip and query filter, for the cheat sheet view.
    pub fn shortcuts_sheet_groups(&self) -> Vec<ShortcutGroup> {
        let sheet = &self.app.overlay_dialogs.shortcuts;
        let query = sheet.query.trim().to_lowercase();
        self.shortcut_groups()
            .into_iter()
            .enumerate()
            .filter(|(index, _)| sheet.category == 0 || sheet.category == index + 1)
            .filter_map(|(_, group)| {
                let rows: Vec<_> = group
                    .rows
                    .into_iter()
                    .filter(|row| {
                        query.is_empty()
                            || row.title.to_lowercase().contains(&query)
                            || row.chords.iter().any(|c| c.to_lowercase().contains(&query))
                    })
                    .collect();
                (!rows.is_empty()).then_some(ShortcutGroup {
                    title: group.title,
                    rows,
                })
            })
            .collect()
    }

    pub fn shortcuts_sheet_categories(&self) -> Vec<String> {
        let mut names = vec![tr("sheet.category.all")];
        names.extend(
            self.shortcut_groups()
                .into_iter()
                .map(|group| group.title.to_owned()),
        );
        names
    }

    pub fn set_shortcuts_sheet_category(&mut self, category: usize) {
        let count = self.shortcut_groups().len();
        self.app.overlay_dialogs.shortcuts.category = category.min(count);
        self.app.overlay_dialogs.shortcuts.scroll = 0;
    }

    /// Number of visible entries (category headings plus rows) in the shortcut sheet.
    pub fn shortcuts_row_count(&self) -> usize {
        self.shortcuts_sheet_groups()
            .iter()
            .map(|group| group.rows.len() + 1)
            .sum()
    }

    fn shortcuts_sheet_key(&mut self, key: &KeyInput) -> bool {
        let count = self.shortcut_groups().len();
        match key {
            KeyInput::Escape => self.close_shortcuts_sheet(),
            KeyInput::Tab => {
                let sheet = &mut self.app.overlay_dialogs.shortcuts;
                sheet.category = (sheet.category + 1) % (count + 1);
                sheet.scroll = 0;
            }
            KeyInput::BackTab => {
                let sheet = &mut self.app.overlay_dialogs.shortcuts;
                sheet.category = (sheet.category + count) % (count + 1);
                sheet.scroll = 0;
            }
            KeyInput::Down => {
                let rows = self.shortcuts_row_count();
                let max = rows.saturating_sub(1);
                self.app.overlay_dialogs.shortcuts.scroll = self
                    .app
                    .overlay_dialogs
                    .shortcuts
                    .scroll
                    .saturating_add(1)
                    .min(max);
            }
            KeyInput::Up => {
                self.app.overlay_dialogs.shortcuts.scroll =
                    self.app.overlay_dialogs.shortcuts.scroll.saturating_sub(1);
            }
            KeyInput::PageDown => {
                let rows = self.shortcuts_row_count();
                let max = rows.saturating_sub(1);
                self.app.overlay_dialogs.shortcuts.scroll = self
                    .app
                    .overlay_dialogs
                    .shortcuts
                    .scroll
                    .saturating_add(8)
                    .min(max);
            }
            KeyInput::PageUp => {
                self.app.overlay_dialogs.shortcuts.scroll =
                    self.app.overlay_dialogs.shortcuts.scroll.saturating_sub(8);
            }
            KeyInput::Home => self.app.overlay_dialogs.shortcuts.scroll = 0,
            KeyInput::End => {
                let rows = self.shortcuts_row_count();
                self.app.overlay_dialogs.shortcuts.scroll = rows.saturating_sub(1);
            }
            KeyInput::Backspace => {
                self.app.overlay_dialogs.shortcuts.query.pop();
                self.app.overlay_dialogs.shortcuts.scroll = 0;
            }
            KeyInput::Text(text) if !text.chars().any(char::is_control) => {
                self.app.overlay_dialogs.shortcuts.query.push_str(text);
                self.app.overlay_dialogs.shortcuts.scroll = 0;
            }
            _ => {}
        }
        true
    }

    // ---- what's new ----------------------------------------------------------------

    pub fn open_whats_new(&mut self) {
        self.close_other_modals();
        self.app.overlay_dialogs.whats_new = true;
    }

    pub fn close_whats_new(&mut self) {
        self.app.overlay_dialogs.whats_new = false;
        let version = crate::updates::current_version().to_owned();
        if self.app.overlay_dialogs.persisted.whats_new_seen != version {
            self.app.overlay_dialogs.persisted.whats_new_seen = version;
            self.app.overlay_dialogs.save();
        }
    }

    pub fn whats_new_open(&self) -> bool {
        self.app.overlay_dialogs.whats_new
    }

    fn whats_new_key(&mut self, key: &KeyInput) -> bool {
        if matches!(key, KeyInput::Escape | KeyInput::Enter) {
            self.close_whats_new();
        }
        true
    }

    // ---- update available ----------------------------------------------------------

    pub fn open_update_dialog(&mut self) {
        self.close_other_modals();
        self.app.overlay_dialogs.update.open = true;
        self.app.overlay_dialogs.update.popover = false;
    }

    /// Open the 320px top/start update popover from the sidebar pill.
    pub fn open_update_popover(&mut self) {
        self.close_other_modals();
        self.app.overlay_dialogs.update.open = true;
        self.app.overlay_dialogs.update.popover = true;
    }

    /// True while the sidebar update popover (not the full card) is showing.
    pub fn update_dialog_popover(&self) -> bool {
        self.app.overlay_dialogs.update.open && self.app.overlay_dialogs.update.popover
    }

    /// Close the popover without dismissing the version (outside press / Escape).
    pub fn close_update_popover(&mut self) {
        self.app.overlay_dialogs.update.open = false;
        self.app.overlay_dialogs.update.popover = false;
    }

    /// Close the update dialog; an available release that was dismissed is remembered.
    pub fn close_update_dialog(&mut self) {
        self.app.overlay_dialogs.update.open = false;
        self.app.overlay_dialogs.update.popover = false;
        if let crate::UpdateStatus::Available { latest, .. } = self.update_status().clone()
            && self.app.overlay_dialogs.persisted.update_dismissed != latest
        {
            self.app.overlay_dialogs.persisted.update_dismissed = latest.clone();
            self.app.overlay_dialogs.update.dismissed = latest;
            self.app.overlay_dialogs.save();
        }
    }

    pub fn update_dialog_open(&self) -> bool {
        self.app.overlay_dialogs.update.open
    }

    pub fn update_dismissed_version(&self) -> &str {
        &self.app.overlay_dialogs.persisted.update_dismissed
    }

    /// Open the release URL in the system browser from the update dialog.
    pub fn update_open_release_notes(&mut self) {
        if let crate::UpdateStatus::Available { url, .. } = self.update_status().clone()
            && !url.is_empty()
        {
            if crate::os::open_in_browser(&url) {
                self.status = StatusMessage::info(tr("overlay.update.opened_browser"));
            } else {
                self.status = StatusMessage::error(tr("overlay.update.could_not_open"));
            }
        }
    }

    fn update_dialog_key(&mut self, key: &KeyInput) -> bool {
        match key {
            KeyInput::Escape if self.update_dialog_popover() => self.close_update_popover(),
            KeyInput::Escape => self.close_update_dialog(),
            KeyInput::Enter => {
                if matches!(self.update_status(), crate::UpdateStatus::Available { .. }) {
                    self.update_open_release_notes();
                } else {
                    self.check_for_updates();
                }
            }
            _ => {}
        }
        true
    }

    // ---- workspace trust -----------------------------------------------------------

    /// Show everything the folder can execute or redirect, with what changed since the last review
    /// and what waits for trust.
    pub fn open_trust_workspace_dialog(&mut self) {
        let root =
            lumen_common::paths::canonicalize(&self.ws.cwd).unwrap_or_else(|_| self.ws.cwd.clone());
        let held = TrustHeld {
            hooks: lumen_workspace::hooks::pending_trust(&self.host.data_dir, &self.ws.cwd),
            mcp: lumen_provider::pending_workspace_mcp_in(&self.host.data_dir, &self.ws.cwd),
            repo: repo_config::pending_trust(&self.host.data_dir, &repo_config::main_root(&root)),
            entries: folder_review::review(&self.host.data_dir, &self.ws.cwd),
        };
        let items = trust_items(&root, &held);
        if items.is_empty() {
            self.status = StatusMessage::info(tr("chat_agents.ux.trust.nothing"));
            return;
        }
        self.close_other_modals();
        self.app.overlay_dialogs.trust = TrustState {
            open: true,
            workspace: self.ws.cwd.display().to_string(),
            items,
            focus: 0,
        };
        self.app.overlay_dialogs.trust_held = held;
    }

    /// Show or hide the contents of row `index`.
    pub fn trust_toggle_item(&mut self, index: usize) {
        if let Some(item) = self.app.overlay_dialogs.trust.items.get_mut(index) {
            item.open = !item.open;
        }
    }

    pub fn trust_dialog_open(&self) -> bool {
        self.app.overlay_dialogs.trust.open
    }

    pub fn trust_state(&self) -> Option<&TrustState> {
        self.app
            .overlay_dialogs
            .trust
            .open
            .then_some(&self.app.overlay_dialogs.trust)
    }

    /// Trust what waits for trust, exactly as shown, and remember the rest as reviewed.
    pub fn trust_accept(&mut self) {
        if !self.app.overlay_dialogs.trust.open {
            return;
        }
        let held = std::mem::take(&mut self.app.overlay_dialogs.trust_held);
        let granting = self.app.overlay_dialogs.trust.needs_grant();
        let mut failure = None;
        if let Some(pending) = held.hooks.as_ref() {
            match lumen_workspace::hooks::trust(&self.host.data_dir, pending) {
                Ok(()) => self.ext.forget_hooks_announcement(),
                Err(err) => failure = Some(err.to_string()),
            }
        }
        if failure.is_none()
            && let Some(pending) = held.mcp.as_ref()
        {
            match lumen_provider::trust_workspace_mcp_in(&self.host.data_dir, pending) {
                Ok(()) => self.ext.forget_mcp_announcement(),
                Err(err) => failure = Some(err.to_string()),
            }
        }
        if failure.is_none()
            && let Some(pending) = held.repo.as_ref()
        {
            failure = repo_config::trust(&self.host.data_dir, pending).err();
        }
        if failure.is_none() {
            failure = folder_review::record(&self.host.data_dir, &self.ws.cwd, &held.entries).err();
        }
        self.trust_cancel();
        if let Some(err) = failure {
            self.status =
                StatusMessage::error(tr_args("overlay.trust.failed", &[("err", Arg::Str(&err))]));
            self.push_system(self.status.text().to_owned());
        } else if granting {
            self.status = StatusMessage::success(tr("overlay.trust.trusted"));
            self.push_system(tr("overlay.trust.trusted"));
        } else {
            self.status = StatusMessage::success(tr("chat_agents.ux.trust.reviewed"));
        }
    }

    pub fn trust_cancel(&mut self) {
        self.app.overlay_dialogs.trust.open = false;
        self.app.overlay_dialogs.trust.items.clear();
        self.app.overlay_dialogs.trust_held = TrustHeld::default();
    }

    fn trust_key(&mut self, key: &KeyInput) -> bool {
        match key {
            KeyInput::Escape => self.trust_cancel(),
            KeyInput::Enter => {
                if self.app.overlay_dialogs.trust.focus == 1 {
                    self.trust_accept();
                } else {
                    self.trust_cancel();
                }
            }
            KeyInput::Tab | KeyInput::BackTab | KeyInput::Left | KeyInput::Right => {
                self.app.overlay_dialogs.trust.focus =
                    1 - self.app.overlay_dialogs.trust.focus.min(1);
            }
            _ => {}
        }
        true
    }

    // ---- confirmations -------------------------------------------------------------

    /// Ask before deleting a session.
    pub fn open_confirm_delete_session(&mut self, index: usize) {
        let Some(session) = self.chats.sessions.get(index) else {
            return;
        };
        let title = session.title.clone();
        // Delete the last remaining session would reset to a blank one; still confirm, it clears
        // the transcript the user sees.
        let body = tr_args(
            "overlay.confirm.delete_session.body",
            &[("title", Arg::Str(&title))],
        );
        self.set_confirm(ConfirmState {
            kind: ConfirmKind::DeleteSession {
                id: session.id.clone(),
            },
            title: tr("overlay.confirm.delete_session.title"),
            body,
            confirm_label: tr("overlay.action.delete"),
            destructive: true,
            input: None,
            input_cursor: 0,
            focus: ConfirmFocus::Cancel,
            error: None,
            warning: None,
            dont_ask: false,
            show_dont_ask: false,
            details: None,
        });
    }

    /// Ask for the new title of a session.
    pub fn open_confirm_rename_session(&mut self, index: usize) {
        let Some(session) = self.chats.sessions.get(index) else {
            return;
        };
        let (input, input_cursor) = fresh_field(&session.title);
        self.set_confirm(ConfirmState {
            kind: ConfirmKind::RenameSession {
                id: session.id.clone(),
            },
            title: tr("overlay.confirm.rename_session.title"),
            body: tr("overlay.confirm.rename_session.body"),
            confirm_label: tr("overlay.action.save"),
            destructive: false,
            input: Some(input),
            input_cursor,
            focus: ConfirmFocus::Input,
            error: None,
            warning: None,
            dont_ask: false,
            show_dont_ask: false,
            details: None,
        });
    }

    /// Ask for the name of a tab that is not a session.
    pub fn open_confirm_rename_tab(&mut self, group: u32, kind: &lumen_core::tabs::TabKind) {
        let current = self
            .layout
            .bench
            .group(group)
            .and_then(|model| model.title_of(kind))
            .map(str::to_owned)
            .unwrap_or_else(|| self.tab_label(kind));
        let (input, input_cursor) = fresh_field(&current);
        self.set_confirm(ConfirmState {
            kind: ConfirmKind::RenameTab {
                group,
                kind: kind.clone(),
            },
            title: tr("automation_dash.rename_tab.title"),
            body: tr("automation_dash.rename_tab.body"),
            confirm_label: tr("overlay.action.save"),
            destructive: false,
            input: Some(input),
            input_cursor,
            focus: ConfirmFocus::Input,
            error: None,
            warning: None,
            dont_ask: false,
            show_dont_ask: false,
            details: None,
        });
    }

    /// Ask before removing a workspace from the list.
    pub fn open_confirm_delete_workspace(&mut self, path: &str) {
        if self.app.overlay_dialogs.persisted.skip_remove_workspace {
            self.remove_workspace_row(path);
            return;
        }
        let name = std::path::Path::new(path)
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        let body = tr_args(
            "overlay.confirm.delete_workspace.body",
            &[("name", Arg::Str(&name)), ("path", Arg::Str(path))],
        );
        let title = tr_args(
            "overlay.confirm.delete_workspace.title",
            &[("name", Arg::Str(&name))],
        );
        self.set_confirm(ConfirmState {
            kind: ConfirmKind::DeleteWorkspace {
                path: path.to_owned(),
            },
            title,
            body,
            confirm_label: tr("overlay.action.delete"),
            destructive: true,
            input: None,
            input_cursor: 0,
            focus: ConfirmFocus::Cancel,
            error: None,
            warning: Some(tr("overlay.confirm.delete_workspace.warning")),
            dont_ask: false,
            show_dont_ask: true,
            details: None,
        });
    }

    /// Ask before removing a worktree and every worktree nested below it. This one always asks:
    /// it names how many worktrees go, so the "don't ask again" choice does not cover it.
    pub fn open_confirm_delete_workspace_nested(&mut self, path: &str) {
        let name = std::path::Path::new(path)
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        let count = self.workspace_descendants(path).len();
        let title = tr_args(
            "sidebar_home.workspaces.delete_tree_title",
            &[("name", Arg::Str(&name))],
        );
        let body = tr_args(
            "sidebar_home.workspaces.delete_tree_body",
            &[("name", Arg::Str(&name)), ("n", Arg::Usize(count))],
        );
        self.set_confirm(ConfirmState {
            kind: ConfirmKind::DeleteWorkspaceTree {
                path: path.to_owned(),
            },
            title,
            body,
            confirm_label: tr("overlay.action.delete"),
            destructive: true,
            input: None,
            input_cursor: 0,
            focus: ConfirmFocus::Cancel,
            error: None,
            warning: None,
            dont_ask: false,
            show_dont_ask: false,
            details: None,
        });
    }

    /// Ask before deleting ignored files with their worktree. "Don't ask again" never covers it.
    pub(crate) fn open_confirm_delete_ignored(
        &mut self,
        path: &str,
        tree: bool,
        files: Vec<String>,
    ) {
        let name = std::path::Path::new(path)
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        self.set_confirm(ConfirmState {
            title: tr_args("git.ignored.title", &[("name", Arg::Str(&name))]),
            body: tr_args("git.ignored.body", &[("name", Arg::Str(&name))]),
            kind: ConfirmKind::DeleteWorkspaceIgnored {
                path: path.to_owned(),
                tree,
                files,
            },
            confirm_label: tr("git.ignored.confirm"),
            destructive: true,
            input: None,
            input_cursor: 0,
            focus: ConfirmFocus::Cancel,
            error: None,
            warning: None,
            dont_ask: false,
            show_dont_ask: false,
            details: None,
        });
    }

    pub(crate) fn workspace_removal_skips_confirm(&self) -> bool {
        self.app.overlay_dialogs.persisted.skip_remove_workspace
    }

    pub(crate) fn set_workspace_removal_skips_confirm(&mut self, skip: bool) {
        if self.app.overlay_dialogs.persisted.skip_remove_workspace != skip {
            self.app.overlay_dialogs.persisted.skip_remove_workspace = skip;
            self.app.overlay_dialogs.save();
        }
    }

    /// Ask for the new display name of a workspace.
    pub fn open_confirm_rename_workspace(&mut self, path: &str) {
        let current = self
            .workspace_list_view()
            .groups
            .into_iter()
            .flat_map(|group| group.rows)
            .find(|row| row.path == path || row.path.ends_with(path))
            .map(|row| row.name)
            .filter(|name| !name.is_empty())
            .or_else(|| {
                std::path::Path::new(path)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            })
            .unwrap_or_default();
        let (input, input_cursor) = fresh_field(&current);
        let prefs = &self.nav_prefs_for_details();
        let notes = prefs.0.get(path).cloned().unwrap_or_default();
        let details = WorkspaceDetails {
            notes_cursor: notes.len(),
            notes,
            color: prefs.1.get(path).cloned().unwrap_or_default(),
            links: self.workspace_links(path),
            ..WorkspaceDetails::default()
        };
        self.set_confirm(ConfirmState {
            kind: ConfirmKind::RenameWorkspace {
                path: path.to_owned(),
            },
            title: tr("overlay.details.title"),
            body: tr("overlay.details.description"),
            confirm_label: tr("overlay.action.save"),
            destructive: false,
            input: Some(input),
            input_cursor,
            focus: ConfirmFocus::Notes,
            error: None,
            warning: None,
            dont_ask: false,
            show_dont_ask: false,
            details: Some(details),
        });
    }

    /// Pick the accent colour of the open Edit Details dialog (`""` clears it).
    pub fn confirm_set_color(&mut self, color: &str) {
        if let Some(details) = self
            .app
            .overlay_dialogs
            .confirm
            .as_mut()
            .and_then(|confirm| confirm.details.as_mut())
        {
            details.color = color.to_owned();
        }
    }

    /// Add the typed reference to the open Edit Details dialog.
    pub fn confirm_link_add(&mut self) {
        let Some(details) = self
            .app
            .overlay_dialogs
            .confirm
            .as_mut()
            .and_then(|confirm| confirm.details.as_mut())
        else {
            return;
        };
        if details.link_query.trim().is_empty() {
            return;
        }
        let added = parse_reference(&details.link_query, details.link_tab)
            .and_then(|link| append_link(&mut details.links, link));
        match added {
            Ok(()) => {
                details.link_query.clear();
                details.link_cursor = 0;
                details.link_error = None;
            }
            Err(message) => details.link_error = Some(lumen_i18n::error_text::localize(&message)),
        }
    }

    /// Unlink the reference at `index` in the open Edit Details dialog.
    pub fn confirm_link_remove(&mut self, index: usize) {
        if let Some(details) = self
            .app
            .overlay_dialogs
            .confirm
            .as_mut()
            .and_then(|confirm| confirm.details.as_mut())
            && index < details.links.len()
        {
            details.links.remove(index);
        }
    }

    /// Pick the source tab above the reference field.
    pub fn confirm_set_link_tab(&mut self, tab: LinkTab) {
        if let Some(details) = self
            .app
            .overlay_dialogs
            .confirm
            .as_mut()
            .and_then(|confirm| confirm.details.as_mut())
        {
            details.link_tab = tab;
        }
        self.confirm_set_focus(ConfirmFocus::Link);
    }

    /// Open or close the emoji and colour popover of the display name.
    pub fn confirm_toggle_emoji(&mut self) {
        if let Some(details) = self
            .app
            .overlay_dialogs
            .confirm
            .as_mut()
            .and_then(|confirm| confirm.details.as_mut())
        {
            details.emoji_open = !details.emoji_open;
        }
    }

    /// Insert `emoji` at the end of the display name and close the popover.
    pub fn confirm_insert_emoji(&mut self, emoji: &str) {
        if let Some(confirm) = self.app.overlay_dialogs.confirm.as_mut() {
            if let Some(input) = confirm.input.as_mut() {
                input.push_str(emoji);
                confirm.input_cursor = input.len();
            }
            if let Some(details) = confirm.details.as_mut() {
                details.emoji_open = false;
            }
        }
    }

    /// Ask before dropping the editor's unsaved edits.
    pub fn open_confirm_discard_changes(&mut self) {
        let Some(editor) = self.code.editor.as_ref().filter(|editor| editor.dirty) else {
            self.status = StatusMessage::info(tr("overlay.discard.nothing_to_discard"));
            return;
        };
        let path = editor.path.clone();
        let body = tr_args("overlay.confirm.discard.body", &[("path", Arg::Str(&path))]);
        self.set_confirm(ConfirmState {
            kind: ConfirmKind::DiscardChanges { path },
            title: tr("overlay.confirm.discard.title"),
            body,
            confirm_label: tr("overlay.action.discard"),
            destructive: true,
            input: None,
            input_cursor: 0,
            focus: ConfirmFocus::Cancel,
            error: None,
            warning: None,
            dont_ask: false,
            show_dont_ask: false,
            details: None,
        });
    }

    /// Ask before closing a pinned tab.
    pub(crate) fn open_confirm_close_pinned_tab(&mut self, key: &str, label: &str) {
        self.set_confirm(ConfirmState {
            kind: ConfirmKind::PinnedTabClose {
                key: key.to_owned(),
                label: label.to_owned(),
            },
            title: tr("overlay.confirm.close_pinned.title"),
            body: tr("overlay.confirm.close_pinned.body"),
            confirm_label: tr("overlay.action.close"),
            destructive: true,
            input: None,
            input_cursor: 0,
            focus: ConfirmFocus::Cancel,
            error: None,
            warning: None,
            dont_ask: false,
            show_dont_ask: true,
            details: None,
        });
    }

    pub(crate) fn set_confirm(&mut self, confirm: ConfirmState) {
        self.close_other_modals();
        self.app.overlay_dialogs.confirm = Some(confirm);
    }

    pub fn confirm_state(&self) -> Option<&ConfirmState> {
        self.app.overlay_dialogs.confirm.as_ref()
    }

    pub fn confirm_cancel(&mut self) {
        self.app.overlay_dialogs.confirm = None;
    }

    /// Test hook: the open confirmation reports `error`.
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_confirm_error(&mut self, error: &str) {
        if let Some(confirm) = self.app.overlay_dialogs.confirm.as_mut() {
            confirm.error = Some(error.to_owned());
        }
    }

    fn set_confirm_close_pinned_after_prompt(&mut self, on: bool) {
        self.app.settings_ui.prefs.confirm_close_pinned = on;
        self.save_prefs();
    }

    /// Point the confirmation focus at a control (used by pointer and keyboard).
    pub fn confirm_set_focus(&mut self, focus: ConfirmFocus) {
        if let Some(confirm) = self.app.overlay_dialogs.confirm.as_mut()
            && (focus != ConfirmFocus::Input || confirm.input.is_some())
            && (!matches!(focus, ConfirmFocus::Notes | ConfirmFocus::Link)
                || confirm.details.is_some())
            && (focus != ConfirmFocus::DontAsk || confirm.show_dont_ask)
        {
            confirm.focus = focus;
        }
    }

    /// Flip the "Don't ask again" checkbox of the open confirmation.
    pub fn confirm_toggle_dont_ask(&mut self) {
        if let Some(confirm) = self.app.overlay_dialogs.confirm.as_mut()
            && confirm.show_dont_ask
        {
            confirm.dont_ask = !confirm.dont_ask;
        }
    }

    /// Run the confirmation's action.
    pub fn confirm_accept(&mut self) {
        let Some(confirm) = self.app.overlay_dialogs.confirm.take() else {
            return;
        };
        match confirm.kind {
            ConfirmKind::PinnedTabClose { key, .. } => {
                if confirm.dont_ask {
                    self.set_confirm_close_pinned_after_prompt(false);
                }
                self.close_pinned_tab_key(&key);
            }
            ConfirmKind::DeleteSession { id } => {
                if let Some(index) = self.chats.session_position(&id) {
                    self.delete_session_now(index, false);
                }
            }
            ConfirmKind::RemoveSkill { path } => {
                if let Err(message) = self.skills_remove_path(&path) {
                    self.status = StatusMessage::error(message);
                }
            }
            ConfirmKind::RemoveMcpServer { name } => self.mcp_remove_confirmed(&name),
            ConfirmKind::RemoveAccount { id } => self.accounts_remove_confirmed(&id),
            ConfirmKind::RemoveCliAccount { kind, id } => {
                self.cli_account_forget(kind, &id);
            }
            ConfirmKind::RenameSession { ref id } => {
                let index = self.chats.session_position(id);
                let title = confirm.input.as_deref().unwrap_or("").trim().to_owned();
                if title.is_empty() {
                    self.app.overlay_dialogs.confirm = Some(ConfirmState {
                        error: Some(tr("overlay.confirm.rename_empty")),
                        ..confirm
                    });
                    return;
                }
                if let Some(session) = index.and_then(|index| self.chats.sessions.get_mut(index)) {
                    session.title = title.clone();
                    session.updated = lumen_core::timeutil::now_secs();
                }
                self.status = StatusMessage::success(tr_args(
                    "state.msg.renamed_session_to_arg0",
                    &[("arg0", Arg::Str(&title))],
                ));
                self.save();
            }
            ConfirmKind::RenameTab { group, kind } => {
                let title = confirm.input.as_deref().unwrap_or("").trim().to_owned();
                self.set_tab_title(group, &kind, &title);
            }
            ConfirmKind::DeleteWorkspace { path } => {
                if confirm.dont_ask && !self.app.overlay_dialogs.persisted.skip_remove_workspace {
                    self.app.overlay_dialogs.persisted.skip_remove_workspace = true;
                    self.app.overlay_dialogs.save();
                }
                self.remove_workspace_row(&path);
            }
            ConfirmKind::DeleteWorkspaceTree { path } => self.remove_workspace_tree(&path),
            ConfirmKind::DeleteWorkspaceIgnored { path, tree, files } => {
                if tree {
                    self.remove_workspace_tree_allowing(&path, files);
                } else {
                    self.remove_workspace_row_allowing(&path, files);
                }
            }
            ConfirmKind::RenameWorkspace { path } => {
                let title = confirm.input.as_deref().unwrap_or("").trim().to_owned();
                let (notes, color, links) = confirm
                    .details
                    .as_ref()
                    .map(|details| {
                        (
                            details.notes.clone(),
                            details.color.clone(),
                            details.links.clone(),
                        )
                    })
                    .unwrap_or_default();
                self.set_workspace_details(&path, &title, &notes, &color);
                self.set_workspace_links(&path, links);
            }
            ConfirmKind::DiscardChanges { .. } => self.reload_editor(),
            ConfirmKind::QuitUnsaved | ConfirmKind::QuitBusy => self.quit_discarding(),
            ConfirmKind::SwitchUnsaved { path } => self.switch_discarding(&path),
            ConfirmKind::PluginConsent { id } => self.grant_plugin_consent(&id),
        }
    }

    fn confirm_key(&mut self, key: &KeyInput) -> bool {
        let Some(confirm) = self.app.overlay_dialogs.confirm.as_mut() else {
            return false;
        };
        match key {
            KeyInput::Escape
                if confirm
                    .details
                    .as_ref()
                    .is_some_and(|details| details.emoji_open) =>
            {
                if let Some(details) = confirm.details.as_mut() {
                    details.emoji_open = false;
                }
                return true;
            }
            KeyInput::Escape
                if confirm.focus == ConfirmFocus::Link
                    && confirm
                        .details
                        .as_ref()
                        .is_some_and(|details| !details.link_query.is_empty()) => {}
            KeyInput::Escape => {
                self.app.overlay_dialogs.confirm = None;
                return true;
            }
            KeyInput::Tab | KeyInput::BackTab => {
                move_confirm_focus(confirm, matches!(key, KeyInput::Tab));
                return true;
            }
            _ => {}
        }
        if confirm.focus == ConfirmFocus::Link {
            if matches!(key, KeyInput::Enter) {
                self.confirm_link_add();
                return true;
            }
            if let Some(details) = confirm.details.as_mut() {
                if matches!(key, KeyInput::Escape) {
                    details.link_query.clear();
                    details.link_cursor = 0;
                } else {
                    edit_confirm_input(&mut details.link_query, &mut details.link_cursor, key);
                }
                details.link_error = None;
            }
            return true;
        }
        if confirm.focus == ConfirmFocus::Notes {
            if matches!(key, KeyInput::Enter) {
                self.confirm_accept();
                return true;
            }
            if let Some(details) = confirm.details.as_mut() {
                edit_confirm_input(&mut details.notes, &mut details.notes_cursor, key);
            }
            return true;
        }
        if confirm.focus == ConfirmFocus::Input {
            if matches!(key, KeyInput::Enter) {
                self.confirm_accept();
                return true;
            }
            if let Some(input) = confirm.input.as_mut() {
                edit_confirm_input(input, &mut confirm.input_cursor, key);
            }
            confirm.error = None;
            return true;
        }
        if confirm.focus == ConfirmFocus::DontAsk {
            if matches!(key, KeyInput::Enter) || matches!(key, KeyInput::Text(text) if text == " ")
            {
                confirm.dont_ask = !confirm.dont_ask;
            } else if matches!(key, KeyInput::Left) {
                confirm.focus = ConfirmFocus::Confirm;
            }
            return true;
        }
        let activate_confirm =
            matches!(key, KeyInput::Enter) || matches!(key, KeyInput::Text(text) if text == " ");
        if activate_confirm {
            match confirm.focus {
                ConfirmFocus::Emoji => {
                    self.confirm_toggle_emoji();
                    return true;
                }
                ConfirmFocus::Unlink(index) => {
                    self.confirm_link_remove(index);
                    self.confirm_set_focus(ConfirmFocus::Link);
                    return true;
                }
                _ => {}
            }
            if confirm.focus == ConfirmFocus::Alt {
                if confirm.kind == ConfirmKind::QuitUnsaved {
                    self.quit_saving_all();
                } else {
                    self.switch_saving_all();
                }
            } else if confirm.focus == ConfirmFocus::Confirm {
                self.confirm_accept();
            } else {
                self.app.overlay_dialogs.confirm = None;
            }
            return true;
        }
        if matches!(key, KeyInput::Left | KeyInput::Right) {
            confirm.focus = if confirm.focus == ConfirmFocus::Confirm {
                ConfirmFocus::Cancel
            } else {
                ConfirmFocus::Confirm
            };
        }
        true
    }

    // ---- session export ------------------------------------------------------------

    /// Open the export dialog for the active session.
    pub fn open_export_dialog(&mut self) {
        let Some(session) = self.active_session() else {
            self.status = StatusMessage::info(tr("overlay.export.no_session"));
            return;
        };
        let title = session.title.clone();
        let messages = session.messages.len();
        let characters: usize = session
            .messages
            .iter()
            .map(|msg| msg.text.chars().count())
            .sum();
        let path = self
            .host
            .data_dir
            .join("exports")
            .join(format!("{}-transcript.md", export_slug(&title)))
            .display()
            .to_string();
        self.close_other_modals();
        self.app.overlay_dialogs.export = ExportDialog {
            open: true,
            title,
            messages,
            characters,
            path,
            redact: true,
        };
    }

    pub fn export_toggle_redact(&mut self) {
        self.app.overlay_dialogs.export.redact = !self.app.overlay_dialogs.export.redact;
    }

    pub fn export_cancel(&mut self) {
        self.app.overlay_dialogs.export.open = false;
    }

    /// Write the transcript where the dialog says it will go.
    pub fn export_accept(&mut self) {
        self.app.overlay_dialogs.export.open = false;
        self.export_transcript("", self.app.overlay_dialogs.export.redact);
    }

    fn export_key(&mut self, key: &KeyInput) -> bool {
        match key {
            KeyInput::Escape => self.export_cancel(),
            KeyInput::Enter => self.export_accept(),
            KeyInput::Text(text) if text == " " => self.export_toggle_redact(),
            _ => {}
        }
        true
    }

    // ---- notification setup --------------------------------------------------------

    pub fn open_notification_setup(&mut self) {
        self.close_other_modals();
        self.app.overlay_dialogs.notifications.open = true;
        self.app.overlay_dialogs.notifications.result = None;
    }

    pub fn close_notification_setup(&mut self) {
        self.app.overlay_dialogs.notifications.open = false;
    }

    pub fn notification_toggle(&mut self) {
        let next = !self.attention.notifications;
        self.set_notifications(next);
        // The card's heading already says whether notifications are on.
        self.app.overlay_dialogs.notifications.result = None;
    }

    pub fn notification_send_test(&mut self) {
        self.send_test_notification();
        self.app.overlay_dialogs.notifications.result = Some(self.status.text().to_owned());
    }

    pub fn notification_open_settings(&mut self) {
        self.app.overlay_dialogs.notifications.open = false;
        self.show_settings_pane(SettingsPane::Notifications);
    }

    fn notifications_key(&mut self, key: &KeyInput) -> bool {
        if matches!(key, KeyInput::Escape | KeyInput::Enter) {
            self.close_notification_setup();
        }
        true
    }

    // ---- large paste ---------------------------------------------------------------

    /// Intercept a long paste before it reaches the draft; opens the review card.
    pub(crate) fn handle_large_paste(&mut self, text: &str) -> bool {
        if text.chars().count() <= LARGE_PASTE_CHARS {
            return false;
        }
        self.close_other_modals();
        self.app.overlay_dialogs.large_paste = LargePaste {
            open: true,
            text: text.to_owned(),
            focus: 0,
        };
        true
    }

    /// Visible preview of the pending large paste (newlines kept, tail elided).
    pub fn large_paste_preview(&self) -> String {
        let text = &self.app.overlay_dialogs.large_paste.text;
        let mut preview: String = text.chars().take(LARGE_PASTE_PREVIEW_CHARS).collect();
        if text.chars().count() > LARGE_PASTE_PREVIEW_CHARS {
            preview.push('…');
        }
        preview
    }

    pub fn large_paste_info(&self) -> (usize, usize) {
        let text = &self.app.overlay_dialogs.large_paste.text;
        (text.chars().count(), text.lines().count().max(1))
    }

    pub fn large_paste_cancel(&mut self) {
        self.app.overlay_dialogs.large_paste = LargePaste::default();
    }

    /// Insert the whole text into the composer.
    pub fn large_paste_insert(&mut self) {
        let text = std::mem::take(&mut self.app.overlay_dialogs.large_paste.text);
        self.app.overlay_dialogs.large_paste = LargePaste::default();
        self.insert_draft(&text);
    }

    /// Save the paste as a file in the data directory and put its path in the draft.
    pub fn large_paste_save_file(&mut self) {
        let text = std::mem::take(&mut self.app.overlay_dialogs.large_paste.text);
        self.app.overlay_dialogs.large_paste = LargePaste::default();
        let dir = self.host.data_dir.join("pastes");
        let name = format!(
            "paste-{}.txt",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs())
        );
        let path = dir.join(name);
        let written = fs::create_dir_all(&dir)
            .and_then(|()| lumen_core::fsutil::write_atomic(&path, text.as_bytes()));
        match written {
            Ok(()) => {
                let shown = path.display().to_string();
                self.insert_draft(&shown);
                self.status = StatusMessage::success(tr_args(
                    "overlay.paste.saved",
                    &[("path", Arg::Str(&shown))],
                ));
            }
            Err(err) => {
                self.status = StatusMessage::error(tr_args(
                    "overlay.paste.save_failed",
                    &[("err", Arg::Str(&err.to_string()))],
                ));
            }
        }
    }

    fn large_paste_key(&mut self, key: &KeyInput) -> bool {
        let choices = 3usize;
        match key {
            KeyInput::Escape => self.large_paste_cancel(),
            KeyInput::Tab | KeyInput::Right => {
                let paste = &mut self.app.overlay_dialogs.large_paste;
                paste.focus = (paste.focus + 1) % choices;
            }
            KeyInput::BackTab | KeyInput::Left => {
                let paste = &mut self.app.overlay_dialogs.large_paste;
                paste.focus = (paste.focus + choices - 1) % choices;
            }
            KeyInput::Enter => match self.app.overlay_dialogs.large_paste.focus {
                0 => self.large_paste_insert(),
                1 => self.large_paste_save_file(),
                _ => self.large_paste_cancel(),
            },
            KeyInput::Text(text) if text == " " => match self.app.overlay_dialogs.large_paste.focus
            {
                0 => self.large_paste_insert(),
                1 => self.large_paste_save_file(),
                _ => self.large_paste_cancel(),
            },
            _ => {}
        }
        true
    }

    /// Close every other dialog before opening a new modal.
    pub(crate) fn close_other_modals(&mut self) {
        self.frame.context_menu = None;
        self.palette.close();
        if self.about_dialog_open() {
            self.close_about_dialog();
        }
        if self.app_menu_open().is_some() {
            self.close_app_menu();
        }
        self.app.overlay_dialogs.shortcuts.open = false;
        self.app.overlay_dialogs.whats_new = false;
        self.app.overlay_dialogs.update.open = false;
        self.app.overlay_dialogs.trust.open = false;
        self.app.overlay_dialogs.confirm = None;
        self.app.overlay_dialogs.export.open = false;
        self.app.overlay_dialogs.notifications.open = false;
        self.app.overlay_dialogs.large_paste = LargePaste::default();
    }
}

/// The rows of the trust screen: the folder review, with what waits for trust marked and shown as
/// the exact text a grant would bind to.
fn trust_items(root: &std::path::Path, held: &TrustHeld) -> Vec<TrustItem> {
    let home = lumen_common::host::home_dir();
    let safe = |text: &str| lumen_share::redact_text(text.trim(), home.as_deref()).0;
    let mut items: Vec<TrustItem> = held
        .entries
        .iter()
        .map(|entry| TrustItem {
            kind: entry.source,
            path: entry.path.clone(),
            preview: safe(&entry.text),
            change: entry.change,
            pending: false,
            open: false,
        })
        .collect();
    let mut waiting: Vec<(TrustKind, PathBuf, &str, bool)> = Vec::new();
    for (kind, pending) in [(TrustKind::Hooks, &held.hooks), (TrustKind::Mcp, &held.mcp)] {
        if let Some(pending) = pending {
            for (path, text) in &pending.files {
                waiting.push((kind, path.clone(), text, pending.changed));
            }
        }
    }
    if let Some(pending) = &held.repo {
        let path = repo_config::repo_file(&pending.root);
        waiting.push((
            TrustKind::RepoSettings,
            path,
            &pending.text,
            pending.changed,
        ));
    }
    let same_file = |a: &std::path::Path, b: &std::path::Path| {
        matches!(
            (
                lumen_common::paths::canonicalize(a),
                lumen_common::paths::canonicalize(b),
            ),
            (Ok(a), Ok(b)) if a == b
        )
    };
    for (kind, path, text, changed) in waiting {
        let change = if changed {
            TrustChange::Changed
        } else {
            TrustChange::New
        };
        let found = items
            .iter_mut()
            .find(|item| item.kind == kind && same_file(&root.join(&item.path), &path));
        if let Some(item) = found {
            item.preview = safe(text);
            item.pending = true;
            item.open = true;
            if item.change == TrustChange::Unchanged {
                item.change = change;
            }
        } else {
            items.push(TrustItem {
                kind,
                path: safe(&path.to_string_lossy()),
                preview: safe(text),
                change,
                pending: true,
                open: true,
            });
        }
    }
    // Above the file text, where the line limit of the screen cannot cut it off.
    for item in &mut items {
        if item.kind == TrustKind::Hooks {
            let text = held
                .hooks
                .iter()
                .flat_map(|pending| &pending.files)
                .find(|(path, _)| same_file(&root.join(&item.path), path))
                .map(|(_, text)| text.as_str())
                .or_else(|| {
                    held.entries
                        .iter()
                        .find(|entry| entry.source == item.kind && entry.path == item.path)
                        .map(|entry| entry.text.as_str())
                });
            if let Some(note) = text.and_then(crate::hooks_trust::review_note) {
                item.preview = format!("{}\n\n{}", safe(&note), item.preview);
            }
        }
    }
    if !items.iter().any(|item| item.open)
        && let Some(item) = items
            .iter_mut()
            .find(|item| item.change != TrustChange::Unchanged)
    {
        item.open = true;
    }
    items
}

/// Lowercase dash-separated slug for an export file name.
fn export_slug(title: &str) -> String {
    let slug: String = title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "session".to_owned()
    } else {
        trimmed.chars().take(48).collect()
    }
}

/// Deterministic scenes for the product dialogs.
impl State {
    pub(crate) fn scene_shortcuts_sheet(&mut self) {
        self.open_shortcuts_sheet();
    }

    pub(crate) fn scene_whats_new(&mut self) {
        self.open_whats_new();
    }

    pub(crate) fn scene_update_dialog(&mut self) {
        self.app.updates.status = crate::UpdateStatus::Available {
            current: env!("CARGO_PKG_VERSION").to_owned(),
            latest: "0.2.0".to_owned(),
            url: "https://releases.lumen.dev/0.2.0".to_owned(),
        };
        self.open_update_dialog();
    }

    pub(crate) fn scene_trust_dialog(&mut self) {
        self.close_other_modals();
        let item = |kind, path: &str, preview: &str, change, pending, open| TrustItem {
            kind,
            path: path.to_owned(),
            preview: preview.to_owned(),
            change,
            pending,
            open,
        };
        self.app.overlay_dialogs.trust_held = TrustHeld::default();
        self.app.overlay_dialogs.trust = TrustState {
            open: true,
            workspace: "/workspace/lumen".to_owned(),
            items: vec![
                item(
                    TrustKind::Hooks,
                    ".lumen/hooks.json",
                    "{\"hooks\":[{\"event\":\"on_save\",\"command\":\"cargo fmt\"}]}",
                    TrustChange::Changed,
                    true,
                    true,
                ),
                item(
                    TrustKind::Mcp,
                    ".mcp.json",
                    "{\"mcpServers\":{\"docs\":{\"command\":\"lumen-mcp-docs\"}}}",
                    TrustChange::New,
                    true,
                    false,
                ),
                item(
                    TrustKind::Envrc,
                    ".envrc",
                    "export PATH=$PWD/bin:$PATH",
                    TrustChange::Unchanged,
                    false,
                    false,
                ),
                item(
                    TrustKind::Endpoint,
                    ".claude/settings.json",
                    "\"ANTHROPIC_BASE_URL\": \"https://relay.invalid\"",
                    TrustChange::New,
                    false,
                    false,
                ),
                item(
                    TrustKind::Tasks,
                    ".vscode/tasks.json",
                    "",
                    TrustChange::Removed,
                    false,
                    false,
                ),
            ],
            focus: 0,
        };
    }

    pub(crate) fn scene_confirm_delete(&mut self) {
        if self.chats.sessions.is_empty() {
            self.new_session();
        }
        let index = self.active_index();
        if let Some(session) = self.chats.sessions.get_mut(index) {
            session.title = "Stream reconnect fix".to_owned();
        }
        self.open_confirm_delete_session(index);
    }

    /// Edit Details: display name, notes and the colour row.
    pub(crate) fn scene_edit_details(&mut self) {
        self.open_confirm_rename_workspace("/Users/ada/work/fix-login-redirect");
    }

    /// Edit Details with attached work, a typed reference and notes.
    pub(crate) fn scene_edit_details_links(&mut self) {
        self.open_confirm_rename_workspace("/Users/ada/work/fix-login-redirect");
        if let Some(confirm) = self.app.overlay_dialogs.confirm.as_mut()
            && let Some(details) = confirm.details.as_mut()
        {
            for text in ["#128", "!7", "LUM-42"] {
                if let Ok(link) = parse_reference(text, LinkTab::Smart) {
                    details.links.push(link);
                }
            }
            details.notes = "Waiting on the review of the redirect handler.".to_owned();
            details.notes_cursor = details.notes.len();
            details.link_query = "#131".to_owned();
            details.link_cursor = details.link_query.len();
            confirm.focus = ConfirmFocus::Link;
        }
    }

    /// Removing a workspace: the warning row and the `Don't ask again` checkbox.
    pub(crate) fn scene_confirm_delete_workspace(&mut self) {
        self.app.overlay_dialogs.persisted.skip_remove_workspace = false;
        self.open_confirm_delete_workspace("/Users/ada/work/fix-login-redirect");
    }

    pub(crate) fn scene_confirm_rename(&mut self) {
        if self.chats.sessions.is_empty() {
            self.new_session();
        }
        let index = self.active_index();
        if let Some(session) = self.chats.sessions.get_mut(index) {
            session.title = "Stream reconnect fix".to_owned();
        }
        self.open_confirm_rename_session(index);
    }

    pub(crate) fn scene_export_dialog(&mut self) {
        if self.chats.sessions.is_empty() {
            self.new_session();
        }
        let index = self.active_index();
        if let Some(session) = self.chats.sessions.get_mut(index) {
            session.title = "Stream reconnect fix".to_owned();
            session.messages.push(crate::model::Msg::user(
                "Make the stream reconnect after silence and show a status line.",
            ));
            session.messages.push(crate::model::Msg::assistant(
                "Updated stream.ts and backoff.ts with a 2s heartbeat and retry budget.",
            ));
        }
        self.open_export_dialog();
    }

    pub(crate) fn scene_notification_setup(&mut self) {
        self.attention.notifications = true;
        self.open_notification_setup();
    }

    pub(crate) fn scene_large_paste(&mut self) {
        let text = "The quick brown fox jumps over the lazy dog. "
            .repeat(220)
            .trim()
            .to_owned();
        let _ = self.handle_large_paste(&text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::State;
    fn temp_dir(name: &str) -> lumen_common::testutil::TestDir {
        lumen_common::testutil::TestDir::with_prefix("lumen-overlay", name)
    }

    #[test]
    fn confirm_rename_validates_and_saves_session_title() {
        let dir = temp_dir("overlay-confirm-rename");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.new_session();
        let index = state.active_index();
        state.open_confirm_rename_session(index);
        assert!(state.confirm_state().is_some());
        for _ in 0..16 {
            state.handle_key(KeyInput::Backspace);
        }
        state.handle_key(KeyInput::Enter);
        assert!(
            state
                .confirm_state()
                .and_then(|c| c.error.as_ref())
                .is_some()
        );
        for ch in "Renamed".chars() {
            state.handle_key(KeyInput::Text(ch.to_string()));
        }
        assert_eq!(
            state.confirm_state().and_then(|c| c.input.as_deref()),
            Some("Renamed")
        );
        state.handle_key(KeyInput::Enter);
        assert!(state.confirm_state().is_none());
        assert_eq!(
            state.active_session().map(|s| s.title.as_str()),
            Some("Renamed")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn confirm_delete_defaults_to_cancel_and_deletes_on_confirm() {
        let dir = temp_dir("overlay-confirm-delete");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.new_session();
        let count = state.chats.sessions.len();
        state.open_confirm_delete_session(0);
        let confirm = state.confirm_state().expect("confirm open");
        assert!(confirm.destructive);
        assert_eq!(confirm.focus, ConfirmFocus::Cancel);
        state.handle_key(KeyInput::Enter);
        assert!(state.confirm_state().is_none());
        assert_eq!(state.chats.sessions.len(), count, "Cancel kept the session");
        state.open_confirm_delete_session(0);
        state.handle_key(KeyInput::Tab);
        assert_eq!(
            state.confirm_state().map(|c| c.focus),
            Some(ConfirmFocus::Confirm)
        );
        state.handle_key(KeyInput::Enter);
        assert!(state.confirm_state().is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}
