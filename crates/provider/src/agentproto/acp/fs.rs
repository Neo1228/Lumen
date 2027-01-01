use super::*;
use lumen_common::secret_paths::is_secret_path;

impl Turn<'_> {
    pub(super) fn host_error(
        &mut self,
        id: &Value,
        text: impl Into<String>,
    ) -> Result<(), ProviderError> {
        self.reply(id, Err((INVALID_PARAMS, text.into())))
    }

    /// Keep allowing this very call. Without words or a path to tell it by, it is allowed once.
    pub(super) fn grant_always(&mut self, kind: String, subject: Option<String>) {
        match subject {
            Some(subject) => self.always.push((kind, subject)),
            None => self.granted.push((kind, None)),
        }
    }

    pub(super) fn always_allows(&self, kind: &str, covers: impl Fn(&str) -> bool) -> bool {
        self.always
            .iter()
            .any(|(one, subject)| one == kind && covers(subject))
    }

    /// Use up a single approval of `kind` that covers this call.
    pub(super) fn take_grant(&mut self, kind: &str, covers: impl Fn(&str) -> bool) -> bool {
        let found = self
            .granted
            .iter()
            .position(|(k, subject)| k == kind && subject.as_deref().is_none_or(&covers));
        found.map(|at| self.granted.remove(at)).is_some()
    }

    pub(super) fn fs_read(&mut self, id: &Value, params: &Value) -> Result<(), ProviderError> {
        let Some(path) = params.get("path").and_then(Value::as_str) else {
            return self.host_error(id, "missing path");
        };
        let root = self.root_for(path);
        let full = match acp_host::resolve_in_root(&root, path) {
            Ok(full) => full,
            Err(reason) => return self.host_error(id, reason),
        };
        let line = params.get("line").and_then(Value::as_u64);
        let limit = params.get("limit").and_then(Value::as_u64);
        // Judged on the resolved path, so a link named `notes.txt` does not hide `.env`. A root
        // that cannot be stripped is judged whole, which errs towards asking.
        let real_root = lumen_common::paths::canonicalize(&root).unwrap_or(root);
        if !is_secret_path(full.strip_prefix(&real_root).unwrap_or(&full)) {
            return self.do_read(id, &full, line, limit);
        }
        // Keys and environment files are a person's call in every mode.
        let Some(hook) = self.request.approval.clone() else {
            return self.host_error(id, NO_APPROVER);
        };
        let rel = self.rel_path(&full);
        let token = self.token();
        self.asks.insert(
            token,
            PendingAsk::HostRead {
                rpc_id: id.clone(),
                path: full,
                line,
                limit,
            },
        );
        let context = ApprovalContext {
            explicit: true,
            ..ApprovalContext::default()
        };
        self.wire.ask(
            token,
            &gate::already_screened(&hook),
            ApprovalRequest {
                tool: "read_file".to_string(),
                detail: rel,
                preview: None,
                kind: ApprovalKind::Tool,
                always_label: None,
                context,
            },
        );
        Ok(())
    }

    pub(super) fn do_read(
        &mut self,
        id: &Value,
        full: &Path,
        line: Option<u64>,
        limit: Option<u64>,
    ) -> Result<(), ProviderError> {
        match acp_host::read_text(full, line, limit) {
            Ok(content) => self.reply(id, Ok(json!({"content": content}))),
            Err(reason) => self.host_error(id, reason),
        }
    }

    pub(super) fn fs_write(&mut self, id: &Value, params: &Value) -> Result<(), ProviderError> {
        let (Some(path), Some(content)) = (
            params.get("path").and_then(Value::as_str),
            params.get("content").and_then(Value::as_str),
        ) else {
            return self.host_error(id, "missing path or content");
        };
        if self.request.mode == HarnessMode::Plan {
            return self.host_error(id, "the workspace is read-only in Plan mode");
        }
        let root = self.root_for(path);
        let full = match acp_host::resolve_in_root(&root, path) {
            Ok(full) => full,
            Err(reason) => return self.host_error(id, reason),
        };
        if acp_host::is_protected_write(&root, &full) {
            return self.host_error(id, "writing inside .git is not allowed");
        }
        let before = std::fs::read(&full).ok();
        let (external, gate_root) = self.write_call(&full, content);
        let required = match self
            .pipeline
            .admit(&external.call(&self.request.provider, &gate_root))
        {
            Verdict::Allow => None,
            Verdict::Ask(reason) => Some(reason),
            Verdict::Deny(reason) => return self.host_error(id, reason),
        };
        // Full access that only asks for the gates' sake writes what they let through.
        let unattended = self.screens && self.request.mode == HarnessMode::Full;
        let covers = |approved: &str| Path::new(approved) == full;
        let settled = unattended || self.always_allows("edit", covers);
        let needs_prompt = (required.is_some() || !settled) && !self.take_grant("edit", covers);
        if !needs_prompt {
            return self.do_write(id, &full, before, content);
        }
        let hook = self.request.approval.clone();
        let hook = match decide(self.request.mode, required.is_some(), false, hook.is_some()) {
            Decision::Ask => hook,
            Decision::Run => return self.do_write(id, &full, before, content),
            Decision::Refuse => None,
        };
        let Some(hook) = hook else {
            return self.host_error(id, required.unwrap_or_else(|| NO_APPROVER.to_owned()));
        };
        let rel = self.rel_path(&full);
        let before_text = before.as_deref().and_then(decoded);
        let mut preview =
            crate::native::text_diff_preview(&rel, before_text.as_deref(), Some(content));
        for file in &mut preview.files {
            file.base_hash = None;
        }
        let token = self.token();
        self.asks.insert(
            token,
            PendingAsk::HostWrite {
                rpc_id: id.clone(),
                path: full,
                before,
                content: content.to_string(),
                preview: preview.clone(),
            },
        );
        let mut context = ApprovalContext::default();
        if let Some(reason) = required {
            context.explicit = true;
            context.reason = Some(reason);
        }
        self.wire.ask(
            token,
            &gate::already_screened(&hook),
            ApprovalRequest {
                tool: "write_file".to_string(),
                detail: rel,
                preview: Some(preview),
                kind: ApprovalKind::Tool,
                always_label: None,
                context,
            },
        );
        Ok(())
    }

    /// The pipeline's view of a `fs/write_text_file` and the folder whose gates apply to it.
    pub(super) fn write_call(&self, full: &Path, content: &str) -> (ExternalCall, PathBuf) {
        let file = full.to_string_lossy().into_owned();
        let root = self.gate_root(Some(&file));
        let call = ExternalCall::new(
            &root,
            "write_file",
            std::slice::from_ref(&file),
            None,
            &self.rel_path(full),
            json!({"path": file, "content": content}),
        );
        (call, root)
    }

    pub(super) fn do_write(
        &mut self,
        id: &Value,
        full: &Path,
        before: Option<Vec<u8>>,
        content: &str,
    ) -> Result<(), ProviderError> {
        if let Err(reason) = lumen_common::admin_policy::current().check_tool("write_file", None) {
            return self.host_error(id, reason);
        }
        let after = match acp_host::write_text(full, content) {
            Ok(after) => after,
            Err(reason) => return self.host_error(id, reason),
        };
        let rel = self.rel_path(full);
        let before_text = before.as_deref().and_then(decoded);
        let preview = crate::native::text_diff_preview(&rel, before_text.as_deref(), Some(content));
        let (added, removed) = preview
            .files
            .first()
            .map_or((0, 0), |file| (file.added, file.removed));
        self.written.insert(full.to_path_buf());
        self.emit(ChatEvent::FileChange(FileChange {
            path: rel,
            before: before.into(),
            after: Some(after).into(),
            added,
            removed,
            executable: false,
        }));
        let (call, root) = self.write_call(full, content);
        self.settle(&call, &root, "written", false);
        self.reply(id, Ok(json!({})))
    }
}
