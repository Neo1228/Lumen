//! Event topics and the queries subscribers read.

use lumen_core::jobs::{Job, JobPoll};
use lumen_platform::ipc::Call;

use super::*;

/// A forwarded call a worker answered, for the event published on the window thread.
pub(crate) struct Served {
    method: String,
    ok: bool,
    /// What the reply leaves the window thread to carry on.
    after: Option<Box<After>>,
}

pub(crate) type After = dyn FnOnce(&mut State) + Send;

/// Hand `call` to a worker, which computes the answer and replies.
pub(super) fn serve_on_worker(
    call: Call,
    work: impl FnOnce() -> Reply + Send + 'static,
) -> Job<Served> {
    serve_then(call, move || (work(), None))
}

/// [`serve_on_worker`] for a change the window has to follow up on.
pub(super) fn serve_then(
    call: Call,
    work: impl FnOnce() -> (Reply, Option<Box<After>>) + Send + 'static,
) -> Job<Served> {
    Job::spawn(move || {
        let (reply, after) = work();
        let served = Served {
            method: call.method.clone(),
            ok: reply.is_ok(),
            after,
        };
        call.reply(reply);
        served
    })
}

/// What `diagnostics.memory` reads from the state; the process size is added by
/// [`MemoryFacts::reply`].
pub(super) struct MemoryFacts {
    sessions: usize,
    pending_approvals: usize,
    pending_io: bool,
}

impl MemoryFacts {
    /// Runs `ps` where `/proc` is missing, so the window thread never calls it: a forwarded
    /// call runs this on a worker.
    pub(super) fn reply(self) -> Reply {
        Ok(json!({
            "pid": std::process::id(),
            "rss_bytes": process_rss_bytes(),
            "sessions": self.sessions,
            "pending_approvals": self.pending_approvals,
            "pending_io": self.pending_io,
            "version": env!("CARGO_PKG_VERSION"),
        }))
    }
}

/// Event topic for a mutating IPC method.
pub(super) fn event_topic(method: &str) -> &'static str {
    let prefix = method.split('.').next().unwrap_or("");
    match prefix {
        "workspaces" | "open" => "workspaces",
        "sessions" | "prompt" | "runs" => "sessions",
        "approvals" => "approvals",
        "notes" => "notes",
        "browser" => "browser",
        "orchestration" => "orchestration",
        "terminal" => "terminal",
        "git" => "git",
        "fs" => "fs",
        "settings" => "settings",
        "telemetry" => "telemetry",
        "update" => "update",
        "notifications" => "notifications",
        "automations" => "automations",
        "bots" => "bots",
        "window" => "window",
        "app" => "app",
        "plugins" => "app",
        _ => "status",
    }
}

/// Resident set size of this process in bytes, from `/proc` (Linux) or `ps` (macOS/Unix).
fn process_rss_bytes() -> u64 {
    if let Ok(statm) = std::fs::read_to_string("/proc/self/statm")
        && let Some(pages) = statm
            .split_whitespace()
            .nth(1)
            .and_then(|value| value.parse::<u64>().ok())
    {
        return pages.saturating_mul(4096);
    }
    let pid = std::process::id().to_string();
    let mut command = lumen_common::proc::command("ps");
    command
        .args(["-o", "rss=", "-p", &pid])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let Ok(mut child) = command.spawn() else {
        return 0;
    };
    // Off the window thread: see `MemoryFacts::reply`.
    let captured = lumen_core::proc::capture(
        &mut child,
        lumen_core::proc::CaptureLimits {
            timeout: Duration::from_secs(2),
            max_bytes: 64,
            grace: Duration::from_millis(100),
            timeout_grace: Duration::from_millis(100),
        },
    );
    String::from_utf8_lossy(&captured.stdout)
        .trim()
        .parse::<u64>()
        .map_or(0, |kb| kb.saturating_mul(1024))
}

impl State {
    pub(super) fn memory_facts(&self) -> MemoryFacts {
        MemoryFacts {
            sessions: self.chats.sessions.len(),
            pending_approvals: self.pending_approvals().len(),
            pending_io: self.has_pending_io(),
        }
    }

    /// Publish the events of the calls whose workers have replied.
    pub(crate) fn poll_ipc_workers(&mut self) -> bool {
        let mut done = Vec::new();
        self.app
            .platform
            .ipc_workers
            .retain(|job| match job.poll() {
                JobPoll::Pending => true,
                JobPoll::Done(served) => {
                    done.push(served);
                    false
                }
                JobPoll::Lost => false,
            });
        let changed = !done.is_empty();
        for served in &mut done {
            if let Some(after) = served.after.take() {
                after(self);
            }
        }
        if let Some(server) = &self.app.platform.ipc {
            for served in done {
                server.publish(
                    event_topic(&served.method),
                    json!({
                        "method": served.method,
                        "ok": served.ok,
                        "time": lumen_core::timeutil::now_secs(),
                    }),
                );
            }
        }
        changed
    }

    /// The read-only methods; `None` when `method` is not one of them.
    pub(super) fn ipc_query(&mut self, method: &str, params: &Value) -> Option<Reply> {
        Some(match method {
            "status" => {
                let mut status = self.status_json();
                status["version"] = json!(env!("CARGO_PKG_VERSION"));
                status["window"] = json!(!self.host.headless);
                status["pending_approvals"] = json!(self.pending_approvals().len());
                status["update"] = json!(format!("{:?}", self.update_stage()));
                Ok(status)
            }
            "workspaces.list" => Ok(self.ipc_workspaces()),
            "sessions.list" => Ok(
                json!({ "sessions": self.chats.sessions.iter().enumerate().map(|(index, session)| json!({
                "index": index, "id": session.id, "title": session.title,
                "messages": self.transcript_len(session), "updated": session.updated,
            })).collect::<Vec<_>>() }),
            ),
            "sessions.read" => self.ipc_read_session(params),
            "runs.list" => Ok(json!({
                "busy": self.busy(),
                "active_agents": self.active_agents(),
                "queued_prompts": self.chat.turn.queue.len(),
                "active_session": self.active_session().map(|session| session.id.clone()),
            })),
            "approvals.list" => Ok(json!({ "approvals": self.approvals_for_scripts() })),
            "notes.list" => {
                self.refresh_notes();
                Ok(json!({ "notes": self.notes().iter().map(|note| json!({
                    "file": note.file, "title": note.title, "modified": note.modified, "size": note.size,
                })).collect::<Vec<_>>() }))
            }
            "browser.tabs" => {
                self.browser_tabs_refresh();
                Ok(
                    json!({ "tabs": self.preview.browser_ui.tabs.iter().map(|tab| json!({
                    "id": tab.id, "title": tab.title, "url": tab.url,
                })).collect::<Vec<_>>() }),
                )
            }
            _ => return None,
        })
    }

    pub(super) fn browser_tabs_json(&self) -> Vec<Value> {
        self.preview
            .browser_ui
            .tabs
            .iter()
            .map(|tab| json!({ "id": tab.id, "title": tab.title, "url": tab.url }))
            .collect()
    }
}
