use crate::accessibility::{TreeInput, apply_action, text_keys, wheel_step};
use crate::window::WindowState;

impl<S: 'static> WindowState<S> {
    pub(super) fn sync_accessibility(&mut self, force: bool) {
        let scale = self.scale();
        let window_px = (self.config.width, self.config.height);
        let focused = self.runtime.focused_key().map(str::to_owned);
        let notes = self.runtime.take_announcements();
        self.a11y.announce(&notes);
        let announced = !notes.is_empty();
        let signature = crate::accessibility::tree_signature(
            self.runtime.scene(),
            focused.as_deref(),
            window_px,
            scale,
            Some(self.title),
        );
        let snapshot = (signature, focused, window_px, scale);
        if !force && !announced && self.a11y_last.as_ref() == Some(&snapshot) {
            return;
        }
        let input = TreeInput {
            scene: self.runtime.scene(),
            focused_key: snapshot.1.as_deref(),
            window_px,
            scale,
            title: Some(self.title),
        };
        let tree = &mut self.a11y;
        self.adapter.update_if_active(|| tree.update(&input));
        self.a11y_last = Some(snapshot);
    }

    pub(super) fn handle_accesskit_event(&mut self, event: accesskit_winit::Event) {
        if event.window_id != self.window.id() {
            return;
        }
        match event.window_event {
            accesskit_winit::WindowEvent::InitialTreeRequested => {
                self.a11y_last = None;
                self.send_full_tree();
                self.window.request_redraw();
            }
            accesskit_winit::WindowEvent::ActionRequested(request) => {
                if apply_action(&mut self.runtime, &self.a11y, &request) {
                    self.runtime.mark_dirty();
                    self.sync_focus_callback();
                    self.window.request_redraw();
                } else if let Some((key, (x, y), delta)) =
                    wheel_step(&self.runtime, &self.a11y, &request)
                {
                    // A pane the app scrolls: act as the wheel over it would.
                    if let Some(on_hover) = self.on_hover {
                        on_hover(self.runtime.state_mut_clean(), Some(key));
                    }
                    if let Some(on_scroll_at) = self.on_scroll_at {
                        on_scroll_at(self.runtime.state_mut_clean(), x, y, delta);
                    }
                    self.runtime.mark_dirty();
                    self.window.request_redraw();
                } else if let Some(keys) = text_keys(&mut self.runtime, &self.a11y, &request) {
                    // A field the app owns: type the edit as a user would.
                    self.runtime.mark_dirty();
                    self.sync_focus_callback();
                    for key in keys {
                        self.deliver_key(key);
                    }
                    self.window.request_redraw();
                }
                self.apply_window_commands();
            }
            accesskit_winit::WindowEvent::AccessibilityDeactivated => {}
        }
    }

    /// Reply to the platform's request for the whole tree.
    fn send_full_tree(&mut self) {
        let focused = self.runtime.focused_key().map(str::to_owned);
        let input = TreeInput {
            scene: self.runtime.scene(),
            focused_key: focused.as_deref(),
            window_px: (self.config.width, self.config.height),
            scale: self.scale(),
            title: Some(self.title),
        };
        let tree = &mut self.a11y;
        self.adapter.update_if_active(|| tree.full(&input));
    }
}
