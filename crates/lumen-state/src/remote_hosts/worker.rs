//! Requests run off the UI thread.

use super::*;

/// Facts from a successful `hello` / `list_workspaces` exchange, applied to the session.
pub(crate) struct RemoteOpened {
    pub(crate) shell: bool,
    pub(crate) version: String,
    pub(crate) hostname: String,
    pub(crate) workspace: Option<String>,
    pub(crate) workspaces: Option<(Option<String>, Vec<RemoteWorkspace>)>,
    /// The remembered folder when the host no longer has it.
    pub(crate) folder_gone: Option<String>,
}

/// One user action's view of a remote session, owned by the worker thread running it. It holds
/// the stdio transport, so the blocking requests, the reconnect and the tree walk never touch
/// the UI thread. Every request is clamped to the action's overall deadline.
pub(crate) struct RemoteWorker {
    pub(crate) transport: Option<RemoteLink>,
    pub(crate) connect: RemoteConnect,
    pub(crate) deadline: Instant,
    /// Reconnects this action may still make (one per action, not one per request).
    pub(crate) reconnects_left: u32,
    pub(crate) opened: Option<RemoteOpened>,
    /// The folder the user had open, opened again on every new session.
    pub(crate) folder: Option<String>,
}

impl RemoteWorker {
    /// Start a new stdio session: spawn ssh, `hello`, list the workspaces.
    pub(crate) fn open(&mut self) -> Result<(), String> {
        self.transport = None;
        let (transport, hello) = self.connect.greet()?;
        self.transport = Some(transport);
        // Typing a passphrase does not count against the action's own time.
        if !self.connect.env.is_empty() {
            self.deadline = Instant::now() + REMOTE_ACTION_DEADLINE;
        }
        let mut folder_gone = None;
        let mut opened_folder = None;
        if let Some(folder) = self.folder.clone()
            && hello.get("workspace").and_then(Value::as_str) != Some(folder.as_str())
        {
            match self.request("open_workspace", json!({"path": folder}), REMOTE_TIMEOUT) {
                Ok(reply) => {
                    opened_folder = reply
                        .get("workspace")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                }
                Err(_) => folder_gone = Some(folder),
            }
        }
        let listed = self
            .call("list_workspaces", json!({}), REMOTE_TIMEOUT, false)
            .ok();
        let text = |key: &str| hello.get(key).and_then(Value::as_str);
        self.opened = Some(RemoteOpened {
            shell: hello.get("shell").and_then(Value::as_bool) != Some(false),
            version: text("version").unwrap_or("").to_owned(),
            hostname: text("hostname").unwrap_or("").to_owned(),
            workspace: opened_folder.or_else(|| text("workspace").map(str::to_owned)),
            folder_gone,
            workspaces: listed.map(|reply| {
                (
                    reply.get("root").and_then(Value::as_str).map(str::to_owned),
                    parse_workspaces(&reply),
                )
            }),
        });
        Ok(())
    }

    pub(crate) fn request(
        &mut self,
        op: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, RequestError> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(RequestError::failed(lumen_i18n::tr_with(
                "korean.msg.timed_out_waiting_for_the_remote_host",
                &[("op", &op)],
            )));
        }
        let Some(transport) = self.transport.as_mut() else {
            return Err(RequestError::failed(lumen_i18n::tr(
                "korean.msg.not_connected",
            )));
        };
        transport.request(op, params, timeout.min(left))
    }

    /// Send one request; when the session died, reconnect once per action and retry.
    pub(crate) fn call(
        &mut self,
        op: &str,
        params: Value,
        timeout: Duration,
        allow_reconnect: bool,
    ) -> Result<Value, String> {
        let err = match self.request(op, params.clone(), timeout) {
            Ok(reply) => return Ok(reply),
            Err(err) => err,
        };
        let Some(transport) = self.transport.as_mut() else {
            return Err(err.message);
        };
        // A refused request (ok:false) keeps the session; only a dead process reconnects.
        if transport.is_alive() && !err.session_closed {
            return Err(err.message);
        }
        let stderr = self
            .transport
            .as_ref()
            .map(RemoteLink::settled_stderr)
            .unwrap_or_default();
        if allow_reconnect && self.reconnects_left > 0 {
            self.reconnects_left -= 1;
            if self.open().is_ok()
                && let Ok(reply) = self.request(op, params, timeout)
            {
                return Ok(reply);
            }
        }
        self.transport = None;
        Err(classify_ssh_error(&stderr, &self.connect.host))
    }

    /// The flattened file tree with the `expanded` folders open.
    pub(crate) fn tree(&mut self, expanded: &[String]) -> Result<Vec<RemoteEntry>, String> {
        let mut rows = Vec::new();
        self.collect_tree("", 0, expanded, &mut rows)?;
        Ok(rows)
    }

    pub(crate) fn collect_tree(
        &mut self,
        path: &str,
        depth: usize,
        expanded: &[String],
        rows: &mut Vec<RemoteEntry>,
    ) -> Result<(), String> {
        if depth > 6 {
            return Ok(());
        }
        let reply = self.call("list_dir", json!({"path": path}), REMOTE_TIMEOUT, true)?;
        let entries = reply
            .get("entries")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for entry in entries {
            let Some(name) = entry.get("name").and_then(Value::as_str) else {
                continue;
            };
            let Some(entry_path) = entry.get("path").and_then(Value::as_str) else {
                continue;
            };
            let kind = entry
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("file")
                .to_owned();
            let is_dir = kind == "dir";
            let is_open = is_dir && expanded.iter().any(|item| item == entry_path);
            rows.push(RemoteEntry {
                name: name.to_owned(),
                path: entry_path.to_owned(),
                kind,
                size: entry.get("size").and_then(Value::as_u64).unwrap_or(0),
                depth,
                expanded: is_open,
            });
            if is_open {
                self.collect_tree(entry_path, depth + 1, expanded, rows)?;
            }
        }
        Ok(())
    }
}
