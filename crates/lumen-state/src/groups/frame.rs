//! Pointer, hover, open menus and one-shot motion cues.

use crate::ScrollGlide;
use crate::layout::TOOLTIP_DELAY;
use std::time::Duration;
use std::time::Instant;

use crate::menus::MenuSession;
use crate::types::ContextMenuState;

/// Pointer, hover, open menus and one-shot motion cues.
pub(crate) struct FrameState {
    pub(crate) pointer: (f32, f32),
    /// Element the runtime last moved keyboard focus to, for fields that draw a focus ring.
    pub(crate) element_focus: Option<String>,
    pub(crate) context_menu: Option<ContextMenuState>,
    pub(crate) menu: MenuSession,
    /// Serial of the editor reveal flash (a link opened an already-visible document).
    pub(crate) editor_reveal_flash: Option<u64>,
    /// Serial of the terminal pane focus rim flash.
    pub(crate) pane_focus_serial: u64,
    /// Serial of the chat composer glow (text handed to the composer to finish).
    pub(crate) composer_glow: Option<u64>,
    /// Smooth scroll to the settings target (`behavior: 'smooth'`, 200 ms ease-in-out).
    pub(crate) settings_glide: Option<ScrollGlide>,
    /// Smooth scroll of the code viewer to a jumped symbol.
    pub(crate) viewer_glide: Option<ScrollGlide>,
    /// Workspace the reveal action brought into view: path, when, serial.
    pub(crate) workspace_reveal: Option<(String, Instant, u64)>,
    pub(crate) workspace_reveal_serial: u64,
    pub(crate) hovered: Option<String>,
    /// An OS drag is hovering the sidebar with a folder: the drop overlay shows.
    pub(crate) os_drop_sidebar_hover: bool,
    hover_since: Option<Instant>,
    /// Dock seam the pointer rests over and when it entered, for the 200ms gutter delay.
    seam_hover: Option<SeamHover>,
    tooltip_shown: bool,
}

impl FrameState {
    pub(crate) fn new() -> Self {
        Self {
            pointer: (0.0, 0.0),
            element_focus: None,
            context_menu: None,
            menu: MenuSession::default(),
            editor_reveal_flash: None,
            pane_focus_serial: 0,
            composer_glow: None,
            settings_glide: None,
            viewer_glide: None,
            workspace_reveal: None,
            workspace_reveal_serial: 0,
            hovered: None,
            os_drop_sidebar_hover: false,
            hover_since: None,
            seam_hover: None,
            tooltip_shown: false,
        }
    }

    /// Point at `key`: a new target restarts the tooltip clock and the seam delay.
    pub(crate) fn hover(&mut self, key: Option<String>) {
        if self.hovered == key {
            return;
        }
        self.hovered = key;
        self.hover_since = self.hovered.as_ref().map(|_| Instant::now());
        self.tooltip_shown = false;
        self.seam_hover = self
            .hovered
            .as_ref()
            .filter(|hovered| hovered.starts_with("resize.split."))
            .map(|hovered| SeamHover {
                key: hovered.clone(),
                since: Instant::now(),
                lit: false,
            });
    }

    /// Forget the hover target, as a workspace switch does.
    pub(crate) fn clear_hover(&mut self) {
        self.hovered = None;
        self.hover_since = None;
        self.tooltip_shown = false;
        self.seam_hover = None;
    }

    /// Hide the tooltip and start its delay again, after a tick a slow frame may have stretched.
    pub(crate) fn restart_hover_clock(&mut self) {
        self.tooltip_shown = false;
        if self.hovered.is_some() {
            self.hover_since = Some(Instant::now());
        }
    }

    /// True once the pointer rested on dock seam `key` for 200ms, so that a pointer passing over it
    /// does not light it up.
    #[must_use]
    pub(crate) fn seam_hot(&self, key: &str) -> bool {
        self.seam_hover
            .as_ref()
            .is_some_and(|seam| seam.lit && seam.key == key)
    }

    pub(crate) fn tooltip_ready(&self) -> bool {
        self.tooltip_shown
            && self
                .hover_since
                .is_some_and(|since| since.elapsed() >= TOOLTIP_DELAY)
    }

    /// Repaint when a hovered dock seam crosses the 200ms delay.
    pub(crate) fn sync_seam_hover(&mut self) -> bool {
        let Some(seam) = self.seam_hover.as_mut() else {
            return false;
        };
        if !seam.lit
            && seam.since.elapsed() >= Duration::from_millis(200)
            && self.hovered.as_deref() == Some(seam.key.as_str())
        {
            seam.lit = true;
            return true;
        }
        false
    }

    /// Show the hover tooltip once the pointer rested long enough; hide it with the hover.
    pub(crate) fn tick_tooltip(&mut self) -> bool {
        let mut changed = false;
        if self.hovered.is_some()
            && !self.tooltip_shown
            && self
                .hover_since
                .is_some_and(|since| since.elapsed() >= TOOLTIP_DELAY)
        {
            self.tooltip_shown = true;
            changed = true;
        }
        if self.hovered.is_none() {
            self.tooltip_shown = false;
        }
        changed
    }

    pub(crate) fn tooltip_pending(&self) -> bool {
        self.hovered.is_some()
            && !self.tooltip_ready()
            && self
                .hover_since
                .is_some_and(|since| since.elapsed() < Duration::from_millis(500))
    }
}

impl crate::State {
    /// Whether the element `key` has keyboard focus.
    #[must_use]
    pub fn tb_focused(&self, key: &str) -> bool {
        self.frame.element_focus.as_deref() == Some(key)
    }
}

/// The dock seam the pointer rests on; `lit` once it rested long enough to show the gutter.
struct SeamHover {
    key: String,
    since: Instant,
    lit: bool,
}
