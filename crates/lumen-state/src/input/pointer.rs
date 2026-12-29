//! Pointer, context-menu and scroll input.

use lumen_core::dock::{DockDropZone, PRIMARY_GROUP, SplitAxis};
use lumen_core::tabs::TabKind;
use lumen_input::ChordMods;

use crate::State;
use crate::composer_field::FieldDrag;
use crate::dock::{MIN_SPLIT_PANE_H, MIN_SPLIT_PANE_W};
use crate::drag::{
    Drag, FloatingEdge, Resize, TAB_DRAG_SLOP, TabDrag, WorkspaceDrag, WorkspaceDropZone,
};
use crate::kanban::CardDrag;
use crate::status::StatusMessage;
use crate::tabs::{group_from_dock_key, parse_dock_tab_key};
use crate::types::{CenterTab, FocusedSeam};

/// True when two widths differ at the bit level (exact change detection, not a tolerance).
fn differs(before: f32, after: f32) -> bool {
    before.to_bits() != after.to_bits()
}

impl State {
    /// Track a pointer move. Returns true only when the move changed something the view
    /// shows: a sidebar or seam drag, a tab-drag drop preview, or the pointer-anchored
    /// tooltip. A pointer drifting over one target returns false and costs no rebuild.
    #[allow(clippy::too_many_lines, reason = "one ordered hit-test cascade")]
    pub fn handle_pointer_move(&mut self, x: f32, y: f32) -> bool {
        self.note_user_input();
        if let Some(changed) = self.browser_pointer_move(x, y) {
            return changed;
        }
        if self.image_panning() {
            self.frame.pointer = (x, y);
            return self.image_pan_move(x, y);
        }
        let terminal_changed = self.terminal_pointer_move(x, y);
        let file_drag_changed = self.file_pointer_move(x, y);
        if self.terminal_dragging() {
            self.frame.pointer = (x, y);
            return terminal_changed;
        }
        if self.selection_dragging() {
            self.frame.pointer = (x, y);
            return self.selection_pointer_move(x, y);
        }
        if let Some((y0, scroll0, total_h, view_h)) = self.composer.fields.minimap_drag {
            self.frame.pointer = (x, y);
            return self.minimap_drag_to(y0, scroll0, total_h, view_h, y);
        }
        if let Some(key) = self.composer.fields.drag_field.clone() {
            self.frame.pointer = (x, y);
            return self.field_pointer_drag(&key, x);
        }
        if let Some(field) = self.composer.fields.drag_scm {
            self.frame.pointer = (x, y);
            return self.scm_pointer_drag(field, x, y);
        }
        match self.composer.fields.drag {
            Some(FieldDrag::Composer) => {
                self.frame.pointer = (x, y);
                return self.composer_pointer_drag(x, y);
            }
            Some(FieldDrag::Editor) => {
                self.frame.pointer = (x, y);
                return self.editor_pointer_drag(x);
            }
            None => {}
        }
        let previous = self.frame.pointer;
        self.frame.pointer = (x, y);
        let toast_changed = self.toast_pointer_move(x);
        let widths = self.layout_widths();
        let mut changed = toast_changed;
        match self.layout.drag.clone() {
            Drag::Resize(Resize::LeftSidebar) => {
                let before = self.layout.sidebar_width;
                self.layout.sidebar_width = (x - widths.rail).clamp(
                    lumen_core::layout::LEFT_SIDEBAR_MIN,
                    lumen_core::layout::LEFT_SIDEBAR_MAX,
                );
                changed = differs(before, self.layout.sidebar_width);
            }
            Drag::Resize(Resize::RightSidebar) => {
                let before = self.layout.inspector_width;
                self.layout.inspector_width = (self.layout.viewport.0 - x).clamp(220.0, 480.0);
                changed = differs(before, self.layout.inspector_width);
            }
            Drag::Resize(Resize::Split(seam_id)) => {
                let gap = lumen_core::layout::PANE_CARD_GAP;
                let geometry = self.dock_geometry_abs();
                if let Some(seam) = geometry.seams.iter().find(|seam| seam.id == seam_id) {
                    let (raw, usable, min_pane) = match seam.axis {
                        SplitAxis::Horizontal => (
                            (x - seam.node_rect.x) / (seam.node_rect.w - gap).max(1.0),
                            (seam.node_rect.w - gap).max(1.0),
                            MIN_SPLIT_PANE_W,
                        ),
                        SplitAxis::Vertical => (
                            (y - seam.node_rect.y) / (seam.node_rect.h - gap).max(1.0),
                            (seam.node_rect.h - gap).max(1.0),
                            MIN_SPLIT_PANE_H,
                        ),
                    };
                    let ratio = if usable >= min_pane * 2.0 {
                        raw.clamp(min_pane / usable, 1.0 - min_pane / usable)
                    } else {
                        raw
                    };
                    let before = self.dock().split_ratio(seam.id);
                    self.layout.bench.set_split_ratio(seam.id, ratio);
                    changed = before != self.dock().split_ratio(seam.id);
                }
            }
            Drag::Tab(TabDrag::Pressed { tab, group, start }) => {
                // A press that never leaves the slop stays a click.
                if (x - start.0).hypot(y - start.1) >= TAB_DRAG_SLOP {
                    self.layout.drag = Drag::Tab(TabDrag::Moving {
                        tab,
                        group,
                        over: None,
                        zone: None,
                    });
                    self.update_tab_drag_preview(x, y);
                    // The drag began: the view shows the dragged tab even with no preview yet.
                    changed = true;
                }
            }
            Drag::Tab(TabDrag::Moving { .. }) => {
                changed = self.update_tab_drag_preview(x, y);
            }
            Drag::Workspace(WorkspaceDrag::Pressed { path, start }) => {
                if (x - start.0).hypot(y - start.1) >= TAB_DRAG_SLOP {
                    self.layout.drag = Drag::Workspace(WorkspaceDrag::Moving {
                        path,
                        over: None,
                        zone: WorkspaceDropZone::Before,
                    });
                    self.update_workspace_drag_preview();
                    changed = true;
                }
            }
            Drag::Workspace(WorkspaceDrag::Moving { .. }) => {
                changed = self.update_workspace_drag_preview();
            }
            Drag::Workspace(WorkspaceDrag::ProjectPressed { root, start }) => {
                if (x - start.0).hypot(y - start.1) >= TAB_DRAG_SLOP {
                    self.layout.drag =
                        Drag::Workspace(WorkspaceDrag::ProjectMoving { root, over: None });
                    self.update_project_drag_preview();
                    changed = true;
                }
            }
            Drag::Workspace(WorkspaceDrag::ProjectMoving { .. }) => {
                changed = self.update_project_drag_preview();
            }
            Drag::Card(CardDrag::Pressed {
                board,
                card,
                lane,
                start,
            }) => {
                if (x - start.0).hypot(y - start.1) >= TAB_DRAG_SLOP {
                    self.layout.drag = Drag::Card(CardDrag::Moving {
                        board,
                        card,
                        lane,
                        over: None,
                        over_card: None,
                    });
                    self.update_card_drag();
                    changed = true;
                }
            }
            Drag::Card(CardDrag::Moving { .. }) => {
                changed = self.update_card_drag();
            }
            Drag::Floating {
                edge,
                start,
                origin,
            } => {
                let next = crate::terminal::floating_drag_bounds(
                    origin,
                    edge,
                    x - start.0,
                    y - start.1,
                    (self.layout.viewport.0, self.layout.viewport.1),
                );
                let before = self.floating_terminal_bounds();
                self.set_floating_live_bounds(next);
                changed = before != self.floating_terminal_bounds();
            }
            Drag::None => {}
        }
        // The tooltip is anchored to the pointer, so it must follow it while shown.
        changed
            || terminal_changed
            || file_drag_changed
            || (self.frame.pointer != previous
                && self.frame.context_menu.is_none()
                && self.tooltip_ready())
    }

    /// Recompute the drop preview of a moving tab drag for the pointer at `(x, y)`. True when the
    /// preview changed.
    fn update_tab_drag_preview(&mut self, x: f32, y: f32) -> bool {
        let Drag::Tab(TabDrag::Moving { group, .. }) = &self.layout.drag else {
            return false;
        };
        let source = *group;
        let geometry = self.dock_geometry_abs();
        let mut zone = geometry.drop_zone(x, y, 28.0);
        // The top 34px of every dock group is its tab strip: treat it as
        // a center move target rather than a split edge.
        if let Some(DockDropZone::Edge(target, _)) = zone
            && let Some(rect) = geometry.group(target)
            && y <= rect.y + 34.0
        {
            zone = Some(DockDropZone::Center(target));
        }

        let over = self
            .frame
            .hovered
            .as_deref()
            .and_then(parse_dock_tab_key)
            .filter(|(target_group, target)| {
                *target_group == source
                    && self
                        .layout
                        .drag
                        .tab()
                        .is_some_and(|dragged| dragged.tab() != target)
            });
        let Drag::Tab(TabDrag::Moving {
            over: shown_over,
            zone: shown_zone,
            ..
        }) = &mut self.layout.drag
        else {
            return false;
        };
        let changed = *shown_zone != zone || *shown_over != over;
        *shown_zone = zone;
        *shown_over = over;
        changed
    }

    /// Recompute the drop target of a moving workspace-card drag. True when it changed.
    fn update_workspace_drag_preview(&mut self) -> bool {
        // The card draws three hit zones while a card is carried; the pointer on the card body
        // nests, on the top or bottom gutter reorders.
        let hovered = self.frame.hovered.as_deref().and_then(|key| {
            [
                ("ws.zone.before.", WorkspaceDropZone::Before),
                ("ws.zone.nest.", WorkspaceDropZone::Nest),
                ("ws.zone.after.", WorkspaceDropZone::After),
                ("ws.open.", WorkspaceDropZone::Before),
                ("ws.card.", WorkspaceDropZone::Before),
            ]
            .into_iter()
            .find_map(|(prefix, zone)| key.strip_prefix(prefix).map(|index| (index, zone)))
        });
        let zone = hovered.map_or(WorkspaceDropZone::Before, |(_, zone)| zone);
        let over = hovered
            .and_then(|(index, _)| index.parse::<usize>().ok())
            .and_then(|index| self.workspace_row_view(index))
            .map(|row| row.path);
        let Drag::Workspace(WorkspaceDrag::Moving {
            path,
            over: shown,
            zone: shown_zone,
        }) = &mut self.layout.drag
        else {
            return false;
        };
        let over = over.filter(|target| target.as_str() != path.as_str());
        let changed = *shown != over || *shown_zone != zone;
        *shown = over;
        *shown_zone = zone;
        changed
    }

    /// Recompute the drop target of a moving project-header drag. True when it changed.
    fn update_project_drag_preview(&mut self) -> bool {
        let target = self
            .frame
            .hovered
            .as_deref()
            .and_then(|key| key.strip_prefix("workspaces.repo."))
            .and_then(|index| index.parse::<usize>().ok());
        let groups = self.workspace_list_view().groups;
        let Drag::Workspace(WorkspaceDrag::ProjectMoving { root, over: shown }) =
            &mut self.layout.drag
        else {
            return false;
        };
        let from = groups.iter().position(|group| group.root == *root);
        let over = target
            .and_then(|index| groups.get(index).map(|group| (index, group)))
            .filter(|(_, group)| group.root != *root)
            // Moving down drops behind the header under the pointer, moving up in front of it.
            .map(|(index, group)| (group.root.clone(), from.is_some_and(|from| from < index)));
        let changed = *shown != over;
        *shown = over;
        changed
    }

    pub fn handle_pointer_down(&mut self, x: f32, y: f32, key: Option<String>) {
        self.terminal_pointer_down(x, y, ChordMods::default(), 1);
        self.pointer_down(x, y, key, false, false, None);
    }

    /// Press with modifiers and the OS click count (`AppSpec::on_pointer_down_ext`): shift-click
    /// extends the selection in the composer, editor and transcript; double and triple clicks
    /// select a word / line or paragraph. Register this instead of `handle_pointer_down`.
    pub fn handle_pointer_down_ext(&mut self, down: lumen_input::PointerDown) {
        self.note_user_input();
        if self.browser_pointer_down(&down) {
            return;
        }
        let clicks = down.clicks.clamp(1, 3);
        self.code.tools.cmd_click = down.mods.cmd;
        self.code.tools.alt_click = down.mods.alt;
        self.code.tools.shift_click = down.mods.shift;
        self.terminal_pointer_down(down.x, down.y, down.mods, clicks);
        self.pointer_down(
            down.x,
            down.y,
            down.key,
            down.mods.shift,
            down.mods.cmd,
            Some(clicks),
        );
    }

    #[allow(
        clippy::too_many_lines,
        reason = "one dispatch over every hit target of a pointer press"
    )]
    fn pointer_down(
        &mut self,
        x: f32,
        y: f32,
        key: Option<String>,
        shift: bool,
        cmd: bool,
        clicks: Option<u8>,
    ) {
        if self
            .frame
            .context_menu
            .as_ref()
            .is_some_and(|_| !key.as_deref().is_some_and(|k| k.starts_with("context.")))
        {
            self.close_context_menu();
        }
        self.dismiss_tab_switcher();
        self.code.tools.shift_click = shift;
        self.plugin_pointer_down(key.as_deref());
        self.frame.pointer = (x, y);
        self.scm_note_modifiers(shift, cmd);
        if key
            .as_deref()
            .is_some_and(|key| key.starts_with("ws.open."))
        {
            self.note_workspace_press(shift, cmd);
        }
        self.layout.focused_seam = None;
        self.toast_pointer_down(key.as_deref(), x);
        self.editor_tab_drag_start(key.as_deref(), x);
        let on_menu = key
            .as_deref()
            .is_some_and(|key| key.starts_with("context."));
        if !on_menu
            && (self.center_tab() == CenterTab::Chat
                || self.selectable_text_at(x, y)
                || self.preview_selection_path().is_some())
        {
            // Count only presses that land on transcript text, so the composer keeps its own count.
            let count = if shift || self.selectable_text_at(x, y) {
                clicks.unwrap_or_else(|| self.composer.fields.register_click(x, y))
            } else {
                1
            };
            self.selection_pointer_down_ext(x, y, shift, count);
        }
        match key.as_deref() {
            Some(row) if row.starts_with("file.") || row.starts_with("dir.") => {
                if let Some((path, is_dir)) = self.file_key_target(row) {
                    self.files.tree.open_preview_click = !is_dir && clicks.unwrap_or(1) == 1;
                    self.file_row_pointer_down(&path, is_dir, cmd, shift, (x, y));
                }
            }
            Some(row) if row.starts_with("tab.editor.") || row.contains(".tab.editor.") => {
                if clicks.unwrap_or(1) >= 2
                    && let Some((_, TabKind::Editor(path))) = parse_dock_tab_key(row)
                    && let Some(index) = self.editor_tab_for_path(&path)
                {
                    self.make_editor_tab_permanent(index);
                }
            }
            Some(row) if row.starts_with("editor.tab.") => {
                if clicks.unwrap_or(1) >= 2
                    && let Ok(index) = row.trim_start_matches("editor.tab.").parse::<usize>()
                {
                    self.switch_editor_tab(index);
                    self.make_editor_tab_permanent(index);
                }
            }
            Some("composer") => {
                self.composer_pointer_down(x, y, shift);
            }
            Some(row) if row.starts_with("edit.") => {
                self.editor_pointer_down(row, x, shift);
            }
            Some(row) if row.starts_with("viewer.minimap.") => {
                if let Some(fraction) = row
                    .trim_start_matches("viewer.minimap.")
                    .parse::<f32>()
                    .ok()
                    .map(|index| (index + 0.5) / crate::editor::MINIMAP_STRIPS as f32)
                {
                    self.minimap_jump(fraction);
                    self.minimap_press(y);
                }
            }
            Some("viewer.image.canvas") => {
                self.image_pan_start(x, y);
            }
            Some(row) if row.starts_with("scm.field.") => {
                if let Some((_, field)) =
                    crate::ScmField::KEYS.iter().find(|(name, _)| *name == row)
                {
                    let count = clicks.unwrap_or_else(|| self.composer.fields.register_click(x, y));
                    self.scm_pointer_down(*field, shift, count);
                }
            }
            Some(row) if self.field_box(row).is_some() => {
                let count = clicks.unwrap_or_else(|| self.composer.fields.register_click(x, y));
                self.dialog_field_pointer_down(row, x, shift, count);
            }
            _ => {}
        }
        self.layout.drag = Drag::None;
        if self.terms.floating.open
            && let Some(edge) = key.as_deref().and_then(FloatingEdge::from_key)
            && !(self.terms.floating.maximized && edge.is_resize())
        {
            if edge.is_resize() && self.terms.floating.maximized {
                return;
            }
            let origin = self.floating_terminal_bounds();
            self.layout.drag = Drag::Floating {
                edge,
                start: (x, y),
                origin,
            };
            return;
        }
        if let Some(key_text) = key.as_deref().filter(|k| k.starts_with("resize.")) {
            self.focus_resize_seam(key_text);
        }
        let widths = self.layout_widths();
        if self.layout.sidebar_open && (x - (widths.rail + widths.sidebar)).abs() <= 7.0 {
            self.layout.drag = Drag::Resize(Resize::LeftSidebar);
            self.layout.focused_seam = Some(FocusedSeam::Sidebar);
            return;
        }
        if widths.inspector > 0.0 && (x - (self.layout.viewport.0 - widths.inspector)).abs() <= 7.0
        {
            self.layout.drag = Drag::Resize(Resize::RightSidebar);
            self.layout.focused_seam = Some(FocusedSeam::Inspector);
            return;
        }
        let geometry = self.dock_geometry_abs();
        let reach = 7.0;
        for seam in &geometry.seams {
            let rect = seam.rect;
            if x >= rect.x - reach
                && x <= rect.x + rect.w + reach
                && y >= rect.y - reach
                && y <= rect.y + rect.h + reach
            {
                self.layout.drag = Drag::Resize(Resize::Split(seam.id));
                self.layout.focused_seam = Some(FocusedSeam::Split(seam.id));
                return;
            }
        }
        let key_group = key.as_deref().and_then(|key_text| {
            group_from_dock_key(key_text)
                .or_else(|| parse_dock_tab_key(key_text).map(|(group, _)| group))
        });
        let pointer_group = geometry
            .groups
            .iter()
            .rev()
            .find(|(_, rect)| rect.contains(x, y))
            .map(|(group, _)| *group);
        if let Some(group) = key_group.or(pointer_group) {
            self.set_focused_group(group);
            // Inside a pane (not its tab strip above the card) keys follow what it shows.
            if pointer_group == Some(group) {
                self.focus_pane(group);
            }
        } else if key.is_some() {
            self.set_focused_group(PRIMARY_GROUP);
        }
        if let Some(key_text) = key.as_deref()
            && let Some((group, _)) = parse_dock_tab_key(key_text)
        {
            self.set_focused_group(group);
        }
        if let Some(key_text) = key.as_deref()
            && self.kanban_press(key_text, (x, y))
        {
            return;
        }
        if let Some(index) = key
            .as_deref()
            .and_then(|key_text| {
                key_text
                    .strip_prefix("ws.open.")
                    .or_else(|| key_text.strip_prefix("ws.card."))
            })
            .and_then(|index| index.parse::<usize>().ok())
            && let Some(row) = self.workspace_row_view(index)
        {
            if shift || cmd {
                return;
            }
            self.layout.drag = Drag::Workspace(WorkspaceDrag::Pressed {
                path: row.path,
                start: (x, y),
            });
            return;
        }
        if let Some(index) = key
            .as_deref()
            .and_then(|key_text| key_text.strip_prefix("workspaces.repo."))
            .and_then(|index| index.parse::<usize>().ok())
            && let Some(group) = self.workspace_list_view().groups.into_iter().nth(index)
        {
            self.layout.drag = Drag::Workspace(WorkspaceDrag::ProjectPressed {
                root: group.root,
                start: (x, y),
            });
            return;
        }
        if let Some((group, tab)) = key.as_deref().and_then(parse_dock_tab_key)
            && self.layout.bench.group_of(&tab) == Some(group)
        {
            self.layout.drag = Drag::Tab(TabDrag::Pressed {
                tab,
                group,
                start: (x, y),
            });
        }
    }

    pub fn handle_pointer_up(&mut self, x: f32, y: f32, key: Option<String>) {
        if self.browser_pointer_up(x, y) {
            return;
        }
        self.terminal_pointer_up(x, y);
        self.image_pan_end();
        self.toast_pointer_up();
        self.editor_tab_drag_end();
        self.file_pointer_up(key.as_deref());
        self.selection_pointer_up();
        self.field_pointer_up();
        self.composer.fields.minimap_drag = None;
        match std::mem::take(&mut self.layout.drag) {
            Drag::Resize(_) => self.save(),
            Drag::Floating { .. } => self.commit_floating_bounds(),
            Drag::Tab(TabDrag::Moving {
                tab,
                group,
                zone,
                over,
            }) => self.finish_tab_drag(&tab, group, zone, over, key.as_deref()),
            Drag::Workspace(WorkspaceDrag::Moving { path, over, zone }) => {
                if let Some(target) = over {
                    self.drop_workspace_row(&path, &target, zone);
                }
            }
            Drag::Card(CardDrag::Moving {
                board,
                card,
                lane,
                over,
                over_card,
            }) => self.finish_card_drag(board, &card, &lane, over, over_card),
            Drag::Workspace(WorkspaceDrag::ProjectMoving {
                root,
                over: Some((target, after)),
            }) => self.move_project_to(&root, &target, after),
            Drag::Workspace(
                WorkspaceDrag::ProjectMoving { over: None, .. }
                | WorkspaceDrag::ProjectPressed { .. }
                | WorkspaceDrag::Pressed { .. },
            )
            | Drag::Tab(TabDrag::Pressed { .. })
            | Drag::Card(CardDrag::Pressed { .. })
            | Drag::None => {}
        }
    }

    /// A tab drag ended after moving: reorder inside its pane, move it to another pane, or split
    /// a pane at the edge it was dropped on.
    fn finish_tab_drag(
        &mut self,
        dragged: &TabKind,
        source_group: u32,
        zone: Option<DockDropZone>,
        over: Option<(u32, TabKind)>,
        key: Option<&str>,
    ) {
        let hover_target = key.and_then(parse_dock_tab_key).or(over);
        let mut changed = false;
        let mut touched_primary = source_group == PRIMARY_GROUP;
        let reorder_in = |this: &mut Self, target: &TabKind| -> bool {
            if target == dragged {
                return false;
            }
            let positions = this.layout.bench.group(source_group).map(|model| {
                (
                    model.tabs.iter().position(|tab| tab == dragged),
                    model.tabs.iter().position(|tab| tab == target),
                )
            });
            match positions {
                Some((Some(from), Some(to))) => this.layout.bench.reorder(source_group, from, to),
                _ => false,
            }
        };
        if let Some(zone) = zone {
            match zone {
                DockDropZone::Center(target_group) => {
                    if target_group == source_group {
                        let reordered = hover_target
                            .as_ref()
                            .filter(|(group, _)| *group == source_group)
                            .map(|(_, target)| target.clone())
                            .is_some_and(|target| reorder_in(self, &target));
                        if reordered {
                            changed = true;
                        } else if self.layout.bench.move_to(dragged, target_group) {
                            changed = true;
                            touched_primary |= target_group == PRIMARY_GROUP;
                        }
                    } else if source_group == PRIMARY_GROUP
                        && target_group != PRIMARY_GROUP
                        && self.tabs().tabs.len() <= 1
                    {
                        self.status = StatusMessage::error(lumen_i18n::tr(
                            "state.msg.cannot_move_the_only_primary_tab_into_a_split_pane",
                        ));
                    } else if self.layout.bench.move_to(dragged, target_group) {
                        changed = true;
                        touched_primary |= target_group == PRIMARY_GROUP;
                    }
                }
                DockDropZone::Edge(target_group, edge) => {
                    if source_group == PRIMARY_GROUP
                        && target_group != PRIMARY_GROUP
                        && self.tabs().tabs.len() <= 1
                    {
                        self.status = StatusMessage::error(lumen_i18n::tr(
                            "state.msg.cannot_move_the_only_primary_tab_into_a_split_pane",
                        ));
                    } else if self.split_source_blocked(dragged, target_group) {
                        self.status = StatusMessage::error(lumen_i18n::tr(
                            "state.msg.cannot_split_a_single_tab_pane_by_itself",
                        ));
                    } else if let Err(reason) = self.split_target_fits(target_group, edge.axis()) {
                        self.status = StatusMessage::from(reason);
                    } else if self
                        .layout
                        .bench
                        .split(dragged.clone(), target_group, edge)
                        .is_some()
                    {
                        changed = true;
                        touched_primary = touched_primary
                            || target_group == PRIMARY_GROUP
                            || source_group == PRIMARY_GROUP;
                    }
                }
            }
        } else if let Some((target_group, target)) = hover_target
            && target_group == source_group
            && target != *dragged
        {
            changed = reorder_in(self, &target);
        }
        if changed {
            if touched_primary {
                self.apply_active_tab();
            }
            self.normalize_terminal_focus();
            self.save();
        }
    }

    #[allow(clippy::too_many_lines, reason = "one case per scrollable region")]
    pub fn handle_scroll_at(&mut self, x: f32, y: f32, delta: f32) {
        self.note_user_input();
        if !delta.is_finite()
            || self.scroll_menu(delta)
            || self.scroll_dialog(delta)
            || self.scroll_approval_card(delta)
        {
            return;
        }
        if let Some(id) = self
            .frame
            .hovered
            .as_deref()
            .and_then(|key| key.strip_prefix("agent.question."))
            .and_then(|rest| rest.split('.').next())
            .and_then(|id| id.parse::<u64>().ok())
        {
            let rows = if delta < 0.0 { 1 } else { -1 };
            self.question_scroll_by(id, rows);
            return;
        }
        if self.browser_wheel(x, y, delta) {
            return;
        }
        if self.fleet.worker_sheet.is_some() {
            let max = self.max_worker_sheet_scroll();
            self.fleet.worker_sheet_scroll =
                (self.fleet.worker_sheet_scroll - delta).clamp(0.0, max);
            return;
        }
        if self.bots_templates_wheel(delta) {
            return;
        }
        if self.agent_catalog_wheel(delta) {
            return;
        }
        if self.terminal_wheel(x, y, delta) {
            return;
        }
        if self.composer_wheel(x, y, delta) {
            return;
        }
        let widths = self.layout_widths();
        let left_total = widths.rail + widths.sidebar;
        if x <= left_total && x > widths.rail && self.layout.sidebar_open {
            if self
                .frame
                .hovered
                .as_deref()
                .is_some_and(|key| key.starts_with("ws.") || key.starts_with("workspaces."))
            {
                self.scroll_workspaces(delta);
            } else if self
                .frame
                .hovered
                .as_deref()
                .is_some_and(|key| key.starts_with("sidebar.bot"))
            {
                self.bots_scroll_sidebar(delta);
            } else {
                self.scroll_sidebar(delta);
            }
            return;
        }
        if self.page_hosted()
            && x > left_total
            && (widths.inspector <= 0.0 || x < self.layout.viewport.0 - widths.inspector)
        {
            self.scroll_page(delta);
            return;
        }
        if x >= self.layout.viewport.0 - widths.inspector && widths.inspector > 0.0 {
            if self.search_wheel(delta) || self.agent_session_wheel(delta) {
                return;
            }
            if self.plugin_dock_wheel(delta) {
                return;
            }
            if self.scm_wheel(delta) {
                return;
            }
            if self.preview.viewer.is_some() {
                if self.image_wheel_at(x, y, delta) {
                    return;
                }
                self.scroll_viewer_wheel(delta);
            } else {
                let steps = (delta.abs() / self.files_row_h()).ceil() as usize;
                let max = self.max_files_scroll();
                if delta >= 0.0 {
                    self.layout.files_scroll = self
                        .clamp_scroll_offset(self.layout.files_scroll.saturating_sub(steps), max);
                } else {
                    self.layout.files_scroll = self
                        .clamp_scroll_offset(self.layout.files_scroll.saturating_add(steps), max);
                }
            }
            return;
        }
        if x <= left_total {
            return;
        }
        // A page covers the workbench: panes hidden under it must not take the wheel.
        if self.page().is_none() && self.dock().is_split() {
            let geometry = self.dock_geometry_abs();
            if let Some((group, rect)) = geometry
                .groups
                .iter()
                .rev()
                .find(|(group, rect)| *group != PRIMARY_GROUP && rect.contains(x, y))
            {
                let active = self.dock().group(*group).map(|model| model.active.clone());
                match active {
                    Some(TabKind::Editor(path)) => {
                        self.wheel_file_pane(&path, x, y, delta, rect.x);
                        return;
                    }
                    Some(TabKind::Diff) => {
                        self.diff_pane_wheel(delta);
                        return;
                    }
                    Some(TabKind::Terminal) => return,
                    Some(TabKind::Settings) => {
                        self.scroll_settings(delta);
                        return;
                    }
                    Some(TabKind::Inbox) => {
                        self.scroll_inbox(delta);
                        return;
                    }
                    Some(TabKind::Session(_)) => {
                        self.chat_scroll_add(delta);
                        return;
                    }
                    Some(TabKind::Tasks) => {
                        self.scroll_forge_tasks(delta);
                        return;
                    }
                    Some(TabKind::PullRequest) => {
                        self.scroll_forge_pr(delta);
                        return;
                    }
                    _ => return,
                }
            }
        }
        if self.center_tab() == CenterTab::Settings {
            self.scroll_settings(delta);
            return;
        }
        if self.center_tab() == CenterTab::Terminal {
            return;
        }
        if self.center_tab() == CenterTab::Inbox {
            self.scroll_inbox(delta);
            return;
        }
        if self.center_tab() == CenterTab::Tasks {
            self.scroll_forge_tasks(delta);
            return;
        }
        if self.center_tab() == CenterTab::PullRequest {
            self.scroll_forge_pr(delta);
            return;
        }
        if self.center_tab() == CenterTab::Editor {
            if let Some(path) = self.tabs().active.editor_path().map(str::to_owned) {
                self.wheel_file_pane(&path, x, y, delta, left_total);
            }
            return;
        }
        if self.center_tab() == CenterTab::Diff {
            self.diff_pane_wheel(delta);
            return;
        }
        if self.center_tab() == CenterTab::Browser {
            return;
        }
        self.chat_scroll_add(delta);
    }

    /// A wheel over a pane showing `path`, whose left edge is at `left`: the live buffer
    /// scrolls with everything it has (images, PDF thumbnails, the side view), another pane
    /// scrolls its own text.
    fn wheel_file_pane(&mut self, path: &str, x: f32, y: f32, delta: f32, left: f32) {
        if self
            .preview
            .viewer
            .as_ref()
            .is_none_or(|viewer| viewer.path != path)
        {
            self.scroll_peek(path, delta);
            return;
        }
        if self.image_wheel_at(x, y, delta) {
            return;
        }
        if self.viewer_pdf_active()
            && !self.inspector().edit_mode
            && self.viewer_pdf().is_some_and(|pdf| pdf.thumbs)
            && x - left <= crate::viewer_ext::PDF_THUMB_STRIP_W + 2.0
            && self.pdf_scroll_thumbs(delta)
        {
            return;
        }
        self.scroll_viewer_wheel(delta);
    }

    pub fn handle_resize(&mut self, width: f32, height: f32) {
        if width > 0.0 && height > 0.0 {
            self.layout.viewport = (width, height);
        }
    }
}
