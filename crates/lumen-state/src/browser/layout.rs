//! Geometry of the browser panel shared by the view and pointer routing.
//!
//! The panel is a centered overlay whose size is clamped to the window. The
//! page viewport sits right of the tab list and above the console/network
//! logs; pointer positions are converted to page-local CSS pixels with the
//! same numbers the view lays out.

/// Panel header height.
const HEADER_H: f32 = 44.0;
/// Address row height.
const ADDRESS_H: f32 = 44.0;
/// Find row height when open.
const FIND_H: f32 = 38.0;
/// Footer height.
const FOOTER_H: f32 = 68.0;
/// Tab list width.
const TABS_W: f32 = 216.0;
/// Console/network log height.
const LOGS_H: f32 = 178.0;

/// Panel and page-viewport rectangles in window logical px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct BrowserLayout {
    pub panel_x: f32,
    pub panel_y: f32,
    pub panel_w: f32,
    pub panel_h: f32,
    pub tabs_w: f32,
    pub body_h: f32,
    pub page_w: f32,
    pub viewport_x: f32,
    pub viewport_y: f32,
    pub viewport_w: f32,
    pub viewport_h: f32,
    pub logs_h: f32,
    pub find_open: bool,
}

impl BrowserLayout {
    /// Compute the panel and viewport rectangles for a window of `width` x `height`.
    pub(super) fn for_window(width: f32, height: f32, find_open: bool) -> Self {
        let panel_w = (width - 96.0)
            .clamp(720.0, 1180.0)
            .min((width - 24.0).max(320.0));
        let panel_h = (height - 72.0)
            .clamp(460.0, 760.0)
            .min((height - 24.0).max(260.0));
        let panel_x = ((width - panel_w) * 0.5).floor();
        let panel_y = ((height - panel_h) * 0.5).floor();
        let find_extra = if find_open { FIND_H + 1.0 } else { 0.0 };
        let body_h = (panel_h - HEADER_H - ADDRESS_H - FOOTER_H - 3.0 - find_extra).max(160.0);
        let page_w = (panel_w - TABS_W).max(240.0);
        let viewport_x = panel_x + TABS_W + 1.0;
        let viewport_y =
            panel_y + HEADER_H + 1.0 + ADDRESS_H + if find_open { 1.0 + FIND_H } else { 0.0 } + 1.0;
        let viewport_w = page_w;
        let viewport_h = (body_h - LOGS_H).max(80.0);
        Self {
            panel_x,
            panel_y,
            panel_w,
            panel_h,
            tabs_w: TABS_W,
            body_h,
            page_w,
            viewport_x,
            viewport_y,
            viewport_w,
            viewport_h,
            logs_h: LOGS_H,
            find_open,
        }
    }

    /// True when the window point is inside the page viewport.
    pub(super) fn contains_page(&self, x: f32, y: f32) -> bool {
        x >= self.viewport_x
            && x < self.viewport_x + self.viewport_w
            && y >= self.viewport_y
            && y < self.viewport_y + self.viewport_h
    }

    /// Page-local CSS pixel coordinates for a window point inside the viewport.
    pub(super) fn page_point(&self, x: f32, y: f32) -> Option<(f64, f64)> {
        self.contains_page(x, y).then(|| {
            (
                f64::from(x - self.viewport_x),
                f64::from(y - self.viewport_y),
            )
        })
    }

    /// Page-local coordinates without the bounds check (clamped to the viewport),
    /// used for pointer release/drag outside the page.
    pub(super) fn clamped_page_point(&self, x: f32, y: f32) -> (f64, f64) {
        let px = (x - self.viewport_x).clamp(0.0, self.viewport_w.max(1.0));
        let py = (y - self.viewport_y).clamp(0.0, self.viewport_h.max(1.0));
        (f64::from(px), f64::from(py))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_matches_window_clamps_and_find_row() {
        let wide = BrowserLayout::for_window(1440.0, 900.0, false);
        assert_eq!(wide.panel_w, 1180.0);
        assert_eq!(wide.panel_h, 760.0);
        assert_eq!(wide.panel_x, 130.0);
        assert_eq!(wide.panel_y, 70.0);
        assert_eq!(wide.viewport_x, 130.0 + TABS_W + 1.0);
        assert_eq!(wide.viewport_y, 70.0 + 90.0);
        let with_find = BrowserLayout::for_window(1440.0, 900.0, true);
        assert_eq!(with_find.viewport_y - wide.viewport_y, FIND_H + 1.0);
        assert_eq!(wide.body_h - with_find.body_h, FIND_H + 1.0);
        // Small windows clamp to their available space.
        let small = BrowserLayout::for_window(500.0, 400.0, false);
        assert!(small.panel_x >= 0.0 && small.panel_w <= 500.0);
        assert!(small.panel_y >= 0.0 && small.panel_h <= 400.0);
    }

    #[test]
    fn pointer_conversion_stays_inside_the_page_viewport() {
        let layout = BrowserLayout::for_window(1440.0, 900.0, false);
        assert_eq!(
            layout.page_point(layout.viewport_x + 10.0, layout.viewport_y + 20.0),
            Some((10.0, 20.0))
        );
        assert_eq!(
            layout.page_point(layout.viewport_x - 1.0, layout.viewport_y),
            None
        );
        assert_eq!(
            layout.clamped_page_point(layout.viewport_x - 5.0, layout.viewport_y - 7.0),
            (0.0, 0.0)
        );
        assert!(layout.contains_page(
            layout.viewport_x + layout.viewport_w - 1.0,
            layout.viewport_y + layout.viewport_h - 1.0
        ));
    }
}
