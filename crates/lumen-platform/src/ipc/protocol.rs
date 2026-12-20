//! Wire types and the method table.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Protocol version reported by `hello`.
pub const PROTOCOL: u32 = 1;
/// Longest request or response line accepted.
pub const MAX_LINE: usize = 1024 * 1024;

/// A capability a token can hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Cap {
    /// Read state: status, workspaces, sessions, approvals, runs, notes.
    Read,
    /// Open files, workspaces and sessions in the window.
    Open,
    /// Send a prompt to an agent session.
    Prompt,
    /// Approve or deny pending tool requests.
    Approve,
    /// Create and modify workspaces.
    Workspaces,
    /// Add notes.
    Notes,
    /// Use the in-app browser.
    Browser,
    /// Start, drive and resolve multi-agent orchestration runs.
    Orchestrate,
    /// Manage tokens and quit the app.
    Admin,
}

impl Cap {
    /// Every capability.
    pub const ALL: [Self; 9] = [
        Self::Read,
        Self::Open,
        Self::Prompt,
        Self::Approve,
        Self::Workspaces,
        Self::Notes,
        Self::Browser,
        Self::Orchestrate,
        Self::Admin,
    ];

    /// Lowercase name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Open => "open",
            Self::Prompt => "prompt",
            Self::Approve => "approve",
            Self::Workspaces => "workspaces",
            Self::Notes => "notes",
            Self::Browser => "browser",
            Self::Orchestrate => "orchestrate",
            Self::Admin => "admin",
        }
    }

    /// Parse a capability name.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|cap| cap.as_str() == text.trim().to_ascii_lowercase())
    }

    /// Parse a comma-separated list; `None` when any name is unknown. `all` expands to everything.
    #[must_use]
    pub fn parse_list(text: &str) -> Option<Vec<Self>> {
        let mut out = Vec::new();
        for part in text
            .split(',')
            .map(str::trim)
            .filter(|part| !part.is_empty())
        {
            if part == "all" {
                return Some(Self::ALL.to_vec());
            }
            let cap = Self::parse(part)?;
            if !out.contains(&cap) {
                out.push(cap);
            }
        }
        Some(out)
    }
}

/// One entry of the method table.
#[derive(Clone, Copy, Debug)]
pub struct Method {
    pub name: &'static str,
    /// Capability a token needs; `None` for methods any valid token may call.
    pub cap: Option<Cap>,
    pub about: &'static str,
}

/// Every method the endpoint knows. `lumen-state` implements those not marked "(endpoint)".
pub const METHODS: &[Method] = &[
    Method {
        name: "hello",
        cap: None,
        about: "(endpoint) protocol version, app version, this token's capabilities",
    },
    Method {
        name: "ping",
        cap: None,
        about: "(endpoint) liveness check",
    },
    Method {
        name: "status",
        cap: Some(Cap::Read),
        about: "app status: version, workspace, session counts, update state",
    },
    Method {
        name: "workspaces.list",
        cap: Some(Cap::Read),
        about: "open and known workspaces",
    },
    Method {
        name: "workspaces.create",
        cap: Some(Cap::Workspaces),
        about: "create a git worktree workspace {repo, branch}",
    },
    Method {
        name: "sessions.list",
        cap: Some(Cap::Read),
        about: "agent sessions",
    },
    Method {
        name: "sessions.read",
        cap: Some(Cap::Read),
        about: "messages of one session {id, limit}",
    },
    Method {
        name: "runs.list",
        cap: Some(Cap::Read),
        about: "agent runs in flight and recent results",
    },
    Method {
        name: "open.file",
        cap: Some(Cap::Open),
        about: "open a file in the editor {path, line}",
    },
    Method {
        name: "open.workspace",
        cap: Some(Cap::Open),
        about: "open a workspace folder {path}",
    },
    Method {
        name: "open.link",
        cap: Some(Cap::Open),
        about: "open a routed lumen:// link {url}",
    },
    Method {
        name: "open.session",
        cap: Some(Cap::Open),
        about: "open a session {id}",
    },
    Method {
        name: "prompt.send",
        cap: Some(Cap::Prompt),
        about: "queue a prompt {text, workspace?, session?}",
    },
    Method {
        name: "approvals.list",
        cap: Some(Cap::Read),
        about: "pending approval requests",
    },
    Method {
        name: "approvals.resolve",
        cap: Some(Cap::Approve),
        about: "approve or deny a request {id, decision}",
    },
    Method {
        name: "notes.list",
        cap: Some(Cap::Read),
        about: "notes of the current workspace",
    },
    Method {
        name: "notes.add",
        cap: Some(Cap::Notes),
        about: "append a note {text}",
    },
    Method {
        name: "browser.tabs",
        cap: Some(Cap::Browser),
        about: "tabs of the connected browser",
    },
    Method {
        name: "browser.navigate",
        cap: Some(Cap::Browser),
        about: "navigate the connected browser {url}",
    },
    Method {
        name: "orchestration.list",
        cap: Some(Cap::Read),
        about: "orchestration runs with task counters",
    },
    Method {
        name: "orchestration.status",
        cap: Some(Cap::Read),
        about: "task graph, states and messages of one run {run?}",
    },
    Method {
        name: "orchestration.config",
        cap: Some(Cap::Read),
        about: "orchestration settings",
    },
    Method {
        name: "orchestration.configure",
        cap: Some(Cap::Orchestrate),
        about: "replace the orchestration settings",
    },
    Method {
        name: "orchestration.start",
        cap: Some(Cap::Orchestrate),
        about: "start a run from a goal or plan {goal, repo?, base?, plan?, depth?}",
    },
    Method {
        name: "orchestration.add_task",
        cap: Some(Cap::Orchestrate),
        about: "add a task to a run {run?, id, title?, prompt?, deps?, agent?, gate?}",
    },
    Method {
        name: "orchestration.send",
        cap: Some(Cap::Orchestrate),
        about: "send a mailbox message to an agent {run?, from?, to, subject?, body?}",
    },
    Method {
        name: "orchestration.inbox",
        cap: Some(Cap::Orchestrate),
        about: "read mailbox messages for an agent {run?, agent, peek?}",
    },
    Method {
        name: "orchestration.done",
        cap: Some(Cap::Orchestrate),
        about: "report a task result {run?, task, status?, summary?}",
    },
    Method {
        name: "orchestration.gate",
        cap: Some(Cap::Orchestrate),
        about: "approve or reject a review gate {run?, task, approved, note?}",
    },
    Method {
        name: "orchestration.tick",
        cap: Some(Cap::Orchestrate),
        about: "run one scheduler step for a run {run?}",
    },
    Method {
        name: "orchestration.recover",
        cap: Some(Cap::Orchestrate),
        about: "requeue tasks left active by a previous process {run?}",
    },
    Method {
        name: "orchestration.cancel",
        cap: Some(Cap::Orchestrate),
        about: "cancel a run or one task {run?, task?}",
    },
    Method {
        name: "tokens.issue",
        cap: Some(Cap::Admin),
        about: "(endpoint) create a scoped token {label, caps, ttl_secs?}",
    },
    Method {
        name: "tokens.list",
        cap: Some(Cap::Admin),
        about: "(endpoint) list scoped tokens (never their secrets)",
    },
    Method {
        name: "tokens.revoke",
        cap: Some(Cap::Admin),
        about: "(endpoint) revoke a scoped token {id}",
    },
    Method {
        name: "app.quit",
        cap: Some(Cap::Admin),
        about: "ask the app to quit",
    },
];

/// The method table entry for `name`.
#[must_use]
pub fn method(name: &str) -> Option<&'static Method> {
    METHODS.iter().find(|method| method.name == name)
}

/// A request line.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Request {
    #[serde(default)]
    pub id: Value,
    #[serde(default)]
    pub method: String,
    #[serde(default)]
    pub params: Value,
    #[serde(default)]
    pub token: String,
}

/// An error answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcError {
    pub code: String,
    pub message: String,
}

impl RpcError {
    /// Build an error with a stable machine code.
    #[must_use]
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_owned(),
            message: message.into(),
        }
    }

    /// Bad or missing parameters.
    #[must_use]
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new("invalid_params", message)
    }
}

/// A response line.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Response {
    pub id: Value,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub error: Option<RpcError>,
}

impl Response {
    /// A success answer.
    #[must_use]
    pub fn ok(id: Value, result: Value) -> Self {
        Self {
            id,
            ok: true,
            result: Some(result),
            error: None,
        }
    }

    /// A failure answer.
    #[must_use]
    pub fn err(id: Value, error: RpcError) -> Self {
        Self {
            id,
            ok: false,
            result: None,
            error: Some(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_lists_parse_strictly() {
        assert_eq!(
            Cap::parse_list("read, prompt"),
            Some(vec![Cap::Read, Cap::Prompt])
        );
        assert_eq!(Cap::parse_list("read,read"), Some(vec![Cap::Read]));
        assert_eq!(
            Cap::parse_list("all").map(|v| v.len()),
            Some(Cap::ALL.len())
        );
        assert_eq!(Cap::parse_list("read,root"), None);
        assert_eq!(Cap::parse_list(""), Some(vec![]));
    }

    #[test]
    fn method_names_are_unique_and_admin_methods_need_admin() {
        let mut names: Vec<_> = METHODS.iter().map(|m| m.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), METHODS.len());
        for name in ["tokens.issue", "tokens.revoke", "tokens.list", "app.quit"] {
            assert_eq!(method(name).and_then(|m| m.cap), Some(Cap::Admin), "{name}");
        }
        assert!(method("hello").is_some_and(|m| m.cap.is_none()));
    }
}
