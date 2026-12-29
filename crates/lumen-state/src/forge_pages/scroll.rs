//! Scrolling of the forge pages.

use crate::State;
use crate::extents::ScrollRegion;

impl State {
    fn page_max_scroll(&self, region: ScrollRegion, fallback: f32) -> f32 {
        if let Some((content, view)) = self.layout.extents.extent(region) {
            (content - view).max(0.0)
        } else {
            fallback
        }
    }

    pub(crate) fn max_forge_tasks_scroll(&mut self) -> f32 {
        let items = self.forge.tasks.visible_tasks().len();
        let fallback = (items as f32 * 56.0 + 180.0 - 500.0).max(0.0);
        self.page_max_scroll(ScrollRegion::Tasks, fallback)
    }

    pub(crate) fn scroll_forge_tasks(&mut self, delta: f32) {
        if !delta.is_finite() {
            return;
        }
        let max = self.max_forge_tasks_scroll();
        self.forge.tasks.scroll = (self.forge.tasks.scroll - delta).clamp(0.0, max);
    }

    pub(crate) fn max_forge_pr_scroll(&mut self) -> f32 {
        let fallback = if self.forge.pr.detail.is_some() {
            400.0
        } else {
            0.0
        };
        self.page_max_scroll(ScrollRegion::PullRequest, fallback)
    }

    pub(crate) fn scroll_forge_pr(&mut self, delta: f32) {
        if !delta.is_finite() {
            return;
        }
        let max = self.max_forge_pr_scroll();
        self.forge.pr.scroll = (self.forge.pr.scroll - delta).clamp(0.0, max);
    }
}
