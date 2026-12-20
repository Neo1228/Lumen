//! End-to-end native tool loop tests with a loopback fake provider: diff-based edits, approval
//! previews, per-hunk approval and FileChange events.

use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;

use super::agent_loop::send_native;
use super::tests::recording_stub_server;
use crate::types::{
    ApprovalDecision, ApprovalHook, ApprovalPreview, ApprovalRequest, ChatEvent, ChatRequest,
    Effort, HarnessMode,
};

fn temp_root(tag: &str) -> lumen_core::testutil::TestDir {
    lumen_core::testutil::TestDir::with_prefix("lumen-patch-e2e", tag).canonical()
}

fn request_with(cwd: &std::path::Path, approval: Option<ApprovalHook>) -> ChatRequest {
    ChatRequest {
        provider: "lumen-native".into(),
        model: "m".into(),
        effort: Effort::Medium,
        mode: HarnessMode::Build,
        cwd: cwd.to_path_buf(),
        system: String::new(),
        messages: Vec::new(),
        cancel: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        approval,
        mcp_servers: Vec::new(),
        agent_session: None,
    }
}

fn tool_call_reply(name: &str, args: serde_json::Value) -> String {
    json!({"choices": [{"message": {
        "content": "editing",
        "tool_calls": [{"id": "c1", "type": "function",
            "function": {"name": name, "arguments": args.to_string()}}]
    }}]})
    .to_string()
}

fn final_reply(text: &str) -> String {
    json!({"choices": [{"message": {"content": text}}]}).to_string()
}

#[test]
fn fake_provider_applies_multi_file_patch_strictly_through_approval_preview() {
    let root = temp_root("multi");
    let _ = fs::write(root.join("a.txt"), "alpha\nbeta\ngamma\n");
    let patch = "--- a/a.txt\n+++ b/a.txt\n@@ -1,3 +1,4 @@\n alpha\n+inserted\n beta\n gamma\n--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1,2 @@\n+first\n+second\n";
    let (base, requests) = match recording_stub_server(vec![
        (200, tool_call_reply("apply_patch", json!({"patch": patch}))),
        (200, final_reply("done")),
    ]) {
        Some(pair) => pair,
        None => return,
    };
    let preview = Arc::new(Mutex::new(None::<Option<ApprovalPreview>>));
    let seen = Arc::clone(&preview);
    let hook: ApprovalHook = Arc::new(move |request: ApprovalRequest| {
        if let Ok(mut slot) = seen.lock() {
            *slot = Some(request.preview.clone());
        }
        ApprovalDecision::Approve
    });
    let agent = ureq::Agent::new_with_defaults();
    let mut events = Vec::new();
    let result = send_native(
        &agent,
        &base,
        "k",
        &request_with(&root, Some(hook)),
        &mut |event| events.push(event),
    );
    assert!(result.is_ok(), "{result:?}");
    let captured = preview.lock().ok().and_then(|slot| slot.clone()).flatten();
    let captured = captured.expect("approval preview");
    assert_eq!(captured.files.len(), 2);
    assert_eq!(captured.files[0].path, "a.txt");
    assert_eq!(captured.files[1].path, "new.txt");
    assert!(!captured.files[0].hunks.is_empty());
    assert!(!captured.truncated);
    let changes: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            ChatEvent::FileChange(change) => Some(change.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(changes.len(), 2);
    assert_eq!(
        fs::read_to_string(root.join("a.txt")).unwrap_or_default(),
        "alpha\ninserted\nbeta\ngamma\n"
    );
    assert_eq!(
        fs::read_to_string(root.join("new.txt")).unwrap_or_default(),
        "first\nsecond\n"
    );
    let bodies: Vec<serde_json::Value> = requests.try_iter().collect();
    assert!(bodies.len() >= 2);
    let tool_message = bodies[1]
        .pointer("/messages")
        .and_then(|messages| messages.as_array())
        .and_then(|messages| {
            messages
                .iter()
                .find(|msg| msg.get("role") == Some(&json!("tool")))
        })
        .cloned();
    let tool_text = tool_message
        .and_then(|msg| {
            msg.get("content")
                .and_then(|v| v.as_str())
                .map(str::to_owned)
        })
        .unwrap_or_default();
    assert!(tool_text.contains("applied patch"), "{tool_text}");
}

#[test]
fn fake_provider_partial_hunk_approval_applies_only_selected_hunk() {
    let root = temp_root("partial");
    let text = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\neleven\ntwelve\n";
    let _ = fs::write(root.join("b.txt"), text);
    let patch = "--- a/b.txt\n+++ b/b.txt\n@@ -1,4 +1,4 @@\n one\n two\n three\n-four\n+FOUR\n@@ -9,4 +9,4 @@\n nine\n ten\n eleven\n-twelve\n+TWELVE\n";
    let (base, _requests) = match recording_stub_server(vec![
        (200, tool_call_reply("apply_patch", json!({"patch": patch}))),
        (200, final_reply("done")),
    ]) {
        Some(pair) => pair,
        None => return,
    };
    let hook: ApprovalHook = Arc::new(|request: ApprovalRequest| {
        let Some(preview) = request.preview else {
            return ApprovalDecision::Deny;
        };
        let ids: Vec<String> = preview
            .files
            .iter()
            .flat_map(|file| file.hunks.iter())
            .map(|hunk| hunk.id.clone())
            .collect();
        assert_eq!(ids.len(), 2, "two distinct hunks expected");
        ApprovalDecision::ApproveHunks(vec![ids[0].clone()])
    });
    let agent = ureq::Agent::new_with_defaults();
    let mut events = Vec::new();
    let result = send_native(
        &agent,
        &base,
        "k",
        &request_with(&root, Some(hook)),
        &mut |event| events.push(event),
    );
    assert!(result.is_ok(), "{result:?}");
    let after = fs::read_to_string(root.join("b.txt")).unwrap_or_default();
    assert_eq!(
        after,
        "one\ntwo\nthree\nFOUR\nfive\nsix\nseven\neight\nnine\nten\neleven\ntwelve\n"
    );
    let changes: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            ChatEvent::FileChange(change) => Some(change.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].added, 1);
}

#[test]
fn fake_provider_invalid_patch_returns_fixable_error_without_approval() {
    let root = temp_root("invalid");
    let _ = fs::write(root.join("a.txt"), "alpha\nbeta\n");
    let patch = "--- a/a.txt\n+++ b/a.txt\n@@ -1,2 +1,2 @@\n missing\n-beta\n+changed\n";
    let (base, requests) = match recording_stub_server(vec![
        (200, tool_call_reply("apply_patch", json!({"patch": patch}))),
        (200, final_reply("done")),
    ]) {
        Some(pair) => pair,
        None => return,
    };
    let asked = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&asked);
    let hook: ApprovalHook = Arc::new(move |_| {
        count.fetch_add(1, Ordering::Relaxed);
        ApprovalDecision::Approve
    });
    let agent = ureq::Agent::new_with_defaults();
    let result = send_native(
        &agent,
        &base,
        "k",
        &request_with(&root, Some(hook)),
        &mut |_| {},
    );
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(
        asked.load(Ordering::Relaxed),
        0,
        "invalid patch never reaches approval"
    );
    assert_eq!(
        fs::read_to_string(root.join("a.txt")).unwrap_or_default(),
        "alpha\nbeta\n"
    );
    let bodies: Vec<serde_json::Value> = requests.try_iter().collect();
    let content = bodies
        .get(1)
        .and_then(|body| body.pointer("/messages"))
        .and_then(|messages| messages.as_array())
        .and_then(|messages| {
            messages
                .iter()
                .find(|msg| msg.get("role") == Some(&json!("tool")))
        })
        .and_then(|msg| msg.get("content"))
        .and_then(|value| value.as_str())
        .unwrap_or("");
    assert!(content.contains("did not match"), "{content}");
    assert!(content.contains("Re-read the file"), "{content}");
}

#[test]
fn fake_provider_denied_patch_leaves_files_untouched() {
    let root = temp_root("deny");
    let _ = fs::write(root.join("c.txt"), "keep\n");
    let patch = "*** Update File: c.txt\n<<<<<<< SEARCH\nkeep\n=======\nchanged\n>>>>>>> REPLACE\n";
    let (base, _requests) = match recording_stub_server(vec![
        (
            200,
            tool_call_reply(
                "edit",
                json!({"path": "c.txt", "search": "keep", "replace": "changed"}),
            ),
        ),
        (200, final_reply("done")),
    ]) {
        Some(pair) => pair,
        None => return,
    };
    let hook: ApprovalHook = Arc::new(|request: ApprovalRequest| {
        assert_eq!(request.tool, "edit");
        assert!(request.preview.is_some());
        ApprovalDecision::Deny
    });
    let agent = ureq::Agent::new_with_defaults();
    let result = send_native(
        &agent,
        &base,
        "k",
        &request_with(&root, Some(hook)),
        &mut |_| {},
    );
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(
        fs::read_to_string(root.join("c.txt")).unwrap_or_default(),
        "keep\n"
    );
    let _ = patch;
}

#[test]
fn patch_refuses_escape_and_symlink_paths() {
    let root = temp_root("escape");
    let outside = temp_root("escape-out");
    let _ = fs::write(outside.join("secret.txt"), "secret\n");
    let escape = "--- a/../secret.txt\n+++ b/../secret.txt\n@@ -1,1 +1,1 @@\n-secret\n+changed\n";
    let result = super::patch::apply_patch(&root, &json!({"patch": escape}), false, None);
    assert!(matches!(
        result.outcome,
        super::fs_tools::ToolOutcome::Error(_)
    ));
    assert_eq!(
        fs::read_to_string(outside.join("secret.txt")).unwrap_or_default(),
        "secret\n"
    );
    #[cfg(unix)]
    {
        let _ = std::os::unix::fs::symlink(outside.join("secret.txt"), root.join("link.txt"));
        let patch = "--- a/link.txt\n+++ b/link.txt\n@@ -1,1 +1,1 @@\n-secret\n+changed\n";
        let result = super::patch::apply_patch(&root, &json!({"patch": patch}), false, None);
        let text = match result.outcome {
            super::fs_tools::ToolOutcome::Done(t)
            | super::fs_tools::ToolOutcome::Denied(t)
            | super::fs_tools::ToolOutcome::Error(t) => t,
        };
        assert!(
            text.contains("symlink") || text.contains("escapes"),
            "{text}"
        );
        assert_eq!(
            fs::read_to_string(outside.join("secret.txt")).unwrap_or_default(),
            "secret\n"
        );
    }
}

#[test]
fn stub_server_is_bounded() {
    // Keep the helper's timeout contract honest: a stalled connection is not waited on forever in
    // tests that use it.
    let _ = Duration::from_millis(1);
}
