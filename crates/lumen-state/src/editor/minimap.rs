//! Minimap beside the code: which files show it and how a click scrolls the file.

use crate::State;

/// Press strips along the minimap's height (shared with the view).
pub(crate) const MINIMAP_STRIPS: usize = 20;

/// Narrowest file view that still shows a minimap.
const MIN_WIDTH_FOR_MINIMAP: f32 = 360.0;

impl State {
    /// Whether the code view draws the minimap for the open file at `width`.
    pub fn minimap_visible(&self, width: f32) -> bool {
        if !self.app.settings_ui.prefs.editor_minimap || width < MIN_WIDTH_FOR_MINIMAP {
            return false;
        }
        self.preview.viewer.as_ref().is_some_and(|viewer| {
            !viewer.is_binary && viewer.image_png.is_none() && !viewer.lines.is_empty()
        })
    }

    /// Scroll the file view so the line at `fraction` (0..1) of the minimap sits mid-screen.
    pub fn minimap_jump(&mut self, fraction: f32) {
        let Some(count) = self
            .preview
            .viewer
            .as_ref()
            .map(|viewer| viewer.lines.len())
        else {
            return;
        };
        let line = lumen_editor::minimap::line_at(count, fraction);
        let top = self.viewer_scroll_for_line(line);
        let view = self.viewer_view_height().unwrap_or(0.0);
        let target = (top - view * 0.5).clamp(0.0, self.max_viewer_scroll());
        if (self.preview.viewer_scroll - target).abs() > f32::EPSILON {
            self.preview.viewer_scroll = target;
            self.mark_dirty();
        }
    }

    /// Begin a minimap drag at pointer `y`, jumping to `fraction` first and anchoring the
    /// current scroll so subsequent pointer moves scroll proportionally to the document.
    pub(crate) fn minimap_press(&mut self, y: f32) {
        let Some((total_h, view_h)) = self.viewer_reported_extent() else {
            return;
        };
        let max = (total_h - view_h).max(0.0);
        let start = self.preview.viewer_scroll.min(max);
        self.composer.fields.minimap_drag = Some((y, start, total_h, view_h));
    }

    /// Continue a minimap drag: moving the pointer by `view_h` scrolls the whole document.
    /// Returns whether the scroll offset changed.
    pub(crate) fn minimap_drag_to(
        &mut self,
        y0: f32,
        scroll0: f32,
        total_h: f32,
        view_h: f32,
        y: f32,
    ) -> bool {
        if view_h <= 0.0 || total_h <= 0.0 {
            return false;
        }
        let max = (total_h - view_h).max(0.0);
        let target = (scroll0 + (y - y0) / view_h * total_h).clamp(0.0, max);
        if (self.preview.viewer_scroll - target).abs() > f32::EPSILON {
            self.preview.viewer_scroll = target;
            self.mark_dirty();
            true
        } else {
            false
        }
    }
}
