//! Language-server errors for the agent's own edits. The turn runs on a worker thread and the
//! sessions belong to the UI thread, so the two meet in a mailbox: the worker posts the files it
//! wrote and waits a bounded time, and the tick sends the new text to the running servers, waits
//! for them to publish and answers. No server is started for this, and nothing waits when none
//! covers the files.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use lumen_editor::editor_tools::LspDiagnostic;
use lumen_editor::lsp::language_id;
use lumen_provider::{DiagnosticsHook, PostEditError};

use super::plan_serves;
use crate::State;
use crate::lsp::LspPlan;

/// Longest the worker waits for an answer.
const WAIT: Duration = Duration::from_millis(1_500);
/// When the tick answers with what it has; inside `WAIT`, so a partial answer still arrives.
const DEADLINE: Duration = Duration::from_millis(1_300);
/// Quiet time after the last publish: servers often send an empty or partial list first.
const SETTLE: Duration = Duration::from_millis(200);
/// Larger files are not sent to the server for this.
const MAX_BYTES: u64 = 1024 * 1024;
/// `DiagnosticSeverity.Error`.
const ERROR: u8 = 1;

#[derive(Default)]
struct Mailbox {
    /// Canonical root and plan of every ready server.
    servers: Vec<(PathBuf, LspPlan)>,
    requests: Vec<Request>,
}

struct Request {
    files: Vec<PathBuf>,
    /// Errors that existed when the turn started.
    baseline: Arc<[LspDiagnostic]>,
    reply: Sender<Vec<PostEditError>>,
}

struct Watched {
    /// The document as the servers know it (under their root).
    file: PathBuf,
    /// Its path in published diagnostics.
    shown: String,
    /// New text was sent, so only a later publish describes it.
    changed: bool,
    published: bool,
    /// Opened only for this check.
    opened: bool,
}

struct Waiting {
    request: Request,
    files: Vec<Watched>,
    deadline: Instant,
    last_publish: Instant,
}

impl Waiting {
    fn done(&self, now: Instant) -> bool {
        now >= self.deadline
            || (self.files.iter().all(|file| file.published)
                && now.duration_since(self.last_publish) >= SETTLE)
    }
}

#[derive(Default)]
pub(crate) struct AgentLsp {
    mailbox: Arc<Mutex<Mailbox>>,
    waiting: Vec<Waiting>,
}

fn lock(mailbox: &Mutex<Mailbox>) -> MutexGuard<'_, Mailbox> {
    mailbox.lock().unwrap_or_else(PoisonError::into_inner)
}

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

impl AgentLsp {
    /// Whether the tick has something to answer.
    pub(crate) fn has_work(&self) -> bool {
        !self.waiting.is_empty() || !lock(&self.mailbox).requests.is_empty()
    }

    /// A server published diagnostics for `path`.
    pub(crate) fn published(&mut self, path: &str) {
        for waiting in &mut self.waiting {
            for file in waiting.files.iter_mut().filter(|file| file.shown == path) {
                file.published = true;
                waiting.last_publish = Instant::now();
            }
        }
    }
}

impl State {
    /// The callback a turn carries so its edits come back with the errors they introduced.
    pub(crate) fn diagnostics_hook(&self) -> DiagnosticsHook {
        self.sync_agent_lsp();
        let mailbox = Arc::clone(&self.code.tools.agent_lsp.mailbox);
        let baseline: Arc<[LspDiagnostic]> = self
            .code
            .lsp_diagnostics
            .iter()
            .filter(|diag| diag.severity == ERROR)
            .cloned()
            .collect();
        Arc::new(move |files| {
            let answer = {
                let mut mailbox = lock(&mailbox);
                if mailbox.servers.is_empty() {
                    return Vec::new();
                }
                let files: Vec<PathBuf> = files
                    .iter()
                    .map(|file| canonical(file))
                    .filter(|file| {
                        let language = language_id(file);
                        mailbox.servers.iter().any(|(root, plan)| {
                            file.starts_with(root) && plan_serves(plan, language)
                        })
                    })
                    .collect();
                if files.is_empty() {
                    return Vec::new();
                }
                let (reply, answer) = channel();
                mailbox.requests.push(Request {
                    files,
                    baseline: Arc::clone(&baseline),
                    reply,
                });
                answer
            };
            answer.recv_timeout(WAIT).unwrap_or_default()
        })
    }

    /// Tell the mailbox which servers are ready.
    fn sync_agent_lsp(&self) {
        let tools = &self.code.tools;
        let active = tools.lsp.as_ref().zip(tools.lsp_plan.as_ref());
        let servers = active
            .into_iter()
            .chain(tools.lsp_x.parked.iter().filter_map(|p| p.running()))
            .filter(|(session, _)| session.is_ready())
            .map(|(session, plan)| (canonical(session.root()), plan.clone()))
            .collect();
        lock(&tools.agent_lsp.mailbox).servers = servers;
    }

    /// Run from the language-server tick, after the sessions' events were read.
    pub(crate) fn poll_agent_lsp(&mut self) {
        self.sync_agent_lsp();
        let requests = std::mem::take(&mut lock(&self.code.tools.agent_lsp.mailbox).requests);
        for request in requests {
            let files = request
                .files
                .iter()
                .filter_map(|file| self.send_to_servers(file))
                .collect::<Vec<_>>();
            if files.is_empty() {
                let _ = request.reply.send(Vec::new());
                continue;
            }
            let now = Instant::now();
            self.code.tools.agent_lsp.waiting.push(Waiting {
                request,
                files,
                deadline: now + DEADLINE,
                last_publish: now,
            });
        }
        let now = Instant::now();
        let (done, waiting): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.code.tools.agent_lsp.waiting)
                .into_iter()
                .partition(|waiting| waiting.done(now));
        self.code.tools.agent_lsp.waiting = waiting;
        for waiting in done {
            self.answer(waiting);
        }
    }

    /// Give the server of `file` (canonical) its text on disk. `None` when no server takes it or
    /// the editor holds unsaved changes, which the server must keep seeing.
    fn send_to_servers(&mut self, file: &Path) -> Option<Watched> {
        let editor_path = self.editor_abs_path().map(|path| canonical(&path));
        let dirty = self.code.editor.as_ref().is_some_and(|editor| editor.dirty);
        if dirty && editor_path.as_deref() == Some(file) {
            return None;
        }
        if std::fs::metadata(file).ok()?.len() > MAX_BYTES {
            return None;
        }
        let text = std::fs::read_to_string(file).ok()?;
        let language = language_id(file);
        let tools = &mut self.code.tools;
        let active = tools.lsp.as_mut().zip(tools.lsp_plan.as_ref());
        let (session, _) = active
            .into_iter()
            .chain(
                tools
                    .lsp_x
                    .parked
                    .iter_mut()
                    .filter_map(|p| p.running_mut()),
            )
            .find(|(session, plan)| {
                session.is_ready()
                    && file.starts_with(canonical(session.root()))
                    && plan_serves(plan, language)
            })?;
        let relative = file.strip_prefix(canonical(session.root())).ok()?;
        // The same spelling the editor opens documents with.
        let path = session.root().join(relative);
        let opened = session.version(&path).is_none();
        let before = session.version(&path);
        if opened {
            session.did_open(&path, language, &text);
        } else {
            session.did_change(&path, &text);
        }
        let changed = opened || session.version(&path) != before;
        session.did_save(&path);
        session.did_change_watched_files(&[(path.clone(), 2)]);
        Some(Watched {
            shown: relative.to_string_lossy().replace('\\', "/"),
            file: path,
            changed,
            published: false,
            opened,
        })
    }

    fn answer(&mut self, waiting: Waiting) {
        let mut before: Vec<&LspDiagnostic> = waiting.request.baseline.iter().collect();
        let mut errors = Vec::new();
        // A file whose new text the server has not answered yet only has stale results.
        for file in waiting
            .files
            .iter()
            .filter(|file| file.published || !file.changed)
        {
            for diag in self
                .code
                .lsp_diagnostics
                .iter()
                .filter(|diag| diag.severity == ERROR && diag.path == file.shown)
            {
                // Lines move with an edit, so an old error is matched by what it says.
                if let Some(index) = before.iter().position(|old| {
                    old.path == diag.path
                        && old.message == diag.message
                        && old.source == diag.source
                        && old.code == diag.code
                }) {
                    before.swap_remove(index);
                    continue;
                }
                errors.push(PostEditError {
                    path: diag.path.clone(),
                    line: diag.line.saturating_add(1),
                    column: diag.character.saturating_add(1),
                    message: diag.message.clone(),
                });
            }
        }
        let editor_path = self.editor_abs_path().map(|path| canonical(&path));
        let tools = &mut self.code.tools;
        for file in waiting.files.iter().filter(|file| file.opened) {
            if editor_path.as_deref() == Some(canonical(&file.file).as_path()) {
                continue;
            }
            let parked = tools
                .lsp_x
                .parked
                .iter_mut()
                .filter_map(|p| p.running_mut());
            for session in tools.lsp.as_mut().into_iter().chain(parked.map(|p| p.0)) {
                session.did_close(&file.file);
            }
        }
        let _ = waiting.request.reply.send(errors);
    }
}
