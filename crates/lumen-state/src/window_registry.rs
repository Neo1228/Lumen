//! The `State` side of the shared window registry.

use std::path::{Path, PathBuf};

use lumen_companion::window_registry::{WINDOW_POLL_INTERVAL, take_startup_requests};
pub use lumen_companion::window_registry::{
    WindowEntry, WindowHandle, live_windows, request_focus, take_restore_workspaces, workspace_key,
    workspace_owner, write_startup_requests,
};

use crate::State;
use crate::status::StatusMessage;

impl State {
    pub(crate) fn apply_window_startup_requests(&mut self) {
        for request in take_startup_requests(&self.host.data_dir, std::process::id()) {
            self.apply_cli_request(request);
        }
    }

    /// Live window list for the Window menu, oldest first.
    #[must_use]
    pub fn window_entries(&self) -> Vec<WindowEntry> {
        self.ws.windows.entries()
    }

    /// This window's registry id, when the state is a desktop window.
    #[must_use]
    pub fn current_window_id(&self) -> Option<String> {
        self.ws.windows.current_id().map(str::to_owned)
    }

    /// Consume a pending focus request aimed at this window and raise it.
    pub(crate) fn windows_tick(&mut self) -> bool {
        if self.ws.windows.handle.is_none() {
            return false;
        }
        let due = self
            .ws
            .windows
            .last_poll
            .is_none_or(|at| self.store.clock.since(at) >= WINDOW_POLL_INTERVAL);
        if !due {
            return false;
        }
        self.ws.windows.last_poll = Some(self.store.clock.now());
        if self.ws.windows.released() && !self.close_is_pending() {
            // The close after a move was cancelled: the folder is this window's again.
            let folder = self.ws.cwd.clone();
            self.ws.windows.set_workspace(&folder);
        }
        if self.ws.windows.take_focus() {
            self.request_window_command(lumen_input::WindowCommand::Raise);
            return true;
        }
        false
    }

    /// A close that was asked for, is being asked about, or was agreed to.
    fn close_is_pending(&self) -> bool {
        self.layout.pending_window_command == Some(lumen_input::WindowCommand::Close)
            || self.app.overlay_dialogs.confirm.is_some()
            || self.code.tools.exit.close_approved()
    }

    /// Ask another window to come forward; the target raises itself on its next registry poll.
    pub fn focus_window(&mut self, id: &str) {
        if self.ws.windows.current_id() == Some(id) {
            return;
        }
        match self.ws.windows.request_focus(id) {
            Ok(()) => {
                self.status = StatusMessage::info(lumen_i18n::tr("state.window.brought_forward"));
                self.ws.windows.refresh();
            }
            Err(err) => {
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "state.window.focus_failed",
                    &[("err", lumen_i18n::Arg::Str(&err))],
                ));
            }
        }
    }

    /// Open the first workspace another live window does not own (home, then the current
    /// folder's parent, then recent workspaces).
    fn free_workspace_for_new_window(&self) -> Option<PathBuf> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        candidates.extend(self.ws.recent_workspaces.iter().map(PathBuf::from));
        if let Some(parent) = self.ws.cwd.parent() {
            candidates.push(parent.to_path_buf());
        }
        if let Some(home) = lumen_common::host::home_dir() {
            candidates.push(home);
        }
        let own = workspace_key(&self.ws.cwd);
        let claimed = self.ws.windows.claimed_keys();
        let own_id = self.ws.windows.current_id().map(str::to_owned);
        let entries = self.ws.windows.entries();
        candidates.into_iter().find(|path| {
            if !path.is_dir() {
                return false;
            }
            let key = workspace_key(path);
            key != own
                && !claimed.contains(&key)
                && !entries.iter().any(|entry| {
                    Some(entry.id.as_str()) != own_id.as_deref() && entry.workspace == key
                })
        })
    }

    fn launch_window(&mut self, workspace: &Path) -> Result<u32, String> {
        let launcher = self.ws.windows.launcher();
        launcher(Some(workspace))
    }

    /// Open a fresh window in another free workspace, each window its own OS process.
    pub fn new_window(&mut self) {
        if !self.feature_enabled(crate::FeatureFlag::MultiWindow) {
            self.status = StatusMessage::info(lumen_i18n::tr("state.window.multi_off"));
            return;
        }
        let Some(workspace) = self.free_workspace_for_new_window() else {
            self.status = StatusMessage::info(lumen_i18n::tr("state.window.no_free_workspace"));
            return;
        };
        match self.launch_window(&workspace) {
            Ok(pid) => {
                self.status = StatusMessage::info(lumen_i18n::tr_args(
                    "state.window.opened",
                    &[
                        (
                            "workspace",
                            lumen_i18n::Arg::Str(&workspace.display().to_string()),
                        ),
                        ("pid", lumen_i18n::Arg::Str(&pid.to_string())),
                    ],
                ));
            }
            Err(err) => {
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "state.window.open_failed",
                    &[("err", lumen_i18n::Arg::Str(&err))],
                ));
            }
        }
    }

    /// Hand this window's workspace to a new window process and close this one.
    pub fn move_workspace_to_new_window(&mut self) {
        if !self.feature_enabled(crate::FeatureFlag::MultiWindow) {
            self.status = StatusMessage::info(lumen_i18n::tr("state.window.multi_off"));
            return;
        }
        let workspace = self.ws.cwd.clone();
        self.ws.windows.release_workspace();
        match self.launch_window(&workspace) {
            Ok(pid) => {
                self.status = StatusMessage::info(lumen_i18n::tr_args(
                    "state.window.moved",
                    &[
                        (
                            "workspace",
                            lumen_i18n::Arg::Str(&workspace.display().to_string()),
                        ),
                        ("pid", lumen_i18n::Arg::Str(&pid.to_string())),
                    ],
                ));
                self.request_window_command(lumen_input::WindowCommand::Close);
            }
            Err(err) => {
                self.ws.windows.set_workspace(&workspace);
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "state.window.move_failed",
                    &[("err", lumen_i18n::Arg::Str(&err))],
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_companion::window_registry::read_registry;
    use std::collections::HashSet;
    use std::sync::Mutex;
    use std::sync::atomic::Ordering;

    static LAUNCHED: Mutex<Vec<Option<PathBuf>>> = Mutex::new(Vec::new());
    static LAUNCH_OK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

    fn record_launch(workspace: Option<&Path>) -> Result<u32, String> {
        if !LAUNCH_OK.load(Ordering::Relaxed) {
            return Err("spawn refused".into());
        }
        if let Ok(mut log) = LAUNCHED.lock() {
            log.push(workspace.map(Path::to_path_buf));
        }
        Ok(4242)
    }

    struct Scratch(lumen_common::testutil::TestDir);

    impl Scratch {
        fn new(tag: &str) -> Self {
            Self(lumen_common::testutil::TestDir::with_prefix("lumen-windows", tag).canonical())
        }

        fn dir(&self, name: &str) -> PathBuf {
            let path = self.0.join(name);
            let _ = std::fs::create_dir_all(&path);
            path
        }
    }

    fn state(data: &Path, workspace: &Path) -> State {
        let mut state = State::new_with_data_dir(data.to_path_buf());
        state.set_workspace(workspace);
        state
    }

    #[test]
    fn two_windows_register_own_workspaces_and_prune_on_drop() {
        let scratch = Scratch::new("register");
        let data = scratch.dir("data");
        let first_ws = scratch.dir("one");
        let second_ws = scratch.dir("two");
        let first = state(&data, &first_ws);
        let second = state(&data, &second_ws);
        assert!(first.current_window_id().is_some());
        assert_ne!(first.current_window_id(), second.current_window_id());
        let live = live_windows(&data);
        assert_eq!(live.len(), 2);
        let keys: HashSet<String> = live.iter().map(|entry| entry.workspace.clone()).collect();
        assert!(keys.contains(&workspace_key(&first_ws)));
        assert!(keys.contains(&workspace_key(&second_ws)));
        assert_eq!(
            workspace_owner(&data, &first_ws).map(|entry| entry.id),
            first.current_window_id()
        );
        drop(first);
        let after = live_windows(&data);
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].id, second.current_window_id().unwrap_or_default());
        drop(second);
        assert!(live_windows(&data).is_empty());
    }

    #[test]
    fn second_window_cannot_switch_into_an_owned_workspace_and_focuses_owner() {
        let scratch = Scratch::new("ownership");
        let data = scratch.dir("data");
        let first_ws = scratch.dir("one");
        let second_ws = scratch.dir("two");
        let mut first = state(&data, &first_ws);
        let mut second = state(&data, &second_ws);
        second.set_workspace(&first_ws);
        assert_eq!(workspace_key(&second.ws.cwd), workspace_key(&second_ws));
        let request = read_registry(&data).focus_request;
        assert_eq!(
            request.as_ref().map(|request| request.target.as_str()),
            first.current_window_id().as_deref()
        );
        first.store.clock.freeze();
        first.store.clock.advance(WINDOW_POLL_INTERVAL);
        assert!(first.windows_tick());
        assert_eq!(
            first.take_window_command(),
            Some(lumen_input::WindowCommand::Raise)
        );
        assert!(read_registry(&data).focus_request.is_none());
        // Releasing the first window frees the workspace for the second.
        drop(first);
        second.set_workspace(&first_ws);
        assert_eq!(workspace_key(&second.ws.cwd), workspace_key(&first_ws));
    }

    #[test]
    fn new_window_launches_in_a_free_workspace_and_notice_reports_failure() {
        let scratch = Scratch::new("launch");
        let data = scratch.dir("data");
        let first = scratch.dir("one");
        let sibling = scratch.dir("two");
        let mut state = state(&data, &sibling.join(".."));
        state.set_workspace(&first);
        state.ws.windows.set_launcher(record_launch);
        if let Ok(mut log) = LAUNCHED.lock() {
            log.clear();
        }
        LAUNCH_OK.store(true, Ordering::Relaxed);
        state.ws.recent_workspaces = vec![sibling.to_string_lossy().into_owned()];
        state.new_window();
        let launched = LAUNCHED.lock().map(|log| log.clone()).unwrap_or_default();
        assert_eq!(launched, vec![Some(sibling)]);
        LAUNCH_OK.store(false, Ordering::Relaxed);
        state.new_window();
        assert!(state.status.text().contains("Could not open a new window"));
        LAUNCH_OK.store(true, Ordering::Relaxed);
    }

    #[test]
    fn moving_the_workspace_hands_ownership_over_and_closes_this_window() {
        let scratch = Scratch::new("move");
        let data = scratch.dir("data");
        let first = scratch.dir("one");
        let mut state = state(&data, &first);
        state.ws.windows.set_launcher(record_launch);
        if let Ok(mut log) = LAUNCHED.lock() {
            log.clear();
        }
        state.move_workspace_to_new_window();
        let launched = LAUNCHED.lock().map(|log| log.clone()).unwrap_or_default();
        assert_eq!(launched, vec![Some(first.clone())]);
        assert!(
            state
                .ws
                .windows
                .handle
                .as_ref()
                .is_some_and(|handle| handle.workspace().is_empty())
        );
        assert_eq!(
            state.take_window_command(),
            Some(lumen_input::WindowCommand::Close)
        );
        // The released workspace is immediately free for the moved window.
        assert!(workspace_owner(&data, &first).is_none());
    }

    #[test]
    fn a_move_whose_close_is_cancelled_keeps_the_window_live_and_focusable() {
        let scratch = Scratch::new("vetoed-move");
        let data = scratch.dir("data");
        let workspace = scratch.dir("one");
        let mut window = state(&data, &workspace);
        window.ws.windows.set_launcher(record_launch);
        window
            .chat
            .turn
            .queue
            .push_back(crate::chat::PendingPrompt {
                text: "keeps the window busy".to_owned(),
                workspace: None,
                session: None,
                remote: None,
                notes: Vec::new(),
                held: true,
                terminal: None,
                model: None,
            });
        let id = window.current_window_id().unwrap_or_default();
        window.move_workspace_to_new_window();
        assert_eq!(
            window.take_window_command(),
            Some(lumen_input::WindowCommand::Close)
        );
        assert!(!window.allow_close(), "the close asks first");
        // While it asks, the window still counts for the update installer and image pruning.
        let live = live_windows(&data);
        assert!(live.iter().any(|entry| entry.id == id), "{live:?}");
        window.confirm_cancel();
        window.ws.windows.last_poll = None;
        window.windows_tick();
        let live = live_windows(&data);
        assert!(
            live.iter()
                .any(|entry| entry.id == id && entry.workspace == workspace_key(&workspace)),
            "{live:?}"
        );
        let rows = window.window_menu_items();
        assert!(rows.iter().any(|row| row.label.contains("one")), "{rows:?}");
    }
}
