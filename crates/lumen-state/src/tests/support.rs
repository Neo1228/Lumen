//! Shared helpers for state tests.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use lumen_core::dock::{DockRect, PRIMARY_GROUP};
use lumen_core::timeutil::now_secs;
#[cfg(unix)]
use lumen_terminal::terminal::TerminalSession;

use crate::agents::*;
use crate::files::*;
use crate::model::*;
use crate::persist::*;
use crate::sample::*;
#[cfg(unix)]
use crate::types::*;
use crate::util::*;
use crate::*;

/// In-memory clipboard for tests: the real one is a host service (`lumen_input::Clipboard`)
/// that unit tests must not touch.
#[derive(Debug, Default)]
pub(super) struct ClipboardDouble(std::sync::Mutex<Vec<String>>);

impl ClipboardDouble {
    /// Every text copied since it was installed, oldest first.
    pub(super) fn copied(&self) -> Vec<String> {
        self.0.lock().map(|texts| texts.clone()).unwrap_or_default()
    }
}

impl lumen_input::Clipboard for ClipboardDouble {
    fn set_text(&self, text: &str) -> bool {
        self.0
            .lock()
            .map(|mut texts| texts.push(text.to_owned()))
            .is_ok()
    }

    fn text(&self) -> Option<String> {
        self.0.lock().ok()?.last().cloned()
    }
}

/// Install a [`ClipboardDouble`] as the process-wide clipboard and return it.
pub(super) fn install_clipboard_double() -> Arc<ClipboardDouble> {
    let double = Arc::new(ClipboardDouble::default());
    let service: Arc<dyn lumen_input::Clipboard> =
        Arc::clone(&double) as Arc<dyn lumen_input::Clipboard>;
    lumen_input::install_clipboard(service);
    double
}

/// `(x, y, width, height)` of a dock pane in logical pixels.
#[cfg(test)]
pub(super) type PaneRect = (f32, f32, f32, f32);

/// Ceiling for every wait in a test. A passing run returns at the first success, so the ceiling only
/// costs time when something is really stuck (nextest's `slow-timeout` bounds that).
pub(super) const CEILING: Duration = Duration::from_secs(60);

/// Tick `state` until `done` holds; panic after [`CEILING`] so a hang is a failure, not a silent pass.
pub(super) fn wait_for(state: &mut State, mut done: impl FnMut(&State) -> bool) {
    let end = Instant::now() + CEILING;
    loop {
        state.tick();
        if done(state) {
            return;
        }
        assert!(
            Instant::now() < end,
            "timed out after {CEILING:?} waiting for the state to settle"
        );
        std::thread::sleep(Duration::from_millis(4));
    }
}

pub(super) use lumen_core::testutil::TestDir;

pub(super) fn fresh_dir(tag: &str) -> TestDir {
    TestDir::with_prefix("lumen-edge", tag)
}

/// Approve the hook file in `workspace` the way the user does (the commands were read).
pub(super) fn trust_workspace_hooks(state: &State, workspace: &Path) {
    let pending = lumen_workspace::hooks::pending_trust(&state.data_dir, workspace)
        .expect("a hook file waiting for approval");
    lumen_workspace::hooks::trust(&state.data_dir, &pending).expect("grant trust");
}

pub(super) fn fresh_state(tag: &str) -> (State, TestDir) {
    let dir = fresh_dir(tag);
    let mut state = State::new_with_data_dir(dir.join("data"));
    let workspace = dir.join("workspace");
    let _ = fs::create_dir_all(&workspace);
    state.set_workspace(&workspace);
    state.provider = "missing-provider".into();
    state.model = "missing-model".into();
    (state, dir)
}

pub(super) fn running_agent(id: u32) -> AgentRun {
    AgentRun {
        id,
        role: AgentRole::Worker,
        title: "Background task".into(),
        prompt: "do work".into(),
        status: RunState::Running,
        detail: "Working".into(),
        output: String::new(),
        tokens: 0,
        cost_usd: 0.0,
        elapsed_secs: 0,
        rx: None,
        cancel: Arc::new(AtomicBool::new(false)),
        started: Instant::now(),
        finished_secs: None,
    }
}

/// Poll `done` until it holds; returns `true` at the first success. Past [`CEILING`] it returns
/// `false` so the caller's own assertion reports what was missing.
pub(super) fn wait_until(mut done: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + CEILING;
    while Instant::now() < deadline {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    done()
}

pub(super) fn big_state(
    tag: &str,
    sessions: usize,
    messages: usize,
    bytes: usize,
) -> (State, TestDir) {
    let (mut state, dir) = fresh_state(tag);
    let body = "lorem ipsum dolor sit amet ".repeat(bytes / 27 + 1);
    state.sessions.clear();
    for index in 0..sessions {
        let mut session = session(&format!("Session {index}"), "A", 0, Vec::new());
        session.id = format!("s{index}-1");
        for m in 0..messages {
            session.messages.push(if m % 2 == 0 {
                Msg::user(body.clone())
            } else {
                Msg::assistant(body.clone())
            });
        }
        state.sessions.push(session);
    }
    state.active = 0;
    (state, dir)
}

#[cfg(unix)]
/// `None` when no PTY can be spawned here; otherwise whether the shell was seen exiting.
pub(super) fn exited_terminal(state: &mut State) -> Option<bool> {
    let program = ["/usr/bin/true", "/bin/true"]
        .into_iter()
        .find(|path| Path::new(path).exists());
    let program = program?;
    let session = TerminalSession::spawn_program(&state.cwd, program, 20, 80).ok()?;
    state.term.session = Some(session);
    state.show_center(CenterTab::Terminal);
    Some(wait_until(|| {
        state.tick();
        state
            .term
            .session
            .as_ref()
            .is_some_and(|terminal| terminal.exited)
    }))
}

#[cfg(not(unix))]
/// No portable no-op program on Windows; tests that need an exited shell skip.
pub(super) fn exited_terminal(_state: &mut State) -> Option<bool> {
    None
}

pub(super) fn push_session_with(state: &mut State, text: &str) -> String {
    state.new_session();
    let index = state.active_index();
    let id = state.sessions[index].id.clone();
    state.sessions[index].title = text.into();
    state.sessions[index].messages.push(Msg::user(text));
    state.sessions[index].updated = now_secs();
    id
}

pub(super) fn open_pair(tag: &str) -> (State, State, TestDir) {
    let dir = fresh_dir(tag);
    let data = dir.join("data");
    let mut desktop = State::new_with_data_dir(data.clone());
    desktop.set_external_polling(true);
    desktop.save();
    let mut headless = State::new_with_data_dir(data);
    headless.set_external_polling(false);
    headless.set_session_only_writer(true);
    (desktop, headless, dir)
}

pub(super) fn disk_ids(data: &Path) -> Vec<String> {
    let text = fs::read_to_string(data.join("sessions.json")).unwrap_or_default();
    serde_json::from_str::<Persisted>(&text)
        .map(|p| p.sessions.into_iter().map(|s| s.id).collect())
        .unwrap_or_default()
}

pub(super) fn slow_upper(
    _path: &Path,
    text: &str,
    _timeout: Duration,
) -> Result<Option<String>, String> {
    std::thread::sleep(Duration::from_millis(250));
    Ok(Some(text.to_uppercase()))
}

pub(super) fn failing_format(
    _path: &Path,
    _text: &str,
    _timeout: Duration,
) -> Result<Option<String>, String> {
    std::thread::sleep(Duration::from_millis(50));
    Err("formatter crashed".into())
}

pub(super) fn editing_state(tag: &str, contents: &str) -> (State, TestDir) {
    let (mut state, dir) = fresh_state(tag);
    let file = dir.join("workspace/note.rs");
    let _ = fs::write(&file, contents);
    state.open_file("note.rs");
    assert!(wait_until(|| {
        state.tick();
        state.viewer.is_some()
    }));
    state.enter_edit_mode();
    assert!(state.edit_mode, "status: {}", state.status);
    (state, dir)
}

pub(super) fn toks(input: &str) -> Vec<String> {
    split_tokens(input)
}

pub(super) fn titles(state: &State) -> Vec<String> {
    state.sessions.iter().map(|s| s.title.clone()).collect()
}

/// Park until `dir/release` exists (the test releases the worker) or `dir` is gone (the test ended).
fn park_until_released(dir: &Path) {
    let end = Instant::now() + CEILING;
    while !dir.join("release").exists() && dir.exists() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Index runner that waits for `root/release`: the test proves the UI thread did not block by state
/// (the job is still pending when the call returned), not by a latency bound.
pub(super) fn gated_index(root: &Path) -> lumen_workspace::quick::QuickIndex {
    park_until_released(root);
    lumen_workspace::quick::build_index(root)
}

/// Format runner that waits for `release` next to the file.
pub(super) fn gated_upper(
    path: &Path,
    text: &str,
    _timeout: Duration,
) -> Result<Option<String>, String> {
    if let Some(parent) = path.parent() {
        park_until_released(parent);
    }
    Ok(Some(text.to_uppercase()))
}

/// Create `dir/release`, letting a gated worker continue.
pub(super) fn release(dir: &Path) {
    fs::write(dir.join("release"), "").expect("write release file");
}

#[cfg(unix)]
pub(super) fn pid_is_alive(pid: u32) -> bool {
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

pub(super) fn last_system_text(state: &State) -> String {
    state
        .active_session()
        .and_then(|session| session.messages.last())
        .map(|msg| msg.text.clone())
        .unwrap_or_default()
}

/// Finish every background command (git, `/run`, forge, browser) so its result is applied.
pub(super) fn settle(state: &mut State) {
    state.settle_background_jobs(CEILING);
}

pub(super) fn reload(dir: &Path) -> State {
    State::new_with_data_dir(dir.join("data"))
}

impl State {
    #[cfg(test)]
    pub(super) fn complete_attention(
        &mut self,
        session_id: &str,
        title: &str,
        body: &str,
        kind: &str,
    ) {
        let cwd = self.cwd.clone();
        self.complete_attention_in(session_id, &cwd, title, body, kind);
    }

    #[cfg(test)]
    pub(super) fn loaded_file_count(&self) -> usize {
        self.file_rows().iter().filter(|row| !row.is_dir).count()
    }

    /// Search workspace text synchronously. The UI uses [`Self::start_grep`] instead.
    #[cfg(test)]
    pub(super) fn search_workspace(&mut self, query: &str, limit: usize) -> Vec<String> {
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return Vec::new();
        }
        let root = fs::canonicalize(&self.cwd).unwrap_or_else(|_| self.cwd.clone());
        if self.quick_root.as_deref() != Some(root.as_path()) {
            self.quick_index = lumen_workspace::quick::build_index(&root);
            self.quick_root = Some(root.clone());
        }
        grep_workspace(&root, &self.quick_index, &needle, limit)
    }

    /// Test hook: make the next tick poll the external queue files immediately.
    #[cfg(test)]
    pub(super) fn force_queue_poll(&mut self) {
        self.external.last_queue_poll = None;
    }

    #[cfg(test)]
    pub(super) fn toggle_notifications(&mut self) {
        self.set_notifications(!self.notifications);
    }

    #[cfg(test)]
    pub(super) fn dock_pane_rects(&self) -> Option<(PaneRect, PaneRect)> {
        if !self.dock().is_split() {
            return None;
        }
        let geometry = self.dock_geometry_abs();
        let to_tuple = |rect: DockRect| (rect.x, rect.y, rect.w, rect.h);
        let primary = geometry
            .groups
            .iter()
            .find(|(group, _)| *group == PRIMARY_GROUP)
            .map(|(_, rect)| to_tuple(*rect))?;
        let secondary = geometry
            .groups
            .iter()
            .find(|(group, _)| *group != PRIMARY_GROUP)
            .map(|(_, rect)| to_tuple(*rect))?;
        Some((primary, secondary))
    }
}

/// Terminal-restore runner that waits for `data_dir/release`, then restores like the real one.
pub(super) fn gated_restore(
    data_dir: &Path,
) -> Option<lumen_terminal::terminal_store::TerminalSnapshot> {
    park_until_released(data_dir);
    let snapshot = terminal::restore_first_snapshot(data_dir);
    let _ = fs::write(data_dir.join("restore-finished"), "");
    snapshot
}

/// Store reader that waits for `release` next to the store, then reads like the real one.
pub(super) fn gated_store_read(path: &Path) -> Option<Persisted> {
    if let Some(parent) = path.parent() {
        park_until_released(parent);
    }
    read_persisted(path)
}
