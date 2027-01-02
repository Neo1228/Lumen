//! What the hosting process provides: data directory, clipboard, tasks and scene flags.

use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

use crate::clipboard::Clipboard;
use crate::clipboard::SystemClipboard;
use crate::tasks;
use crate::tick::ExternalPollState;

/// What the hosting process provides: data directory, clipboard, tasks and scene flags.
pub(crate) struct Host {
    /// The desktop app has not started in this data folder yet, and no earlier release has used
    /// it. A marker file says so when the command line comes first.
    pub(crate) new_install: bool,
    /// A policy the settings only display, set by the `settings-managed` scene. It can add locks
    /// on screen; it never replaces or loosens the system policy.
    pub(crate) scene_policy: Option<Arc<lumen_common::admin_policy::AdminPolicy>>,
    pub(crate) clipboard: Box<dyn Clipboard>,
    /// Set once a named scene was applied: scrolls jump instead of gliding, so a scene renders
    /// the same at any frame time.
    pub(crate) scene_snap_scrolls: bool,
    /// Key of the element the running scene shows held down.
    pub(crate) scene_pressed: Option<&'static str>,
    /// Why the running scene could not be built; a headless run fails with it.
    pub(crate) scene_failure: Option<String>,
    /// Set once a named scene was applied: what the host would answer (toolchain probes, the
    /// shell's window title) is replaced by fixed values, so a scene renders the same anywhere.
    pub(crate) scene_fixed: bool,
    pub(crate) sample_data: bool,
    /// A headless state (CLI, remote, daemon): desktop-only startup and tick work stays off.
    pub(crate) headless: bool,
    /// Slow commands (git, shell, forge, browser) running off the UI thread.
    pub(crate) tasks: Vec<tasks::Task>,
    /// Issuer of the task continuation that is running right now, if any.
    pub(crate) task_origin: Option<tasks::TaskOrigin>,
    pub(crate) data_dir: PathBuf,
    pub(crate) external: ExternalPollState,
    /// Things startup repaired or migrated that the user should read (shown as a system note once
    /// the first session exists).
    notices: Vec<String>,
}

impl Host {
    pub(crate) fn new(data_dir: &Path) -> Self {
        Self {
            new_install: false,
            scene_policy: None,
            clipboard: Box::new(SystemClipboard),
            scene_snap_scrolls: false,
            scene_pressed: None,
            scene_failure: None,
            scene_fixed: false,
            sample_data: false,
            headless: false,
            tasks: Vec::new(),
            task_origin: None,
            data_dir: data_dir.to_path_buf(),
            external: ExternalPollState::default(),
            notices: Vec::new(),
        }
    }

    /// Queue something startup or a background write wants the user to read.
    pub(crate) fn note(&mut self, notice: String) {
        self.notices.push(notice);
    }

    pub(crate) fn take_notices(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notices)
    }
}
