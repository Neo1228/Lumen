//! Product dialogs beyond onboarding: the keyboard shortcut sheet, what's new notes, update
//! availability, workspace trust, rename/delete/discard confirmations, session export, the
//! notification setup card, large paste handling and the feature gallery.
//!
//! One modal owns the keyboard at a time. The view paints the active dialog over the same dim
//! scrim as the pickers; Esc and the scrim close it, except for a destructive confirmation whose
//! initial focus is Cancel and a busy export.

use std::fs;
use std::path::PathBuf;

use lumen_input::{Chord, ChordKey, KeyInput};
use serde::{Deserialize, Serialize};

use crate::i18n::{Arg, tr, tr_args};
use crate::keymap::ShortcutGroup;
use crate::status::StatusMessage;
use crate::workspaces::attach::{LinkTab, WorkspaceLink, append_link, parse_reference};
use crate::{SettingsPane, State};

/// Persisted small dialog state in the data directory.
pub const FILE: &str = "overlay_state.json";
const MAX_BYTES: u64 = 16 * 1024;
/// A paste longer than this is offered as a file instead of flooding the composer.
pub const LARGE_PASTE_CHARS: usize = 8_000;
/// Characters of the pasted text shown in the preview.
pub const LARGE_PASTE_PREVIEW_CHARS: usize = 420;
/// Characters of a hook or MCP file shown in the trust card.
const TRUST_PREVIEW_CHARS: usize = 700;

/// Confirmation dialog variants: session/workspace rename and delete, and discarding edits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfirmKind {
    DeleteSession {
        index: usize,
    },
    /// Close a pinned tab after asking: key is a tab strip element key (`editor.tab.N`,
    /// `tab.<id>`, `dock.<n>.tab.<kind>`), label the tab title shown in the dialog.
    PinnedTabClose {
        key: String,
        label: String,
    },
    RenameSession {
        index: usize,
    },
    DeleteWorkspace {
        path: String,
    },
    RenameWorkspace {
        path: String,
    },
    DiscardChanges {
        path: String,
    },
    /// The per-plugin consent dialog for a format-2 plugin.
    PluginConsent {
        id: String,
    },
}

/// Which footer/field control holds the confirmation's focus.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConfirmFocus {
    #[default]
    Cancel,
    Confirm,
    Input,
    /// The notes field of the Edit Details dialog.
    Notes,
    /// The reference search field of the Edit Details dialog.
    Link,
    DontAsk,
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

/// One entry of the trust card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrustKind {
    Hooks,
    Mcp,
}

impl TrustKind {
    pub const fn id(self) -> &'static str {
        match self {
            Self::Hooks => "hooks",
            Self::Mcp => "mcp",
        }
    }
}

/// A workspace file waiting for a trust decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustItem {
    pub kind: TrustKind,
    pub path: String,
    pub preview: String,
}

/// The workspace trust card state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrustState {
    pub open: bool,
    pub workspace: String,
    pub items: Vec<TrustItem>,
    pub focus: usize,
}

/// Update available / release notes dialog.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpdateDialog {
    pub open: bool,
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

/// One step of the feature gallery.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FeatureStep {
    #[default]
    Workspaces,
    Tasks,
    Agents,
    Workbench,
    Review,
}

impl FeatureStep {
    pub const ALL: [Self; 5] = [
        Self::Workspaces,
        Self::Tasks,
        Self::Agents,
        Self::Workbench,
        Self::Review,
    ];

    pub const fn index(self) -> usize {
        match self {
            Self::Workspaces => 0,
            Self::Tasks => 1,
            Self::Agents => 2,
            Self::Workbench => 3,
            Self::Review => 4,
        }
    }

    pub const fn next(self) -> Option<Self> {
        match self {
            Self::Workspaces => Some(Self::Tasks),
            Self::Tasks => Some(Self::Agents),
            Self::Agents => Some(Self::Workbench),
            Self::Workbench => Some(Self::Review),
            Self::Review => None,
        }
    }

    pub const fn previous(self) -> Option<Self> {
        match self {
            Self::Workspaces => None,
            Self::Tasks => Some(Self::Workspaces),
            Self::Agents => Some(Self::Tasks),
            Self::Workbench => Some(Self::Agents),
            Self::Review => Some(Self::Workbench),
        }
    }

    pub const fn title_id(self) -> &'static str {
        match self {
            Self::Workspaces => "feature.step.workspaces.title",
            Self::Tasks => "feature.step.tasks.title",
            Self::Agents => "feature.step.agents.title",
            Self::Workbench => "feature.step.workbench.title",
            Self::Review => "feature.step.review.title",
        }
    }

    pub const fn lede_id(self) -> &'static str {
        match self {
            Self::Workspaces => "feature.step.workspaces.lede",
            Self::Tasks => "feature.step.tasks.lede",
            Self::Agents => "feature.step.agents.lede",
            Self::Workbench => "feature.step.workbench.lede",
            Self::Review => "feature.step.review.lede",
        }
    }

    pub const fn points(self) -> &'static [&'static str] {
        match self {
            Self::Workspaces => &[
                "feature.step.workspaces.point1",
                "feature.step.workspaces.point2",
                "feature.step.workspaces.point3",
            ],
            Self::Tasks => &[
                "feature.step.tasks.point1",
                "feature.step.tasks.point2",
                "feature.step.tasks.point3",
            ],
            Self::Agents => &[
                "feature.step.agents.point1",
                "feature.step.agents.point2",
                "feature.step.agents.point3",
            ],
            Self::Workbench => &[
                "feature.step.workbench.point1",
                "feature.step.workbench.point2",
                "feature.step.workbench.point3",
            ],
            Self::Review => &[
                "feature.step.review.point1",
                "feature.step.review.point2",
                "feature.step.review.point3",
            ],
        }
    }
}

/// The feature gallery dialog.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FeatureWall {
    pub open: bool,
    pub step: FeatureStep,
    pub visited: [bool; 5],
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
    pub confirm: Option<ConfirmState>,
    pub export: ExportDialog,
    pub notifications: NotificationCard,
    pub large_paste: LargePaste,
    pub feature_wall: FeatureWall,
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
    feature_wall_seen: bool,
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
            || self.feature_wall.open
    }

    /// True while the export task is allowed to close without a prompt.
    pub const fn is_destructive_confirm(&self) -> bool {
        matches!(&self.confirm, Some(c) if c.destructive)
    }
}

/// Controls of the open dialog in Tab order.
fn confirm_focus_order(has_input: bool, has_notes: bool, has_dont_ask: bool) -> Vec<ConfirmFocus> {
    let mut order = Vec::with_capacity(5);
    if has_input {
        order.push(ConfirmFocus::Input);
    }
    if has_notes {
        order.push(ConfirmFocus::Link);
        order.push(ConfirmFocus::Notes);
    }
    order.push(ConfirmFocus::Cancel);
    order.push(ConfirmFocus::Confirm);
    if has_dont_ask {
        order.push(ConfirmFocus::DontAsk);
    }
    order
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

    /// True while one of the product dialogs covers the workspace.
    pub fn overlay_dialog_open(&self) -> bool {
        self.overlay_dialogs.any_open() || self.agent_status_consent_pending()
    }

    /// Every product dialog's state, for the view.
    pub fn overlay_dialogs_state(&self) -> &OverlayDialogs {
        &self.overlay_dialogs
    }

    /// Handle Cmd+/ before any other chord; returns true when consumed.
    pub(crate) fn overlay_chord(&mut self, chord: Chord) -> bool {
        if chord.mods.cmd
            && !chord.mods.alt
            && !chord.mods.shift
            && chord.key == ChordKey::Char('/')
        {
            // The editor keeps Mod+/ for Toggle line comment while editing.
            if self.edit_mode && !self.overlay_dialogs.shortcuts.open {
                return false;
            }
            if self.overlay_dialogs.shortcuts.open {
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
        if self.overlay_dialogs.shortcuts.open {
            return self.shortcuts_sheet_key(key);
        }
        if self.overlay_dialogs.whats_new {
            return self.whats_new_key(key);
        }
        if self.overlay_dialogs.update.open {
            return self.update_dialog_key(key);
        }
        if self.overlay_dialogs.trust.open {
            return self.trust_key(key);
        }
        if self.overlay_dialogs.confirm.is_some() {
            return self.confirm_key(key);
        }
        if self.overlay_dialogs.export.open {
            return self.export_key(key);
        }
        if self.overlay_dialogs.notifications.open {
            return self.notifications_key(key);
        }
        if self.overlay_dialogs.large_paste.open {
            return self.large_paste_key(key);
        }
        if self.overlay_dialogs.feature_wall.open {
            return self.feature_wall_key(key);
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
        self.overlay_dialogs.toast_swipe = Some((id, x, x));
    }

    /// Track a swipe in progress; true when the offset changed.
    pub(crate) fn toast_pointer_move(&mut self, x: f32) -> bool {
        let Some((_, _, current)) = self.overlay_dialogs.toast_swipe.as_mut() else {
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
        let Some((id, start_x, current_x)) = self.overlay_dialogs.toast_swipe.take() else {
            return false;
        };
        if (current_x - start_x).abs() >= 72.0 {
            return self.dismiss_toast(id);
        }
        false
    }

    /// Horizontal offset of a card during a swipe, for the stack view.
    pub fn toast_swipe_offset(&self, id: u64) -> f32 {
        match self.overlay_dialogs.toast_swipe {
            Some((swiped, start, current)) if swiped == id => current - start,
            _ => 0.0,
        }
    }

    /// Toast whose card the pointer is over, from the hovered key (`toast.*.<id>`).
    pub fn hovered_toast(&self) -> Option<u64> {
        let key = self.hovered.as_deref()?;
        let rest = key.strip_prefix("toast.")?;
        let (_, id) = rest.split_once('.')?;
        id.parse::<u64>().ok()
    }

    // ---- keyboard shortcut sheet ---------------------------------------------------

    pub fn open_shortcuts_sheet(&mut self) {
        self.close_other_modals();
        self.overlay_dialogs.shortcuts.open = true;
        self.overlay_dialogs.shortcuts.query.clear();
        self.overlay_dialogs.shortcuts.category = 0;
        self.overlay_dialogs.shortcuts.scroll = 0;
    }

    pub fn close_shortcuts_sheet(&mut self) {
        self.overlay_dialogs.shortcuts.open = false;
    }

    pub fn toggle_shortcuts_sheet(&mut self) {
        if self.overlay_dialogs.shortcuts.open {
            self.close_shortcuts_sheet();
        } else {
            self.open_shortcuts_sheet();
        }
    }

    pub fn shortcuts_sheet_open(&self) -> bool {
        self.overlay_dialogs.shortcuts.open
    }

    pub fn shortcuts_sheet_state(&self) -> &ShortcutsSheet {
        &self.overlay_dialogs.shortcuts
    }

    /// The shortcut groups after the category chip and query filter, for the cheat sheet view.
    pub fn shortcuts_sheet_groups(&self) -> Vec<ShortcutGroup> {
        let sheet = &self.overlay_dialogs.shortcuts;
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

    pub fn shortcuts_sheet_scroll(&self) -> usize {
        self.overlay_dialogs.shortcuts.scroll
    }

    pub fn set_shortcuts_sheet_scroll(&mut self, scroll: usize) {
        self.overlay_dialogs.shortcuts.scroll = scroll;
    }

    pub fn set_shortcuts_sheet_category(&mut self, category: usize) {
        let count = self.shortcut_groups().len();
        self.overlay_dialogs.shortcuts.category = category.min(count);
        self.overlay_dialogs.shortcuts.scroll = 0;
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
                let sheet = &mut self.overlay_dialogs.shortcuts;
                sheet.category = (sheet.category + 1) % (count + 1);
                sheet.scroll = 0;
            }
            KeyInput::BackTab => {
                let sheet = &mut self.overlay_dialogs.shortcuts;
                sheet.category = (sheet.category + count) % (count + 1);
                sheet.scroll = 0;
            }
            KeyInput::Down => {
                let rows = self.shortcuts_row_count();
                let max = rows.saturating_sub(1);
                self.overlay_dialogs.shortcuts.scroll = self
                    .overlay_dialogs
                    .shortcuts
                    .scroll
                    .saturating_add(1)
                    .min(max);
            }
            KeyInput::Up => {
                self.overlay_dialogs.shortcuts.scroll =
                    self.overlay_dialogs.shortcuts.scroll.saturating_sub(1);
            }
            KeyInput::PageDown => {
                let rows = self.shortcuts_row_count();
                let max = rows.saturating_sub(1);
                self.overlay_dialogs.shortcuts.scroll = self
                    .overlay_dialogs
                    .shortcuts
                    .scroll
                    .saturating_add(8)
                    .min(max);
            }
            KeyInput::PageUp => {
                self.overlay_dialogs.shortcuts.scroll =
                    self.overlay_dialogs.shortcuts.scroll.saturating_sub(8);
            }
            KeyInput::Home => self.overlay_dialogs.shortcuts.scroll = 0,
            KeyInput::End => {
                let rows = self.shortcuts_row_count();
                self.overlay_dialogs.shortcuts.scroll = rows.saturating_sub(1);
            }
            KeyInput::Backspace => {
                self.overlay_dialogs.shortcuts.query.pop();
                self.overlay_dialogs.shortcuts.scroll = 0;
            }
            KeyInput::Text(text) if !text.chars().any(char::is_control) => {
                self.overlay_dialogs.shortcuts.query.push_str(text);
                self.overlay_dialogs.shortcuts.scroll = 0;
            }
            _ => {}
        }
        true
    }

    // ---- what's new ----------------------------------------------------------------

    pub fn open_whats_new(&mut self) {
        self.close_other_modals();
        self.overlay_dialogs.whats_new = true;
    }

    pub fn close_whats_new(&mut self) {
        self.overlay_dialogs.whats_new = false;
        let version = crate::updates::current_version().to_owned();
        if self.overlay_dialogs.persisted.whats_new_seen != version {
            self.overlay_dialogs.persisted.whats_new_seen = version;
            self.overlay_dialogs.save();
        }
    }

    pub fn whats_new_open(&self) -> bool {
        self.overlay_dialogs.whats_new
    }

    pub fn whats_new_seen_version(&self) -> &str {
        &self.overlay_dialogs.persisted.whats_new_seen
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
        self.overlay_dialogs.update.open = true;
    }

    /// Close the update dialog; an available release that was dismissed is remembered.
    pub fn close_update_dialog(&mut self) {
        self.overlay_dialogs.update.open = false;
        if let crate::UpdateStatus::Available { latest, .. } = self.update_status().clone()
            && self.overlay_dialogs.persisted.update_dismissed != latest
        {
            self.overlay_dialogs.persisted.update_dismissed = latest.clone();
            self.overlay_dialogs.update.dismissed = latest;
            self.overlay_dialogs.save();
        }
    }

    pub fn update_dialog_open(&self) -> bool {
        self.overlay_dialogs.update.open
    }

    pub fn update_dismissed_version(&self) -> &str {
        &self.overlay_dialogs.persisted.update_dismissed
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

    /// Read once and show every `.lumen/hooks.json` and `mcp.json` waiting for approval.
    pub fn open_trust_workspace_dialog(&mut self) {
        let mut items = Vec::new();
        if let Some(pending) = lumen_workspace::hooks::pending_trust(&self.data_dir, &self.cwd) {
            for (path, text) in &pending.files {
                items.push(TrustItem {
                    kind: TrustKind::Hooks,
                    path: path.display().to_string(),
                    preview: preview_text(text, TRUST_PREVIEW_CHARS),
                });
            }
        }
        if let Some(pending) = lumen_provider::pending_workspace_mcp_in(&self.data_dir, &self.cwd) {
            for (path, text) in &pending.files {
                items.push(TrustItem {
                    kind: TrustKind::Mcp,
                    path: path.display().to_string(),
                    preview: preview_text(text, TRUST_PREVIEW_CHARS),
                });
            }
        }
        if items.is_empty() {
            self.status = StatusMessage::info(tr("overlay.trust.nothing_pending"));
            return;
        }
        self.close_other_modals();
        self.overlay_dialogs.trust = TrustState {
            open: true,
            workspace: self.cwd.display().to_string(),
            items,
            focus: 0,
        };
    }

    pub fn trust_dialog_open(&self) -> bool {
        self.overlay_dialogs.trust.open
    }

    pub fn trust_state(&self) -> Option<&TrustState> {
        self.overlay_dialogs
            .trust
            .open
            .then_some(&self.overlay_dialogs.trust)
    }

    /// Trust the pending hooks and MCP configuration in this workspace.
    pub fn trust_accept(&mut self) {
        let hooks = lumen_workspace::hooks::pending_trust(&self.data_dir, &self.cwd);
        let mcp = lumen_provider::pending_workspace_mcp_in(&self.data_dir, &self.cwd);
        let mut trusted_hooks = false;
        let mut trusted_mcp = false;
        let mut failure = None;
        if let Some(pending) = hooks.as_ref() {
            match lumen_workspace::hooks::trust(&self.data_dir, pending) {
                Ok(()) => {
                    self.hooks_announced = None;
                    trusted_hooks = true;
                }
                Err(err) => failure = Some(err.to_string()),
            }
        }
        if failure.is_none()
            && let Some(pending) = mcp.as_ref()
        {
            match lumen_provider::trust_workspace_mcp_in(&self.data_dir, pending) {
                Ok(()) => {
                    self.mcp_announced = None;
                    trusted_mcp = true;
                }
                Err(err) => failure = Some(err.to_string()),
            }
        }
        self.overlay_dialogs.trust.open = false;
        self.overlay_dialogs.trust.items.clear();
        if let Some(err) = failure {
            self.status =
                StatusMessage::error(tr_args("overlay.trust.failed", &[("err", Arg::Str(&err))]));
            self.push_system(self.status.text().to_owned());
        } else if trusted_hooks || trusted_mcp {
            self.status = StatusMessage::success(tr("overlay.trust.trusted"));
            self.push_system(tr("overlay.trust.trusted"));
        }
    }

    pub fn trust_cancel(&mut self) {
        self.overlay_dialogs.trust.open = false;
        self.overlay_dialogs.trust.items.clear();
    }

    fn trust_key(&mut self, key: &KeyInput) -> bool {
        match key {
            KeyInput::Escape => self.trust_cancel(),
            KeyInput::Enter => {
                if self.overlay_dialogs.trust.focus == 1 {
                    self.trust_accept();
                } else {
                    self.trust_cancel();
                }
            }
            KeyInput::Tab | KeyInput::BackTab | KeyInput::Left | KeyInput::Right => {
                self.overlay_dialogs.trust.focus = 1 - self.overlay_dialogs.trust.focus.min(1);
            }
            _ => {}
        }
        true
    }

    // ---- confirmations -------------------------------------------------------------

    /// Ask before deleting a session.
    pub fn open_confirm_delete_session(&mut self, index: usize) {
        let Some(session) = self.sessions.get(index) else {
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
            kind: ConfirmKind::DeleteSession { index },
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
        let Some(session) = self.sessions.get(index) else {
            return;
        };
        let (input, input_cursor) = fresh_field(&session.title);
        self.set_confirm(ConfirmState {
            kind: ConfirmKind::RenameSession { index },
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

    /// Ask before removing a workspace from the list.
    pub fn open_confirm_delete_workspace(&mut self, path: &str) {
        if self.overlay_dialogs.persisted.skip_remove_workspace {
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

    pub(crate) fn workspace_removal_skips_confirm(&self) -> bool {
        self.overlay_dialogs.persisted.skip_remove_workspace
    }

    pub(crate) fn set_workspace_removal_skips_confirm(&mut self, skip: bool) {
        if self.overlay_dialogs.persisted.skip_remove_workspace != skip {
            self.overlay_dialogs.persisted.skip_remove_workspace = skip;
            self.overlay_dialogs.save();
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
            Err(message) => details.link_error = Some(message),
        }
    }

    /// Unlink the reference at `index` in the open Edit Details dialog.
    pub fn confirm_link_remove(&mut self, index: usize) {
        if let Some(details) = self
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
        if let Some(confirm) = self.overlay_dialogs.confirm.as_mut() {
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
        let Some(editor) = self.editor.as_ref().filter(|editor| editor.dirty) else {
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
        self.overlay_dialogs.confirm = Some(confirm);
    }

    pub fn confirm_state(&self) -> Option<&ConfirmState> {
        self.overlay_dialogs.confirm.as_ref()
    }

    pub fn confirm_cancel(&mut self) {
        self.overlay_dialogs.confirm = None;
    }

    fn set_confirm_close_pinned_after_prompt(&mut self, on: bool) {
        self.settings_ui.prefs.confirm_close_pinned = on;
        self.save_prefs();
    }

    /// Point the confirmation focus at a control (used by pointer and keyboard).
    pub fn confirm_set_focus(&mut self, focus: ConfirmFocus) {
        if let Some(confirm) = self.overlay_dialogs.confirm.as_mut()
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
        if let Some(confirm) = self.overlay_dialogs.confirm.as_mut()
            && confirm.show_dont_ask
        {
            confirm.dont_ask = !confirm.dont_ask;
        }
    }

    /// Run the confirmation's action.
    pub fn confirm_accept(&mut self) {
        let Some(confirm) = self.overlay_dialogs.confirm.take() else {
            return;
        };
        match confirm.kind {
            ConfirmKind::PinnedTabClose { key, .. } => {
                if confirm.dont_ask {
                    self.set_confirm_close_pinned_after_prompt(false);
                }
                self.close_pinned_tab_key(&key);
            }
            ConfirmKind::DeleteSession { index } => self.delete_session_at(index),
            ConfirmKind::RenameSession { index } => {
                let title = confirm.input.as_deref().unwrap_or("").trim().to_owned();
                if title.is_empty() {
                    self.overlay_dialogs.confirm = Some(ConfirmState {
                        error: Some(tr("overlay.confirm.rename_empty")),
                        ..confirm
                    });
                    return;
                }
                if let Some(session) = self.sessions.get_mut(index) {
                    session.title = title.clone();
                    session.updated = lumen_core::timeutil::now_secs();
                }
                self.status = StatusMessage::success(tr_args(
                    "state.msg.renamed_session_to_arg0",
                    &[("arg0", Arg::Str(&title))],
                ));
                self.save();
            }
            ConfirmKind::DeleteWorkspace { path } => {
                if confirm.dont_ask && !self.overlay_dialogs.persisted.skip_remove_workspace {
                    self.overlay_dialogs.persisted.skip_remove_workspace = true;
                    self.overlay_dialogs.save();
                }
                self.remove_workspace_row(&path);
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
            ConfirmKind::PluginConsent { id } => self.grant_plugin_consent(&id),
        }
    }

    fn confirm_key(&mut self, key: &KeyInput) -> bool {
        let Some(confirm) = self.overlay_dialogs.confirm.as_mut() else {
            return false;
        };
        let has_input = confirm.input.is_some();
        let has_dont_ask = confirm.show_dont_ask;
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
                self.overlay_dialogs.confirm = None;
                return true;
            }
            KeyInput::Tab | KeyInput::BackTab => {
                let order = confirm_focus_order(has_input, confirm.details.is_some(), has_dont_ask);
                let at = order
                    .iter()
                    .position(|focus| *focus == confirm.focus)
                    .unwrap_or(0);
                let next = if matches!(key, KeyInput::Tab) {
                    (at + 1) % order.len()
                } else {
                    (at + order.len() - 1) % order.len()
                };
                confirm.focus = order[next];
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
            if confirm.focus == ConfirmFocus::Confirm {
                self.confirm_accept();
            } else {
                self.overlay_dialogs.confirm = None;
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
            .data_dir
            .join("exports")
            .join(format!("{}-transcript.md", export_slug(&title)))
            .display()
            .to_string();
        self.close_other_modals();
        self.overlay_dialogs.export = ExportDialog {
            open: true,
            title,
            messages,
            characters,
            path,
        };
    }

    pub fn export_dialog(&self) -> Option<&ExportDialog> {
        self.overlay_dialogs
            .export
            .open
            .then_some(&self.overlay_dialogs.export)
    }

    pub fn export_cancel(&mut self) {
        self.overlay_dialogs.export.open = false;
    }

    /// Write the transcript where the dialog says it will go.
    pub fn export_accept(&mut self) {
        self.overlay_dialogs.export.open = false;
        self.export_markdown("");
    }

    fn export_key(&mut self, key: &KeyInput) -> bool {
        match key {
            KeyInput::Escape => self.export_cancel(),
            KeyInput::Enter => self.export_accept(),
            _ => {}
        }
        true
    }

    // ---- notification setup --------------------------------------------------------

    pub fn open_notification_setup(&mut self) {
        self.close_other_modals();
        self.overlay_dialogs.notifications.open = true;
        self.overlay_dialogs.notifications.result = None;
    }

    pub fn close_notification_setup(&mut self) {
        self.overlay_dialogs.notifications.open = false;
    }

    pub fn notification_card_open(&self) -> bool {
        self.overlay_dialogs.notifications.open
    }

    pub fn notification_card_result(&self) -> Option<&str> {
        self.overlay_dialogs.notifications.result.as_deref()
    }

    pub fn notification_toggle(&mut self) {
        let next = !self.notifications;
        self.set_notifications(next);
        self.overlay_dialogs.notifications.result = Some(if next {
            tr("overlay.notify.enabled_now")
        } else {
            tr("overlay.notify.disabled_now")
        });
    }

    pub fn notification_send_test(&mut self) {
        self.send_test_notification();
        self.overlay_dialogs.notifications.result = Some(self.status.text().to_owned());
    }

    pub fn notification_open_settings(&mut self) {
        self.overlay_dialogs.notifications.open = false;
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
        self.overlay_dialogs.large_paste = LargePaste {
            open: true,
            text: text.to_owned(),
            focus: 0,
        };
        true
    }

    /// Visible preview of the pending large paste (newlines kept, tail elided).
    pub fn large_paste_preview(&self) -> String {
        let text = &self.overlay_dialogs.large_paste.text;
        let mut preview: String = text.chars().take(LARGE_PASTE_PREVIEW_CHARS).collect();
        if text.chars().count() > LARGE_PASTE_PREVIEW_CHARS {
            preview.push('…');
        }
        preview
    }

    pub fn large_paste_info(&self) -> (usize, usize) {
        let text = &self.overlay_dialogs.large_paste.text;
        (text.chars().count(), text.lines().count().max(1))
    }

    pub fn large_paste_open(&self) -> bool {
        self.overlay_dialogs.large_paste.open
    }

    pub fn large_paste_focus(&self) -> usize {
        self.overlay_dialogs.large_paste.focus
    }

    pub fn large_paste_cancel(&mut self) {
        self.overlay_dialogs.large_paste = LargePaste::default();
    }

    /// Insert the whole text into the composer.
    pub fn large_paste_insert(&mut self) {
        let text = std::mem::take(&mut self.overlay_dialogs.large_paste.text);
        self.overlay_dialogs.large_paste = LargePaste::default();
        self.insert_draft(&text);
    }

    /// Save the paste as a file in the data directory and put its path in the draft.
    pub fn large_paste_save_file(&mut self) {
        let text = std::mem::take(&mut self.overlay_dialogs.large_paste.text);
        self.overlay_dialogs.large_paste = LargePaste::default();
        let dir = self.data_dir.join("pastes");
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
                let paste = &mut self.overlay_dialogs.large_paste;
                paste.focus = (paste.focus + 1) % choices;
            }
            KeyInput::BackTab | KeyInput::Left => {
                let paste = &mut self.overlay_dialogs.large_paste;
                paste.focus = (paste.focus + choices - 1) % choices;
            }
            KeyInput::Enter => match self.overlay_dialogs.large_paste.focus {
                0 => self.large_paste_insert(),
                1 => self.large_paste_save_file(),
                _ => self.large_paste_cancel(),
            },
            KeyInput::Text(text) if text == " " => match self.overlay_dialogs.large_paste.focus {
                0 => self.large_paste_insert(),
                1 => self.large_paste_save_file(),
                _ => self.large_paste_cancel(),
            },
            _ => {}
        }
        true
    }

    // ---- feature gallery -----------------------------------------------------------

    pub fn open_feature_wall(&mut self) {
        self.close_other_modals();
        self.overlay_dialogs.feature_wall = FeatureWall {
            open: true,
            step: FeatureStep::default(),
            visited: [true, false, false, false, false],
        };
    }

    pub fn close_feature_wall(&mut self) {
        self.overlay_dialogs.feature_wall.open = false;
        if !self.overlay_dialogs.persisted.feature_wall_seen {
            self.overlay_dialogs.persisted.feature_wall_seen = true;
            self.overlay_dialogs.save();
        }
    }

    pub fn feature_wall_open(&self) -> bool {
        self.overlay_dialogs.feature_wall.open
    }

    pub fn feature_wall_state(&self) -> &FeatureWall {
        &self.overlay_dialogs.feature_wall
    }

    pub fn feature_wall_seen(&self) -> bool {
        self.overlay_dialogs.persisted.feature_wall_seen
    }

    pub fn feature_wall_select(&mut self, step: FeatureStep) {
        let wall = &mut self.overlay_dialogs.feature_wall;
        wall.step = step;
        if let Some(slot) = wall.visited.get_mut(step.index()) {
            *slot = true;
        }
    }

    pub fn feature_wall_next(&mut self) {
        match self.overlay_dialogs.feature_wall.step.next() {
            Some(next) => self.feature_wall_select(next),
            None => self.close_feature_wall(),
        }
    }

    pub fn feature_wall_previous(&mut self) {
        if let Some(previous) = self.overlay_dialogs.feature_wall.step.previous() {
            self.feature_wall_select(previous);
        }
    }

    fn feature_wall_key(&mut self, key: &KeyInput) -> bool {
        match key {
            KeyInput::Escape => self.close_feature_wall(),
            KeyInput::Enter | KeyInput::Right | KeyInput::Down | KeyInput::Tab => {
                self.feature_wall_next();
            }
            KeyInput::Left | KeyInput::Up | KeyInput::BackTab => self.feature_wall_previous(),
            KeyInput::Text(text) => {
                if let Some(ch) = text.chars().next()
                    && let Some(index) = ch.to_digit(10)
                    && (1..=5).contains(&index)
                {
                    let step = FeatureStep::ALL[index as usize - 1];
                    self.feature_wall_select(step);
                }
            }
            _ => {}
        }
        true
    }

    /// Close every other dialog before opening a new modal.
    pub(crate) fn close_other_modals(&mut self) {
        self.context_menu = None;
        self.picker = crate::types::PickerKind::None;
        self.picker_query.clear();
        if self.about_dialog_open() {
            self.close_about_dialog();
        }
        if self.app_menu_open().is_some() {
            self.close_app_menu();
        }
        self.tour.open = false;
        self.overlay_dialogs.shortcuts.open = false;
        self.overlay_dialogs.whats_new = false;
        self.overlay_dialogs.update.open = false;
        self.overlay_dialogs.trust.open = false;
        self.overlay_dialogs.confirm = None;
        self.overlay_dialogs.export.open = false;
        self.overlay_dialogs.notifications.open = false;
        self.overlay_dialogs.large_paste = LargePaste::default();
        self.overlay_dialogs.feature_wall.open = false;
    }
}

fn preview_text(text: &str, limit: usize) -> String {
    let trimmed = text.trim();
    let mut out: String = trimmed.chars().take(limit).collect();
    if trimmed.chars().count() > limit {
        out.push('…');
    }
    out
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
        self.updates.status = crate::UpdateStatus::Available {
            current: env!("CARGO_PKG_VERSION").to_owned(),
            latest: "0.2.0".to_owned(),
            url: "https://releases.lumen.dev/0.2.0".to_owned(),
        };
        self.open_update_dialog();
    }

    pub(crate) fn scene_trust_dialog(&mut self) {
        self.close_other_modals();
        self.overlay_dialogs.trust = TrustState {
            open: true,
            workspace: "/workspace/lumen".to_owned(),
            items: vec![
                TrustItem {
                    kind: TrustKind::Hooks,
                    path: ".lumen/hooks.json".to_owned(),
                    preview: "{\"hooks\":[{\"event\":\"on_save\",\"command\":\"cargo fmt\"}]}"
                        .to_owned(),
                },
                TrustItem {
                    kind: TrustKind::Mcp,
                    path: ".mcp.json".to_owned(),
                    preview: "{\"mcpServers\":{\"docs\":{\"command\":\"lumen-mcp-docs\"}}}"
                        .to_owned(),
                },
            ],
            focus: 0,
        };
    }

    pub(crate) fn scene_confirm_delete(&mut self) {
        if self.sessions.is_empty() {
            self.new_session();
        }
        let index = self.active_index();
        if let Some(session) = self.sessions.get_mut(index) {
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
        if let Some(confirm) = self.overlay_dialogs.confirm.as_mut()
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
        self.overlay_dialogs.persisted.skip_remove_workspace = false;
        self.open_confirm_delete_workspace("/Users/ada/work/fix-login-redirect");
    }

    pub(crate) fn scene_confirm_rename(&mut self) {
        if self.sessions.is_empty() {
            self.new_session();
        }
        let index = self.active_index();
        if let Some(session) = self.sessions.get_mut(index) {
            session.title = "Stream reconnect fix".to_owned();
        }
        self.open_confirm_rename_session(index);
    }

    pub(crate) fn scene_export_dialog(&mut self) {
        if self.sessions.is_empty() {
            self.new_session();
        }
        let index = self.active_index();
        if let Some(session) = self.sessions.get_mut(index) {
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
        self.notifications = true;
        self.open_notification_setup();
        self.overlay_dialogs.notifications.result = Some(tr("overlay.notify.enabled_now"));
    }

    pub(crate) fn scene_large_paste(&mut self) {
        let text = "The quick brown fox jumps over the lazy dog. "
            .repeat(220)
            .trim()
            .to_owned();
        let _ = self.handle_large_paste(&text);
    }

    pub(crate) fn scene_feature_wall(&mut self) {
        self.open_feature_wall();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::State;
    fn temp_dir(name: &str) -> lumen_core::testutil::TestDir {
        lumen_core::testutil::TestDir::with_prefix("lumen-overlay", name)
    }

    #[test]
    fn shortcut_sheet_filters_searches_and_persists_scroll() {
        let dir = temp_dir("overlay-sheet");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.open_shortcuts_sheet();
        assert!(state.overlay_dialog_open());
        assert!(state.modal_open());
        let all = state.shortcuts_sheet_groups();
        assert!(!all.is_empty());
        state.handle_key(KeyInput::Tab);
        assert_eq!(state.shortcuts_sheet_state().category, 1);
        let filtered = state.shortcuts_sheet_groups();
        assert!(filtered.len() <= 1);
        state.handle_key(KeyInput::Text("zzz-no-shortcut".into()));
        assert!(state.shortcuts_sheet_groups().is_empty());
        state.handle_key(KeyInput::Escape);
        assert!(!state.shortcuts_sheet_open());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn shortcut_sheet_toggles_with_mod_slash_and_other_modals_close_it() {
        let dir = temp_dir("overlay-sheet-toggle");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        let chord = Chord {
            key: ChordKey::Char('/'),
            mods: lumen_input::ChordMods {
                shift: false,
                alt: false,
                cmd: true,
            },
        };
        state.handle_chord(chord);
        assert!(state.shortcuts_sheet_open());
        state.handle_chord(chord);
        assert!(!state.shortcuts_sheet_open());
        state.open_shortcuts_sheet();
        state.open_feature_wall();
        assert!(!state.shortcuts_sheet_open());
        assert!(state.feature_wall_open());
        let _ = fs::remove_dir_all(&dir);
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
        let count = state.sessions.len();
        state.open_confirm_delete_session(0);
        let confirm = state.confirm_state().expect("confirm open");
        assert!(confirm.destructive);
        assert_eq!(confirm.focus, ConfirmFocus::Cancel);
        state.handle_key(KeyInput::Enter);
        assert!(state.confirm_state().is_none());
        assert_eq!(state.sessions.len(), count, "Cancel kept the session");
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

    #[test]
    fn large_paste_opens_card_and_inserts_or_saves() {
        let dir = temp_dir("overlay-paste");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        assert!(!state.handle_large_paste("short"));
        let text = "x".repeat(LARGE_PASTE_CHARS + 10);
        assert!(state.handle_large_paste(&text));
        assert!(state.large_paste_open());
        assert_eq!(state.draft, "");
        state.handle_key(KeyInput::Enter);
        assert!(!state.large_paste_open());
        assert_eq!(state.draft, text);

        assert!(state.handle_large_paste(&text));
        state.handle_key(KeyInput::Tab);
        state.handle_key(KeyInput::Enter);
        assert!(!state.large_paste_open());
        assert!(state.draft.contains("paste-"));
        let pastes = dir.join("pastes");
        assert!(
            fs::read_dir(&pastes)
                .map(|mut entries| entries.next().is_some())
                .unwrap_or(false)
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn feature_wall_steps_persist_visited_and_seen() {
        let dir = temp_dir("overlay-feature-wall");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.open_feature_wall();
        assert_eq!(state.feature_wall_state().step, FeatureStep::Workspaces);
        state.handle_key(KeyInput::Right);
        assert_eq!(state.feature_wall_state().step, FeatureStep::Tasks);
        assert!(state.feature_wall_state().visited[1]);
        state.handle_key(KeyInput::Text("4".into()));
        assert_eq!(state.feature_wall_state().step, FeatureStep::Workbench);
        state.handle_key(KeyInput::Left);
        assert_eq!(state.feature_wall_state().step, FeatureStep::Agents);
        state.handle_key(KeyInput::Escape);
        assert!(!state.feature_wall_open());
        assert!(state.feature_wall_seen());
        let reloaded = State::new_with_data_dir(dir.to_path_buf());
        assert!(reloaded.feature_wall_seen());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn whats_new_and_update_dismissals_persist() {
        let dir = temp_dir("overlay-notes");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        assert!(!state.whats_new_open());
        state.open_whats_new();
        assert!(state.whats_new_open());
        state.handle_key(KeyInput::Escape);
        assert!(!state.whats_new_open());
        assert_eq!(
            state.whats_new_seen_version(),
            crate::updates::current_version()
        );
        state.open_update_dialog();
        assert!(state.update_dialog_open());
        state.handle_key(KeyInput::Escape);
        assert!(!state.update_dialog_open());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hovering_a_submenu_trigger_opens_it_and_hovering_a_plain_row_closes_it() {
        let dir = temp_dir("overlay-menu-hover");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.handle_context(100.0, 100.0, Some("file.src/main.rs".into()));
        let rows = state.context_menu_entries("file.src/main.rs");
        let trigger = rows
            .iter()
            .position(|row| !row.submenu.is_empty())
            .expect("file menu has an Open In submenu");
        let plain = rows
            .iter()
            .position(|row| row.submenu.is_empty())
            .expect("file menu has a plain row");
        state.menu_pointer_over(Some(&format!("context.item.{trigger}")));
        assert_eq!(state.input().context_menu_cursor.depth(), 2);
        state.menu_pointer_over(Some(&format!("context.item.{plain}")));
        assert_eq!(state.input().context_menu_cursor.depth(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn toast_hover_pauses_countdown_and_swipe_dismisses() {
        let dir = temp_dir("overlay-toast-swipe");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        let id = state.push_toast(crate::notify::ToastKind::Turn, "Done", "body", "", None);
        state.set_hover(Some(format!("toast.card.{id}")));
        assert!(state.tick_toasts());
        let toast = state
            .toasts()
            .iter()
            .find(|toast| toast.id == id)
            .expect("toast");
        assert!(toast.expires_at.is_none(), "hover paused the countdown");
        assert!(toast.paused_remaining.is_some());
        state.set_hover(None);
        assert!(state.tick_toasts());
        let toast = state
            .toasts()
            .iter()
            .find(|toast| toast.id == id)
            .expect("toast");
        assert!(toast.expires_at.is_some());
        assert!(toast.paused_remaining.is_none());
        let key = format!("toast.card.{id}");
        state.toast_pointer_down(Some(&key), 100.0);
        assert!(state.toast_pointer_move(190.0));
        assert!(state.toast_pointer_up());
        assert!(state.toasts().iter().all(|toast| toast.id != id));
        // A short drag keeps the card.
        let id = state.push_toast(crate::notify::ToastKind::Turn, "Done", "body", "", None);
        let key = format!("toast.card.{id}");
        state.toast_pointer_down(Some(&key), 100.0);
        assert!(state.toast_pointer_move(120.0));
        assert!(!state.toast_pointer_up());
        assert!(state.toasts().iter().any(|toast| toast.id == id));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ledger_dialogs_close_other_overlays() {
        let dir = temp_dir("overlay-modal");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.open_about_dialog();
        state.open_whats_new();
        assert!(!state.about_dialog_open());
        assert!(state.whats_new_open());
        state.open_shortcuts_sheet();
        assert!(!state.whats_new_open());
        state.open_shortcuts_sheet();
        assert!(state.shortcuts_sheet_open());
        let _ = fs::remove_dir_all(&dir);
    }
}
