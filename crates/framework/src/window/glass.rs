//! Translucent window: the renderer clears to transparent and the system blurs what is behind
//! the window. Needs a transparent, premultiplied-alpha surface; the per-system part (what can
//! blur, how it is asked for, what is reported) lives in `vibrancy`. Where the surface or the
//! blur is missing the request is declined and the app keeps opaque fills.

use super::WindowState;

impl<S: 'static> WindowState<S> {
    /// Follow the app's translucency preference (polled once per frame) and report the status.
    pub(super) fn sync_glass(&mut self) {
        let Some(wants) = self.chrome.window_translucent else {
            return;
        };
        let wants = wants(self.runtime.state());
        let dark = self
            .theme_dark
            .is_some_and(|theme_dark| theme_dark(self.runtime.state()));
        let backend = self.vibrancy.backend_for(wants);
        if backend.is_some() != self.chrome.glass_active || self.vibrancy.tone_changed(dark) {
            let active = self.vibrancy.apply(&self.window, backend, dark);
            if active != self.chrome.glass_active {
                self.chrome.glass_active = active;
                self.renderer.set_translucent(active);
                if let Some(callback) = self.chrome.on_window_glass {
                    callback(self.runtime.state_mut_clean(), active);
                    self.runtime.mark_dirty();
                }
                self.force_render = true;
                self.window.request_redraw();
            }
        }
        self.report_glass_status(wants);
    }

    /// Tell the app what the system can do, when that changed.
    fn report_glass_status(&mut self, wants: bool) {
        let Some(callback) = self.chrome.on_window_glass_status else {
            return;
        };
        if let Some(status) = self.vibrancy.take_report(wants, self.chrome.glass_active) {
            callback(self.runtime.state_mut_clean(), status);
            self.runtime.mark_dirty();
            self.window.request_redraw();
        }
    }
}
