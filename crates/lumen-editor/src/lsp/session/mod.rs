//! One language-server process and the JSON-RPC conversation with it.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use lumen_common::sandbox::{Tool, Tools};
use lumen_core::jobs::join_within;
use lumen_core::proc;
use serde_json::{Value, json};

use super::caps::{ServerCaps, SyncKind};
use super::change::incremental_change;
use super::{PositionEncoding, offset_to_position};
use crate::editor_tools::{
    decode_lsp_buffer, diagnostics_from_message, encode_lsp_message, path_to_uri,
};

mod types;
use types::{Doc, Pending};
pub use types::{Event, Kind, SessionState};

/// Longest the server may take to answer `initialize`.
const INIT_TIMEOUT: Duration = Duration::from_secs(60);
/// Requests in flight before the oldest is dropped.
const MAX_PENDING: usize = 64;
const READER_JOIN_LIMIT: Duration = Duration::from_millis(200);
/// Bytes queued for the server's stdin before the session is marked dead.
const MAX_OUTBOUND_MESSAGES: usize = 256;
/// Messages queued from the server's stdout before it is back-pressured.
const MAX_INBOX_MESSAGES: usize = 256;
/// Messages queued between handshake start and completion.
const MAX_OUTBOX_MESSAGES: usize = 256;

#[cfg(test)]
static LEAKED_THREADS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(test)]
fn record_leaked_thread() {
    LEAKED_THREADS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
}

#[derive(Debug)]
pub struct Session {
    child: Child,
    writer: Option<mpsc::SyncSender<Vec<u8>>>,
    rx: Receiver<Value>,
    threads: Vec<JoinHandle<()>>,
    next_id: i64,
    init_id: i64,
    started: Instant,
    state: SessionState,
    caps: ServerCaps,
    root: PathBuf,
    docs: HashMap<PathBuf, Doc>,
    pending: HashMap<i64, Pending>,
    /// Messages produced before the handshake finished.
    outbox: Vec<Value>,
    command: String,
    exit_reported: bool,
    /// The JSON and YAML servers may download schemas a document or the server's catalog names.
    remote_schemas: bool,
    /// Runs in the command sandbox.
    confined: bool,
    /// What the sandbox relies on while the server runs.
    _hold: lumen_common::sandbox::Hold,
}

/// Where the YAML server's downloads are sent while remote schemas are off: nothing listens.
const CLOSED_PROXY: &str = "http://127.0.0.1:9";

impl Session {
    /// Start the server and send `initialize`. Returns at once; [`Event::Ready`] follows. The
    /// server downloads no schemas.
    #[cfg(test)]
    pub(crate) fn spawn(command: &Path, args: &[String], root: &Path) -> Result<Self, String> {
        Self::spawn_with(command, args, root, false, &Tools::unconfined(root))
    }

    /// [`Self::spawn`], with the user's choice whether the JSON and YAML servers may download
    /// schemas.
    pub fn spawn_with(
        command: &Path,
        args: &[String],
        root: &Path,
        remote_schemas: bool,
        tools: &Tools,
    ) -> Result<Self, String> {
        let name = command.file_name().map_or_else(
            || command.to_string_lossy().into_owned(),
            |n| n.to_string_lossy().into_owned(),
        );
        let mut server = proc::command(command);
        proc::withhold_lumen_secrets(&mut server);
        server.args(args).current_dir(root);
        let Tool {
            command: mut server,
            hold,
            confined,
        } = tools.prepare(server)?;
        server
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = proc::spawn_group(&mut server)
            .map_err(|err| format!("failed to start language server `{name}`: {err}"))?;
        let (Some(mut stdin), Some(mut stdout)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("language server `{name}` has no stdio pipes"));
        };
        let (out_tx, out_rx) = mpsc::sync_channel::<Vec<u8>>(MAX_OUTBOUND_MESSAGES);
        let writer = thread::spawn(move || {
            for bytes in out_rx {
                if stdin
                    .write_all(&bytes)
                    .and_then(|()| stdin.flush())
                    .is_err()
                {
                    break;
                }
            }
        });
        let (tx, rx) = mpsc::sync_channel::<Value>(MAX_INBOX_MESSAGES);
        let reader = thread::spawn(move || {
            let mut buffer: Vec<u8> = Vec::new();
            let mut chunk = [0u8; crate::READ_CHUNK_BYTES];
            'read: loop {
                match stdout.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(read) => {
                        buffer.extend_from_slice(&chunk[..read]);
                        loop {
                            let before = buffer.len();
                            match decode_lsp_buffer(&mut buffer) {
                                Some(value) => {
                                    if is_ignored(&value) {
                                        continue;
                                    }
                                    if tx.send(value).is_err() {
                                        return;
                                    }
                                    lumen_core::jobs::notify_completion();
                                }
                                None if buffer.len() == before => break,
                                None => {}
                            }
                        }
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break 'read,
                }
            }
            // Do not block shutdown on a full inbox: poll() checks child exit itself.
            let _ = tx.try_send(json!({"__eof": true}));
            lumen_core::jobs::notify_completion();
        });
        let mut session = Self {
            child,
            writer: Some(out_tx),
            rx,
            threads: vec![writer, reader],
            next_id: 1,
            init_id: 1,
            started: Instant::now(),
            state: SessionState::Starting,
            caps: ServerCaps::default(),
            root: root.to_path_buf(),
            docs: HashMap::new(),
            pending: HashMap::new(),
            outbox: Vec::new(),
            command: name,
            exit_reported: false,
            remote_schemas,
            confined,
            _hold: hold,
        };
        session.send_initialize();
        Ok(session)
    }

    pub fn command(&self) -> &str {
        &self.command
    }

    pub fn state(&self) -> &SessionState {
        &self.state
    }

    pub fn is_ready(&self) -> bool {
        self.state == SessionState::Ready
    }

    pub fn is_dead(&self) -> bool {
        matches!(self.state, SessionState::Dead(_))
    }

    pub fn caps(&self) -> &ServerCaps {
        &self.caps
    }

    pub fn encoding(&self) -> PositionEncoding {
        self.caps.encoding
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Document version the server currently has for `path`.
    pub fn version(&self, path: &Path) -> Option<i32> {
        self.docs.get(path).map(|doc| doc.version)
    }

    fn send_raw(&mut self, value: &Value) {
        let bytes = encode_lsp_message(value);
        if bytes.is_empty() {
            return;
        }
        let outcome = match self.writer.as_ref() {
            Some(tx) => tx.try_send(bytes),
            None => {
                self.die("the language server closed its input".into());
                return;
            }
        };
        match outcome {
            Ok(()) => {}
            Err(mpsc::TrySendError::Full(_)) => {
                self.writer = None;
                self.die("the language server is not reading its input".into());
            }
            Err(mpsc::TrySendError::Disconnected(_)) => {
                self.writer = None;
                self.die("the language server closed its input".into());
            }
        }
    }

    /// Send now when ready, else queue until the handshake finishes.
    fn send_or_queue(&mut self, value: Value) {
        match self.state {
            SessionState::Ready => self.send_raw(&value),
            SessionState::Starting => {
                if self.outbox.len() >= MAX_OUTBOX_MESSAGES {
                    self.writer = None;
                    self.die("the language server did not finish starting".into());
                } else {
                    self.outbox.push(value);
                }
            }
            SessionState::Dead(_) => {}
        }
    }

    fn send_initialize(&mut self) {
        let root_uri = path_to_uri(&self.root);
        let name = self
            .root
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("workspace")
            .to_owned();
        let params = json!({
            // A server ends itself when it cannot find this process, which is not to be seen
            // from inside the sandbox.
            "processId": (!self.confined).then(std::process::id),
            "clientInfo": {"name": "Lumen"},
            "rootPath": self.root.to_string_lossy(),
            "rootUri": root_uri,
            "capabilities": {
                "general": {"positionEncodings": ["utf-8", "utf-16", "utf-32"]},
                "workspace": {
                    "configuration": true,
                    "workspaceFolders": true,
                    "applyEdit": true,
                    "workspaceEdit": {
                        "documentChanges": true,
                        "resourceOperations": ["create", "rename", "delete"],
                        "failureHandling": "abort"
                    },
                    "symbol": {"symbolKind": {"valueSet": (1..=26).collect::<Vec<u32>>()}},
                    "executeCommand": {"dynamicRegistration": false},
                    "didChangeWatchedFiles": {"dynamicRegistration": false}
                },
                "textDocument": {
                    "synchronization": {"didSave": true, "dynamicRegistration": false},
                    "publishDiagnostics": {"relatedInformation": false},
                    "hover": {"contentFormat": ["markdown", "plaintext"]},
                    "definition": {"linkSupport": true},
                    "typeDefinition": {"linkSupport": true},
                    "implementation": {"linkSupport": true},
                    "references": {"dynamicRegistration": false},
                    "documentSymbol": {"hierarchicalDocumentSymbolSupport": true},
                    "signatureHelp": {
                        "contextSupport": true,
                        "signatureInformation": {
                            "documentationFormat": ["markdown", "plaintext"],
                            "parameterInformation": {"labelOffsetSupport": true},
                            "activeParameterSupport": true
                        }
                    },
                    "codeAction": {
                        "isPreferredSupport": true,
                        "disabledSupport": true,
                        "dataSupport": true,
                        "resolveSupport": {"properties": ["edit"]},
                        "codeActionLiteralSupport": {"codeActionKind": {"valueSet": [
                            "quickfix", "refactor", "refactor.extract", "refactor.inline",
                            "refactor.rewrite", "source", "source.organizeImports"
                        ]}}
                    },
                    "completion": {
                        "contextSupport": true,
                        "completionItem": {
                            "snippetSupport": true,
                            "documentationFormat": ["plaintext", "markdown"],
                            "resolveSupport": {"properties": ["documentation", "detail", "additionalTextEdits"]}
                        }
                    },
                    "rename": {"prepareSupport": true},
                    "formatting": {"dynamicRegistration": false},
                    "inlayHint": {"dynamicRegistration": false},
                    "semanticTokens": {
                        "requests": {"full": true},
                        "tokenTypes": [],
                        "tokenModifiers": [],
                        "formats": ["relative"],
                        "overlappingTokenSupport": false,
                        "multilineTokenSupport": false
                    }
                }
            },
            "workspaceFolders": [{"uri": root_uri, "name": name}]
        });
        // `json!` serializes an interpolated variable by reference (a deep copy); assign it instead.
        let mut message = json!({"jsonrpc": "2.0", "id": self.init_id, "method": "initialize"});
        message["params"] = params;
        // The JSON server then asks us for `http(s)` schemas, and we have none to give.
        if !self.remote_schemas && self.command.starts_with("vscode-json-language-server") {
            message["params"]["initializationOptions"] =
                json!({"handledSchemaProtocols": ["file"]});
        }
        self.send_raw(&message);
    }

    fn die(&mut self, reason: String) {
        if !self.is_dead() {
            self.state = SessionState::Dead(reason);
            self.outbox.clear();
        }
    }

    /// A short note on how the process ended, if it has.
    fn exit_note(&mut self) -> Option<String> {
        match self.child.try_wait() {
            Ok(Some(status)) => Some(format!("{} exited ({status})", self.command)),
            _ => None,
        }
    }

    // ---- documents -----------------------------------------------------------------------------

    pub fn did_open(&mut self, path: &Path, language: &str, text: &str) {
        if self.docs.contains_key(path) {
            self.did_change(path, text);
            return;
        }
        self.docs.insert(
            path.to_path_buf(),
            Doc {
                version: 1,
                text: text.to_owned(),
                language: language.to_owned(),
            },
        );
        self.send_or_queue(json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {
            "textDocument": {"uri": path_to_uri(path), "languageId": language, "version": 1, "text": text}
        }}));
    }

    /// Tell the server the document is now `text`: an incremental edit when it wants those.
    pub fn did_change(&mut self, path: &Path, text: &str) {
        let encoding = self.caps.encoding;
        let sync = self.caps.sync;
        let Some(doc) = self.docs.get_mut(path) else {
            return;
        };
        if doc.text == text {
            return;
        }
        let changes = match sync {
            SyncKind::Incremental if self.state == SessionState::Ready => {
                incremental_change(&doc.text, text, encoding)
                    .map(|c| {
                        vec![json!({
                            "range": {
                                "start": {"line": c.start.0, "character": c.start.1},
                                "end": {"line": c.end.0, "character": c.end.1}
                            },
                            "text": c.text
                        })]
                    })
                    .unwrap_or_default()
            }
            _ => vec![json!({"text": text})],
        };
        doc.version += 1;
        let version = doc.version;
        doc.text = text.to_owned();
        if sync == SyncKind::None && self.state == SessionState::Ready {
            return;
        }
        // While starting, the open message queued earlier carries the old text; replace the queue
        // entry with the current text instead of stacking changes the server cannot place.
        if self.state == SessionState::Starting {
            let uri = path_to_uri(path);
            let open = json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {
                "textDocument": {"uri": uri, "languageId": doc.language, "version": version, "text": text}
            }});
            // In place: a didSave queued after it must still follow it.
            match self.outbox.iter_mut().rfind(|message| {
                message["method"] == "textDocument/didOpen"
                    && message["params"]["textDocument"]["uri"] == uri.as_str()
            }) {
                Some(queued) => *queued = open,
                None => self.outbox.push(open),
            }
            return;
        }
        self.send_or_queue(
            json!({"jsonrpc": "2.0", "method": "textDocument/didChange", "params": {
                "textDocument": {"uri": path_to_uri(path), "version": version},
                "contentChanges": changes
            }}),
        );
    }

    pub fn did_save(&mut self, path: &Path) {
        if !self.docs.contains_key(path) {
            return;
        }
        self.send_or_queue(
            json!({"jsonrpc": "2.0", "method": "textDocument/didSave", "params": {
                "textDocument": {"uri": path_to_uri(path)}
            }}),
        );
    }

    pub fn did_close(&mut self, path: &Path) {
        if self.docs.remove(path).is_some() {
            self.send_or_queue(
                json!({"jsonrpc": "2.0", "method": "textDocument/didClose", "params": {
                    "textDocument": {"uri": path_to_uri(path)}
                }}),
            );
        }
    }

    /// Documents currently open (to reopen them after a restart).
    pub fn open_documents(&self) -> Vec<(PathBuf, String, String)> {
        self.docs
            .iter()
            .map(|(path, doc)| (path.clone(), doc.language.clone(), doc.text.clone()))
            .collect()
    }

    // ---- requests ------------------------------------------------------------------------------

    /// Send a request about `path` at byte `offset` of the text the server has. `extra` holds the
    /// kind's own params (`newName`, `options`, the item to resolve). Returns the request id.
    pub fn request(
        &mut self,
        kind: Kind,
        path: &Path,
        offset: usize,
        extra: Value,
        token: u64,
    ) -> Option<i64> {
        if self.is_dead() {
            return None;
        }
        if kind.supersedes() {
            self.cancel_kind(kind);
        }
        let doc = self.docs.get(path)?;
        let (line, character) = offset_to_position(&doc.text, offset, self.caps.encoding);
        let uri = path_to_uri(path);
        let position = json!({"line": line, "character": character});
        let mut params = match kind {
            Kind::CompletionResolve | Kind::CodeActionResolve | Kind::ExecuteCommand => {
                extra.clone()
            }
            Kind::Format => json!({"textDocument": {"uri": uri}, "options": extra}),
            Kind::DocumentSymbol | Kind::SemanticTokens => json!({"textDocument": {"uri": uri}}),
            Kind::InlayHint => {
                let (end_line, end_character) =
                    offset_to_position(&doc.text, doc.text.len(), self.caps.encoding);
                json!({
                    "textDocument": {"uri": uri},
                    "range": {
                        "start": {"line": 0, "character": 0},
                        "end": {"line": end_line, "character": end_character}
                    }
                })
            }
            Kind::WorkspaceSymbol => json!({"query": extra}),
            Kind::CodeAction => {
                let end = extra
                    .get("end")
                    .and_then(Value::as_u64)
                    .and_then(|end| usize::try_from(end).ok())
                    .unwrap_or(offset);
                let (end_line, end_character) =
                    offset_to_position(&doc.text, end, self.caps.encoding);
                let only = extra.get("only").cloned().unwrap_or(Value::Null);
                let mut context = json!({
                    "diagnostics": extra.get("diagnostics").cloned().unwrap_or_else(|| json!([])),
                    "triggerKind": 1
                });
                if !only.is_null() {
                    context["only"] = only;
                }
                json!({
                    "textDocument": {"uri": uri},
                    "range": {
                        "start": position,
                        "end": {"line": end_line, "character": end_character}
                    },
                    "context": context
                })
            }
            _ => json!({"textDocument": {"uri": uri}, "position": position}),
        };
        match kind {
            Kind::Rename => params["newName"] = extra,
            Kind::Completion | Kind::SignatureHelp if !extra.is_null() => {
                params["context"] = extra;
            }
            Kind::References => params["context"] = json!({"includeDeclaration": true}),
            Kind::InlayHint | Kind::SemanticTokens => {}
            _ => {}
        }
        self.next_id += 1;
        let id = self.next_id;
        if self.pending.len() >= MAX_PENDING
            && let Some(oldest) = self.pending.keys().min().copied()
        {
            self.pending.remove(&oldest);
        }
        self.pending.insert(
            id,
            Pending {
                kind,
                token,
                path: path.to_path_buf(),
                version: doc.version,
            },
        );
        let mut message = json!({"jsonrpc": "2.0", "id": id, "method": kind.method()});
        message["params"] = params;
        self.send_or_queue(message);
        Some(id)
    }

    /// Cancel requests of `kind` still in flight: the server is told, the answer is dropped.
    pub fn cancel_kind(&mut self, kind: Kind) {
        let ids: Vec<i64> = self
            .pending
            .iter()
            .filter(|(_, p)| p.kind == kind)
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            self.cancel(id);
        }
    }

    pub fn cancel(&mut self, id: i64) {
        if self.pending.remove(&id).is_some() {
            self.send_or_queue(
                json!({"jsonrpc": "2.0", "method": "$/cancelRequest", "params": {"id": id}}),
            );
        }
    }

    /// Answer a `workspace/applyEdit` request reported as [`Event::ApplyEdit`].
    pub fn reply_apply_edit(&mut self, id: &Value, applied: bool, failure: Option<&str>) {
        let mut result = json!({"applied": applied});
        if let Some(reason) = failure {
            result["failureReason"] = json!(reason);
        }
        self.send_raw(&json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }

    /// Tell the server that files changed on disk behind its back: `(path, kind)` with kind 1
    /// created, 2 changed, 3 deleted.
    pub fn did_change_watched_files(&mut self, changes: &[(PathBuf, u8)]) {
        if changes.is_empty() {
            return;
        }
        let changes: Vec<Value> = changes
            .iter()
            .map(|(path, kind)| json!({"uri": path_to_uri(path), "type": kind}))
            .collect();
        self.send_or_queue(
            json!({"jsonrpc": "2.0", "method": "workspace/didChangeWatchedFiles", "params": {
                "changes": changes
            }}),
        );
    }

    /// Requests waiting for an answer.
    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    // ---- reading -------------------------------------------------------------------------------

    /// Drain everything the server sent. Handles the handshake, answers the server's own requests
    /// and turns the rest into [`Event`]s.
    pub fn poll(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        while let Ok(message) = self.rx.try_recv() {
            self.handle(message, &mut events);
        }
        if self.state == SessionState::Starting && self.started.elapsed() > INIT_TIMEOUT {
            self.die("the language server did not answer initialize".into());
        }
        if !self.is_dead()
            && let Some(note) = self.exit_note()
        {
            // Drain what it wrote before dying, then report.
            while let Ok(message) = self.rx.try_recv() {
                self.handle(message, &mut events);
            }
            self.die(note);
        }
        if let SessionState::Dead(reason) = &self.state
            && !self.exit_reported
        {
            let reason = reason.clone();
            self.exit_reported = true;
            self.pending.clear();
            self.writer = None;
            events.push(Event::Exited(reason));
        }
        events
    }

    fn handle(&mut self, message: Value, events: &mut Vec<Event>) {
        if message.get("__eof").is_some() {
            let note = self
                .exit_note()
                .unwrap_or_else(|| format!("{} closed its output", self.command));
            self.die(note);
            return;
        }
        let method = message.get("method").and_then(Value::as_str);
        let id = message.get("id");
        match (method, id) {
            (Some("textDocument/publishDiagnostics"), None) => {
                let items = diagnostics_from_message(&message, &self.root);
                let path = message
                    .get("params")
                    .and_then(|p| p.get("uri"))
                    .and_then(Value::as_str)
                    .map(|uri| crate::editor_tools::diagnostic_path(&self.root, uri))
                    .unwrap_or_default();
                events.push(Event::Diagnostics { path, items });
            }
            (Some("workspace/applyEdit"), Some(id)) => {
                let params = message.get("params");
                events.push(Event::ApplyEdit {
                    id: id.clone(),
                    label: params
                        .and_then(|p| p.get("label"))
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    edit: params
                        .and_then(|p| p.get("edit"))
                        .cloned()
                        .unwrap_or(Value::Null),
                });
            }
            (Some(method), Some(id)) => {
                let offline_yaml =
                    !self.remote_schemas && self.command.starts_with("yaml-language-server");
                let reply = match server_request_result(
                    method,
                    message.get("params"),
                    &self.root,
                    offline_yaml,
                ) {
                    Some(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
                    None => {
                        json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": format!("method not supported: {method}")}})
                    }
                };
                self.send_raw(&reply);
            }
            (None, Some(id)) => self.handle_response(id.as_i64(), &message, events),
            _ => {}
        }
    }

    fn handle_response(&mut self, id: Option<i64>, message: &Value, events: &mut Vec<Event>) {
        let Some(id) = id else {
            return;
        };
        let result = match message.get("error").filter(|e| !e.is_null()) {
            Some(error) => Err(format!(
                "{} (code {})",
                error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown error"),
                error.get("code").and_then(Value::as_i64).unwrap_or(0)
            )),
            None => Ok(message.get("result").cloned().unwrap_or(Value::Null)),
        };
        if id == self.init_id && self.state == SessionState::Starting {
            match result {
                Ok(result) => {
                    self.caps = ServerCaps::from_initialize(&result);
                    self.state = SessionState::Ready;
                    self.send_raw(
                        &json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}),
                    );
                    // Make the YAML server read the offline settings before any document.
                    if !self.remote_schemas && self.command.starts_with("yaml-language-server") {
                        self.send_raw(&json!({"jsonrpc": "2.0",
                            "method": "workspace/didChangeConfiguration",
                            "params": {"settings": {}}}));
                    }
                    for queued in std::mem::take(&mut self.outbox) {
                        self.send_raw(&queued);
                    }
                    events.push(Event::Ready(self.caps.clone()));
                }
                Err(reason) => self.die(format!("initialize failed: {reason}")),
            }
            return;
        }
        let Some(pending) = self.pending.remove(&id) else {
            // Cancelled or superseded: the answer is not wanted.
            return;
        };
        events.push(Event::Response {
            kind: pending.kind,
            token: pending.token,
            path: pending.path,
            version: pending.version,
            result,
        });
    }

    /// Say goodbye and end the process; waits briefly for it to leave. Run it off the UI thread.
    pub fn shutdown(&mut self) {
        if self.writer.is_some() && self.state == SessionState::Ready {
            self.next_id += 1;
            let id = self.next_id;
            self.send_raw(&json!({"jsonrpc": "2.0", "id": id, "method": "shutdown"}));
            self.send_raw(&json!({"jsonrpc": "2.0", "method": "exit"}));
            let deadline = Instant::now() + Duration::from_millis(250);
            while Instant::now() < deadline {
                if matches!(self.child.try_wait(), Ok(Some(_))) {
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
        }
        self.writer = None;
        proc::kill_tree(&mut self.child);
        let _ = self.child.wait();
        // Free any slots a helper thread may be parked on so it can see the closed receiver.
        while self.rx.try_recv().is_ok() {}
        for handle in self.threads.drain(..) {
            if join_within(handle, READER_JOIN_LIMIT).is_none() {
                #[cfg(test)]
                record_leaked_thread();
            }
        }
        self.die("stopped".into());
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if !self.threads.is_empty() {
            self.shutdown();
        }
    }
}

/// Whether a response error is the server dropping a request because the document moved on or
/// the workspace is still loading (`RequestCancelled` -32800, `ContentModified` -32801,
/// `ServerCancelled` -32802). rust-analyzer sends these routinely; they are not failures to show.
pub fn is_transient_error(error: &str) -> bool {
    ["-32800", "-32801", "-32802"]
        .iter()
        .any(|code| error.ends_with(&format!("(code {code})")))
}

/// Notifications nobody reads: progress and log messages arrive by the thousand.
fn is_ignored(value: &Value) -> bool {
    value.get("id").is_none()
        && value
            .get("method")
            .and_then(Value::as_str)
            .is_some_and(|method| method != "textDocument/publishDiagnostics")
}

/// Answers to requests the server makes of us.
pub(super) fn server_request_result(
    method: &str,
    params: Option<&Value>,
    root: &Path,
    offline_yaml: bool,
) -> Option<Value> {
    match method {
        "workspace/configuration" => {
            let items = params
                .and_then(|p| p.get("items"))
                .and_then(Value::as_array);
            let answers = items.into_iter().flatten().map(|item| {
                match item.get("section").and_then(Value::as_str) {
                    // No schema catalog, and `$schema` addresses lead to a closed proxy.
                    Some("yaml") if offline_yaml => json!({"schemaStore": {"enable": false}}),
                    Some("http") if offline_yaml => {
                        json!({"proxy": CLOSED_PROXY, "proxyStrictSSL": true})
                    }
                    _ => Value::Null,
                }
            });
            Some(Value::Array(answers.collect()))
        }
        "client/registerCapability"
        | "client/unregisterCapability"
        | "window/workDoneProgress/create"
        | "window/showMessageRequest"
        | "workspace/semanticTokens/refresh"
        | "workspace/inlayHint/refresh"
        | "workspace/codeLens/refresh"
        | "workspace/diagnostic/refresh" => Some(Value::Null),
        "window/showDocument" => Some(json!({"success": false})),
        "workspace/workspaceFolders" => {
            let name = root
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("workspace");
            Some(json!([{"uri": path_to_uri(root), "name": name}]))
        }
        _ => None,
    }
}

#[cfg(all(test, unix))]
mod env_secret_tests {
    use super::*;
    use crate::env_probe::{assert_clean, env_dumper, rerun_with_secrets};

    #[test]
    fn a_language_server_gets_no_lumen_secret() {
        if rerun_with_secrets(module_path!(), "a_language_server_gets_no_lumen_secret") {
            return;
        }
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-env", "editor");
        let program = env_dumper(&dir);
        let _session = Session::spawn(&program, &[], &dir).expect("spawn");
        assert_clean(&dir);
    }
}
