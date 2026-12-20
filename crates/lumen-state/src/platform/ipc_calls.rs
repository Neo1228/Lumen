//! The IPC methods State implements. Called from `State::tick` on the UI thread, so they may
//! touch any state; the endpoint already authenticated the caller and checked its capability.

use lumen_companion::cli_queue::CliRequest;
use lumen_platform::ipc::RpcError;
use serde_json::{Value, json};

use crate::State;

type Reply = Result<Value, RpcError>;

fn str_param<'a>(params: &'a Value, name: &str) -> Result<&'a str, RpcError> {
    params
        .get(name)
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty())
        .ok_or_else(|| RpcError::invalid(format!("{name} is required")))
}

impl State {
    /// Answer up to a few forwarded calls per tick.
    pub(crate) fn serve_ipc_calls(&mut self) -> bool {
        let Some(server) = &self.platform.ipc else {
            return false;
        };
        let calls = server.poll(8);
        let changed = !calls.is_empty();
        if changed {
            self.note_feature("ipc");
        }
        for call in calls {
            let reply = self.ipc_dispatch(&call.method.clone(), &call.params.clone());
            lumen_platform::crash::crumb(
                "ipc",
                &format!("{} by {}", call.method, call.principal.label),
            );
            call.reply(reply);
        }
        changed
    }

    /// Run one control method against this state. The endpoint has already authenticated the
    /// caller; the headless MCP fallback calls this directly for its read-only subset.
    pub fn ipc_dispatch(&mut self, method: &str, params: &Value) -> Result<Value, RpcError> {
        if let Some(reply) = self.ipc_query(method, params) {
            return reply;
        }
        if let Some(reply) = self.ipc_orchestration(method, params) {
            return reply;
        }
        match method {
            "workspaces.create" => self.ipc_create_workspace(params),
            "open.file" => {
                let path = str_param(params, "path")?.to_owned();
                self.apply_cli_request(CliRequest::OpenFile { path });
                Ok(json!({ "requested": true }))
            }
            "open.workspace" => {
                let path = str_param(params, "path")?.to_owned();
                if !std::path::Path::new(&path).is_dir() {
                    return Err(RpcError::invalid("path is not a directory"));
                }
                self.apply_cli_request(CliRequest::OpenWorkspace { path });
                Ok(json!({ "requested": true }))
            }
            "open.link" => {
                let url = str_param(params, "url")?.to_owned();
                if lumen_companion::deep_link::parse(&url).is_none() {
                    return Err(RpcError::invalid("not a routed lumen:// link"));
                }
                self.apply_cli_request(CliRequest::OpenLink { url });
                Ok(json!({ "requested": true }))
            }
            "open.session" => {
                let id = str_param(params, "id")?.to_owned();
                if !self.sessions.iter().any(|session| session.id == id) {
                    return Err(RpcError::new("not_found", "no such session"));
                }
                self.apply_cli_request(CliRequest::OpenSession { id });
                Ok(json!({ "requested": true }))
            }
            "prompt.send" => {
                let text = str_param(params, "text")?.to_owned();
                let workspace = params
                    .get("workspace")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                let session = params
                    .get("session")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                self.apply_cli_request(CliRequest::SendPrompt {
                    text,
                    workspace,
                    session,
                });
                Ok(json!({ "queued": true }))
            }
            "approvals.resolve" => {
                let id = params.get("id").and_then(Value::as_u64).or_else(|| {
                    params
                        .get("id")
                        .and_then(Value::as_str)
                        .and_then(|text| text.parse().ok())
                });
                let id = id.ok_or_else(|| RpcError::invalid("id must be an approval id"))?;
                let decision = match str_param(params, "decision")? {
                    "approve" => lumen_provider::ApprovalDecision::Approve,
                    "deny" => lumen_provider::ApprovalDecision::Deny,
                    _ => return Err(RpcError::invalid("decision must be approve or deny")),
                };
                if !self
                    .pending_approvals()
                    .iter()
                    .any(|approval| approval.id == id)
                {
                    return Err(RpcError::new("not_found", "no such pending approval"));
                }
                self.decide_approval(id, decision);
                Ok(json!({ "resolved": true }))
            }
            "notes.add" => {
                let text = str_param(params, "text")?;
                self.ipc_add_note(text)
            }
            "browser.navigate" => {
                let url = str_param(params, "url")?;
                if !(url.starts_with("http://") || url.starts_with("https://")) {
                    return Err(RpcError::invalid("url must be http or https"));
                }
                self.browser_navigate_to(url);
                Ok(json!({ "requested": true }))
            }
            "app.quit" => {
                self.request_window_command(lumen_input::WindowCommand::Close);
                Ok(json!({ "requested": true }))
            }
            other => Err(RpcError::new(
                "not_implemented",
                format!("{other} is not available in this build"),
            )),
        }
    }

    /// The read-only methods; `None` when `method` is not one of them.
    fn ipc_query(&mut self, method: &str, params: &Value) -> Option<Reply> {
        Some(match method {
            "status" => {
                let mut status = self.status_json();
                status["version"] = json!(env!("CARGO_PKG_VERSION"));
                status["pending_approvals"] = json!(self.pending_approvals().len());
                status["update"] = json!(format!("{:?}", self.update_stage()));
                Ok(status)
            }
            "workspaces.list" => Ok(self.ipc_workspaces()),
            "sessions.list" => Ok(
                json!({ "sessions": self.sessions.iter().enumerate().map(|(index, session)| json!({
                "index": index, "id": session.id, "title": session.title,
                "messages": session.messages.len(), "updated": session.updated,
            })).collect::<Vec<_>>() }),
            ),
            "sessions.read" => self.ipc_read_session(params),
            "runs.list" => Ok(json!({
                "busy": self.busy(),
                "active_agents": self.active_agents(),
                "queued_prompts": self.turn.queue.len(),
                "active_session": self.active_session().map(|session| session.id.clone()),
            })),
            "approvals.list" => Ok(
                json!({ "approvals": self.pending_approvals().iter().map(|approval| json!({
                "id": approval.id, "tool": approval.tool, "detail": approval.detail,
            })).collect::<Vec<_>>() }),
            ),
            "notes.list" => {
                self.refresh_notes();
                Ok(json!({ "notes": self.notes().iter().map(|note| json!({
                    "file": note.file, "title": note.title, "modified": note.modified, "size": note.size,
                })).collect::<Vec<_>>() }))
            }
            "browser.tabs" => {
                self.browser_tabs_refresh();
                Ok(
                    json!({ "tabs": self.browser_ui.tabs.iter().map(|tab| json!({
                    "id": tab.id, "title": tab.title, "url": tab.url,
                })).collect::<Vec<_>>() }),
                )
            }
            _ => return None,
        })
    }

    fn ipc_workspaces(&self) -> Value {
        let windows: Vec<Value> = crate::window_registry::live_windows(&self.data_dir)
            .into_iter()
            .map(|window| json!({ "path": window.workspace, "title": window.title, "pid": window.pid }))
            .collect();
        let projects: Vec<Value> = self
            .projects
            .projects
            .iter()
            .map(|project| json!({
                "id": project.id, "name": project.name,
                "members": project.members.iter().map(|member| json!({ "name": member.name, "path": member.path })).collect::<Vec<_>>(),
            }))
            .collect();
        json!({ "current": self.cwd.display().to_string(), "windows": windows, "projects": projects })
    }

    fn ipc_create_workspace(&mut self, params: &Value) -> Reply {
        let repo = str_param(params, "repo")?;
        let branch = str_param(params, "branch")?;
        let repo = std::path::Path::new(repo);
        if !repo.is_dir() {
            return Err(RpcError::invalid("repo is not a directory"));
        }
        if lumen_core::branch::BranchName::parse(branch).is_err() {
            return Err(RpcError::invalid("branch is not a valid branch name"));
        }
        let name: String = branch
            .chars()
            .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' })
            .collect();
        self.set_workspace(repo);
        self.handle_worktree_command(&format!("new {name} {branch}"));
        Ok(json!({ "requested": true, "name": name }))
    }

    fn ipc_read_session(&self, params: &Value) -> Reply {
        let id = str_param(params, "id")?;
        let limit = params
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(20)
            .clamp(1, 200);
        let session = self
            .sessions
            .iter()
            .find(|session| session.id == id)
            .ok_or_else(|| RpcError::new("not_found", "no such session"))?;
        let skip = session
            .messages
            .len()
            .saturating_sub(usize::try_from(limit).unwrap_or(20));
        Ok(json!({
            "id": session.id,
            "title": session.title,
            "messages": session.messages[skip..].iter().map(|msg| json!({
                "role": format!("{:?}", msg.role).to_lowercase(),
                "text": lumen_core::textutil::truncate_with(&msg.text, 8000, "…"),
            })).collect::<Vec<_>>(),
        }))
    }

    fn ipc_add_note(&mut self, text: &str) -> Reply {
        let dir = self.notes_dir();
        std::fs::create_dir_all(&dir).map_err(|err| RpcError::new("io", err.to_string()))?;
        let base = lumen_core::timeutil::now_secs();
        let mut name = format!("note-{base}.md");
        let mut bump = 2u64;
        while dir.join(&name).exists() {
            name = format!("note-{base}-{bump}.md");
            bump += 1;
        }
        lumen_core::fsutil::write_atomic(&dir.join(&name), format!("# Note\n\n{text}\n"))
            .map_err(|err| RpcError::new("io", err.to_string()))?;
        self.refresh_notes();
        Ok(json!({ "file": name }))
    }
}
