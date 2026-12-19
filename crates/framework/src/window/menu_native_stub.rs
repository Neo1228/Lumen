//! Platforms without a system menu bar adapter: the app keeps its own in-window menu.

use lumen_input::NativeMenuBar;
use winit::event_loop::EventLoopProxy;

use super::UserEvent;

/// Why the system menu bar is not in use.
#[derive(Debug)]
pub(super) enum InstallError {
    /// This platform has no adapter.
    Unavailable,
}

impl std::fmt::Display for InstallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("no system menu bar adapter on this platform")
    }
}

impl InstallError {
    /// Worth a log line (the stub's "no adapter on this platform" is not).
    pub(super) fn is_notable(&self) -> bool {
        false
    }
}

/// Never constructed here.
pub(super) enum Installed {}

pub(super) fn install(
    _model: &NativeMenuBar,
    _proxy: EventLoopProxy<UserEvent>,
) -> Result<Installed, InstallError> {
    Err(InstallError::Unavailable)
}

impl Installed {
    pub(super) fn apply(
        &mut self,
        _old: &NativeMenuBar,
        _new: &NativeMenuBar,
    ) -> Result<(), InstallError> {
        match *self {}
    }
}
