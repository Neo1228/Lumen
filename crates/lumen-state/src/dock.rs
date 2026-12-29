//! Split dock: panes, groups and tab moves.

use lumen_core::dock::{DockEdge, DockGeometry, DockRect, PRIMARY_GROUP, SplitAxis};
use lumen_core::tabs::TabKind;

use crate::State;
use crate::drag::Drag;
use crate::status::StatusMessage;
use crate::tabs::{parse_dock_tab_key, tab_id_from_kind};
use crate::types::{FocusArea, PickerKind};

pub(super) const MIN_SPLIT_PANE_W: f32 = 320.0;

pub(super) const MIN_SPLIT_PANE_H: f32 = 180.0;

impl State {
    /// Focus a pane; ignored when it does not exist.
    pub(super) fn set_focused_group(&mut self, group: u32) {
        self.layout.bench.focus_group(group);
    }

    /// The focused pane (the primary one when the focused pane went away).
    pub(super) fn focused_dock_group(&self) -> u32 {
        self.layout.bench.focused_group()
    }

    pub(super) fn focused_group_is_readonly_session(&self) -> bool {
        let group = self.focused_dock_group();
        group != PRIMARY_GROUP
            && self
                .dock()
                .group(group)
                .is_some_and(|model| matches!(model.active, TabKind::Session(_)))
    }

    pub(super) fn start_spawn_prompt(&mut self) {
        self.palette.picker = PickerKind::None;
        self.chats.searching = false;
        self.set_focus(FocusArea::Chat);
        self.set_focused_group(PRIMARY_GROUP);
        self.clear_draft_history();
        self.composer.draft = "/spawn scout ".into();
        self.composer.caret_to_end();
    }

    pub fn toggle_split_terminal(&mut self) {
        let terminal_group = self.dock().leaf_groups().into_iter().find(|group| {
            *group != PRIMARY_GROUP
                && self.dock().group(*group).is_some_and(|model| {
                    model.active == TabKind::Terminal
                        || (!model.tabs.is_empty()
                            && model.tabs.iter().all(|tab| *tab == TabKind::Terminal))
                })
        });
        if let Some(group) = terminal_group {
            if self.terminal_close_needs_confirm() {
                return;
            }
            self.layout.bench.merge_group(group);
            self.apply_active_tab();
            self.release_terminal_if_closed();
            self.normalize_terminal_focus();
        } else {
            if let Err(reason) = self.split_target_fits(PRIMARY_GROUP, SplitAxis::Horizontal) {
                self.status = StatusMessage::from(crate::i18n::tr(reason));
                return;
            }
            if !self.ensure_terminal_session() {
                return;
            }
            self.layout
                .bench
                .split(TabKind::Terminal, PRIMARY_GROUP, DockEdge::Right);
            self.apply_active_tab();
            self.adopt_split_terminal_pane();
        }
        self.status = StatusMessage::from(if self.dock().is_split() {
            crate::i18n::tr("state.msg.split_terminal_open")
        } else {
            crate::i18n::tr("state.msg.split_terminal_closed")
        });
        self.save();
    }

    pub fn dock_geometry_local(&self, card_w: f32, body_h: f32) -> DockGeometry {
        let mut geometry = self.dock().group_rects(
            DockRect {
                x: 0.0,
                y: 0.0,
                w: card_w,
                h: body_h,
            },
            lumen_core::layout::PANE_CARD_GAP,
        );
        if let Some(group) = self.expanded_group() {
            geometry.groups.retain(|(candidate, _)| *candidate == group);
            if let Some((_, rect)) = geometry.groups.first_mut() {
                rect.x = 0.0;
                rect.y = 0.0;
                rect.w = card_w;
                rect.h = body_h;
            }
            geometry.seams.clear();
        }
        geometry
    }

    pub(super) fn dock_geometry_abs(&self) -> DockGeometry {
        let widths = self.layout_widths();
        let card_x = widths.rail + widths.sidebar;
        let card_w = (widths.main - if widths.inspector > 0.0 { 0.0 } else { 6.0 }).max(120.0);
        let card_y = lumen_core::layout::APP_HEADER_H;
        let card_h = (self.content_height() - lumen_core::layout::APP_HEADER_H - 6.0).max(160.0);
        let body_h = (card_h - lumen_core::layout::STATUS_H).max(80.0);
        let mut geometry = self.dock().group_rects(
            DockRect {
                x: 0.0,
                y: 0.0,
                w: card_w,
                h: body_h,
            },
            lumen_core::layout::PANE_CARD_GAP,
        );
        for (_, rect) in &mut geometry.groups {
            rect.x += card_x;
            rect.y += card_y;
        }
        for seam in &mut geometry.seams {
            seam.rect.x += card_x;
            seam.rect.y += card_y;
            seam.node_rect.x += card_x;
            seam.node_rect.y += card_y;
        }
        if let Some(group) = self.expanded_group() {
            geometry.groups.retain(|(candidate, _)| *candidate == group);
            if let Some((_, rect)) = geometry.groups.first_mut() {
                rect.x = card_x;
                rect.y = card_y;
                rect.w = card_w;
                rect.h = body_h;
            }
            geometry.seams.clear();
        }
        geometry
    }

    /// The split pane drawn expanded over the whole dock card, when it still exists.
    pub fn expanded_group(&self) -> Option<u32> {
        let group = self.layout.expanded_group?;
        (self.dock().is_split() && self.dock().group(group).is_some()).then_some(group)
    }

    /// Expand the focused split pane over the card, or collapse it back.
    pub fn toggle_expand_pane(&mut self) {
        let group = self.focused_dock_group();
        if self.layout.expanded_group.is_some() {
            self.layout.expanded_group = None;
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.pane_sizes_restored"));
        } else if self.dock().is_split() && self.dock().group(group).is_some() {
            self.layout.expanded_group = Some(group);
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.pane_expanded"));
        } else {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.pane_nothing_to_expand"));
            return;
        }
        self.save();
    }

    /// Reset every split ratio to an even 50/50 split.
    pub fn equalize_pane_sizes(&mut self) {
        fn splits(layout: &lumen_core::dock::DockLayout, out: &mut Vec<u32>) {
            if let lumen_core::dock::DockLayout::Split {
                id, first, second, ..
            } = layout
            {
                out.push(*id);
                splits(first, out);
                splits(second, out);
            }
        }
        let mut ids = Vec::new();
        splits(self.dock().layout(), &mut ids);
        if ids.is_empty() {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.pane_no_splits"));
            return;
        }
        let mut changed = false;
        for id in ids {
            changed |= self.layout.bench.set_split_ratio(id, 0.5);
        }
        self.layout.expanded_group = None;
        self.status = StatusMessage::info(if changed {
            crate::i18n::tr("state.msg.pane_equalized")
        } else {
            crate::i18n::tr("state.msg.pane_already_even")
        });
        self.save();
    }

    pub(super) fn split_source_blocked(&self, tab: &TabKind, target_group: u32) -> bool {
        if self.layout.bench.group_of(tab) != Some(target_group) {
            return false;
        }
        self.layout
            .bench
            .group(target_group)
            .is_none_or(|model| model.tabs.len() <= 1)
    }

    pub(super) fn split_target_fits(
        &self,
        target_group: u32,
        axis: SplitAxis,
    ) -> Result<(), &'static str> {
        let gap = lumen_core::layout::PANE_CARD_GAP;
        let Some(rect) = self.dock_geometry_abs().group(target_group) else {
            return Err("state.msg.target_pane_not_found");
        };
        match axis {
            SplitAxis::Horizontal if rect.w < MIN_SPLIT_PANE_W * 2.0 + gap => {
                Err("state.msg.pane_too_narrow_to_split_horizontally")
            }
            SplitAxis::Vertical if rect.h < MIN_SPLIT_PANE_H * 2.0 + gap => {
                Err("state.msg.pane_too_short_to_split_vertically")
            }
            _ => Ok(()),
        }
    }

    pub(crate) fn open_tab_in_split(&mut self, tab: TabKind, axis: SplitAxis) {
        if self.open_destination(&tab) {
            return;
        }
        let edge = match axis {
            SplitAxis::Horizontal => DockEdge::Right,
            SplitAxis::Vertical => DockEdge::Bottom,
        };
        self.open_tab_in_split_at(tab, PRIMARY_GROUP, edge);
    }

    pub(crate) fn open_tab_in_split_at(&mut self, tab: TabKind, target_group: u32, edge: DockEdge) {
        if self.open_destination(&tab) {
            return;
        }
        if self.split_source_blocked(&tab, target_group) {
            self.status = StatusMessage::error(crate::i18n::tr(
                "state.msg.cannot_split_a_single_tab_pane_by_itself",
            ));
            return;
        }
        if let Err(reason) = self.split_target_fits(target_group, edge.axis()) {
            self.status = StatusMessage::from(crate::i18n::tr(reason));
            return;
        }
        if tab == TabKind::Terminal && !self.ensure_terminal_session() {
            return;
        }
        let shown = tab.clone();
        if self.layout.bench.split(tab, target_group, edge).is_none() {
            self.status = StatusMessage::error(crate::i18n::tr("state.msg.could_not_split_pane"));
            return;
        }
        self.layout.drag = Drag::None;
        self.apply_active_tab();
        // The pane just made takes the keyboard, whatever the primary strip turned to.
        if let Some(group) = self.layout.bench.group_of(&shown) {
            self.focus_pane(group);
        }
        self.settle_panes();
        self.status = StatusMessage::from(match edge {
            DockEdge::Left | DockEdge::Right => {
                crate::i18n::tr("state.msg.opened_split_pane_horizontally")
            }
            DockEdge::Top | DockEdge::Bottom => {
                crate::i18n::tr("state.msg.opened_split_pane_vertically")
            }
        });
        self.save();
    }

    pub fn split_tab_by_key(&mut self, key: &str, axis: SplitAxis) {
        let Some((group, tab)) = parse_dock_tab_key(key) else {
            return;
        };
        let edge = match axis {
            SplitAxis::Horizontal => DockEdge::Right,
            SplitAxis::Vertical => DockEdge::Bottom,
        };
        self.open_tab_in_split_at(tab, group, edge);
    }

    pub fn toggle_group_axis(&mut self, group: u32) {
        let Some((split_id, current_axis)) = self.dock().parent_split(group) else {
            return;
        };
        let next_axis = match current_axis {
            SplitAxis::Horizontal => SplitAxis::Vertical,
            SplitAxis::Vertical => SplitAxis::Horizontal,
        };
        let gap = lumen_core::layout::PANE_CARD_GAP;
        let geometry = self.dock_geometry_abs();
        if let Some(seam) = geometry.seam(split_id) {
            let fits = match next_axis {
                SplitAxis::Horizontal => seam.node_rect.w >= MIN_SPLIT_PANE_W * 2.0 + gap,
                SplitAxis::Vertical => seam.node_rect.h >= MIN_SPLIT_PANE_H * 2.0 + gap,
            };
            if !fits {
                self.status = StatusMessage::from(match next_axis {
                    SplitAxis::Horizontal => {
                        crate::i18n::tr("state.msg.node_too_narrow_to_split_horizontally")
                    }
                    SplitAxis::Vertical => {
                        crate::i18n::tr("state.msg.node_too_short_to_split_vertically")
                    }
                });
                return;
            }
        }
        if self.layout.bench.toggle_axis(group).is_some() {
            self.status =
                StatusMessage::info(crate::i18n::tr("state.msg.split_orientation_toggled"));
            self.save();
        }
    }

    pub(super) fn toggle_split_axis(&mut self) {
        self.toggle_group_axis(PRIMARY_GROUP);
    }

    pub fn request_window_command(&mut self, command: lumen_input::WindowCommand) {
        self.layout.pending_window_command = Some(command);
    }

    pub fn take_window_command(&mut self) -> Option<lumen_input::WindowCommand> {
        self.layout.pending_window_command.take()
    }

    pub(crate) fn group_has_terminal(&self, group: u32) -> bool {
        self.dock()
            .group(group)
            .is_some_and(|model| model.tabs.contains(&TabKind::Terminal))
    }

    pub(super) fn close_split_dock(&mut self) {
        let has_terminal = self
            .dock()
            .leaf_groups()
            .into_iter()
            .any(|group| group != PRIMARY_GROUP && self.group_has_terminal(group));
        if has_terminal && self.terminal_close_needs_confirm() {
            return;
        }
        self.layout.bench.merge_all();
        self.layout.expanded_group = None;
        self.apply_active_tab();
        self.settle_panes();
        self.release_terminal_if_closed();
        self.normalize_terminal_focus();
        self.status = StatusMessage::info(crate::i18n::tr("state.msg.split_terminal_closed"));
        self.save();
    }

    /// Close a split pane with its tabs: the tabs close, they are not merged
    /// into the primary strip). When the pane had focus, focus moves to the neighbour that takes
    /// its place; closing another pane leaves focus alone.
    pub fn close_dock_group(&mut self, group: u32) {
        if group == PRIMARY_GROUP {
            return;
        }
        if self.group_has_terminal(group) && self.terminal_close_needs_confirm() {
            return;
        }
        let Some(model) = self.layout.bench.group(group) else {
            return;
        };
        // Files, the diff and the page close what stands behind their tab too.
        for tab in model.tabs.clone() {
            if self.close_viewer_tab(&tab) && self.layout.bench.contains(&tab) {
                // Unsaved edits: the pane stays while the question is up.
                return;
            }
        }
        if self.layout.bench.group(group).is_none() || self.layout.bench.close_group(group) {
            if self.layout.expanded_group == Some(group) {
                self.layout.expanded_group = None;
            }
            self.apply_active_tab();
            self.settle_panes();
            self.release_terminal_if_closed();
            self.normalize_terminal_focus();
            self.save();
        }
    }

    /// Close a file, diff or browser tab the way the centre strip does: the buffer (asking
    /// about unsaved edits), the diff or the page goes with it. False for other kinds.
    fn close_viewer_tab(&mut self, kind: &TabKind) -> bool {
        match kind {
            TabKind::Editor(path) => self.close_editor_centre_tab(path),
            TabKind::Diff => self.close_diff_centre_tab(),
            TabKind::Browser => self.browser_close_panel(),
            _ => return false,
        }
        true
    }

    pub fn select_group_tab(&mut self, group: u32, kind: &TabKind) {
        if self.layout.bench.select(group, kind) {
            if group == PRIMARY_GROUP {
                self.apply_active_tab();
            }
            if self.dock().is_split() {
                self.focus_pane(group);
                self.settle_panes();
            }
            if *kind == TabKind::Terminal {
                self.set_focus(FocusArea::Terminal);
            } else if self.focus() == FocusArea::Terminal {
                self.set_focus(FocusArea::Chat);
            }
            self.save();
        }
    }

    pub fn cycle_group_tab(&mut self, group: u32, delta: i32) {
        let next_tab = {
            let Some(model) = self.layout.bench.group(group) else {
                return;
            };
            let len = model.tabs.len();
            if len <= 1 {
                return;
            }
            let Some(current) = model.tabs.iter().position(|tab| *tab == model.active) else {
                return;
            };
            let next = ((current as i32 + delta).rem_euclid(len as i32)) as usize;
            model.tabs.get(next).cloned()
        };
        if let Some(kind) = next_tab {
            self.select_group_tab(group, &kind);
        }
    }

    pub fn close_group_tab(&mut self, group: u32, kind: &TabKind) {
        if group == PRIMARY_GROUP {
            // Same path as Cmd+W so the last-tab rule is identical everywhere.
            if self.tabs().tabs.contains(kind) {
                self.close_tab(&tab_id_from_kind(kind));
            }
            return;
        }
        if self.guard_pinned_tab_close(group, kind) {
            return;
        }
        self.close_group_tab_confirmed(group, kind);
    }

    pub(crate) fn close_group_tab_confirmed(&mut self, group: u32, kind: &TabKind) {
        if group == PRIMARY_GROUP {
            if self.tabs().tabs.contains(kind) {
                self.close_tab_confirmed(&tab_id_from_kind(kind));
            }
            return;
        }
        if *kind == TabKind::Terminal && self.terminal_close_needs_confirm() {
            return;
        }
        if self.layout.bench.group_of(kind) == Some(group) && self.close_viewer_tab(kind) {
            if !self.layout.bench.contains(kind) {
                self.note_tab_closed(kind.clone());
                // Closing in a pane leaves the keyboard there.
                if self.dock().group(group).is_some() {
                    self.focus_pane(group);
                }
                self.settle_panes();
                self.save();
            }
            return;
        }
        if self.layout.bench.close_in(group, kind).removed {
            self.note_tab_closed(kind.clone());
            self.settle_panes();
            self.release_terminal_if_closed();
            self.normalize_terminal_focus();
            self.save();
        }
    }

    pub fn move_tab_to_group(&mut self, kind: &TabKind, target_group: u32) {
        let source_group = self.layout.bench.group_of(kind);
        if source_group == Some(PRIMARY_GROUP)
            && target_group != PRIMARY_GROUP
            && self.tabs().tabs.len() <= 1
        {
            self.status = StatusMessage::error(crate::i18n::tr(
                "state.msg.cannot_move_the_only_primary_tab_into_a_split_pane",
            ));
            return;
        }
        if self.layout.bench.move_to(kind, target_group) {
            if source_group == Some(PRIMARY_GROUP) || target_group == PRIMARY_GROUP {
                self.apply_active_tab();
            }
            self.focus_pane(target_group);
            self.settle_panes();
            self.normalize_terminal_focus();
            self.save();
        }
    }
}
