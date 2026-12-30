//! Drop previews while a tab, workspace card or project header is dragged.

use lumen_core::dock::DockDropZone;

use crate::State;
use crate::drag::{Drag, TabDrag, WorkspaceDrag, WorkspaceDropZone};
use crate::tabs::parse_dock_tab_key;

impl State {
    /// Recompute the drop preview of a moving tab drag for the pointer at `(x, y)`. True when the
    /// preview changed.
    pub(super) fn update_tab_drag_preview(&mut self, x: f32, y: f32) -> bool {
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
    pub(super) fn update_workspace_drag_preview(&mut self) -> bool {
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
    pub(super) fn update_project_drag_preview(&mut self) -> bool {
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
}
