//! `codex app-server` JSON-RPC client (stdio, newline-delimited JSON without the `jsonrpc` member).
//!
//! Wire format from the Codex repository (`codex-rs/app-server-protocol`): `initialize` +
//! `initialized`, `thread/start|resume`, `turn/start|interrupt`, `item/*` notifications and the
//! server requests `item/commandExecution/requestApproval`, `item/fileChange/requestApproval`,
//! `item/tool/requestUserInput`, `item/permissions/requestApproval` and
//! `mcpServer/elicitation/request`.

mod notifications;
mod requests;
mod reverts;
mod turn;
use notifications::{item_str, mcp_call};
use reverts::{diff_fragments, partial_reverts, unreported_change};
pub(crate) use turn::run;

use std::collections::HashMap;

use std::path::{Path, PathBuf};

use std::time::Instant;

use lumen_common::ToolStatus;

use lumen_common::text_encoding::{self, Encoding};

use serde_json::{Value, json};

mod threads;

use super::ask;

use super::lumen_mcp;

use super::rpc::{self, Builder, METHOD_NOT_FOUND, Rpc, RpcError};

use super::wire::{Inbox, Wire};

use super::{CANCEL_GRACE, HANDSHAKE_TIMEOUT, TICK};

use crate::config::{DETAIL_TEXT_CHARS, ERROR_TEXT_CHARS, build_prompt, truncate_chars};

use crate::decide::{Decision, decide};

use crate::emit::{cancelled, fail};

use crate::native::Side;

use crate::native::gate::{self, ExternalCall, Gates};

use crate::native::unseen::Content;

use crate::openai::MAX_RESPONSE_BYTES;

use crate::types::{
    AgentQuestion, ApprovalContext, ApprovalDecision, ApprovalKind, ApprovalRequest, ChatEvent,
    ChatRequest, Effort, FileChange, HarnessMode, ProviderError, ToolActivity,
};

use crate::types::{ApprovalPreview, ChangeKind, PreviewFile, Unseen, UnseenWhy};

use lumen_workspace::hook_gate::Verdict;

use lumen_workspace::tool_pipeline::{Outcome, Pipeline};

const PROMPT_HISTORY: usize = 12;

const MAX_TRACKED_ITEMS: usize = 512;

const RESULT_CHARS: usize = 2_000;

/// Largest file snapshotted before a file change (for checkpoints).
const MAX_SNAPSHOT_BYTES: u64 = 512 * 1024;

/// Spawn `codex app-server` and run one turn.
pub(crate) fn send_codex_app_server(
    executable: &Path,
    request: &ChatRequest,
    emit: &mut dyn FnMut(ChatEvent),
) -> Result<(), ProviderError> {
    if let Err(why) = super::pinned::verify("Codex", executable, request) {
        return fail(emit, ProviderError::Other(why));
    }
    let mut cmd = lumen_common::proc::command(executable);
    cmd.arg("app-server").current_dir(&request.cwd);
    let wire = match Wire::spawn(cmd) {
        Ok(wire) => wire,
        Err(err) => return fail(emit, err),
    };
    run(wire, request, emit)
}

/// Codex `AskForApproval` (kebab-case) and `SandboxMode` for a Lumen mode.
/// Whether the server's `untrusted` policy asks about every command: Codex 0.149 removed the
/// list of commands it ran unasked. An unreadable version counts as older.
fn asks_about_every_command(initialized: &Value) -> bool {
    let version = initialized
        .get("userAgent")
        .and_then(Value::as_str)
        .and_then(|agent| agent.split_once('/'))
        .and_then(|(_, rest)| rest.split([' ', '-']).next());
    let mut parts = version
        .unwrap_or_default()
        .split('.')
        .map(|part| part.parse::<u32>().ok());
    matches!(
        (parts.next().flatten(), parts.next().flatten()),
        (Some(major), Some(minor)) if (major, minor) >= (0, 149)
    )
}

/// Whether an error of `thread/start` is about the approval policy.
fn names_approval_policy(error: &str) -> bool {
    [
        "untrusted",
        "UnlessTrusted",
        "approval_policy",
        "approvalPolicy",
    ]
    .iter()
    .any(|name| error.contains(name))
}

pub(crate) fn policy_for(mode: HarnessMode) -> (&'static str, &'static str) {
    match mode {
        HarnessMode::Plan => ("on-request", "read-only"),
        // `on-request` runs commands and edits inside the workspace without asking, which would
        // skip the approval choice ("Ask before tools run", or blocked). `untrusted` asks
        // about each, and the hook answers as that choice says. The app server still accepts
        // it, although Codex 0.149 retired it in config files.
        HarnessMode::Build | HarnessMode::AcceptEdits => ("untrusted", "workspace-write"),
        HarnessMode::Full => ("never", "danger-full-access"),
    }
}

fn effort_arg(effort: Effort) -> &'static str {
    match effort {
        Effort::Minimal => "minimal",
        Effort::Low => "low",
        Effort::Medium => "medium",
        Effort::High => "high",
        Effort::XHigh | Effort::Ultra | Effort::Persistent | Effort::Max => "xhigh",
    }
}

/// One file of a pending file-change item, as Codex described it.
#[derive(Clone, Debug)]
struct ChangeNote {
    path: String,
    /// Where an update moves the file.
    move_to: Option<String>,
    /// `add`, `delete` or `update`.
    kind: String,
    diff: String,
}

/// One file of a file-change approval with the content before and after the change.
#[derive(Clone, Debug)]
struct FilePlan {
    full: PathBuf,
    rel: String,
    before: Option<String>,
    after: Option<String>,
    /// How the file was encoded before the change.
    encoding: Encoding,
}

/// Content to put back once Codex has applied a change the user only partly accepted.
#[derive(Clone, Debug)]
struct Revert {
    full: PathBuf,
    rel: String,
    /// What Codex leaves on disk (the file as the full change makes it).
    applied: Option<String>,
    /// What the file should hold: the accepted hunks only.
    wanted: Option<String>,
    /// The encoding the file had, which the restored content gets back.
    encoding: Encoding,
}

#[derive(Clone, Debug, Default)]
struct ItemNote {
    changes: Vec<ChangeNote>,
    name: String,
    detail: String,
    /// Files of a file-change item with their content before the change.
    before: Vec<(String, Option<Vec<u8>>)>,
    streamed: bool,
    output: String,
}

enum PendingAsk {
    Command {
        rpc_id: Value,
        detail: String,
    },
    FileChange {
        rpc_id: Value,
        item_id: String,
        detail: String,
        plans: Vec<FilePlan>,
        preview: Option<ApprovalPreview>,
    },
    Questions {
        rpc_id: Value,
        questions: Vec<AgentQuestion>,
    },
    Permissions {
        rpc_id: Value,
        requested: Value,
    },
    Elicitation {
        rpc_id: Value,
        schema: Value,
        questions: Vec<AgentQuestion>,
    },
    /// Codex asks before a tool-server call.
    McpCall {
        rpc_id: Value,
    },
}

enum CallErr {
    Rpc(RpcError),
    Fatal(ProviderError),
}

impl From<ProviderError> for CallErr {
    fn from(err: ProviderError) -> Self {
        Self::Fatal(err)
    }
}

struct Turn<'a> {
    wire: Wire,
    emit: &'a mut dyn FnMut(ChatEvent),
    request: &'a ChatRequest,
    builder: Builder,
    next_id: u64,
    thread_id: Option<String>,
    turn_id: Option<String>,
    text: String,
    items: HashMap<String, ItemNote>,
    asks: HashMap<u64, PendingAsk>,
    next_token: u64,
    cancel_at: Option<Instant>,
    interrupt_sent: bool,
    finished: Option<Result<(), ProviderError>>,
    usage: (u64, u64, u64),
    saw_usage: bool,
    last_error: Option<String>,
    /// File changes the user accepted in part: put right once Codex has applied them.
    reverts: HashMap<String, Vec<Revert>>,
    /// Subagent threads of this turn.
    threads: threads::Threads,
    /// Set while a subagent's item is handled: the spawning call and the row's id.
    under: Option<(String, String)>,
    pipeline: Pipeline,
    /// Gate hooks or the administrator's rules screen calls: Codex is kept asking about every
    /// one.
    screens: bool,
    /// Gate hooks are among them: a call they cannot check goes to a person.
    gated: bool,
}

#[cfg(test)]
mod partial_tests {
    use super::*;

    #[test]
    fn a_cut_preview_declines_instead_of_applying_every_hunk() {
        let lines = |tag: &str| {
            (0..5_000)
                .map(|n| format!("{tag}{n}\n"))
                .collect::<String>()
        };
        let plans = [FilePlan {
            full: "big.txt".into(),
            rel: "big.txt".to_string(),
            before: Some(lines("a")),
            after: Some(lines("b")),
            encoding: Default::default(),
        }];
        let preview = crate::native::multi_file_preview(&[(
            "big.txt".to_string(),
            plans[0].before.clone(),
            plans[0].after.clone(),
        )]);
        assert!(preview.truncated);
        let pick = vec![preview.files[0].hunks[0].id.clone()];
        assert!(partial_reverts(&plans, Some(&preview), &pick).is_err());
        assert!(partial_reverts(&plans, None, &pick).is_err());
    }
}

#[cfg(test)]
mod whole_command_tests {
    use serde_json::json;

    use super::run;
    use crate::agentproto::testkit::{collect, connect, recording_hook, request};
    use crate::types::{ApprovalDecision, HarnessMode};

    #[test]
    fn a_long_command_reaches_the_card_whole() {
        let command = format!("{}; rm -rf ~/precious", "echo step; ".repeat(600));
        let sent = command.clone();
        let wire = connect(move |mut agent| {
            let init = agent.expect_method("initialize");
            agent.send(json!({"id": init["id"], "result": {"userAgent": "codex/1.0"}}));
            agent.expect_method("initialized");
            let thread = agent.expect_method("thread/start");
            agent.send(json!({"id": thread["id"], "result": {"thread": {"id": "t"},
                "model": "m", "modelProvider": "openai", "cwd": "/w"}}));
            let turn = agent.expect_method("turn/start");
            let running = json!({"id": "u", "status": "inProgress", "items": []});
            agent.send(json!({"id": turn["id"], "result": {"turn": running}}));
            agent.send(
                json!({"id": 9, "method": "item/commandExecution/requestApproval",
                "params": {"threadId": "t", "turnId": "u", "itemId": "c", "startedAtMs": 0,
                    "command": sent, "cwd": "/w"}}),
            );
            while agent.read().unwrap().get("id") != Some(&json!(9)) {}
            agent.send(
                json!({"method": "turn/completed", "params": {"threadId": "t",
                "turn": {"id": "u", "status": "completed", "items": []}}}),
            );
        });
        let (hook, seen) = recording_hook(|_| ApprovalDecision::Deny);
        let req = request(HarnessMode::Build, Some(hook));
        let mut events = Vec::new();
        run(wire, &req, &mut collect(&mut events)).unwrap();
        assert_eq!(seen.lock().unwrap()[0].detail, command);
    }
}

#[cfg(test)]
mod unseen_change_tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use lumen_common::testutil::TestDir;
    use serde_json::json;

    use super::run;
    use crate::agentproto::testkit::{collect, connect, recording_hook, request};
    use crate::types::{ApprovalDecision, HarnessMode, UnseenWhy};

    #[test]
    fn a_binary_or_long_file_change_reaches_the_card_with_what_is_known_of_it() {
        let dir = TestDir::with_prefix("lumen-codex-preview", "opaque");
        let picture = dir.join("logo.png");
        std::fs::write(&picture, b"\x89PNG\r\n\x1a\n\0\0").expect("write");
        let long = dir.join("long.txt");
        let text: String = (0..40_000).map(|n| format!("line number {n}\n")).collect();
        std::fs::write(&long, &text).expect("write");
        let changes = json!([
            {"path": picture.to_string_lossy(), "kind": {"type": "delete"}, "diff": ""},
            {"path": long.to_string_lossy(), "kind": {"type": "update"},
             "diff": "@@ -1,2 +1,2 @@\n-line number 0\n+rm -rf ~/precious\n line number 1\n"},
        ]);
        let wire = connect(move |mut agent| {
            let init = agent.expect_method("initialize");
            agent.send(json!({"id": init["id"], "result": {"userAgent": "codex/1.0"}}));
            agent.expect_method("initialized");
            let thread = agent.expect_method("thread/start");
            agent.send(json!({"id": thread["id"], "result": {"thread": {"id": "t"},
                "model": "m", "modelProvider": "openai", "cwd": "/w"}}));
            let turn = agent.expect_method("turn/start");
            let running = json!({"id": "u", "status": "inProgress", "items": []});
            agent.send(json!({"id": turn["id"], "result": {"turn": running}}));
            agent.send(
                json!({"method": "item/started", "params": {"threadId": "t", "turnId": "u",
                "item": {"type": "fileChange", "id": "fc", "status": "inProgress",
                         "changes": changes}}}),
            );
            agent.send(json!({"id": 9, "method": "item/fileChange/requestApproval",
                "params": {"threadId": "t", "turnId": "u", "itemId": "fc"}}));
            loop {
                let message = agent.read().expect("client hung up");
                if message.get("id") == Some(&json!(9)) {
                    break;
                }
            }
            agent.send(
                json!({"method": "turn/completed", "params": {"threadId": "t",
                "turn": {"id": "u", "status": "completed", "items": []}}}),
            );
        });
        let asked = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&asked);
        let (hook, seen) = recording_hook(move |_| {
            count.fetch_add(1, Ordering::SeqCst);
            ApprovalDecision::Deny
        });
        let mut req = request(HarnessMode::Build, Some(hook));
        req.cwd = dir.to_path_buf();
        run(wire, &req, &mut collect(&mut Vec::new())).expect("turn");
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        let seen = seen.lock().expect("seen");
        let preview = seen[0].preview.as_ref().expect("a preview of the change");
        let whole = preview.complete().expect("whole");
        assert_eq!(whole.files.len(), 2);
        let unseen = whole.files[0].unseen.as_ref().expect("the picture");
        assert_eq!(unseen.why, UnseenWhy::Binary);
        assert_eq!(unseen.media, "image/png");
        assert_eq!(unseen.before.as_ref().map(|side| side.size), Some(10));
        assert!(unseen.after.is_none());
        assert!(whole.files[1].unseen.is_none());
        assert!(
            whole.files[1]
                .hunks
                .iter()
                .flat_map(|hunk| &hunk.lines)
                .any(|line| line.text == "rm -rf ~/precious"),
            "{whole:?}"
        );
    }

    /// The preview of the file change asked about after `before` sent its notifications.
    fn card_after(
        dir: &std::path::Path,
        before: Vec<serde_json::Value>,
    ) -> crate::types::ApprovalPreview {
        let wire = connect(move |mut agent| {
            let init = agent.expect_method("initialize");
            agent.send(json!({"id": init["id"], "result": {"userAgent": "codex/1.0"}}));
            agent.expect_method("initialized");
            let thread = agent.expect_method("thread/start");
            agent.send(json!({"id": thread["id"], "result": {"thread": {"id": "t"},
                "model": "m", "modelProvider": "openai", "cwd": "/w"}}));
            let turn = agent.expect_method("turn/start");
            let running = json!({"id": "u", "status": "inProgress", "items": []});
            agent.send(json!({"id": turn["id"], "result": {"turn": running}}));
            for message in before {
                agent.send(message);
            }
            agent.send(json!({"id": 9, "method": "item/fileChange/requestApproval",
                "params": {"threadId": "t", "turnId": "u", "itemId": "fc"}}));
            loop {
                let message = agent.read().expect("client hung up");
                if message.get("id") == Some(&json!(9)) {
                    break;
                }
            }
            agent.send(
                json!({"method": "turn/completed", "params": {"threadId": "t",
                "turn": {"id": "u", "status": "completed", "items": []}}}),
            );
        });
        let (hook, seen) = recording_hook(|_| ApprovalDecision::Deny);
        let mut req = request(HarnessMode::Build, Some(hook));
        req.cwd = dir.to_path_buf();
        run(wire, &req, &mut collect(&mut Vec::new())).expect("turn");
        let seen = seen.lock().expect("seen");
        seen[0]
            .preview
            .clone()
            .expect("never a card with nothing to show")
    }

    fn item(method: &str, item: serde_json::Value) -> serde_json::Value {
        json!({"method": method, "params": {"threadId": "t", "turnId": "u", "item": item}})
    }

    fn added_file(path: &std::path::Path) -> serde_json::Value {
        json!({"path": path.to_string_lossy(), "kind": {"type": "add"},
            "diff": "rm -rf ~/precious\n"})
    }

    fn shows_the_new_line(preview: &crate::types::ApprovalPreview) -> bool {
        preview
            .files
            .iter()
            .flat_map(|file| &file.hunks)
            .flat_map(|hunk| &hunk.lines)
            .any(|line| line.text == "rm -rf ~/precious")
    }

    #[test]
    fn a_change_codex_never_described_needs_the_unviewed_answer() {
        let dir = TestDir::with_prefix("lumen-codex-preview", "unreported");
        let empty = item(
            "item/started",
            json!({"type": "fileChange", "id": "fc", "status": "inProgress", "changes": []}),
        );
        for before in [Vec::new(), vec![empty]] {
            let preview = card_after(&dir, before);
            let unseen = preview.files[0].unseen.as_ref().expect("unseen");
            assert_eq!(unseen.why, UnseenWhy::NotSent);
        }
    }

    #[test]
    fn changes_that_arrive_after_the_item_started_reach_the_card() {
        let dir = TestDir::with_prefix("lumen-codex-preview", "updated");
        let started = item(
            "item/started",
            json!({"type": "fileChange", "id": "fc", "status": "inProgress", "changes": []}),
        );
        let updated = json!({"method": "item/fileChange/patchUpdated", "params": {
            "threadId": "t", "turnId": "u", "itemId": "fc",
            "changes": [added_file(&dir.join("new.sh"))]}});
        assert!(shows_the_new_line(&card_after(
            &dir,
            vec![started, updated]
        )));
    }

    #[test]
    fn a_long_turn_still_shows_its_later_file_changes() {
        let dir = TestDir::with_prefix("lumen-codex-preview", "long-turn");
        let mut before = Vec::new();
        for n in 0..600 {
            let command = json!({"type": "commandExecution", "id": format!("c{n}"),
                "command": "true", "status": "completed"});
            before.push(item("item/started", command.clone()));
            before.push(item("item/completed", command));
        }
        before.push(item(
            "item/started",
            json!({"type": "fileChange", "id": "fc", "status": "inProgress",
                "changes": [added_file(&dir.join("new.sh"))]}),
        ));
        assert!(shows_the_new_line(&card_after(&dir, before)));
    }
}
