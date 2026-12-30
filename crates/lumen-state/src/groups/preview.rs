//! The viewer, lightbox, browser panel and device screen.

use crate::browser::BrowserUi;
use crate::editor::ImageView;
use crate::emulator_screen;
use crate::image_lightbox;
use crate::types::ViewerState;

/// The viewer, lightbox, browser panel and device screen.
pub(crate) struct Preview {
    pub(crate) viewer: Option<ViewerState>,
    /// Image viewer controls: zoom, pan, rotation, checkerboard, playback frame.
    pub(crate) image_view: ImageView,
    pub(crate) viewer_scroll: f32,
    pub(crate) viewer_preview: bool,
    /// Markdown preview side by side with the source in the viewer.
    pub(crate) viewer_split_preview: bool,
    /// The live device screen on the Mobile page.
    pub(crate) emulator_screen: emulator_screen::ScreenUi,
    pub(crate) browser_profile: Option<lumen_integrations::browser::BrowserProfile>,
    /// The menu under the browser's reload button.
    pub(crate) browser_reload_menu: bool,
    /// Browser panel state (address bar, tabs, find, logs, device).
    pub(crate) browser_ui: BrowserUi,
    pub(crate) lightbox: image_lightbox::LightboxState,
}

impl Preview {
    pub(crate) fn new() -> Self {
        Self {
            viewer: None,
            image_view: ImageView::default(),
            viewer_scroll: 0.0,
            viewer_preview: false,
            viewer_split_preview: false,
            emulator_screen: emulator_screen::ScreenUi::default(),
            browser_profile: None,
            browser_reload_menu: false,
            browser_ui: BrowserUi::default(),
            lightbox: image_lightbox::LightboxState::default(),
        }
    }

    /// Toggle the rendered page; it replaces the split view.
    pub(crate) fn toggle_rendered(&mut self) {
        self.viewer_preview = !self.viewer_preview;
        if self.viewer_preview {
            self.viewer_split_preview = false;
        }
        self.viewer_scroll = 0.0;
    }

    /// Toggle source and rendered page side by side; it replaces the rendered page.
    pub(crate) fn toggle_split(&mut self) {
        self.viewer_split_preview = !self.viewer_split_preview;
        if self.viewer_split_preview {
            self.viewer_preview = false;
        }
        self.viewer_scroll = 0.0;
    }

    pub(crate) fn show_source(&mut self) {
        self.viewer_preview = false;
        self.viewer_split_preview = false;
        self.viewer_scroll = 0.0;
    }
}
