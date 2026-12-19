//! Translucent window: the renderer clears to transparent and the system blurs what is behind
//! the window. Needs the transparent, premultiplied-alpha surface of the shaped window (macOS
//! custom title bar); elsewhere the request is declined and the app keeps opaque fills.

use super::WindowState;

/// Whether a translucency request can be honoured: the surface must be transparent.
pub(super) fn glass_possible(want: bool, shaped: bool) -> bool {
    want && shaped
}

impl<S: 'static> WindowState<S> {
    /// Follow the app's translucency preference (polled once per frame).
    pub(super) fn sync_glass(&mut self) {
        let Some(wants) = self.chrome.window_translucent else {
            return;
        };
        let active = glass_possible(wants(self.runtime.state()), self.shaped);
        if active == self.chrome.glass_active {
            return;
        }
        self.chrome.glass_active = active;
        self.renderer.set_translucent(active);
        // winit: macOS blurs behind a transparent window (private CGS call in 0.30), Wayland KDE
        // honours the blur protocol, other platforms ignore it.
        self.window.set_blur(active);
        if let Some(callback) = self.chrome.on_window_glass {
            callback(self.runtime.state_mut_clean(), active);
            self.runtime.mark_dirty();
        }
        self.force_render = true;
        self.window.request_redraw();
    }
}

#[cfg(test)]
mod tests {
    use super::glass_possible;

    #[test]
    fn translucency_needs_a_transparent_surface() {
        assert!(glass_possible(true, true));
        assert!(!glass_possible(true, false), "opaque surface: declined");
        assert!(!glass_possible(false, true));
        assert!(!glass_possible(false, false));
    }
}
