//! Language-server errors for the agent's own edits. The turn runs on a worker thread and the
//! sessions belong to the UI thread, so the two meet in a mailbox: the worker posts the files it
//! wrote and waits a bounded time, and the tick sends the new text to the running servers, waits
//! for them to publish and answers. No server is started for this, and nothing waits when none
//! covers the files.

use std::collections::HashMap;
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
/// Timeouts in a row without any publish before a server's files are no longer waited for.
const PATIENCE: u8 = 3;
/// `DiagnosticSeverity.Error`.
const ERROR: u8 = 1;

/// Errors by absolute file path: two servers' roots may both hold a `src/lib.rs`.
type Errors = HashMap<PathBuf, Vec<LspDiagnostic>>;

#[derive(Default)]
struct Mailbox {
    /// Canonical root and plan of every ready server.
    servers: Vec<(PathBuf, LspPlan)>,
    requests: Vec<Request>,
}

/// A server: canonical root and plan label.
type ServerKey = (PathBuf, String);

#[derive(Default)]
struct Health {
    /// Timeouts since its last publish.
    silent: u8,
    published: Option<Instant>,
}

struct Request {
    files: Vec<PathBuf>,
    /// Errors that existed when the turn started.
    baseline: Arc<Errors>,
    reply: Sender<Vec<PostEditError>>,
}

struct Watched {
    /// The document as the servers know it (under their root).
    file: PathBuf,
    /// Canonical absolute path: the key of its errors.
    key: PathBuf,
    /// New text was sent, so only a later publish describes it.
    changed: bool,
    published: bool,
    /// Opened only for this check.
    opened: bool,
    server: ServerKey,
}

struct Waiting {
    baseline: Arc<Errors>,
    /// Taken once the worker has its answer.
    reply: Option<Sender<Vec<PostEditError>>>,
    started: Instant,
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
    /// What every server last published.
    errors: Errors,
    health: HashMap<ServerKey, Health>,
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

    /// The server `label` rooted at `root` published `items` for `path` (relative to it, or
    /// absolute).
    pub(crate) fn published(
        &mut self,
        root: &Path,
        label: &str,
        path: &str,
        items: &[LspDiagnostic],
    ) {
        let root = canonical(root);
        let key = root.join(path);
        let health = self.health.entry((root, label.to_owned())).or_default();
        health.silent = 0;
        health.published = Some(Instant::now());
        let errors: Vec<_> = items
            .iter()
            .filter(|diag| diag.severity == ERROR)
            .cloned()
            .collect();
        if errors.is_empty() {
            self.errors.remove(&key);
        } else {
            self.errors.insert(key.clone(), errors);
        }
        for waiting in &mut self.waiting {
            for file in waiting.files.iter_mut().filter(|file| file.key == key) {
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
        let baseline = Arc::new(self.code.tools.agent_lsp.errors.clone());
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
                // Unbounded: one reply.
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
            let health = &self.code.tools.agent_lsp.health;
            let slow = |file: &Watched| {
                health
                    .get(&file.server)
                    .is_some_and(|health| health.silent >= PATIENCE)
            };
            let mut reply = Some(request.reply);
            if files.iter().all(slow)
                && let Some(reply) = reply.take()
            {
                let _ = reply.send(Vec::new());
            }
            if files.is_empty() {
                continue;
            }
            let now = Instant::now();
            self.code.tools.agent_lsp.waiting.push(Waiting {
                baseline: request.baseline,
                reply,
                started: now,
                files,
                deadline: now + DEADLINE,
                last_publish: now,
            });
        }
        let now = Instant::now();
        // One at a time: the others stay listed while this one decides what to close.
        while let Some(index) = self
            .code
            .tools
            .agent_lsp
            .waiting
            .iter()
            .position(|waiting| waiting.done(now))
        {
            let waiting = self.code.tools.agent_lsp.waiting.remove(index);
            self.answer(waiting);
        }
    }

    /// Whether the active buffer or a tab holds `file` (canonical) in an editor, with unsaved
    /// changes when `unsaved`.
    fn editor_holds(&self, file: &Path, unsaved: bool) -> bool {
        let stashed = self.code.tools.tabs.slots.iter();
        self.code
            .editor
            .iter()
            .chain(stashed.filter_map(|slot| slot.payload.as_ref()?.editor.as_ref()))
            .filter(|editor| editor.dirty || !unsaved)
            .any(|editor| canonical(&self.ws.cwd.join(&editor.path)) == file)
    }

    /// Give the server of `file` (canonical) its text on disk. `None` when no server takes it or
    /// a buffer holds unsaved changes, which the server must keep seeing.
    fn send_to_servers(&mut self, file: &Path) -> Option<Watched> {
        if self.editor_holds(file, true) {
            return None;
        }
        if std::fs::metadata(file).ok()?.len() > MAX_BYTES {
            return None;
        }
        let text = std::fs::read_to_string(file).ok()?;
        let language = language_id(file);
        let tools = &mut self.code.tools;
        let active = tools.lsp.as_mut().zip(tools.lsp_plan.as_ref());
        let (session, plan) = active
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
        let root = canonical(session.root());
        let relative = file.strip_prefix(&root).ok()?;
        let server = (root.clone(), plan.label.clone());
        // The same spelling the editor opens documents with.
        let path = session.root().join(relative);
        let opened = session.version(&path).is_none();
        let before = session.version(&path);
        if opened {
            session.did_open(&path, language, &text);
        } else {
            session.did_change(&path, &text);
        }
        let sent = opened || session.version(&path) != before;
        session.did_save(&path);
        session.did_change_watched_files(&[(path.clone(), 2)]);
        let unanswered = tools
            .agent_lsp
            .waiting
            .iter()
            .flat_map(|waiting| &waiting.files)
            .any(|other| other.key == file && other.changed && !other.published);
        let changed = sent || unanswered;
        Some(Watched {
            key: file.to_path_buf(),
            file: path,
            changed,
            published: false,
            opened,
            server,
        })
    }

    /// Count a timeout against each server that stayed silent for the whole wait.
    fn note_silence(&mut self, waiting: &Waiting) {
        if Instant::now() < waiting.deadline {
            return;
        }
        let mut silent: Vec<&ServerKey> = waiting
            .files
            .iter()
            .filter(|file| file.changed && !file.published)
            .map(|file| &file.server)
            .collect();
        silent.sort_unstable();
        silent.dedup();
        for server in silent {
            let health = self
                .code
                .tools
                .agent_lsp
                .health
                .entry(server.clone())
                .or_default();
            if health.published.is_none_or(|at| at < waiting.started) {
                health.silent = health.silent.saturating_add(1);
            }
        }
    }

    fn answer(&mut self, waiting: Waiting) {
        self.note_silence(&waiting);
        let mut errors = Vec::new();
        // A file whose new text the server has not answered yet only has stale results.
        for file in waiting
            .files
            .iter()
            .filter(|file| file.published || !file.changed)
        {
            let mut before: Vec<&LspDiagnostic> = waiting
                .baseline
                .get(&file.key)
                .into_iter()
                .flatten()
                .collect();
            for diag in self
                .code
                .tools
                .agent_lsp
                .errors
                .get(&file.key)
                .into_iter()
                .flatten()
            {
                // Lines move with an edit, so an old error is matched by what it says.
                if let Some(index) = before.iter().position(|old| {
                    old.message == diag.message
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
        for file in waiting.files.iter().filter(|file| file.opened) {
            // A check still waiting on the document inherits the close.
            let heir = self
                .code
                .tools
                .agent_lsp
                .waiting
                .iter_mut()
                .flat_map(|other| &mut other.files)
                .find(|other| other.key == file.key);
            if let Some(heir) = heir {
                heir.opened = true;
                continue;
            }
            if self.editor_holds(&file.key, false) {
                continue;
            }
            let tools = &mut self.code.tools;
            let parked = tools
                .lsp_x
                .parked
                .iter_mut()
                .filter_map(|p| p.running_mut());
            for session in tools.lsp.as_mut().into_iter().chain(parked.map(|p| p.0)) {
                session.did_close(&file.file);
            }
        }
        if let Some(reply) = waiting.reply {
            let _ = reply.send(errors);
        }
    }
}

#[cfg(test)]
impl AgentLsp {
    /// Requests the tick has not taken yet.
    pub(crate) fn queued(&self) -> usize {
        lock(&self.mailbox).requests.len()
    }

    /// Time out the oldest waiting check.
    pub(crate) fn expire_oldest(&mut self) {
        if let Some(waiting) = self.waiting.first_mut() {
            waiting.deadline = Instant::now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_roots_with_the_same_relative_path_keep_their_own_errors() {
        let error = LspDiagnostic {
            path: "src/lib.rs".into(),
            line: 0,
            character: 0,
            end_line: 0,
            end_character: 1,
            severity: ERROR,
            message: "broken".into(),
            source: String::new(),
            code: String::new(),
        };
        let (one, two) = (Path::new("/one"), Path::new("/two"));
        let mut agent = AgentLsp::default();
        agent.published(one, "stub", "src/lib.rs", std::slice::from_ref(&error));
        agent.published(two, "stub", "src/lib.rs", &[]);
        assert_eq!(
            agent.errors.get(&one.join("src/lib.rs")),
            Some(&vec![error])
        );
        assert_eq!(agent.errors.get(&two.join("src/lib.rs")), None);
    }
}
