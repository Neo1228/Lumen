//! Request kinds, session events and the per-document records of a language-server session.

use std::path::PathBuf;

use serde_json::Value;

use super::super::caps::ServerCaps;
use crate::editor_tools::LspDiagnostic;

/// What a request asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Hover,
    Definition,
    Completion,
    CompletionResolve,
    PrepareRename,
    Rename,
    Format,
    References,
    TypeDefinition,
    Implementation,
    SignatureHelp,
    DocumentSymbol,
    WorkspaceSymbol,
    CodeAction,
    CodeActionResolve,
    ExecuteCommand,
    InlayHint,
    SemanticTokens,
}

impl Kind {
    pub(super) const fn method(self) -> &'static str {
        match self {
            Self::Hover => "textDocument/hover",
            Self::Definition => "textDocument/definition",
            Self::Completion => "textDocument/completion",
            Self::CompletionResolve => "completionItem/resolve",
            Self::PrepareRename => "textDocument/prepareRename",
            Self::Rename => "textDocument/rename",
            Self::Format => "textDocument/formatting",
            Self::References => "textDocument/references",
            Self::TypeDefinition => "textDocument/typeDefinition",
            Self::Implementation => "textDocument/implementation",
            Self::SignatureHelp => "textDocument/signatureHelp",
            Self::DocumentSymbol => "textDocument/documentSymbol",
            Self::WorkspaceSymbol => "workspace/symbol",
            Self::CodeAction => "textDocument/codeAction",
            Self::CodeActionResolve => "codeAction/resolve",
            Self::ExecuteCommand => "workspace/executeCommand",
            Self::InlayHint => "textDocument/inlayHint",
            Self::SemanticTokens => "textDocument/semanticTokens/full",
        }
    }

    /// Latest-wins kinds: a new request cancels the one still in flight.
    pub(super) fn supersedes(self) -> bool {
        matches!(
            self,
            Self::Hover
                | Self::Completion
                | Self::PrepareRename
                | Self::CompletionResolve
                | Self::SignatureHelp
                | Self::WorkspaceSymbol
                | Self::CodeAction
                | Self::InlayHint
                | Self::SemanticTokens
        )
    }
}

/// Where the session is in its life.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionState {
    /// `initialize` sent, no answer yet.
    Starting,
    Ready,
    /// The server is gone (exit, crash, broken pipe, initialize failure).
    Dead(String),
}

/// What [`super::Session::poll`] reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The handshake finished.
    Ready(ServerCaps),
    /// A full list of diagnostics for one file (an empty list clears it).
    Diagnostics {
        path: String,
        items: Vec<LspDiagnostic>,
    },
    /// The answer to a request made with [`super::Session::request`].
    Response {
        kind: Kind,
        token: u64,
        path: PathBuf,
        /// The document version the request was made against.
        version: i32,
        result: Result<Value, String>,
    },
    /// The server asked the client to apply a `WorkspaceEdit` (`workspace/applyEdit`); answer it
    /// with [`super::Session::reply_apply_edit`].
    ApplyEdit {
        id: Value,
        label: Option<String>,
        edit: Value,
    },
    /// The sandbox refused it a write in the project, as it says itself.
    Refused(lumen_common::sandbox::RefusedWrite),
    /// The sandbox refused it a write outside the project; told once.
    RefusedElsewhere(PathBuf),
    /// The server died.
    Exited(String),
}

#[derive(Debug)]
pub(super) struct Doc {
    pub(super) version: i32,
    /// What the server has: the text of the last `didOpen` / `didChange`.
    pub(super) text: String,
    pub(super) language: String,
}

#[derive(Debug)]
pub(super) struct Pending {
    pub(super) kind: Kind,
    pub(super) token: u64,
    pub(super) path: PathBuf,
    pub(super) version: i32,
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
pub(super) fn is_ignored(value: &Value) -> bool {
    value.get("id").is_none()
        && value
            .get("method")
            .and_then(Value::as_str)
            .is_some_and(|method| method != "textDocument/publishDiagnostics")
}
