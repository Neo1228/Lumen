//! Workspace, session and note calls over IPC.

use super::*;

impl State {
    pub(super) fn ipc_workspaces(&self) -> Value {
        let windows: Vec<Value> = crate::window_registry::live_windows(&self.host.data_dir)
            .into_iter()
            .map(|window| json!({ "path": window.workspace, "title": window.title, "pid": window.pid }))
            .collect();
        let projects: Vec<Value> = self
            .ws.projects
            .projects
            .iter()
            .map(|project| json!({
                "id": project.id, "name": project.name,
                "members": project.members.iter().map(|member| json!({ "name": member.name, "path": member.path })).collect::<Vec<_>>(),
            }))
            .collect();
        json!({ "current": self.ws.cwd.display().to_string(), "windows": windows, "projects": projects })
    }

    pub(super) fn ipc_create_workspace(&mut self, params: &Value) -> Reply {
        let repo = str_param(params, "repo")?;
        let branch = str_param(params, "branch")?;
        let repo = Path::new(repo);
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

    pub(super) fn ipc_read_session(&self, params: &Value) -> Reply {
        let id = str_param(params, "id")?;
        let limit = params
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(20)
            .clamp(1, 200);
        let session = self
            .chats
            .sessions
            .iter()
            .find(|session| session.id == id)
            .ok_or_else(|| RpcError::new("not_found", "no such session"))?;
        let messages = self
            .transcript(session)
            .ok_or_else(|| RpcError::new("io", "the transcript could not be read back"))?;
        let skip = messages
            .len()
            .saturating_sub(usize::try_from(limit).unwrap_or(20));
        Ok(json!({
            "id": session.id,
            "title": session.title,
            "messages": messages[skip..].iter().map(|msg| json!({
                "role": format!("{:?}", msg.role).to_lowercase(),
                "text": lumen_core::textutil::truncate_with(&msg.text, 8000, "…"),
            })).collect::<Vec<_>>(),
        }))
    }

    pub(super) fn ipc_add_note(&mut self, text: &str) -> Reply {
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
