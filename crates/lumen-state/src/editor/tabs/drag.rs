//! Tab order: drag, cycling and middle click.

use super::*;

impl State {
    /// Slot index of the active editor tab (when a real buffer is in front).
    pub fn active_editor_tab_index(&self) -> Option<usize> {
        let active = self.code.tools.tabs.active;
        self.code
            .tools
            .tabs
            .slots
            .get(active)
            .is_some_and(|slot| slot.id != 0)
            .then_some(active)
    }

    /// Open editor tabs in cycling order: most-recent for `TabOrder::MostRecent`, strip order
    /// otherwise.
    pub(super) fn editor_tab_cycle_order(&self) -> Vec<usize> {
        let slots = &self.code.tools.tabs.slots;
        if self.app.settings_ui.prefs.tab_order != crate::TabOrder::MostRecent {
            return slots
                .iter()
                .enumerate()
                .filter(|(_, slot)| slot.id != 0)
                .map(|(index, _)| index)
                .collect();
        }
        let path_of = |index: usize| -> Option<&str> {
            let slot = slots.get(index)?;
            if slot.id == 0 {
                return None;
            }
            if slot.payload.is_none() {
                self.preview
                    .viewer
                    .as_ref()
                    .map(|viewer| viewer.path.as_str())
            } else {
                slot.payload.as_ref().map(|p| p.viewer.path.as_str())
            }
        };
        let mut order = Vec::new();
        for path in &self.code.tools.tabs.recent_buffers {
            if let Some(index) = slots.iter().enumerate().find_map(|(index, slot)| {
                (slot.id != 0 && path_of(index) == Some(path.as_str())).then_some(index)
            }) && !order.contains(&index)
            {
                order.push(index);
            }
        }
        for (index, slot) in slots.iter().enumerate() {
            if slot.id != 0 && !order.contains(&index) {
                order.push(index);
            }
        }
        order
    }

    /// Ctrl+Tab over the editor tab strip: step in recency or strip order and show the switcher.
    pub fn cycle_editor_tab(&mut self, delta: i32) {
        let order = self.editor_tab_cycle_order();
        let len = order.len();
        if len <= 1 {
            return;
        }
        let current = order
            .iter()
            .position(|index| *index == self.code.tools.tabs.active)
            .unwrap_or(0);
        let next_pos = ((current as i32 + delta).rem_euclid(len as i32)) as usize;
        let Some(&target) = order.get(next_pos) else {
            return;
        };
        self.switch_editor_tab(target);
        let slots = &self.code.tools.tabs.slots;
        let items: Vec<crate::TabSwitcherItem> = order
            .iter()
            .map(|&index| {
                let slot = &slots[index];
                let (path, dirty) = if slot.payload.is_none() {
                    (
                        self.preview
                            .viewer
                            .as_ref()
                            .map(|v| v.path.clone())
                            .unwrap_or_default(),
                        self.code.editor.as_ref().is_some_and(|editor| editor.dirty),
                    )
                } else {
                    let payload = slot.payload.as_ref();
                    (
                        payload.map(|p| p.viewer.path.clone()).unwrap_or_default(),
                        payload
                            .and_then(|p| p.editor.as_ref())
                            .is_some_and(|editor| editor.dirty),
                    )
                };
                crate::TabSwitcherItem {
                    label: file_title(&path),
                    detail: path,
                    active: index == target,
                    dirty,
                    pinned: slot.pinned,
                    preview: slot.preview && self.app.settings_ui.prefs.preview_tabs,
                }
            })
            .collect();
        self.show_tab_switcher(items, next_pos);
    }

    /// Middle-click closes the tab under the pointer without switching to it: `editor.tab.N`
    /// closes a buffer, and the shell tab keys (`tab.*`, `dock.<n>.tab.*`) close that tab.
    /// Pinned tabs never close on middle-click.
    pub fn handle_middle_click(&mut self, key: Option<&str>) -> bool {
        if let Some(rest) = key.and_then(|key| key.strip_prefix("editor.tab.")) {
            if let Ok(index) = rest.parse::<usize>()
                && self.editor_tabs().iter().any(|tab| tab.index == index)
            {
                if self.editor_tab_pinned(index) {
                    return false;
                }
                self.close_editor_tab(index);
                return true;
            }
            return false;
        }
        self.handle_tab_middle_click(key)
    }

    /// Move the tab at `from` so it sits at index `to` (both clamped into the strip and the
    /// tab's pin group). Moving makes a preview tab permanent.
    pub fn move_editor_tab(&mut self, from: usize, to: usize) -> bool {
        let len = self.code.tools.tabs.slots.len();
        if from >= len || len < 2 || self.code.tools.tabs.slots[from].id == 0 {
            return false;
        }
        let pinned_count = self.pinned_insert_index();
        let slot_pinned = self.code.tools.tabs.slots[from].pinned;
        let (lo, hi) = if slot_pinned {
            (0, pinned_count.saturating_sub(1))
        } else {
            (pinned_count, len - 1)
        };
        let to = to.clamp(lo, hi);
        if from == to {
            return false;
        }
        let active_id = self
            .code
            .tools
            .tabs
            .slots
            .get(self.code.tools.tabs.active)
            .map(|slot| slot.id);
        let mut slot = self.code.tools.tabs.slots.remove(from);
        slot.preview = false;
        self.code.tools.tabs.slots.insert(to, slot);
        if let Some(active_id) = active_id
            && let Some(index) = self
                .code
                .tools
                .tabs
                .slots
                .iter()
                .position(|slot| slot.id == active_id)
        {
            self.code.tools.tabs.active = index;
        }
        self.save();
        true
    }

    /// A press on a tab (`editor.tab.N`) may become a drag reorder.
    pub(crate) fn editor_tab_drag_start(&mut self, key: Option<&str>, x: f32) {
        let Some(index) = key.and_then(parse_tab_key) else {
            self.code.tools.tabs.tab_drag = None;
            return;
        };
        self.code.tools.tabs.tab_drag = Some((index, x));
    }

    /// While dragging, hovering over another tab moves the held tab to that position.
    pub(crate) fn editor_tab_drag_over(&mut self, key: Option<&str>) {
        let Some((from, start_x)) = self.code.tools.tabs.tab_drag else {
            return;
        };
        let _ = start_x;
        let Some(to) = key.and_then(parse_tab_key) else {
            return;
        };
        if to == from || to >= self.code.tools.tabs.slots.len() {
            return;
        }
        if self.move_editor_tab(from, to) {
            self.code.tools.tabs.tab_drag = Some((to, start_x));
        }
    }

    /// Release ends a tab drag.
    pub(crate) fn editor_tab_drag_end(&mut self) {
        self.code.tools.tabs.tab_drag = None;
    }
}
