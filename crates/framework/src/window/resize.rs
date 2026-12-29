//! Resize coalescing and the one-time `LUMEN_WINDOW_DEBUG` switch.

use std::sync::OnceLock;

/// The newest non-degenerate physical size reported since the last frame.
///
/// A window drag delivers a `Resized` event per pixel step; reconfiguring the
/// surface and re-running the app's `on_resize` for each one is wasted work
/// because only the size at the next redraw is ever presented. Events only
/// record the size; the redraw applies it once.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct PendingResize(Option<(u32, u32)>);

impl PendingResize {
    /// Remember `size`, replacing an earlier unapplied one. Returns true for
    /// the first size since the last [`PendingResize::take`] (a redraw must be
    /// requested then; later ones ride on the request already made).
    pub(super) fn push(&mut self, width: u32, height: u32) -> bool {
        self.0.replace((width, height)).is_none()
    }

    /// The size to apply now, if any.
    pub(super) fn take(&mut self) -> Option<(u32, u32)> {
        self.0.take()
    }

    /// Forget a queued size (a degenerate or scale-driven resize supersedes it).
    pub(super) fn clear(&mut self) {
        self.0 = None;
    }
}

/// Whether `LUMEN_WINDOW_DEBUG` is set; read from the environment once.
pub(super) fn window_debug() -> bool {
    static DEBUG: OnceLock<bool> = OnceLock::new();
    #[expect(
        clippy::disallowed_methods,
        reason = "a framework switch, not a login variable"
    )]
    let read = || std::env::var_os("LUMEN_WINDOW_DEBUG").is_some();
    *DEBUG.get_or_init(read)
}
