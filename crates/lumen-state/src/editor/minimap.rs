//! Minimap beside the code: which files show it and how a click scrolls the file.

use crate::State;

/// Narrowest file view that still shows a minimap.
const MIN_WIDTH_FOR_MINIMAP: f32 = 360.0;

impl State {
    /// Whether the code view draws the minimap for the open file at `width`.
    pub fn minimap_visible(&self, width: f32) -> bool {
        if !self.settings_ui.prefs.editor_minimap || width < MIN_WIDTH_FOR_MINIMAP {
            return false;
        }
        self.viewer.as_ref().is_some_and(|viewer| {
            !viewer.is_binary && viewer.image_png.is_none() && !viewer.lines.is_empty()
        })
    }

    /// Scroll the file view so the line at `fraction` (0..1) of the minimap sits mid-screen.
    pub fn minimap_jump(&mut self, fraction: f32) {
        let Some(count) = self.viewer.as_ref().map(|viewer| viewer.lines.len()) else {
            return;
        };
        let line = lumen_editor::minimap::line_at(count, fraction);
        let top = self.viewer_scroll_for_line(line);
        let view = self.viewer_view_height().unwrap_or(0.0);
        let target = (top - view * 0.5).clamp(0.0, self.max_viewer_scroll());
        if (self.viewer_scroll - target).abs() > f32::EPSILON {
            self.viewer_scroll = target;
            self.mark_dirty();
        }
    }
}
