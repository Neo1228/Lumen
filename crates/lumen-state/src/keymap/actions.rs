//! Running keymap actions: chord dispatch from `handle_chord`, shortcut recording and the state
//! the new shortcuts need (closed-tab stack, tab move/rename, UI zoom).

use lumen_core::tabs::TabKind;
use lumen_input::{Chord, HoldChord, KeyInput};

use crate::State;
use crate::composer_field::TextTarget;
use crate::status::StatusMessage;
use crate::types::{CenterTab, FocusArea, PickerKind};

use lumen_keymap::Resolved;

use super::{ZOOM_MAX, ZOOM_MIN, ZOOM_STEP};

/// Closed tabs remembered for `Mod+Shift+T`.
const CLOSED_TABS_MAX: usize = 20;

impl State {
    // ---- chord dispatch ----

    /// Keymap actions that run before the focused text target reads the chord.
    pub(crate) fn keymap_before(&mut self, chord: Chord, target: TextTarget) -> bool {
        if self.palette.picker != PickerKind::None {
            return false;
        }
        let hit = self
            .app
            .keys
            .map
            .resolve_where(chord, |scope| self.keymap_scope_active(scope));
        let Some(hit) = hit else {
            // A chord a row of another surface owns stays that surface's (and the text field's).
            if self.app.keys.map.resolve(chord).is_some() {
                return false;
            }
            // Built-in chords win; a chord nothing binds may belong to an active plugin.
            if chord.mods.cmd && self.app.keys.map.is_vacated_default(chord) {
                return true;
            }
            return self.plugin_chord(chord);
        };
        // Option/Alt chords without Command are editing keys for a program, the file editor
        // and a composer holding text; the keymap only gets them when the target passes.
        let editing = match target {
            TextTarget::Terminal | TextTarget::Editor => true,
            TextTarget::Composer => !self.composer.draft.is_empty(),
            _ => false,
        };
        if hit.def.after_target || (!chord.mods.cmd && editing) {
            return false;
        }
        self.run_action(hit);
        true
    }

    /// Keymap actions the focused text target did not take.
    pub(crate) fn keymap_after(&mut self, chord: Chord) -> bool {
        if self.palette.picker != PickerKind::None {
            return false;
        }
        match self
            .app
            .keys
            .map
            .resolve_where(chord, |scope| self.keymap_scope_active(scope))
        {
            Some(hit) => {
                self.run_action(hit);
                true
            }
            None => false,
        }
    }

    /// Whether an action scoped to one surface can fire with the current focus.
    /// SetPanesC43: browser, editor and settings actions do not steal chords elsewhere.
    fn keymap_scope_active(&self, scope: lumen_keymap::table::Scope) -> bool {
        match scope {
            lumen_keymap::table::Scope::Global => true,
            lumen_keymap::table::Scope::Editor => self.focus() == FocusArea::Viewer,
            lumen_keymap::table::Scope::Browser => self.browser_has_focus(),
            lumen_keymap::table::Scope::Settings => self.center_tab() == CenterTab::Settings,
            lumen_keymap::table::Scope::Explorer => {
                self.focus() == FocusArea::Files
                    && self.layout.inspector_open
                    && !self.files_text_input_active()
            }
            lumen_keymap::table::Scope::Diff => self.diff_has_focus() && self.scm.diff.is_some(),
            lumen_keymap::table::Scope::Bots => {
                self.center_tab() == CenterTab::Settings
                    && self.app.settings_ui.pane() == crate::SettingsPane::Bots
            }
            lumen_keymap::table::Scope::Tabs => self.focus() != FocusArea::Viewer,
            lumen_keymap::table::Scope::Approval => {
                self.focus() == FocusArea::Chat
                    && self.center_tab() == CenterTab::Chat
                    && self.composer.draft.is_empty()
                    && !self.visible_approvals().is_empty()
            }
        }
    }

    /// Ctrl+Shift+`ch` while a live terminal has the keyboard on Windows/Linux, where Ctrl+key
    /// belongs to the shell: only the Shift layer can reach the keymap.
    pub(crate) fn keymap_terminal_chord(&mut self, ch: char) -> bool {
        if cfg!(target_os = "macos") || self.palette.picker != PickerKind::None {
            return false;
        }
        let chord = Chord {
            key: lumen_input::ChordKey::Char(ch),
            mods: lumen_input::ChordMods {
                shift: true,
                alt: false,
                cmd: true,
            },
        };
        match self.app.keys.map.resolve(chord) {
            Some(hit) => {
                self.run_action(hit);
                true
            }
            None => false,
        }
    }

    fn run_action(&mut self, hit: Resolved) {
        let digit = hit.digit.map_or(0, usize::from);
        match hit.def.id {
            "tab.selectByIndex" => self.select_tab_number(digit),
            "workspace.selectByIndex" => self.select_session_number(digit),
            id => self.run_keymap_action_id(id),
        }
    }

    /// Run a keymap action by its table id, the same path chords and the menu bar use.
    pub(crate) fn run_keymap_action_id(&mut self, id: &str) {
        match id {
            "app.settings" => self.handle_key(KeyInput::OpenSettings),
            "palette.commands" => self.handle_key(KeyInput::CommandPalette),
            "palette.quickOpen" => self.handle_key(KeyInput::QuickOpen),
            "palette.jump" => self.handle_key(KeyInput::JumpPalette),
            "session.new" => self.handle_key(KeyInput::NewSession),
            "project.openFolder" => self.open_folder_dialog(),
            "window.new" => self.new_window(),
            "sidebar.toggle" => self.handle_key(KeyInput::ToggleSidebar),
            "inspector.toggle" => self.handle_key(KeyInput::ToggleInspector),
            "run.stop" => self.handle_key(KeyInput::Stop),
            "tab.close" => {
                if self.viewer_in_inspector() && self.focus() == FocusArea::Viewer {
                    self.close_active_editor_tab();
                } else {
                    self.handle_key(KeyInput::CloseTab);
                }
            }
            "tab.next" => self.handle_key(KeyInput::NextTab),
            "tab.previous" => self.handle_key(KeyInput::PreviousTab),
            "zoom.in" => self.zoom_focused_surface(1),
            "zoom.out" => self.zoom_focused_surface(-1),
            "zoom.reset" => self.zoom_focused_surface(0),
            "tab.newTerminal" => self.new_terminal_tab(),
            "tab.reopenClosed" => self.reopen_closed_tab(),
            "tab.rename" => self.rename_active_tab(),
            "tab.togglePin" => self.toggle_pin_active_tab(),
            "tab.moveLeft" => self.move_active_tab(-1),
            "tab.moveRight" => self.move_active_tab(1),
            "workspace.previous" => self.step_session(-1),
            "workspace.next" => self.step_session(1),
            "history.back" => self.go_back(),
            "history.forward" => self.go_forward(),
            "sidebar.search.toggle" => self.toggle_search_panel(),
            "sidebar.sourceControl.toggle" => self.toggle_source_control(),
            "find" => self.find_in_view(),
            "chat.previousMessage" => self.step_chat_message(-1),
            "chat.nextMessage" => self.step_chat_message(1),
            "chat.dictation" => self.toggle_dictation(),
            "terminal.splitRight" => self.execute_palette_command("split_terminal"),
            "terminal.splitDown" => self.execute_palette_command("split_vertical"),
            "editor.gotoSymbol" => self.open_go_to_symbol(),
            "editor.split" => self.toggle_split_editor(),
            // SetPanesC43: reference actions mapped to existing features.
            "worktree.navigateUp" => self.step_session(-1),
            "worktree.navigateDown" => self.step_session(1),
            "workspace.openBoard" => self.open_board(),
            "view.tasks" => self.open_tasks(),
            "view.plugins" => self.show_settings_pane(crate::SettingsPane::Plugins),
            "sidebar.explorer.toggle" => self.show_files(),
            "sidebar.ports.toggle" => self.toggle_ports_panel(),
            // The reference's collapse-all: fold every project group, or unfold them all.
            "sidebar.projects.toggleCollapse" => self.toggle_all_workspace_groups(),
            "terminal.toggleNativeChat" => self.toggle_terminal(),
            "tab.closeAll" => {
                let group = self.focused_dock_group();
                self.close_all_tabs(group);
            }
            "tab.nextSameType" => self.cycle_tab_same_type(1),
            "tab.previousSameType" => self.cycle_tab_same_type(-1),
            "tab.nextTerminal" => self.cycle_tab_kind(TabKind::Terminal, 1),
            "tab.previousTerminal" => self.cycle_tab_kind(TabKind::Terminal, -1),
            "tab.previousRecent" => self.cycle_tab(-1),
            "tab.openQuickCommandsMenu" => self.open_quick_menu(),
            "browser.showHistory" => self.browser_history_open(),
            "browser.hardReload" => {
                if self.preview.browser_ui.open {
                    self.browser_reload();
                }
            }
            "editor.markdownPreview" => self.toggle_viewer_preview(),
            "terminal.clear" => self.terminal_clear(),
            "terminal.equalizePaneSizes" => self.equalize_pane_sizes(),
            "terminal.expandPane" => self.toggle_expand_pane(),
            "terminal.copySessionId" => {
                if let Some(id) = self.active_session().map(|session| session.id.clone()) {
                    self.copy_text(&id, "session id");
                }
            }
            "terminal.clearPaneTitle" => self.terminal_set_title(""),
            "dashboard.toggle" => {
                if self.page() == Some(crate::PageKind::Dashboard) {
                    self.close_page();
                } else {
                    self.open_dashboard_page();
                }
            }
            "floatingTerminal.toggle" => self.toggle_floating_terminal(),
            "floatingWorkspace.maximize" => self.toggle_floating_terminal_maximized(),
            "floatingWorkspace.minimize" => self.close_floating_terminal(),
            "workspace.create" => self.open_new_workspace(),
            "workspace.delete" => self.delete_workspace_by_chord(),
            "workspace.rename" => {
                let path = self.ws.cwd.to_string_lossy().into_owned();
                self.rename_workspace_row(&path);
            }
            "tab.newBrowser" => self.browser_show_panel(),
            "fileExplorer.copyPath" | "fileExplorer.copyRelativePath" => {
                let paths = self.file_selected_paths().to_vec();
                if !paths.is_empty() {
                    self.copy_file_paths(&paths, id == "fileExplorer.copyRelativePath");
                }
            }
            "editor.toggleWordWrap" => {
                let on = !self.app.settings_ui.prefs.word_wrap;
                self.set_word_wrap(on);
            }
            "browser.back" => self.browser_back(),
            "browser.forward" => self.browser_forward(),
            "browser.reload" => self.browser_reload(),
            "browser.find" => self.browser_find_open(),
            "settings.search" => self.settings_focus_field(crate::SettingsField::Search),
            other => {
                if let Some(run) = added_runner(other) {
                    run(self);
                } else {
                    self.run_surface_action(other);
                }
            }
        }
    }

    // ---- zoom ----

    /// The UI zoom factor the window multiplies into its display scale.
    pub fn ui_zoom(&self) -> f32 {
        self.app.keys.zoom
    }

    /// Zoom belongs to the focused surface: a browser page, a live terminal, the file editor,
    /// otherwise the whole UI. `dir` is `1` in, `-1` out, `0` reset.
    pub(crate) fn zoom_focused_surface(&mut self, dir: i32) {
        if self.browser_page_focused() {
            self.browser_zoom_step(dir * 10);
        } else if self.terminal_input_active() {
            self.zoom_terminal_pane(dir);
        } else if self.focus() == FocusArea::Viewer && self.viewer_in_inspector() {
            if dir == 0 {
                self.set_editor_font_size(crate::EDITOR_FONT_DEFAULT);
            } else {
                self.step_editor_font_size(dir as f32);
            }
        } else if dir == 0 {
            self.set_zoom(1.0);
        } else {
            self.zoom_by(ZOOM_STEP * dir as f32);
        }
    }

    pub(crate) fn zoom_by(&mut self, delta: f32) {
        self.set_zoom(self.app.keys.zoom + delta);
    }

    pub(crate) fn set_zoom(&mut self, zoom: f32) {
        // Round to the step so repeated presses return to exactly 1.0.
        let zoom = (zoom / ZOOM_STEP).round() * ZOOM_STEP;
        self.app.keys.zoom = zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        self.status = StatusMessage::info(lumen_i18n::tr_args(
            "state.msg.zoom_arg0",
            &[(
                "arg0",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(
                    &((self.app.keys.zoom * 100.0).round()),
                )),
            )],
        ));
        self.save();
    }

    // ---- tabs ----

    /// Remember a closed tab so `Mod+Shift+T` can bring it back.
    pub(crate) fn note_tab_closed(&mut self, kind: TabKind) {
        self.app.keys.closed_tabs.retain(|tab| *tab != kind);
        self.app.keys.closed_tabs.push(kind);
        if self.app.keys.closed_tabs.len() > CLOSED_TABS_MAX {
            self.app.keys.closed_tabs.remove(0);
        }
    }

    /// Reopen the most recently closed tab that can still open.
    pub fn reopen_closed_tab(&mut self) {
        if self.reopen_closed_buffer() {
            return;
        }
        while let Some(kind) = self.app.keys.closed_tabs.pop() {
            let gone = match &kind {
                TabKind::Session(id) => {
                    !self.chats.sessions.iter().any(|session| &session.id == id)
                }
                _ => false,
            };
            if gone || self.layout.bench.contains(&kind) {
                continue;
            }
            self.select_tab_kind(kind);
            return;
        }
        self.status = StatusMessage::info(lumen_i18n::tr("state.msg.no_closed_tab_to_reopen"));
    }

    pub fn can_reopen_closed_tab(&self) -> bool {
        self.app.keys.closed_tabs.iter().any(|kind| match kind {
            TabKind::Session(id) => {
                self.chats.sessions.iter().any(|session| &session.id == id)
                    && !self.layout.bench.contains(kind)
            }
            _ => !self.layout.bench.contains(kind),
        })
    }

    fn new_terminal_tab(&mut self) {
        if self.center_tab() != CenterTab::Terminal {
            self.open_terminal();
        }
        self.set_focus(FocusArea::Terminal);
        self.save();
    }

    /// Move the active tab of the focused pane one place left (`-1`) or right (`1`).
    pub fn move_active_tab(&mut self, delta: i32) {
        let group = self.focused_dock_group();
        let Some(model) = self.layout.bench.group(group) else {
            return;
        };
        let Some(from) = model.tabs.iter().position(|tab| *tab == model.active) else {
            return;
        };
        let last = model.tabs.len().saturating_sub(1);
        let to = if delta < 0 {
            from.saturating_sub(1)
        } else {
            (from + 1).min(last)
        };
        if self.layout.bench.reorder(group, from, to) {
            self.save();
        }
    }

    /// Rename the active session tab: the composer takes `/rename <title>` ready to edit.
    pub fn rename_active_tab(&mut self) {
        let group = self.focused_dock_group();
        let focused = self
            .layout
            .bench
            .group(group)
            .map(|model| model.active.clone());
        if let Some(kind) = focused.filter(|kind| !matches!(kind, TabKind::Session(_))) {
            self.rename_tab(group, &kind);
            return;
        }
        let TabKind::Session(_) = self.layout.bench.center() else {
            self.status =
                StatusMessage::info(lumen_i18n::tr("state.msg.only_session_tabs_can_be_renamed"));
            return;
        };
        let Some(title) = self.active_session().map(|session| session.title.clone()) else {
            return;
        };
        self.set_focus(FocusArea::Chat);
        self.set_focused_group(lumen_core::dock::PRIMARY_GROUP);
        let text = format!("/rename {title}");
        self.edit_draft(|field| field.replace_all(&text));
        self.status =
            StatusMessage::info(lumen_i18n::tr("state.msg.edit_the_title_and_press_enter"));
    }

    /// Pin or unpin the active editor tab when the viewer has focus, else the active strip tab.
    fn toggle_pin_active_tab(&mut self) {
        if self.viewer_in_inspector() && self.focus() == FocusArea::Viewer {
            if let Some(index) = self.active_editor_tab_index() {
                self.toggle_pin_editor_tab(index);
            }
            return;
        }
        let group = self.focused_dock_group();
        let kind = self
            .layout
            .bench
            .group(group)
            .map(|model| model.active.clone());
        if let Some(kind) = kind {
            self.toggle_pin_tab(group, &kind);
        }
    }

    /// Show tab number `number` (1 to 9) of the focused pane; with the viewer focused the
    /// numbers pick editor buffers instead.
    fn select_tab_number(&mut self, number: usize) {
        if number >= 1 && self.viewer_in_inspector() && self.focus() == FocusArea::Viewer {
            let tabs = self.editor_tabs();
            if let Some(tab) = tabs.get(number - 1) {
                let index = tab.index;
                self.switch_editor_tab(index);
                return;
            }
        }
        let group = self.focused_dock_group();
        let Some(kind) = self
            .layout
            .bench
            .group(group)
            .and_then(|model| model.tabs.get(number.saturating_sub(1)))
            .cloned()
        else {
            return;
        };
        if group == lumen_core::dock::PRIMARY_GROUP {
            self.select_tab_kind(kind);
        } else {
            self.select_group_tab(group, &kind);
        }
    }

    // ---- sessions ----

    fn select_session_number(&mut self, number: usize) {
        if number >= 1 && number <= self.chats.sessions.len() {
            self.select_session(number - 1);
            self.save();
        }
    }

    fn step_session(&mut self, delta: i32) {
        let len = self.chats.sessions.len();
        if len < 2 {
            return;
        }
        let next = (self.chats.active as i64 + i64::from(delta)).rem_euclid(len as i64) as usize;
        self.select_session(next);
        self.save();
    }

    /// `Mod+F`: the session search field (the editor and terminal own their own find bars).
    pub(super) fn find_in_view(&mut self) {
        match self.focused_view() {
            CenterTab::Settings => {
                self.settings_focus_field(crate::SettingsField::Search);
            }
            CenterTab::Chat => self.open_chat_find(),
            CenterTab::Tasks => {
                if self.forge_tasks().projects_tab {
                    self.projects_focus_filter();
                } else {
                    self.tasks_query_focus();
                }
            }
            _ => self.focus_search(),
        }
    }

    /// Cycle tabs of the focused strip that share the active tab's kind (all Session tabs count
    /// as one kind). SetPanesC43.
    pub(crate) fn cycle_tab_same_type(&mut self, delta: i32) {
        let Some(active) = self
            .layout
            .bench
            .group(self.focused_dock_group())
            .map(|model| model.active.clone())
        else {
            return;
        };
        self.cycle_tab_filtered(delta, |kind| same_tab_type(kind, &active));
    }

    /// Cycle tabs of the focused strip that match `kind` (terminal tabs). SetPanesC43.
    pub(crate) fn cycle_tab_kind(&mut self, kind: TabKind, delta: i32) {
        self.cycle_tab_filtered(delta, |tab| *tab == kind);
    }

    fn cycle_tab_filtered(&mut self, delta: i32, keep: impl Fn(&TabKind) -> bool) {
        let group = self.focused_dock_group();
        let Some(model) = self.layout.bench.group(group).cloned() else {
            return;
        };
        let matching: Vec<usize> = model
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, tab)| keep(tab))
            .map(|(index, _)| index)
            .collect();
        if matching.len() < 2 {
            return;
        }
        let Some(current) = matching
            .iter()
            .position(|index| model.tabs.get(*index) == Some(&model.active))
        else {
            return;
        };
        let next = (current as i32 + delta).rem_euclid(matching.len() as i32) as usize;
        let Some(kind) = model.tabs.get(matching[next]).cloned() else {
            return;
        };
        if group == lumen_core::dock::PRIMARY_GROUP {
            self.select_tab_kind(kind);
        } else {
            self.select_group_tab(group, &kind);
        }
    }

    // ---- recording ----

    pub(crate) fn keys_recording(&self) -> bool {
        self.app.keys.recording.is_some()
    }

    /// Wait for a chord to bind to `slot` of `action` (`slot == chord count` adds one).
    pub fn start_shortcut_recording(&mut self, action: &str, slot: usize) {
        if lumen_keymap::table::action(action)
            .is_none_or(|def| def.kind == lumen_keymap::table::Kind::Fixed)
        {
            return;
        }
        self.app.keys.recording = Some((action.to_owned(), slot));
        self.app.keys.clear_issue();
        self.palette.picker = PickerKind::None;
        self.status = StatusMessage::info(lumen_i18n::tr(
            "state.msg.press_the_new_shortcut_or_esc_to_cancel",
        ));
    }

    /// Scene: the New session row waiting for keys after a refused chord (Cmd+K is the palette's).
    pub(crate) fn scene_shortcut_recording(&mut self) {
        self.start_shortcut_recording("session.new", 0);
        self.record_chord(Chord {
            key: lumen_input::ChordKey::Char('k'),
            mods: lumen_input::ChordMods {
                shift: false,
                alt: false,
                cmd: true,
            },
        });
    }

    pub fn cancel_shortcut_recording(&mut self) {
        self.app.keys.clear_issue();
        if self.app.keys.recording.take().is_some() {
            self.status = StatusMessage::ready();
        }
    }

    /// While recording: take the chord. A refused chord keeps the recorder waiting.
    pub(crate) fn record_chord(&mut self, chord: Chord) -> bool {
        let Some((action, slot)) = self.app.keys.recording.clone() else {
            return false;
        };
        // The hold row records a press-and-release combination, not a chord.
        if lumen_keymap::table::is_hold_action(&action) {
            return true;
        }
        let chord = lumen_input::chord::normalize(chord);
        self.app.keys.clear_issue();
        if let Some(other) = self.app.keys.map.conflicting_def(&action, chord)
            && other.kind == lumen_keymap::table::Kind::Bindable
            && !lumen_keymap::table::is_hold_action(other.id)
            && !lumen_keymap::table::is_hold_action(&action)
        {
            self.app.keys.conflict = Some(super::PendingConflict {
                action,
                slot,
                chord,
                other,
            });
            return true;
        }
        match self.app.keys.map.bind(&action, slot, chord) {
            Ok(()) => {
                self.app.keys.recording = None;
                self.persist_keymap();
                self.status = StatusMessage::success(lumen_i18n::tr("state.msg.shortcut_saved"));
            }
            Err(why) => self.app.keys.error = Some((action, why)),
        }
        true
    }

    /// Settle a pending chord conflict: `swap` hands the old chord to the other action, else the
    /// other action loses the chord.
    pub fn resolve_shortcut_conflict(&mut self, swap: bool) {
        let Some(pending) = self.app.keys.conflict.take() else {
            return;
        };
        match self
            .app
            .keys
            .map
            .bind_taking(&pending.action, pending.slot, pending.chord, swap)
        {
            Ok(()) => {
                self.app.keys.recording = None;
                self.app.keys.clear_issue();
                self.persist_keymap();
                self.status = StatusMessage::success(lumen_i18n::tr("state.msg.shortcut_saved"));
            }
            Err(why) => self.app.keys.error = Some((pending.action, why)),
        }
    }

    /// Drop a pending conflict and keep listening for another chord.
    #[cfg(test)]
    pub fn dismiss_shortcut_conflict(&mut self) {
        self.app.keys.conflict = None;
    }

    /// Ask to reset every shortcut; nothing changes until [`State::reset_all_shortcuts`].
    pub fn ask_reset_all_shortcuts(&mut self) {
        self.app.keys.recording = None;
        self.app.keys.clear_issue();
        self.app.keys.confirm_reset_all = self.app.keys.map.any_modified();
    }

    pub fn cancel_reset_all_shortcuts(&mut self) {
        self.app.keys.confirm_reset_all = false;
    }

    /// While recording: take a hold combination for the hold-to-dictate row. Other rows ignore
    /// hold presses (their keys arrive through `record_chord`).
    pub(crate) fn record_hold_chord(&mut self, chord: HoldChord) -> bool {
        let Some((action, slot)) = self.app.keys.recording.clone() else {
            return false;
        };
        if !lumen_keymap::table::is_hold_action(&action) {
            return false;
        }
        match self.app.keys.map.bind_hold(&action, slot, chord) {
            Ok(()) => {
                self.app.keys.recording = None;
                self.app.keys.clear_issue();
                self.persist_keymap();
                self.status = StatusMessage::success(lumen_i18n::tr("state.msg.shortcut_saved"));
            }
            Err(why) => self.app.keys.error = Some((action, why)),
        }
        true
    }

    /// Keys that are not chords while recording: Escape cancels, the rest is swallowed.
    pub(crate) fn recording_key(&mut self, key: &KeyInput) -> bool {
        if self.app.keys.recording.is_none() {
            return false;
        }
        if *key == KeyInput::Escape {
            self.cancel_shortcut_recording();
        } else if let Some((action, _)) = self.app.keys.recording.clone() {
            // A key with no modifier held is not a shortcut: say so and keep listening.
            self.app.keys.clear_issue();
            self.app.keys.needs_modifier = Some(action);
        }
        true
    }

    pub fn remove_shortcut(&mut self, action: &str, slot: usize) {
        self.app.keys.recording = None;
        self.app.keys.map.unbind(action, slot);
        self.persist_keymap();
    }

    pub fn reset_shortcut(&mut self, action: &str) {
        self.app.keys.recording = None;
        self.app.keys.clear_issue();
        self.app.keys.map.reset(action);
        self.persist_keymap();
    }

    pub fn reset_all_shortcuts(&mut self) {
        self.app.keys.confirm_reset_all = false;
        self.app.keys.recording = None;
        self.app.keys.clear_issue();
        self.app.keys.map.reset_all();
        self.persist_keymap();
        self.status =
            StatusMessage::success(lumen_i18n::tr("state.msg.shortcuts_reset_to_defaults"));
    }

    /// Re-read `keybindings.json` (after the user edited it by hand).
    pub fn reload_shortcuts(&mut self) {
        self.app.keys.map = lumen_keymap::Keymap::load(&self.host.data_dir);
        self.app.keys.recording = None;
        self.app.keys.clear_issue();
        self.status = StatusMessage::info(lumen_i18n::tr("state.msg.shortcuts_reloaded"));
    }

    /// SetPanesC43: write every effective binding to `keybindings-export.json` in the data
    /// directory and copy its path to the clipboard.
    pub fn export_shortcuts(&mut self) {
        let path = self.host.data_dir.join(super::KEYBINDINGS_EXPORT_FILE);
        let text = self.app.keys.map.export_text();
        match lumen_core::fsutil::write_private(&path, text) {
            Ok(()) => {
                let shown = path.display().to_string();
                self.copy_text(&shown, "keybindings path");
            }
            Err(err) => {
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "state.msg.could_not_save_shortcuts_why",
                    &[(
                        "why",
                        lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err.to_string())),
                    )],
                ));
            }
        }
    }

    /// SetPanesC43: read bindings from another `keybindings.json` path and make them current.
    pub fn import_shortcuts(&mut self, path: &str) {
        let trimmed = path.trim();
        if trimmed.is_empty() {
            self.status =
                StatusMessage::error(lumen_i18n::tr("state.msg.keybindings_import_path_missing"));
            return;
        }
        self.app.keys.recording = None;
        self.app.keys.clear_issue();
        match self.app.keys.map.import_file(std::path::Path::new(trimmed)) {
            Ok(count) => {
                self.persist_keymap();
                self.status = StatusMessage::success(lumen_i18n::tr_args(
                    "a11y_i18n.plural.state.msg.imported_n_keybindings_from_path",
                    &[
                        ("n", lumen_i18n::Arg::Usize(count)),
                        (
                            "path",
                            lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&trimmed)),
                        ),
                    ],
                ));
            }
            Err(err) => {
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "state.msg.could_not_import_keybindings_err",
                    &[("err", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&err)))],
                ));
            }
        }
    }

    pub(super) fn persist_keymap(&mut self) {
        if let Err(why) = self.app.keys.map.save(&self.host.data_dir) {
            self.status = StatusMessage::error(lumen_i18n::tr_args(
                "state.msg.could_not_save_shortcuts_why",
                &[("why", lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&why)))],
            ));
        }
    }
}

/// Two tabs share a type: every session tab is one type, the rest compare equal. SetPanesC43.
fn same_tab_type(a: &TabKind, b: &TabKind) -> bool {
    matches!((a, b), (TabKind::Session(_), TabKind::Session(_))) || a == b
}

/// The runner of the table rows in `table::app::ADDED`.
fn added_runner(id: &str) -> Option<fn(&mut State)> {
    Some(match id {
        "sidebar_home.workspaceMenu" => |state: &mut State| state.open_active_workspace_menu(),
        "approval.approve" => |state: &mut State| state.decide_pending_approval(true),
        "approval.deny" => |state: &mut State| state.decide_pending_approval(false),
        "attention.next" => |state: &mut State| state.next_waiting_agent(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::added_runner;

    #[test]
    fn every_added_row_has_a_runner() {
        for def in lumen_keymap::table::app::ADDED {
            assert!(added_runner(def.id).is_some(), "{} has no runner", def.id);
        }
    }
}
