//! Keys no popup, editor or terminal claimed: the composer, session search, tab shortcuts,
//! scrolling and the Escape chain.

use lumen_core::dock::PRIMARY_GROUP;
use lumen_input::KeyInput;

use crate::State;
use crate::status::StatusMessage;
use crate::tabs::tab_id_from_kind;
use crate::types::{CenterTab, FocusArea};
use crate::util::pop_grapheme;

/// What Escape closes or stops, first match wins (listed in precedence order). Menus, pickers,
/// the file editor and a live terminal take Escape before this chain is consulted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EscapeTarget {
    Dictation,
    WorkerSheet,
    Browser,
    ChatSelection,
    Settings,
    Page,
    TerminalTab,
    TerminalFocus,
    Search,
    Viewer,
    FileJob,
    StopRun,
    ClearFilter,
    Nothing,
}

impl State {
    pub(super) fn workspace_key(&mut self, key: KeyInput) {
        if !matches!(
            key,
            KeyInput::NextTab | KeyInput::PreviousTab | KeyInput::BackTab
        ) {
            self.dismiss_tab_switcher();
        }
        // The image lightbox covers the window: Esc closes it, arrows step.
        if self.lightbox_key(&key) {
            return;
        }
        // The chat find bar owns every key while it is open (Esc closes it).
        if self.chat_find_key(&key) {
            return;
        }
        // A focused file viewer scrolls by whole rows.
        if self.viewer_key_scroll(&key) {
            return;
        }
        // The slash suggestion popover takes navigation and accept keys before the composer.
        if !self.chats.searching && self.slash_popup_key(&key) {
            return;
        }
        if !self.chats.searching && self.mention_popup_key(&key) {
            return;
        }
        match key {
            KeyInput::Text(text) => self.text_key(&text),
            KeyInput::Preedit(text) => {
                if self.chats.searching {
                    self.chats.search_preedit = text;
                } else {
                    self.composer.preedit = text;
                }
            }
            KeyInput::Backspace => self.backspace_key(),
            KeyInput::Delete => self.delete_key(),
            KeyInput::Newline => {
                if !self.chats.searching {
                    self.set_focus(FocusArea::Chat);
                    self.insert_draft("\n");
                }
            }
            KeyInput::CommandPalette => self.set_picker(crate::types::PickerKind::Commands),
            KeyInput::CloseTab => self.close_tab_key(),
            KeyInput::PreviousTab | KeyInput::BackTab => self.cycle_focused_tab(-1),
            KeyInput::NextTab => self.cycle_focused_tab(1),
            KeyInput::OpenSettings => self.show_settings(),
            KeyInput::QuickOpen => self.open_quick_picker(),
            KeyInput::JumpPalette => self.open_jump_picker(),
            KeyInput::NewSession => self.new_session(),
            KeyInput::ToggleSidebar => self.toggle_sidebar(),
            KeyInput::ToggleInspector => self.toggle_inspector(),
            KeyInput::Stop => self.stop(),
            KeyInput::Enter => self.enter_key(),
            KeyInput::Escape => self.escape_key(),
            KeyInput::Up | KeyInput::Down => {
                if self.composer_has_arrows() {
                    self.composer_key(&key);
                } else {
                    self.scroll_active(if key == KeyInput::Up { 70.0 } else { -70.0 });
                }
            }
            KeyInput::PageUp => {
                if !self.page_approval_card(false) {
                    self.scroll_active(320.0);
                }
            }
            KeyInput::PageDown => {
                if !self.page_approval_card(true) {
                    self.scroll_active(-320.0);
                }
            }
            KeyInput::Copy => self.copy_key(),
            KeyInput::Left | KeyInput::Right | KeyInput::Home | KeyInput::End => {
                if !self.chats.searching {
                    self.composer_key(&key);
                }
            }
            KeyInput::Cut => {
                if self.composer_has_arrows() {
                    self.composer_key(&key);
                } else {
                    self.status =
                        StatusMessage::info(crate::i18n::tr("state.msg.select_text_to_cut"));
                }
            }
            KeyInput::Undo => self.undo_key(),
            KeyInput::Redo => self.redo_key(),
            KeyInput::SelectAll => {
                if self.composer_has_arrows() {
                    self.composer_key(&key);
                } else {
                    self.status = StatusMessage::info(crate::i18n::tr(
                        "state.msg.select_all_is_available_in_the_composer_and_the_file_editor",
                    ));
                }
            }
            KeyInput::Tab => self.cycle_mode(),
            KeyInput::Paste => self.paste_clipboard_image(),
            // Hold keys are handled before this layer (see `dictation_hold_key`).
            KeyInput::HoldPressed(_) | KeyInput::HoldReleased => {}
        }
    }

    fn text_key(&mut self, text: &str) {
        self.composer.preedit.clear();
        self.chats.search_preedit.clear();
        if self.chats.searching {
            self.chats.search.push_str(text);
        } else {
            self.set_focus(FocusArea::Chat);
            self.set_focused_group(PRIMARY_GROUP);
            // A very long paste is reviewed first, then inserted or saved as a file.
            if self.handle_large_paste(text) {
                return;
            }
            // A pasted path (or file URL) to an image attaches it instead of inserting the path.
            if text.chars().count() > 1 {
                let candidate = text
                    .trim()
                    .strip_prefix("file://")
                    .map_or(text.trim(), crate::util::local_url_path);
                if self.paste_image_path(candidate) {
                    return;
                }
            }
            self.insert_draft(text);
        }
    }

    fn backspace_key(&mut self) {
        if self.chats.searching {
            if !self.chats.search_preedit.is_empty() {
                self.chats.search_preedit.clear();
            } else {
                pop_grapheme(&mut self.chats.search);
            }
        } else if !self.composer.preedit.is_empty() {
            self.composer.preedit.clear();
        } else {
            self.set_focus(FocusArea::Chat);
            self.set_focused_group(PRIMARY_GROUP);
            self.backspace_draft();
        }
    }

    fn delete_key(&mut self) {
        if self.chats.searching {
            self.chats.search_preedit.clear();
        } else if !self.composer.preedit.is_empty() {
            self.composer.preedit.clear();
        } else {
            self.set_focus(FocusArea::Chat);
            self.set_focused_group(PRIMARY_GROUP);
            self.delete_draft();
        }
    }

    /// Cmd/Ctrl+W: close the active tab of the focused pane.
    fn close_tab_key(&mut self) {
        // A page covers the tab strip: the close chord closes what is on screen.
        if self.page().is_some() {
            self.close_page();
            return;
        }
        let group = self.focused_dock_group();
        if group == PRIMARY_GROUP {
            let id = tab_id_from_kind(&self.tabs().active);
            self.close_tab(&id);
        } else if let Some(kind) = self
            .dock()
            .group(group)
            .filter(|model| model.tabs.contains(&model.active))
            .map(|model| model.active.clone())
        {
            self.close_group_tab(group, &kind);
        }
    }

    fn cycle_focused_tab(&mut self, step: i32) {
        let group = self.focused_dock_group();
        // A page covers the split panes: leave it rather than cycle a pane nobody can see.
        if group != PRIMARY_GROUP && self.page().is_some() {
            self.close_page();
            return;
        }
        if group == PRIMARY_GROUP {
            if self.viewer_in_inspector() && self.focus() == FocusArea::Viewer {
                self.cycle_editor_tab(step);
            } else {
                self.cycle_tab(step);
            }
        } else {
            self.cycle_group_tab(group, step);
        }
    }

    fn enter_key(&mut self) {
        if !self.composer.preedit.is_empty() || !self.chats.search_preedit.is_empty() {
            return;
        }
        if self.chats.searching {
            self.chats.searching = false;
        } else {
            self.submit_from_composer();
        }
    }

    pub(crate) fn escape_target(&self) -> EscapeTarget {
        if self.dictation_phase() != crate::DictationPhase::Idle {
            EscapeTarget::Dictation
        } else if self.fleet.worker_sheet.is_some() {
            EscapeTarget::WorkerSheet
        } else if self.browser_has_focus() {
            EscapeTarget::Browser
        } else if self.has_chat_selection() {
            EscapeTarget::ChatSelection
        } else if self.center_tab() == CenterTab::Settings {
            EscapeTarget::Settings
        } else if matches!(self.center_tab(), CenterTab::Inbox | CenterTab::Tasks) {
            EscapeTarget::Page
        } else if self.center_tab() == CenterTab::Terminal && !self.viewer_pane_focused() {
            EscapeTarget::TerminalTab
        } else if self.focus() == FocusArea::Terminal || self.viewer_pane_focused() {
            EscapeTarget::TerminalFocus
        } else if self.chats.searching {
            EscapeTarget::Search
        } else if self.viewer_in_inspector() {
            EscapeTarget::Viewer
        } else if !self.files.file_jobs.is_empty() {
            EscapeTarget::FileJob
        } else if self.turn_is_here() || self.active_agents() > 0 {
            EscapeTarget::StopRun
        } else if !self.chats.search.is_empty() {
            // Enter left the filter applied; Esc drops it.
            EscapeTarget::ClearFilter
        } else {
            EscapeTarget::Nothing
        }
    }

    fn escape_key(&mut self) {
        // The "Ask each time" link dialog sits over everything; Escape declines it.
        if self.browser_link_ask_cancel() {
            return;
        }
        // An active IME composition is cancelled before the Escape chain runs.
        if !self.chats.search_preedit.is_empty() {
            self.chats.search_preedit.clear();
            return;
        }
        if !self.composer.preedit.is_empty() {
            self.composer.preedit.clear();
            return;
        }
        // Words typed on an approval card go first; on an empty line Escape reaches the stop.
        if self.approval_reply_focused_with_words() {
            self.clear_approval_reply_focused();
            return;
        }
        // A floating terminal without a live shell closes first; a live shell already took
        // Escape in `terminal_key` and sends it to the program.
        if self.floating_terminal_open() && !self.terminal_input_active() {
            self.close_floating_terminal();
            return;
        }
        let target = self.escape_target();
        // The narrow-window drawer covers the chat, so it closes before Escape stops a run.
        if self.layout_widths().inspector_overlay
            && matches!(
                target,
                EscapeTarget::StopRun | EscapeTarget::ClearFilter | EscapeTarget::Nothing
            )
        {
            self.toggle_inspector();
            return;
        }
        match target {
            EscapeTarget::Dictation => self.cancel_dictation(),
            EscapeTarget::WorkerSheet => self.close_worker_sheet(),
            EscapeTarget::Browser => self.browser_escape(),
            EscapeTarget::ChatSelection => self.clear_chat_selection(),
            EscapeTarget::Settings => {
                if self.settings_ui().open_select().is_some() {
                    self.settings_close_select();
                } else if self.settings_ui().nav_open() {
                    self.settings_toggle_nav();
                } else {
                    self.close_settings();
                }
            }
            EscapeTarget::Page => {
                self.close_page();
            }
            EscapeTarget::TerminalTab => self.select_center_chat(),
            EscapeTarget::TerminalFocus => {
                self.set_focus(FocusArea::Chat);
                self.set_focused_group(PRIMARY_GROUP);
            }
            EscapeTarget::Search => {
                self.chats.searching = false;
                self.chats.search.clear();
                self.chats.search_preedit.clear();
            }
            EscapeTarget::Viewer => self.close_viewer(),
            EscapeTarget::FileJob => {
                self.cancel_file_jobs();
            }
            EscapeTarget::StopRun => self.stop(),
            EscapeTarget::ClearFilter => self.chats.search.clear(),
            EscapeTarget::Nothing => self.composer.preedit.clear(),
        }
    }

    fn copy_key(&mut self) {
        if self.preview_selection_path().is_some() {
            self.copy_chat_selection();
        } else if self.focus() == FocusArea::Viewer && self.preview.viewer.is_some() {
            let content = self.viewer_content();
            self.status = StatusMessage::from(if self.clipboard_set(&content) {
                crate::i18n::tr("state.msg.copied_file")
            } else {
                crate::status::copy_failed().to_owned()
            });
        } else if !self.composer_copy_selection() {
            self.copy_last();
        }
    }

    fn undo_key(&mut self) {
        // A just-deleted session comes first, unless the composer holds text being edited.
        if self.composer.draft.is_empty() && self.undo_session_delete() {
            return;
        }
        if self.focus() == FocusArea::Chat
            && self.center_tab() == CenterTab::Chat
            && !self.chats.searching
        {
            self.draft_undo_action();
        } else if self.focus() == FocusArea::Viewer {
            self.status = StatusMessage::info(crate::i18n::tr(
                "state.msg.enter_edit_mode_to_undo_file_edits",
            ));
        } else {
            self.status = StatusMessage::info(crate::status::nothing_to_undo());
        }
    }

    fn redo_key(&mut self) {
        if self.focus() == FocusArea::Chat
            && self.center_tab() == CenterTab::Chat
            && !self.chats.searching
        {
            self.draft_redo_action();
        } else {
            self.status = StatusMessage::info(crate::status::nothing_to_redo());
        }
    }
}
