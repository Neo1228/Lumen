//! End-to-end native tool loop tests with a loopback fake provider: diff-based edits, approval
//! previews, per-hunk approval and FileChange events.

use std::fs;
use std::sync::Arc;

use serde_json::json;

use super::agent_loop::send_native;
use super::tests::recording_stub_server;
use crate::types::{
    ApprovalDecision, ApprovalHook, ApprovalRequest, ChatEvent, ChatRequest, Effort, HarnessMode,
};

fn temp_root(tag: &str) -> lumen_common::testutil::TestDir {
    lumen_common::testutil::TestDir::with_prefix("lumen-patch-e2e", tag).canonical()
}

fn request_with(cwd: &std::path::Path, approval: Option<ApprovalHook>) -> ChatRequest {
    ChatRequest {
        provider: "lumen-native".into(),
        effort: Effort::Medium,
        mode: HarnessMode::Build,
        cwd: cwd.to_path_buf(),
        approval,
        ..ChatRequest::for_test()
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

fn utf16(text: &str, little: bool) -> Vec<u8> {
    let bytes = |unit: u16| {
        if little {
            unit.to_le_bytes()
        } else {
            unit.to_be_bytes()
        }
    };
    std::iter::once(0xFEFF)
        .chain(text.encode_utf16())
        .flat_map(bytes)
        .collect()
}

fn done(outcome: super::fs_tools::ToolOutcome) -> String {
    match outcome {
        super::fs_tools::ToolOutcome::Done(text) => text,
        super::fs_tools::ToolOutcome::Denied(text) | super::fs_tools::ToolOutcome::Error(text) => {
            panic!("tool failed: {text}")
        }
    }
}

#[test]
fn utf16_file_is_read_as_text() {
    let root = temp_root("utf16-read");
    fs::write(root.join("a.txt"), utf16("alpha\nbeta 😀\n", true)).expect("write");
    let read = |args| done(super::fs_tools::tool_read_file(&root, &args, false));
    assert_eq!(read(json!({"path": "a.txt"})), "alpha\nbeta 😀\n");
    assert_eq!(
        read(json!({"path": "a.txt", "offset": 2})),
        "    2| beta 😀\n"
    );
}

#[test]
fn byte_capped_utf16_read_keeps_surrogate_pairs_whole() {
    let root = temp_root("utf16-cap");
    // The 8 KiB line cap falls inside the four UTF-8 bytes of one of the pairs.
    let text = format!("a{}\n", "😀".repeat(5_000));
    fs::write(root.join("a.txt"), utf16(&text, true)).expect("write");
    let args = json!({"path": "a.txt", "offset": 1});
    let out = done(super::fs_tools::tool_read_file(&root, &args, false));
    assert!(out.contains("a😀") && out.contains("line cut"), "{out}");
    assert!(!out.contains('\u{fffd}'), "a character was split");
}

#[test]
fn write_preview_over_utf16_shows_a_text_diff_and_keeps_the_encoding() {
    let root = temp_root("utf16-preview");
    let original = utf16("one\ntwo\n", true);
    fs::write(root.join("a.txt"), &original).expect("write");
    let args = json!({"path": "a.txt", "content": "one\nTWO\n"});
    let preview = super::fs_tools::preview_write_or_replace(&root, "write_file", &args, false)
        .expect("preview")
        .expect("a change");
    let file = &preview.files[0];
    assert!(file.unseen.is_none());
    assert_eq!((file.added, file.removed), (1, 1));
    assert_eq!(
        file.base_hash.as_deref(),
        Some(super::fs_tools::content_hash(&original).as_str())
    );
    let run = super::fs_tools::run_write_file(&root, &args, false);
    done(run.outcome);
    assert_eq!(
        fs::read(root.join("a.txt")).expect("read"),
        utf16("one\nTWO\n", true)
    );
    let change = run.change.expect("change");
    assert_eq!((change.added, change.removed), (1, 1));
}

#[test]
fn replace_in_utf16_be_keeps_bom_and_encoding() {
    let root = temp_root("utf16-be");
    fs::write(root.join("a.txt"), utf16("one\ntwo\n", false)).expect("write");
    let args = json!({"path": "a.txt", "old_text": "two", "new_text": "deux 😀"});
    done(super::fs_tools::run_replace_in_file(&root, &args, false).outcome);
    let bytes = fs::read(root.join("a.txt")).expect("read");
    assert_eq!(&bytes[..2], &[0xFE, 0xFF]);
    assert_eq!(bytes, utf16("one\ndeux 😀\n", false));
}

#[test]
fn patch_keeps_utf16_and_utf8_bom_encodings() {
    let root = temp_root("utf16-patch");
    fs::write(root.join("a.txt"), utf16("one\r\ntwo\r\n", true)).expect("write");
    fs::write(root.join("b.txt"), "\u{feff}one\ntwo\n").expect("write");
    for name in ["a.txt", "b.txt"] {
        let patch = format!("--- a/{name}\n+++ b/{name}\n@@ -1,2 +1,2 @@\n-one\n+ONE\n two\n");
        let result = super::patch::apply_patch(&root, &json!({"patch": patch}), false, None);
        done(result.outcome);
        assert_eq!((result.changes[0].added, result.changes[0].removed), (1, 1));
    }
    assert_eq!(
        fs::read(root.join("a.txt")).expect("read"),
        utf16("ONE\r\ntwo\r\n", true)
    );
    assert_eq!(
        fs::read(root.join("b.txt")).expect("read"),
        "\u{feff}ONE\ntwo\n".as_bytes()
    );
}

#[test]
fn partial_approval_keeps_the_encoding() {
    let root = temp_root("utf16-partial");
    let text = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12\n";
    let both = text.replacen("1\n", "one\n", 1).replace("12\n", "twelve\n");
    let first = text.replacen("1\n", "one\n", 1);
    let bom = |text: &str| format!("\u{feff}{text}").into_bytes();
    let selection = ["f0.h0".to_owned()];
    for (name, original, expected) in [
        ("a.txt", utf16(text, true), utf16(&first, true)),
        ("b.txt", bom(text), bom(&first)),
    ] {
        fs::write(root.join(name), &original).expect("write");
        let calls = [
            ("write_file", json!({"path": name, "content": both})),
            (
                "replace_in_file",
                json!({"path": name, "old_text": text, "new_text": both}),
            ),
        ];
        for (tool, args) in calls {
            fs::write(root.join(name), &original).expect("write");
            let (outcome, _) = super::approval::execute_tool_traced(
                &root,
                HarnessMode::Build,
                tool,
                &args,
                Some(&selection),
            );
            done(outcome);
            assert_eq!(
                fs::read(root.join(name)).expect("read"),
                expected,
                "{tool} {name}"
            );
        }
    }
}

#[test]
fn odd_length_utf16_stays_binary() {
    use super::unseen::Content;
    use crate::types::UnseenWhy;
    for bytes in [vec![0xff, 0xfe, b'a'], utf16("a\0b", true)] {
        assert!(matches!(
            Content::of_bytes(bytes),
            Content::Opaque {
                why: UnseenWhy::Binary,
                ..
            }
        ));
    }
}
