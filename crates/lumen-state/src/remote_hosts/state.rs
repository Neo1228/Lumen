//! The remote-host actions of `State`.

use super::*;

impl State {
    /// What a worker needs to reach saved host `index`; `None` when it is gone.
    pub(crate) fn remote_connect_for(&mut self, index: usize) -> Option<RemoteConnect> {
        let host = self.remote_target(index)?;
        Some(self.remote_connect_to(&host))
    }

    pub(crate) fn remote_connect_to(&mut self, host: &RemoteHost) -> RemoteConnect {
        RemoteConnect {
            program: self.app.settings_ui.remote.program(),
            control_dir: self.ssh_control_dir(),
            host: host.host.clone(),
            config: host.clone(),
            env: self.askpass_env(),
        }
    }

    /// Say which host the link about to be opened came from (`None`: this computer).
    pub(crate) fn set_remote_link_origin(&mut self, origin: Option<HostKey>) {
        self.app.settings_ui.remote.link_origin = origin;
    }

    pub(crate) fn remote_link_origin(&self) -> Option<HostKey> {
        self.app.settings_ui.remote.link_origin.clone()
    }

    /// Open a `localhost` address of this computer, such as the local end of a forward.
    pub(crate) fn open_local_url(&mut self, url: &str) {
        self.set_remote_link_origin(None);
        let _ = self.open_web_link(url, self.terms.term.link_opener, false);
    }

    /// ControlMaster socket directory under the data dir.
    pub(crate) fn ssh_control_dir(&self) -> PathBuf {
        let dir = self.host.data_dir.join(SSH_DIR_NAME);
        let _ = lumen_core::fsutil::ensure_private_dir(&dir);
        dir
    }

    /// True for CLI, daemon and test states (no window, no terminal UI to open).
    #[must_use]
    pub const fn is_headless(&self) -> bool {
        self.host.headless
    }

    /// True when the administrator policy refuses connecting to `host`. False until the
    /// answer is in; connecting is refused either way.
    #[must_use]
    pub fn remote_host_blocked(&self, host: &RemoteHost) -> bool {
        let key = (host.host.clone(), host.ssh_options());
        self.app.settings_ui.remote.refused.get(&key) == Some(&true)
    }

    /// Ask about the saved hosts that have no answer yet, and take the answers that are in.
    pub(crate) fn poll_remote_locks(&mut self) -> bool {
        if let Some(job) = &self.app.settings_ui.remote.lock_job {
            let answers = match job.poll() {
                JobPoll::Pending => return false,
                JobPoll::Done(answers) => answers,
                JobPoll::Lost => Vec::new(),
            };
            self.app.settings_ui.remote.lock_job = None;
            let found = !answers.is_empty();
            self.app.settings_ui.remote.refused.extend(answers);
            return found;
        }
        let policy = lumen_common::admin_policy::current();
        if !policy.restricts_remote_hosts() {
            return false;
        }
        let control_dir = self.host.data_dir.join(SSH_DIR_NAME);
        let asked: Vec<(LockKey, Vec<String>)> = self
            .remote_hosts()
            .iter()
            .filter_map(|host| {
                let key = (host.host.clone(), host.ssh_options());
                (!self.app.settings_ui.remote.refused.contains_key(&key))
                    .then(|| (key, terminal_args(host, &control_dir, None, None)))
            })
            .collect();
        if asked.is_empty() {
            return false;
        }
        let program = self.app.settings_ui.remote.program();
        self.app.settings_ui.remote.lock_job = Some(Job::spawn(lumen_i18n::inherit(move || {
            asked
                .into_iter()
                .map(|(key, args)| (key, policy.check_ssh_with(&program, &args).is_err()))
                .collect()
        })));
        false
    }

    pub(crate) fn remote_locks_pending(&self) -> bool {
        self.app.settings_ui.remote.lock_job.is_some()
    }

    /// Runtime state of every remote host session.
    #[must_use]
    pub fn remote_hosts_ui(&self) -> &RemoteHostsUi {
        &self.app.settings_ui.remote
    }

    /// Runtime session for saved host `index`.
    #[must_use]
    pub fn remote_session(&self, index: usize) -> Option<&RemoteSession> {
        self.app.settings_ui.remote.session(index)
    }

    /// Remote hosts with a live connection (sidebar status).
    pub fn remote_connected(&self) -> Vec<(&str, &str, RemoteStatus)> {
        self.app
            .settings_ui
            .remote
            .sessions()
            .filter(|session| session.status != RemoteStatus::Disconnected)
            .map(|session| {
                (
                    session.label.as_str(),
                    session.host.as_str(),
                    session.status,
                )
            })
            .collect()
    }

    /// Override the ssh executable for remote sessions (`None` restores `$LUMEN_SSH`/`ssh`).
    pub fn settings_set_remote_ssh_bin(&mut self, bin: Option<PathBuf>) {
        self.app.settings_ui.remote.set_ssh_bin(bin);
    }

    /// Saved host `index` and its ssh arguments, or an error when the host is gone.
    pub(crate) fn remote_target(&self, index: usize) -> Option<RemoteHost> {
        self.remote_hosts().get(index).cloned()
    }

    /// Run `work` for host `index` on a worker thread that owns the stdio session meanwhile, then
    /// `done` on the UI thread. `fresh` marks a connect (`false`) or reconnect (`true`): the
    /// session shows that status and starts with an empty tree. An action that arrives while one
    /// runs is dropped; the status line already reads "Working…".
    pub(crate) fn remote_run<T: Send + 'static>(
        &mut self,
        index: usize,
        fresh: Option<bool>,
        deadline: Duration,
        work: impl FnOnce(&mut RemoteWorker) -> Result<T, String> + Send + 'static,
        done: impl FnOnce(&mut State, usize, T) + 'static,
    ) {
        let Some(host) = self.remote_target(index) else {
            self.status = StatusMessage::error(lumen_i18n::tr("settings_a.remote.host_gone"));
            return;
        };
        if !self.can_spawn_task() {
            return;
        }
        let connect = self.remote_connect_to(&host);
        let session = self
            .app
            .settings_ui
            .remote
            .slot(index, &host, &connect.program);
        if session.busy {
            return;
        }
        if let Some(reconnect) = fresh {
            session.transport = None;
            session.status = if reconnect {
                RemoteStatus::Reconnecting
            } else {
                RemoteStatus::Connecting
            };
            session.error = None;
            session.reconnect_attempts = if reconnect {
                session.reconnect_attempts.saturating_add(1)
            } else {
                0
            };
            session.tree.clear();
            session.expanded.clear();
        }
        session.busy = true;
        session.retry_at = None;
        let generation = session.generation;
        let mut worker = RemoteWorker {
            transport: session.transport.take(),
            connect,
            deadline: Instant::now() + deadline,
            reconnects_left: 1,
            opened: None,
            folder: session.workspace.clone(),
        };
        if worker.folder.is_none() {
            worker.folder = self
                .remote_hosts()
                .get(index)
                .map(HostKey::of)
                .and_then(|key| self.remote_store().folder(&key));
        }
        self.spawn_task(
            "ssh",
            move || {
                let result = work(&mut worker);
                (worker, result)
            },
            move |state, (worker, result)| {
                let gone = worker
                    .opened
                    .as_ref()
                    .and_then(|opened| opened.folder_gone.clone());
                // The host may have moved in the list while the action ran.
                let Some(index) = state.remote_settle(generation, worker, result.as_ref().err())
                else {
                    return;
                };
                match result {
                    Ok(value) => done(state, index, value),
                    Err(err) => state.status = StatusMessage::error(err),
                }
                if let Some(folder) = gone {
                    state.status = StatusMessage::error(lumen_i18n::tr_with(
                        "terminal_browser.remote.folder_gone",
                        &[("path", &folder)],
                    ));
                }
                let pending = state
                    .app
                    .settings_ui
                    .remote
                    .session_mut(index)
                    .is_some_and(|session| std::mem::take(&mut session.refresh_pending));
                if pending {
                    state.settings_remote_refresh_tree(index);
                }
            },
        );
    }

    /// Take the session back from a finished worker and say where it is now. `None` when the
    /// session was closed or replaced meanwhile (the worker's connection is dropped and its
    /// result ignored).
    pub(crate) fn remote_settle(
        &mut self,
        generation: u64,
        worker: RemoteWorker,
        failure: Option<&String>,
    ) -> Option<usize> {
        let (index, session) = self
            .app
            .settings_ui
            .remote
            .sessions
            .iter_mut()
            .enumerate()
            .filter_map(|(index, slot)| Some((index, slot.as_mut()?)))
            .find(|(_, session)| session.generation == generation)?;
        session.busy = false;
        session.transport = worker.transport;
        let mut opened_now = false;
        if let Some(opened) = worker.opened {
            opened_now = session.transport.is_some();
            session.shell = opened.shell;
            session.version = opened.version;
            session.hostname = opened.hostname;
            session.workspace = opened.workspace;
            if let Some((root, workspaces)) = opened.workspaces {
                session.root = root;
                session.workspaces = workspaces;
            }
        }
        if session.transport.is_some() {
            session.status = RemoteStatus::Connected;
            session.error = None;
            session.wanted = true;
            session.reconnect_attempts = 0;
        } else if let Some(err) = failure {
            session.status = RemoteStatus::Failed;
            session.error = Some(lumen_i18n::error_text::localize(err));
            if session.wanted && !permanent_ssh_error(err, &session.config) {
                session.retry_at = Some(Instant::now() + backoff(session.reconnect_attempts));
                session.status = RemoteStatus::Reconnecting;
            }
        }
        if opened_now {
            self.remote_host_connected(index);
        }
        Some(index)
    }

    /// A host answered: remember it for the next launch, start its saved forwards, follow the
    /// turns it still runs and ask for its ports.
    pub(crate) fn remote_host_connected(&mut self, index: usize) {
        let Some(key) = self.remote_hosts().get(index).map(HostKey::of) else {
            return;
        };
        if !self.remote_store().reconnect.contains(&key) {
            let remember = key.clone();
            self.edit_remote_store(|store| store.reconnect.push(remember));
        }
        self.app.settings_ui.remote.followed.clear();
        self.app.settings_ui.remote.turns.retry.clear();
        if self
            .remote_session(index)
            .is_some_and(|session| session.shell)
        {
            self.restore_port_forwards(&key);
            self.remote_refresh_ports();
        }
    }

    /// Connect again, once per launch, the hosts that were connected when the app closed.
    pub(crate) fn restore_remote_connections(&mut self) {
        if self.app.settings_ui.remote.restored || self.host.headless {
            return;
        }
        self.app.settings_ui.remote.restored = true;
        for key in self.remote_store().reconnect.clone() {
            if let Some(index) = self.remote_host_index(&key) {
                self.settings_remote_reconnect(index);
            }
        }
    }

    /// Connect saved host `index`: open the stdio session, list its workspaces and open a remote
    /// terminal in the host's workspace. This is the pane's **Connect** action. The work runs on
    /// a worker thread; the result lands on a later tick.
    pub fn settings_remote_connect(&mut self, index: usize) {
        self.remote_run(
            index,
            Some(false),
            REMOTE_ACTION_DEADLINE,
            |worker| {
                worker.open()?;
                Ok(worker.tree(&[]))
            },
            move |state, index, tree| {
                let label = state
                    .remote_session(index)
                    .map(|session| session.label.clone())
                    .unwrap_or_default();
                state.settings_remote_apply_tree(index, tree);
                state.settings_note(lumen_i18n::tr_with(
                    "korean.msg.connected_to",
                    &[("label", &label)],
                ));
                if !state.host.headless {
                    state.settings_remote_terminal(index);
                }
            },
        );
    }

    /// Close the session for host `index`; a connect still running is abandoned.
    pub fn settings_remote_disconnect(&mut self, index: usize) {
        if let Some(key) = self.remote_hosts().get(index).map(HostKey::of) {
            // Turns keep running on the host; forwards stop but stay saved.
            self.detach_remote_turns(&key);
            self.stop_port_forwards(&key);
            self.edit_remote_store(|store| store.reconnect.retain(|host| *host != key));
        }
        let label = self
            .app
            .settings_ui
            .remote
            .session_mut(index)
            .map(|session| {
                session.disconnect();
                session.label.clone()
            });
        if let Some(label) = label {
            self.settings_note(lumen_i18n::tr_with(
                "korean.msg.disconnected_from",
                &[("label", &label)],
            ));
        }
    }

    /// Re-open the session for host `index`; one automatic retry keeps transient failures quiet.
    pub fn settings_remote_reconnect(&mut self, index: usize) {
        self.remote_run(
            index,
            Some(true),
            REMOTE_ACTION_DEADLINE,
            |worker| {
                if worker.open().is_err() {
                    std::thread::sleep(Duration::from_millis(120));
                    worker.open()?;
                }
                Ok(worker.tree(&[]))
            },
            move |state, index, tree| {
                let label = state
                    .remote_session(index)
                    .map(|session| session.label.clone())
                    .unwrap_or_default();
                state.settings_remote_apply_tree(index, tree);
                state.settings_note(lumen_i18n::tr_with(
                    "korean.msg.reconnected_to",
                    &[("label", &label)],
                ));
            },
        );
    }

    /// Open a remote terminal tab (`ssh -tt`, sharing the ControlMaster socket) for host `index`.
    pub fn settings_remote_terminal(&mut self, index: usize) {
        let Some(host) = self.remote_target(index) else {
            return;
        };
        // The built-in server runs its own prompt and refuses shell commands.
        let shell = self
            .remote_session(index)
            .is_none_or(|session| session.shell);
        let workspace = self
            .remote_session(index)
            .filter(|session| session.shell)
            .and_then(|session| session.workspace.clone());
        let session = shell.then(|| self.new_remote_shell(&host, workspace.as_deref()));
        self.open_remote_terminal(&host, workspace, session);
    }

    pub(crate) fn open_remote_terminal(
        &mut self,
        host: &RemoteHost,
        workspace: Option<String>,
        session: Option<String>,
    ) {
        let program = self.app.settings_ui.remote.program();
        let control_dir = self.ssh_control_dir();
        let args = terminal_args(host, &control_dir, workspace.as_deref(), session.as_deref());
        let remote = RemoteTerminal {
            host: host.host.clone(),
            port: host.port,
            jump_host: host.jump_host.clone(),
            workspace,
            session,
        };
        let title = self.remote_terminal_title(&remote);
        if let Err(reason) = crate::admin::check_ssh(&program, &args) {
            self.status = StatusMessage::error(reason);
            return;
        }
        match self.open_terminal_program(&program, &args, &[], &title) {
            Ok(()) => self.terms.term.remote = Some(remote),
            Err(err) => self.status = StatusMessage::error(err),
        }
    }

    /// The saved host a remote terminal was opened on, while it is still saved.
    pub(crate) fn saved_host(&self, remote: &RemoteTerminal) -> Option<&RemoteHost> {
        self.remote_hosts().iter().find(|host| {
            host.host == remote.host
                && host.port == remote.port
                && host.jump_host == remote.jump_host
        })
    }

    /// Tab title of a remote terminal: `label — host`.
    pub(crate) fn remote_terminal_title(&self, remote: &RemoteTerminal) -> String {
        match self.saved_host(remote) {
            Some(host) => format!("{} — {}", host.label, host.host),
            None => remote.host.clone(),
        }
    }

    /// Restart a remote tab: a new `ssh` session to the same host, never a local shell.
    pub(crate) fn reconnect_remote_terminal(&mut self, remote: &RemoteTerminal) {
        let Some(host) = self.saved_host(remote).cloned() else {
            self.status = StatusMessage::error(lumen_i18n::tr("settings_a.remote.host_gone"));
            return;
        };
        if let Some(mut session) = self.terms.term.session.take() {
            session.kill();
        }
        self.open_remote_terminal(&host, remote.workspace.clone(), remote.session.clone());
    }

    /// Notice sessions and port forwards whose `ssh` died, so no host stays "Connected" after its
    /// connection is gone. True when something changed.
    pub(crate) fn remote_poll(&mut self) -> bool {
        self.restore_remote_connections();
        let mut changed = self.poll_askpass();
        changed |= self.poll_remote_turns();
        for session in self.app.settings_ui.remote.sessions.iter_mut().flatten() {
            if session.busy {
                continue;
            }
            if let Some(transport) = session.transport.as_mut()
                && !transport.is_alive()
            {
                let stderr = transport.stderr_text();
                session.transport = None;
                session.status = RemoteStatus::Failed;
                let error = classify_ssh_error(&stderr, &session.host);
                if session.wanted && !permanent_ssh_error(&error, &session.config) {
                    session.retry_at = Some(Instant::now() + backoff(session.reconnect_attempts));
                    session.status = RemoteStatus::Reconnecting;
                }
                session.error = Some(lumen_i18n::error_text::localize(&error));
                changed = true;
            }
            if let Some(forward) = session.forward.as_mut()
                && !matches!(forward.child.try_wait(), Ok(None))
            {
                session.forward = None;
                changed = true;
            }
        }
        let due: Vec<usize> = self
            .app
            .settings_ui
            .remote
            .sessions
            .iter()
            .enumerate()
            .filter(|(_, slot)| {
                slot.as_ref().is_some_and(|session| {
                    !session.busy && session.retry_at.is_some_and(|at| at <= Instant::now())
                })
            })
            .map(|(index, _)| index)
            .collect();
        for index in due {
            self.settings_remote_reconnect(index);
            changed = true;
        }
        changed |= self.poll_remote_mentions();
        changed
    }

    /// Open remote workspace `path` on host `index`: switch the remote session there and load its
    /// file tree.
    pub fn settings_remote_open_workspace(&mut self, index: usize, path: &str) {
        let path = path.to_owned();
        self.remote_run(
            index,
            None,
            REMOTE_ACTION_DEADLINE,
            {
                let path = path.clone();
                move |worker| {
                    let reply = worker.call(
                        "open_workspace",
                        json!({"path": path}),
                        REMOTE_TIMEOUT,
                        true,
                    )?;
                    let workspace = reply
                        .get("workspace")
                        .and_then(Value::as_str)
                        .unwrap_or(&path)
                        .to_owned();
                    Ok((workspace, worker.tree(&[])))
                }
            },
            move |state, index, (workspace, tree)| {
                if let Some(session) = state.app.settings_ui.remote.session_mut(index) {
                    session.workspace = Some(workspace.clone());
                    for item in &mut session.workspaces {
                        item.active = item.path == workspace;
                    }
                    session.expanded.clear();
                }
                if let Some(key) = state.remote_hosts().get(index).map(HostKey::of) {
                    let folder = workspace.clone();
                    state.edit_remote_store(|store| store.remember_folder(&key, folder));
                }
                state.settings_remote_apply_tree(index, tree);
                state.settings_note(lumen_i18n::tr_with(
                    "korean.msg.opened_remotely",
                    &[("a1", &(short_path(&workspace)))],
                ));
            },
        );
    }

    /// Reload the flattened remote file tree (expanded folders included).
    pub fn settings_remote_refresh_tree(&mut self, index: usize) {
        let expanded = self
            .remote_session(index)
            .map(|session| session.expanded.clone())
            .unwrap_or_default();
        self.remote_run(
            index,
            None,
            REMOTE_ACTION_DEADLINE,
            move |worker| Ok(worker.tree(&expanded)),
            |state, index, tree| state.settings_remote_apply_tree(index, tree),
        );
    }

    /// Show a loaded tree, or the error that stopped loading it.
    pub(crate) fn settings_remote_apply_tree(
        &mut self,
        index: usize,
        tree: Result<Vec<RemoteEntry>, String>,
    ) {
        match tree {
            Ok(rows) => {
                if let Some(session) = self.app.settings_ui.remote.session_mut(index) {
                    session.tree = rows;
                }
            }
            Err(err) => self.status = StatusMessage::error(err),
        }
    }

    /// Expand or collapse remote directory `path` in the file tree.
    pub fn settings_remote_toggle_dir(&mut self, index: usize, path: &str) {
        let is_dir = self
            .remote_session(index)
            .and_then(|session| session.tree.iter().find(|entry| entry.path == path))
            .is_some_and(|entry| entry.kind == "dir");
        if !is_dir {
            return;
        }
        if let Some(session) = self.app.settings_ui.remote.session_mut(index) {
            if let Some(at) = session.expanded.iter().position(|item| item == path) {
                session.expanded.remove(at);
            } else {
                session.expanded.push(path.to_owned());
            }
        }
        if let Some(session) = self.app.settings_ui.remote.session_mut(index)
            && session.busy
        {
            session.refresh_pending = true;
        }
        self.settings_remote_refresh_tree(index);
    }

    /// Start `ssh -N -L 127.0.0.1:<local>:127.0.0.1:7341` to host `index`, for the companion on
    /// the remote loopback.
    pub fn settings_remote_start_forward(&mut self, index: usize) {
        let Some(host) = self.remote_target(index) else {
            return;
        };
        let program = self.app.settings_ui.remote.program();
        let env = self.askpass_env();
        let _ = self.app.settings_ui.remote.slot(index, &host, &program);
        let Some(local_port) = free_local_port() else {
            self.status = StatusMessage::error(lumen_i18n::tr("state.msg.no_free_ssh_port"));
            return;
        };
        let args = forward_args(&host, local_port, REMOTE_COMPANION_PORT);
        if let Err(reason) = crate::admin::check_ssh(&program, &args) {
            self.status = StatusMessage::error(reason);
            return;
        }
        let child = match lumen_common::proc::command(lumen_common::host::program(&program))
            .args(&args)
            .envs(env)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => child,
            Err(err) => {
                self.status = StatusMessage::error(lumen_i18n::tr_args(
                    "state.msg.program_failed_to_run",
                    &[
                        ("program", lumen_i18n::Arg::Str(&program)),
                        ("err", lumen_i18n::Arg::Str(&err.to_string())),
                    ],
                ));
                return;
            }
        };
        if let Some(session) = self.app.settings_ui.remote.session_mut(index) {
            if let Some(old) = session.forward.take() {
                old.stop();
            }
            session.forward = Some(Forward {
                child,
                url: format!("http://127.0.0.1:{local_port}"),
            });
        }
        self.settings_note(lumen_i18n::tr_with(
            "korean.msg.ssh_forward_http_127_0_0_1",
            &[
                ("local_port", &local_port),
                ("a1", &(host_address(&host.host))),
                ("a2", &REMOTE_COMPANION_PORT),
            ],
        ));
    }

    /// Stop the `-L` port forward of host `index`.
    pub fn settings_remote_stop_forward(&mut self, index: usize) {
        if let Some(session) = self.app.settings_ui.remote.session_mut(index)
            && let Some(forward) = session.forward.take()
        {
            forward.stop();
        }
    }

    /// Copy the forwarded address or the remote workspace path for host `index`.
    /// Focus the Add host fields from the Remote account section.
    pub fn settings_remote_focus_add(&mut self) {
        self.app.settings_ui.remote.set_editing(None);
        self.edit_pane_prefs(|p| p.remote_dialog_open = true);
        self.settings_set_text(crate::SettingsField::RemoteHost, "");
        self.settings_set_text(crate::SettingsField::RemoteLabel, "");
        self.settings_set_text(crate::SettingsField::RemotePort, "");
        self.settings_set_text(crate::SettingsField::RemoteIdentity, "");
        self.settings_set_text(crate::SettingsField::RemoteJump, "");
        self.settings_focus_field(crate::SettingsField::RemoteHost);
    }

    pub fn settings_remote_dialog_close(&mut self) {
        self.app.settings_ui.remote.set_editing(None);
        self.edit_pane_prefs(|p| p.remote_dialog_open = false);
        self.settings_blur();
    }

    pub fn settings_remote_copy_forward_url(&mut self, index: usize) {
        let url = self
            .remote_session(index)
            .and_then(|session| session.forward_url().map(str::to_owned));
        if let Some(url) = url {
            self.clipboard_set(&url);
            self.settings_note(lumen_i18n::tr("korean.msg.forward_address_copied"));
        }
    }
}
