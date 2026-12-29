//! Scrolling the active workspace into view.

use super::*;

impl State {
    /// Serial of the reveal highlight on `path` while its 1.5 s glow runs.
    pub fn workspace_reveal_serial(&self, path: &str) -> Option<u64> {
        self.frame
            .workspace_reveal
            .as_ref()
            .filter(|(shown, at, _)| shown == path && at.elapsed() < Duration::from_millis(1500))
            .map(|(_, _, serial)| *serial)
    }

    /// Serial of the editor reveal flash, when one has played.
    pub const fn editor_reveal_flash(&self) -> Option<u64> {
        self.frame.editor_reveal_flash
    }

    /// Serial of the last terminal pane focus (0 before the first fill).
    pub const fn terminal_focus_serial(&self) -> u64 {
        self.frame.pane_focus_serial
    }

    /// Expire the reveal highlight after its 1.5 s glow.
    pub(crate) fn poll_workspace_reveal(&mut self) -> bool {
        if self
            .frame
            .workspace_reveal
            .as_ref()
            .is_some_and(|(_, at, _)| at.elapsed() >= Duration::from_millis(1500))
        {
            self.frame.workspace_reveal = None;
            return true;
        }
        false
    }
}
