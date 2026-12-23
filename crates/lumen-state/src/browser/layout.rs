//! Geometry of the browser pane shared by the view and pointer routing.
//!
//! The browser fills the centre pane (below the tab strip, above the status bar) like any other
//! pane. The page viewport sits right of the tab list and above the console/network logs;
//! pointer positions are converted to page-local CSS pixels with the same numbers the view
//! lays out.

/// Pane header height: the toolbar is the first row, so there is none.
const HEADER_H: f32 = 0.0;
/// Toolbar (address row) height.
const ADDRESS_H: f32 = 41.0;
/// Find row height when open.
const FIND_H: f32 = 38.0;
/// Footer height (device presets).
const FOOTER_H: f32 = 36.0;
/// Tab list width.
const TABS_W: f32 = 216.0;
/// Console/network log height.
const LOGS_H: f32 = 178.0;

/// Panel and page-viewport rectangles in window logical px.
/// The optional parts of the pane and the room each takes (zero when hidden).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BrowserChrome {
    pub tabs_w: f32,
    pub logs_h: f32,
    pub footer_h: f32,
}

impl BrowserChrome {
    /// Below this pane width the page list only shows when the pane has room to spare.
    const PAGES_MIN_PANE_W: f32 = 620.0;

    pub(super) fn new(panel_w: f32, pages_hidden: bool, devtools: bool) -> Self {
        Self {
            tabs_w: if pages_hidden || panel_w < Self::PAGES_MIN_PANE_W {
                0.0
            } else {
                TABS_W
            },
            logs_h: if devtools { LOGS_H } else { 0.0 },
            footer_h: if devtools { FOOTER_H } else { 0.0 },
        }
    }
}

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
    /// Compute the pane and viewport rectangles for a centre pane at `(x, y)` of `w` x `h`.
    pub(super) fn for_pane(
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        find_open: bool,
        chrome: BrowserChrome,
    ) -> Self {
        let panel_w = w.max(320.0);
        let panel_h = h.max(260.0);
        let panel_x = x.floor();
        let panel_y = y.floor();
        let find_extra = if find_open { FIND_H + 1.0 } else { 0.0 };
        let body_h =
            (panel_h - HEADER_H - ADDRESS_H - chrome.footer_h - 2.0 - find_extra).max(160.0);
        let page_w = (panel_w - chrome.tabs_w).max(160.0);
        let viewport_x = panel_x
            + if chrome.tabs_w > 0.0 {
                chrome.tabs_w + 1.0
            } else {
                0.0
            };
        let viewport_y =
            panel_y + HEADER_H + ADDRESS_H + if find_open { 1.0 + FIND_H } else { 0.0 } + 1.0;
        let viewport_w = page_w;
        let viewport_h = (body_h - chrome.logs_h).max(80.0);
        Self {
            panel_x,
            panel_y,
            panel_w,
            panel_h,
            tabs_w: chrome.tabs_w,
            body_h,
            page_w,
            viewport_x,
            viewport_y,
            viewport_w,
            viewport_h,
            logs_h: chrome.logs_h,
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

    const FULL: BrowserChrome = BrowserChrome {
        tabs_w: TABS_W,
        logs_h: LOGS_H,
        footer_h: FOOTER_H,
    };

    #[test]
    fn hidden_parts_give_their_room_to_the_page() {
        let full = BrowserLayout::for_pane(0.0, 0.0, 900.0, 800.0, false, FULL);
        let clean = BrowserChrome::new(900.0, true, false);
        let bare = BrowserLayout::for_pane(0.0, 0.0, 900.0, 800.0, false, clean);
        assert!(bare.viewport_h > full.viewport_h + LOGS_H);
        assert_eq!(bare.viewport_x, 0.0);
        assert_eq!(bare.viewport_w, 900.0);
        assert_eq!(BrowserChrome::new(500.0, false, false).tabs_w, 0.0);
    }

    #[test]
    fn layout_fills_the_pane_and_shifts_for_the_find_row() {
        let wide = BrowserLayout::for_pane(296.0, 63.0, 866.0, 895.0, false, FULL);
        assert_eq!(wide.panel_w, 866.0);
        assert_eq!(wide.panel_h, 895.0);
        assert_eq!(wide.panel_x, 296.0);
        assert_eq!(wide.viewport_x, 296.0 + TABS_W + 1.0);
        assert_eq!(wide.viewport_y, 63.0 + ADDRESS_H + 1.0);
        let with_find = BrowserLayout::for_pane(296.0, 63.0, 866.0, 895.0, true, FULL);
        assert_eq!(with_find.viewport_y - wide.viewport_y, FIND_H + 1.0);
        assert_eq!(wide.body_h - with_find.body_h, FIND_H + 1.0);
        // Tiny panes clamp to a usable minimum.
        let small = BrowserLayout::for_pane(0.0, 0.0, 200.0, 100.0, false, FULL);
        assert!(small.panel_w >= 320.0 && small.panel_h >= 260.0);
    }

    #[test]
    fn pointer_conversion_stays_inside_the_page_viewport() {
        let layout = BrowserLayout::for_pane(296.0, 63.0, 866.0, 895.0, false, FULL);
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
