//! Snapshot persistence and restore at launch.

use super::*;

impl State {
    pub(crate) fn persist_terminal_snapshot(&mut self, rows: u16, cols: u16, now: u64) {
        // A restore in flight is rewriting the store; writing now could be overwritten (or
        // overwrite it). `dirty` stays set, so the next tick retries. One write at a time:
        // queued writes would only serialize the same in-memory snapshot twice.
        if self.terms.term.restore_job.is_some() || self.terms.term.snapshot_job.is_some() {
            return;
        }
        let Some(terminal) = self.terms.term.session.as_ref() else {
            return;
        };
        // History and screen: the store keeps the newest 500 rows, so scrollback survives a restart.
        let lines = terminal.transcript(500);
        let cursor = terminal.cursor();
        let cwd = self.ws.cwd.to_string_lossy().into_owned();
        let data_dir = self.host.data_dir.clone();
        let tab_id = self.pane_session_key();
        let session_key = terminal.persistent_key().map(str::to_owned);
        // A daemon-held shell is marked so the next run joins it.
        let socket = terminal.persistent_key().is_some().then(|| {
            lumen_terminal::daemon::socket_path(&data_dir)
                .to_string_lossy()
                .into_owned()
        });
        let remote = self.terminal_remote();
        let agent = self.terms.term.agent.as_ref().map(|agent| {
            lumen_terminal::terminal_store::RestoredAgent {
                id: agent.agent.to_owned(),
                session: agent.session.as_ref().map(|session| session.id.clone()),
                pane_key: agent.pane_key.clone(),
            }
        });
        let store = {
            let store = self
                .terms
                .term
                .store_cache
                .get_or_insert_with(|| lumen_terminal::terminal_store::load(&data_dir));
            lumen_terminal::terminal_store::upsert_live(
                store,
                lumen_terminal::terminal_store::LiveTerminal {
                    tab_id: &tab_id,
                    cwd: &cwd,
                    rows,
                    cols,
                    lines: &lines,
                    cursor,
                    pid: None,
                    now_unix: now,
                    remote: remote.as_ref(),
                    agent: agent.as_ref(),
                },
            );
            if let Some(key) = &session_key {
                lumen_terminal::terminal_store::set_remote_session(store, key, remote.as_ref());
            }
            if let Some(socket) = &socket {
                lumen_terminal::terminal_store::set_daemon_socket(store, &tab_id, socket);
            }
            store.clone()
        };
        // Serialize and fsync off the UI thread: the snapshot is already in `store_cache`, so
        // the next tick can render without waiting for disk.
        self.terms.term.last_save = now;
        self.terms.term.snapshot_job = Some(Job::spawn(move || {
            lumen_terminal::terminal_store::save(&store, &data_dir).is_ok()
        }));
    }
}

/// `text` without the leading whitespace every non-blank line shares.
pub(crate) fn trim_shared_indent(text: &str) -> String {
    let indent = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.len() - line.trim_start().len())
        .min()
        .unwrap_or(0);
    if indent == 0 {
        return text.to_owned();
    }
    let mut out: Vec<&str> = Vec::new();
    for line in text.split('\n') {
        let take = line.len().min(indent);
        out.push(
            if line.is_char_boundary(take) && line[..take].chars().all(char::is_whitespace) {
                &line[take..]
            } else {
                line.trim_start()
            },
        );
    }
    out.join("\n")
}

/// The stored terminal of `workspace`, with its restore state resolved (see
/// [`lumen_terminal::terminal_store::restore_all`]). Reads and rewrites the store and probes a
/// daemon socket, so it only runs on a worker.
pub(crate) fn restore_first_snapshot(
    data_dir: &Path,
    workspace: &Path,
) -> Option<lumen_terminal::terminal_store::TerminalSnapshot> {
    let mut snapshots = lumen_terminal::terminal_store::restore_all(data_dir);
    let prefix = persist::workspace_prefix(workspace);
    let main = format!("{prefix}-main");
    let root = crate::persist::ws_key(workspace);
    let at = snapshots
        .iter()
        .position(|snapshot| snapshot.tab_id == main)
        .or_else(|| {
            snapshots
                .iter()
                .position(|snapshot| snapshot.tab_id.starts_with(&prefix))
        })
        // Written before keys carried the workspace: the recorded folder decides.
        .or_else(|| {
            snapshots.iter().position(|snapshot| {
                persist::is_legacy_key(&snapshot.tab_id)
                    && crate::persist::ws_key(Path::new(&snapshot.cwd)) == root
            })
        })?;
    Some(snapshots.swap_remove(at))
}

impl State {
    /// Show a stopped terminal's saved screen, with the name of the host it ran on.
    pub(crate) fn show_restored(
        &mut self,
        snapshot: lumen_terminal::terminal_store::TerminalSnapshot,
    ) {
        self.terms.term.remote.clone_from(&snapshot.remote);
        if let Some(remote) = &snapshot.remote {
            self.terms.term.title = Some(self.remote_terminal_title(remote));
        }
        if let Some(agent) = &snapshot.agent {
            // Its process ended with the last run: nothing is working any more.
            self.fleet.agent_status.store.clear_pane(&agent.pane_key);
            self.terms.term.title = self.agent_cli(&agent.id).map(|cli| cli.name.to_owned());
        }
        self.terms.term.restored = Some(snapshot);
    }

    /// Start restoring the last terminal's scrollback unless a shell, a restored screen or a
    /// restore already exists.
    pub(crate) fn start_terminal_restore(&mut self) {
        if self.host.headless
            || self.terms.term.session.is_some()
            || self.terms.term.restored.is_some()
            || self.terms.term.restore_job.is_some()
        {
            return;
        }
        let restorer = self.terms.term.restorer;
        let data_dir = self.host.data_dir.clone();
        let workspace = self.ws.cwd.clone();
        self.terms.term.restore_job = Some(Job::spawn(move || restorer(&data_dir, &workspace)));
    }

    /// Apply a finished restore or snapshot write. True when the screen changed.
    pub(crate) fn poll_terminal_restore(&mut self) -> bool {
        self.poll_snapshot_save();
        let Some(job) = self.terms.term.restore_job.as_ref() else {
            return false;
        };
        match job.poll() {
            JobPoll::Pending => false,
            JobPoll::Lost => {
                self.terms.term.restore_job = None;
                false
            }
            JobPoll::Done(snapshot) => {
                self.terms.term.restore_job = None;
                if self.terms.term.session.is_some() || self.terms.term.restored.is_some() {
                    return false;
                }
                if let Some(snapshot) = &snapshot
                    && self.reattach_restored(snapshot)
                {
                    return true;
                }
                let Some(snapshot) = snapshot else {
                    return false;
                };
                self.show_restored(snapshot);
                true
            }
        }
    }

    /// Clear `dirty` once the background snapshot write reports success.
    pub(crate) fn poll_snapshot_save(&mut self) {
        let Some(job) = self.terms.term.snapshot_job.as_ref() else {
            return;
        };
        match job.poll() {
            JobPoll::Pending => {}
            JobPoll::Done(saved) => {
                self.terms.term.snapshot_job = None;
                if saved {
                    self.terms.term.dirty = false;
                }
            }
            JobPoll::Lost => {
                self.terms.term.snapshot_job = None;
            }
        }
    }
}
