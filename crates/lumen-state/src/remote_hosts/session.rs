//! One connected host and the panel's list of them.

use super::*;

/// Runtime state of one saved host.
#[derive(Debug)]
pub struct RemoteSession {
    /// The saved entry this session was made from.
    pub(crate) config: RemoteHost,
    /// False for the server built into `lumen remote`, which has no shell or port forwarding.
    pub shell: bool,
    pub host: String,
    pub label: String,
    pub status: RemoteStatus,
    pub error: Option<String>,
    pub version: String,
    pub hostname: String,
    pub workspaces: Vec<RemoteWorkspace>,
    /// Directory the remote session's headless state works in.
    pub workspace: Option<String>,
    /// Root directory `list_workspaces` browsed.
    pub root: Option<String>,
    /// Flattened remote file tree of the open workspace.
    pub tree: Vec<RemoteEntry>,
    /// Ports listening on the host, as last asked.
    pub(crate) ports: Vec<RemotePort>,
    pub reconnect_attempts: u32,
    /// Connected once and not closed by the user: a drop is retried.
    pub(crate) wanted: bool,
    /// When the next automatic reconnect starts.
    pub(crate) retry_at: Option<Instant>,
    /// A folder was opened or closed while the host was busy.
    pub(crate) refresh_pending: bool,
    /// An action runs on a worker thread: the transport is with it, new actions wait.
    pub busy: bool,
    /// Identity of this runtime session; a finished action for an older one is dropped.
    pub(crate) generation: u64,
    pub(crate) transport: Option<RemoteLink>,
    /// The `-L` port forward to the remote companion, while one runs.
    pub(crate) forward: Option<Forward>,
    pub(crate) expanded: Vec<String>,
    pub(crate) program: String,
}

/// All remote host sessions, in saved-host order.
#[derive(Debug, Default)]
pub struct RemoteHostsUi {
    /// Session per saved-host index (empty `None` slots for hosts never connected).
    pub(crate) sessions: Vec<Option<RemoteSession>>,
    /// Executable used for ssh; `None` uses `$LUMEN_SSH` or `ssh`.
    pub(crate) ssh_bin: Option<PathBuf>,
    /// Source of session generations.
    pub(crate) next_generation: u64,
    pub(crate) editing: Option<usize>,
    /// What is remembered between runs, read on first use.
    pub(crate) store: OnceCell<store::RemoteStore>,
    /// Remote chat turns with a worker.
    pub(crate) live: Vec<chat::LiveTurn>,
    /// Turns already followed since their host connected.
    pub(crate) followed: BTreeSet<String>,
    /// Unconfirmed answers and retries of turns whose link dropped.
    pub(super) turns: rejoin::TurnMemory,
    /// Host the link being opened came from.
    pub(crate) link_origin: Option<HostKey>,
    /// Hosts whose files the sidebar lists.
    pub(crate) files_open: BTreeSet<usize>,
    /// Extra rows of a host's tree the user asked to see.
    pub(crate) files_more: BTreeMap<usize, usize>,
    pub(super) mention: mention::RemoteMention,
    pub(crate) tailnet: tailnet::TailnetSearch,
    pub(crate) askpass: Option<askpass::AskpassServer>,
    pub(crate) question: Option<AskpassPrompt>,
    /// Hosts connected last time have been reconnected.
    pub(crate) restored: bool,
    /// The open search, source control, worktree, model or setup dialog.
    pub(crate) panel: Option<RemotePanel>,
    /// Mirrored files being written to their host; true when saved again meanwhile.
    pub(crate) saving: BTreeMap<String, bool>,
    /// Whether the administrator refuses a saved host, by address and `ssh` options. Asking
    /// takes `ssh -G`, so a worker asks once for each.
    pub(crate) refused: BTreeMap<LockKey, bool>,
    pub(crate) lock_job: Option<Job<Vec<(LockKey, bool)>>>,
}

impl RemoteSession {
    pub(crate) fn new(host: &RemoteHost, program: &str, generation: u64) -> Self {
        Self {
            config: host.clone(),
            shell: true,
            host: host.host.clone(),
            label: host.label.clone(),
            status: RemoteStatus::Disconnected,
            error: None,
            version: String::new(),
            hostname: String::new(),
            workspaces: Vec::new(),
            workspace: None,
            root: None,
            tree: Vec::new(),
            ports: Vec::new(),
            reconnect_attempts: 0,
            wanted: false,
            retry_at: None,
            refresh_pending: false,
            busy: false,
            generation,
            transport: None,
            forward: None,
            expanded: Vec::new(),
            program: program.to_owned(),
        }
    }

    /// The remote `lumen` is another minor release than this app, so some actions may be missing
    /// or behave differently.
    #[must_use]
    pub fn version_differs(&self) -> bool {
        fn minor(version: &str) -> Vec<&str> {
            version.split('.').take(2).collect()
        }
        !self.version.is_empty() && minor(&self.version) != minor(env!("CARGO_PKG_VERSION"))
    }

    /// True while the stdio session exists (or an action holds it on a worker).
    pub fn connected(&self) -> bool {
        self.transport.is_some() || (self.busy && self.status == RemoteStatus::Connected)
    }

    /// Local address of the port forward, while one runs.
    #[must_use]
    pub fn forward_url(&self) -> Option<&str> {
        self.forward.as_ref().map(|forward| forward.url.as_str())
    }

    /// Close the stdio session and any port forward.
    pub fn disconnect(&mut self) {
        self.wanted = false;
        self.retry_at = None;
        self.transport = None;
        // A running action is abandoned: its result no longer matches this generation.
        self.busy = false;
        self.generation = self.generation.wrapping_add(1 << 32);
        if let Some(forward) = self.forward.take() {
            forward.stop();
        }
        self.status = RemoteStatus::Disconnected;
        self.error = None;
        self.tree.clear();
        self.ports.clear();
        self.expanded.clear();
    }
}

impl RemoteHostsUi {
    /// The session for saved host `index`, if any.
    #[must_use]
    pub fn session(&self, index: usize) -> Option<&RemoteSession> {
        self.sessions.get(index).and_then(Option::as_ref)
    }

    /// Every session created so far, in saved-host order.
    pub fn sessions(&self) -> impl Iterator<Item = &RemoteSession> {
        self.sessions.iter().filter_map(Option::as_ref)
    }

    /// Sessions that hold a live stdio connection.
    pub fn connected(&self) -> impl Iterator<Item = &RemoteSession> {
        self.sessions()
            .filter(|session| session.status == RemoteStatus::Connected)
    }

    /// Number of connected remote hosts (sidebar badge).
    #[must_use]
    pub fn connected_count(&self) -> usize {
        self.connected().count()
    }

    /// Override the ssh executable (tests and custom installs).
    pub fn set_ssh_bin(&mut self, bin: Option<PathBuf>) {
        self.ssh_bin = bin;
    }

    /// Executable to spawn for ssh commands.
    #[must_use]
    pub fn program(&self) -> String {
        match &self.ssh_bin {
            Some(path) => path.display().to_string(),
            None => ssh_program(),
        }
    }

    /// The saved host the open host dialog edits; `None` when it adds one.
    #[must_use]
    pub fn editing(&self) -> Option<usize> {
        self.editing
    }

    pub(crate) fn set_editing(&mut self, index: Option<usize>) {
        self.editing = index;
    }

    /// Close and drop the session at `index` without moving the later ones.
    pub(crate) fn reset(&mut self, index: usize) {
        if let Some(mut session) = self.sessions.get_mut(index).and_then(Option::take) {
            session.disconnect();
        }
    }

    /// Forget the runtime session at `index` and close its connection/forward; later hosts
    /// shift down with their saved list entries so no session is shown under another host.
    pub(crate) fn remove(&mut self, index: usize) {
        if let Some(mut session) = self.sessions.get_mut(index).and_then(Option::take) {
            session.disconnect();
        }
        if index < self.sessions.len() {
            self.sessions.remove(index);
        }
    }

    pub(crate) fn slot(
        &mut self,
        index: usize,
        host: &RemoteHost,
        program: &str,
    ) -> &mut RemoteSession {
        if self.sessions.len() <= index {
            self.sessions.resize_with(index + 1, || None);
        }
        let same = self.sessions[index].as_ref().is_some_and(|session| {
            session.config
                == RemoteHost {
                    label: session.config.label.clone(),
                    ..host.clone()
                }
        });
        if !same {
            self.next_generation += 1;
            let generation = self.next_generation;
            self.sessions[index] = Some(RemoteSession::new(host, program, generation));
        }
        let session =
            self.sessions[index].get_or_insert_with(|| RemoteSession::new(host, program, 0));
        session.label.clone_from(&host.label);
        session.program = program.to_owned();
        session
    }
}
