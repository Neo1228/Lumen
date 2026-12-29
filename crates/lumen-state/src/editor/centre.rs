//! Editor buffers, diffs and the browser as tabs of the centre pane.
//!
//! The buffer store (`editor/tabs.rs`) keeps every open file with its text, undo history and
//! scroll; the centre strip (`TabModel`) holds one `TabKind::Editor(path)` per buffer so files
//! sit next to chats and terminals in one strip, with the same pinning, ordering and closing.
//! The strip mirrors the store: opening, closing and pinning a buffer reaches the strip through
//! [`State::sync_centre_tabs`], and selecting a strip tab brings its buffer to the foreground.
//! With the "Open files in side panel" setting on, none of this applies and the inspector hosts
//! the viewer as before.

use lumen_core::tabs::TabKind;

use crate::State;
use crate::types::{CenterTab, FocusArea};

impl State {
    /// Files, previews and diffs open as centre tabs (the default); false keeps them in the
    /// inspector.
    pub fn editor_in_centre(&self) -> bool {
        !self.app.settings_ui.prefs.open_files_in_side_panel
    }

    /// The foreground buffer occupies the inspector (side-panel mode only).
    pub fn viewer_in_inspector(&self) -> bool {
        self.preview.viewer.is_some() && !self.editor_in_centre()
    }

    /// A workbench pane is showing the diff or conflict view.
    pub fn centre_diff_visible(&self) -> bool {
        !matches!(
            self.center_tab(),
            CenterTab::Settings | CenterTab::Inbox | CenterTab::Tasks
        ) && self.group_showing(&TabKind::Diff).is_some()
            && (self.scm.diff.is_some() || self.scm.conflict.is_some())
    }

    /// The diff keys and wheel reach the diff: it is in the centre, or in the inspector with
    /// the Source Control tab in front and no buffer covering it.
    pub(crate) fn diff_has_focus(&self) -> bool {
        (self.centre_diff_visible()
            && self.group_showing(&TabKind::Diff) == Some(self.focused_group()))
            || (self.panel_has_inspector_focus() && self.preview.viewer.is_none())
    }

    /// Left edge (window x) and width of the pane that draws the file viewer.
    pub fn viewer_pane(&self) -> (f32, f32) {
        let widths = self.layout_widths();
        if self.editor_in_centre() {
            let live = self.live_editor_group();
            if let Some((_, rect)) = self
                .dock_geometry_abs()
                .groups
                .iter()
                .find(|(group, _)| *group == live)
            {
                return (rect.x, rect.w.max(120.0));
            }
            return (widths.rail + widths.sidebar, widths.main.max(120.0));
        }
        let width = if widths.inspector <= 0.0 {
            350.0
        } else {
            widths.inspector
        };
        (self.layout.viewport.0 - widths.inspector, width)
    }

    /// Width of the pane that draws the file viewer.
    pub fn viewer_pane_width(&self) -> f32 {
        self.viewer_pane().1
    }

    /// Show the foreground buffer for `path` in the centre pane (centre mode only).
    pub(crate) fn show_editor_centre(&mut self, path: &str) {
        // A restore opens every saved buffer in turn: the strip keeps the saved active tab.
        if !self.editor_in_centre()
            || self.code.tools.tabs.quiet_centre
            || self.restoring_buffers()
            || path.is_empty()
        {
            return;
        }
        let kind = TabKind::Editor(path.to_owned());
        self.sync_centre_tabs();
        self.reveal_tab(kind);
        self.set_focus(FocusArea::Viewer);
        self.save();
    }

    /// Select the centre tab of the buffer `path`: bring its buffer forward and show it.
    pub(crate) fn select_editor_centre_tab(&mut self, path: &str) {
        let Some(index) = self.editor_tab_for_path(path) else {
            // Still reading after a restore: keep the strip's choice until the file lands.
            self.reveal_tab(TabKind::Editor(path.to_owned()));
            return;
        };
        self.switch_editor_tab(index);
        self.show_editor_centre(path);
    }

    /// Close the buffer behind an editor strip tab (asks first when it has unsaved edits).
    pub(crate) fn close_editor_centre_tab(&mut self, path: &str) {
        match self.editor_tab_for_path(path) {
            Some(index) => {
                self.close_editor_tab_confirmed(index);
                self.sync_centre_tabs();
            }
            None => {
                self.layout.bench.close(&TabKind::Editor(path.to_owned()));
                self.apply_active_tab();
            }
        }
        self.save();
    }

    /// Show the diff or conflict view in the centre pane.
    pub(crate) fn show_diff_centre(&mut self) {
        if !self.editor_in_centre() {
            return;
        }
        self.drop_page();
        let host = self.viewer_host_group();
        self.layout
            .bench
            .open_in_group_after(host, TabKind::Diff, None);
        self.reveal_tab(TabKind::Diff);
        self.set_focus(FocusArea::Viewer);
    }

    /// Close the diff tab and the diff behind it.
    pub(crate) fn close_diff_centre_tab(&mut self) {
        if self.scm.conflict.is_some() {
            self.close_conflict();
        }
        self.close_diff();
        self.sync_centre_tabs();
        self.save();
    }

    /// Whether the buffer for `path` is in front showing its rendered Markdown.
    pub fn editor_tab_previewing(&self, path: &str) -> bool {
        self.preview.viewer_preview
            && self
                .preview
                .viewer
                .as_ref()
                .is_some_and(|viewer| viewer.path == path)
    }

    /// Title of the diff tab: the file name and "(diff)".
    pub fn diff_tab_title(&self) -> String {
        let path = self
            .scm
            .conflict
            .as_ref()
            .map(|view| view.path.as_str())
            .or_else(|| self.scm.diff.as_ref().map(|view| view.path.as_str()))
            .unwrap_or_default();
        let name = path.rsplit('/').next().unwrap_or(path);
        crate::i18n::tr_args("tab.diff_of", &[("name", crate::i18n::Arg::Str(name))])
    }

    /// The buffer behind an editor tab, as the strip paints it.
    pub fn editor_tab_info(&self, path: &str) -> Option<crate::editor::EditorTabInfo> {
        self.editor_tabs()
            .into_iter()
            .find(|info| info.path == path)
    }

    /// Tear a tab off into a new window. Each window owns one workspace, so this hands the
    /// workspace to a fresh window process with `kind` in front (the new window restores the
    /// saved tabs, the active one included) and closes this window.
    pub fn tear_off_tab(&mut self, kind: &TabKind) {
        if !self.layout.bench.primary().tabs.contains(kind) {
            return;
        }
        self.select_tab_kind(kind.clone());
        self.save();
        self.move_workspace_to_new_window();
    }

    /// Make the strip agree with what is open: one editor tab per buffer, a diff tab while a
    /// diff is open, a browser tab while the browser shows. Returns whether the strip changed.
    pub(crate) fn sync_centre_tabs(&mut self) -> bool {
        let before = self.layout.bench.primary().clone();
        let centre = self.editor_in_centre();
        let mut apply = false;
        let editor_paths: Vec<String> = self
            .dock()
            .leaf_groups()
            .into_iter()
            .filter_map(|group| self.layout.bench.group(group))
            .flat_map(|model| model.tabs.iter())
            .filter_map(|tab| tab.editor_path().map(str::to_owned))
            .collect();
        if !centre {
            for path in editor_paths {
                apply |= self
                    .layout
                    .bench
                    .close(&TabKind::Editor(path))
                    .primary_changed;
            }
            apply |= self.layout.bench.close(&TabKind::Diff).primary_changed;
        } else {
            apply |= self.sync_editor_strip(editor_paths);
            let diff_open = self.scm.diff.is_some() || self.scm.conflict.is_some();
            if diff_open {
                let host = self.viewer_host_group();
                self.layout
                    .bench
                    .open_in_group_after(host, TabKind::Diff, None);
            } else {
                apply |= self.layout.bench.close(&TabKind::Diff).primary_changed;
            }
        }
        if self.preview.browser_ui.open && !self.layout.bench.contains(&TabKind::Browser) {
            self.layout
                .bench
                .show_in_primary_after(TabKind::Browser, None);
        }
        self.sync_browser_pane();
        self.sync_peek_lines();
        let changed = *self.layout.bench.primary() != before;
        if apply {
            self.apply_active_tab();
        }
        // Keys reach the viewer only while a buffer or diff is in front.
        if centre
            && self.focus() == FocusArea::Viewer
            && !matches!(self.focused_view(), CenterTab::Editor | CenterTab::Diff)
        {
            self.set_focus(FocusArea::Chat);
        }
        changed
    }

    fn sync_editor_strip(&mut self, strip: Vec<String>) -> bool {
        let infos = self.editor_tabs();
        let settling = self.restoring_buffers() || self.files.tree.pending_open > 0;
        let mut apply = false;
        let mut stale: Vec<String> = if settling {
            Vec::new()
        } else {
            strip
                .iter()
                .filter(|path| !infos.iter().any(|info| &info.path == *path))
                .cloned()
                .collect()
        };
        let mut missing: Vec<String> = infos
            .iter()
            .filter(|info| !strip.contains(&info.path))
            .map(|info| info.path.clone())
            .collect();
        // A reused preview tab hands its place to the file that replaced it.
        while !stale.is_empty() && !missing.is_empty() {
            let old = stale.remove(0);
            let new = missing.remove(0);
            self.layout
                .bench
                .replace(&TabKind::Editor(old), TabKind::Editor(new));
        }
        for path in stale {
            apply |= self
                .layout
                .bench
                .close(&TabKind::Editor(path))
                .primary_changed;
        }
        let mut anchor: Option<TabKind> = None;
        let host = self.viewer_host_group();
        for path in missing {
            let kind = TabKind::Editor(path);
            self.layout
                .bench
                .open_in_group_after(host, kind.clone(), anchor.as_ref());
            anchor = Some(kind);
        }
        for info in &infos {
            let kind = TabKind::Editor(info.path.clone());
            let Some(group) = self.layout.bench.group_of(&kind) else {
                continue;
            };
            if self
                .layout
                .bench
                .group(group)
                .is_some_and(|model| model.is_pinned(&kind) != info.pinned)
            {
                self.layout.bench.toggle_pin(group, &kind);
            }
        }
        apply
    }
}
