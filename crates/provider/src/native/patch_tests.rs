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
    let Some((base, _requests)) = recording_stub_server(vec![
        (200, tool_call_reply("apply_patch", json!({"patch": patch}))),
        (200, final_reply("done")),
    ]) else {
        return;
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
    let agent = lumen_common::testutil::http_agent();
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
    let Some((base, _requests)) = recording_stub_server(vec![
        (
            200,
            tool_call_reply(
                "edit",
                json!({"path": "c.txt", "search": "keep", "replace": "changed"}),
            ),
        ),
        (200, final_reply("done")),
    ]) else {
        return;
    };
    let hook: ApprovalHook = Arc::new(|request: ApprovalRequest| {
        assert_eq!(request.tool, "edit");
        assert!(request.preview.is_some());
        ApprovalDecision::Deny
    });
    let agent = lumen_common::testutil::http_agent();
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

/// Apply `patch` to a file holding `before`; the new text, or the error.
fn hunked(before: &str, patch: &str) -> Result<String, String> {
    use super::fs_tools::ToolOutcome;
    let root = temp_root("hunks");
    let _ = fs::write(root.join("a.py"), before);
    let patch = format!("*** Begin Patch\n*** Update File: a.py\n{patch}*** End Patch\n");
    match super::patch::apply_patch(&root, &json!({"patch": patch}), false, None).outcome {
        ToolOutcome::Done(_) => Ok(fs::read_to_string(root.join("a.py")).unwrap_or_default()),
        ToolOutcome::Denied(text) | ToolOutcome::Error(text) => Err(text),
    }
}

const TWO_CLASSES: &str = "class A:\n    def f(self):\n        return 1\n\nclass B:\n    def f(self):\n        return 1\n";

#[test]
fn context_hunks_change_the_place_their_anchors_name() {
    assert_eq!(
        hunked(
            TWO_CLASSES,
            "@@ class B:\n@@     def f(self):\n-        return 1\n+        return 2\n",
        )
        .as_deref(),
        Ok(
            "class A:\n    def f(self):\n        return 1\n\nclass B:\n    def f(self):\n        return 2\n"
        )
    );
    // Hunks follow each other, without anchors once the context says where; a blank context line
    // may lose its space, and the last one may be pinned to the end of the file.
    assert_eq!(
        hunked(
            TWO_CLASSES,
            "@@\n class A:\n     def f(self):\n-        return 1\n+        return 0\n\n class B:\n@@\n-        return 1\n+        return 3\n*** End of File\n",
        )
        .as_deref(),
        Ok(
            "class A:\n    def f(self):\n        return 0\n\nclass B:\n    def f(self):\n        return 3\n"
        )
    );
    // The first hunk may come without `@@`, and additions alone go to the end.
    assert_eq!(
        hunked("a\nb\n", " a\n+x\n b\n@@\n+c\n").as_deref(),
        Ok("a\nx\nb\nc\n")
    );
    // Indentation the model left out is taken from the file.
    assert_eq!(
        hunked("if x:\n    y = 1\n", "@@ if x:\n-y = 1\n+y = 2\n").as_deref(),
        Ok("if x:\n    y = 2\n")
    );
}

#[test]
fn an_anchor_that_is_only_part_of_a_line_must_point_to_one_place() {
    let two = "fn new_with() {\n    a();\n}\nfn new_from() {\n    a();\n}\n";
    let patch = "@@ fn new\n-    a();\n+    b();\n";
    let error = hunked(two, patch).unwrap_err();
    assert!(
        error.contains("anchor `fn new` matches 2 places"),
        "{error}"
    );
    // One such line is enough, but then the context has to be unambiguous too.
    let error = hunked(two, "@@ new_with\n-    a();\n+    b();\n").unwrap_err();
    assert!(error.contains("matches 2 places"), "{error}");
    assert_eq!(
        hunked(two, "@@ new_from\n-    a();\n+    b();\n").as_deref(),
        Ok("fn new_with() {\n    a();\n}\nfn new_from() {\n    b();\n}\n")
    );
    // A whole-line anchor still picks the first match after it.
    assert_eq!(
        hunked(two, "@@ fn new_with() {\n-    a();\n+    b();\n").as_deref(),
        Ok("fn new_with() {\n    b();\n}\nfn new_from() {\n    a();\n}\n")
    );
}

#[test]
fn context_hunks_refuse_what_they_cannot_place() {
    for (patch, expected) in [
        (
            "@@\n-        return 1\n+        return 2\n",
            "matches 2 places",
        ),
        (
            "@@ class C:\n-        return 1\n",
            "anchor `class C:` is not in the file",
        ),
        (
            "@@\n-        return 9\n+        return 2\n",
            "hunk 1 did not match",
        ),
        ("@@ class B:\n+    x = 1\n", "needs a context line"),
        ("@@\nreturn 1\n", "a hunk line starts with"),
    ] {
        let error = hunked(TWO_CLASSES, patch).unwrap_err();
        assert!(error.contains(expected), "{patch:?}: {error}");
    }
}

const RENAME: &str = "*** Begin Patch\n*** Update File: old/run.sh\n*** Move to: new/deep/run.sh\n@@\n-echo one\n+echo two\n*** End Patch\n";

/// A workspace with `old/run.sh`, and `patch` applied to it with `selection`.
fn renaming(
    tag: &str,
    prepare: impl FnOnce(&std::path::Path),
    patch: &str,
    selection: Option<&[String]>,
) -> (lumen_common::testutil::TestDir, super::patch::PatchResult) {
    let root = temp_root(tag);
    let _ = fs::create_dir_all(root.join("old"));
    let _ = fs::write(root.join("old/run.sh"), "#!/usr/bin/env sh\necho one\n");
    prepare(&root);
    let result = super::patch::apply_patch(&root, &json!({"patch": patch}), false, selection);
    (root, result)
}

fn read(root: &std::path::Path, path: &str) -> Option<String> {
    fs::read_to_string(root.join(path)).ok()
}

#[test]
fn a_move_renames_the_file_and_records_both_sides() {
    let (root, result) = renaming(
        "move",
        |root| {
            #[cfg(not(unix))]
            let _ = root;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ =
                    fs::set_permissions(root.join("old/run.sh"), fs::Permissions::from_mode(0o755));
            }
        },
        RENAME,
        None,
    );
    assert_eq!(read(&root, "old/run.sh"), None);
    assert_eq!(
        read(&root, "new/deep/run.sh").as_deref(),
        Some("#!/usr/bin/env sh\necho two\n")
    );
    let sides: Vec<(&str, bool, bool)> = result
        .changes
        .iter()
        .map(|change| {
            (
                change.path.as_str(),
                change.before.bytes().is_some(),
                change.after.bytes().is_some(),
            )
        })
        .collect();
    assert_eq!(
        sides,
        [
            ("new/deep/run.sh", false, true),
            ("old/run.sh", true, false)
        ]
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(root.join("new/deep/run.sh"))
            .map(|meta| meta.permissions().mode() & 0o777);
        assert_eq!(mode.ok(), Some(0o755));
        assert!(result.changes.iter().all(|change| change.executable));
    }
    // The unified form of a rename is the same operation.
    let unified = "--- a/old/run.sh\n+++ b/moved.sh\n@@ -2,1 +2,1 @@\n-echo one\n+echo three\n";
    let (root, _) = renaming("move-unified", |_| {}, unified, None);
    assert_eq!(read(&root, "old/run.sh"), None);
    assert_eq!(
        read(&root, "moved.sh").as_deref(),
        Some("#!/usr/bin/env sh\necho three\n")
    );
}

#[test]
fn a_move_onto_an_existing_file_overwrites_it_and_keeps_its_content_on_record() {
    let prepare = |root: &std::path::Path| {
        let _ = fs::create_dir_all(root.join("new/deep"));
        let _ = fs::write(root.join("new/deep/run.sh"), "kept\n");
    };
    let root = temp_root("move-preview");
    let _ = fs::create_dir_all(root.join("old"));
    let _ = fs::write(root.join("old/run.sh"), "#!/usr/bin/env sh\necho one\n");
    prepare(&root);
    // The card shows what is lost on the way.
    let preview =
        super::patch::patch_preview(&root, &json!({"patch": RENAME}), false).map(|preview| {
            preview
                .files
                .into_iter()
                .map(|file| (file.path, file.removed > 0))
                .collect::<Vec<_>>()
        });
    assert_eq!(
        preview.ok(),
        Some(vec![
            ("old/run.sh".to_owned(), true),
            ("new/deep/run.sh".to_owned(), true)
        ])
    );
    let (root, result) = renaming("move-onto", prepare, RENAME, None);
    assert_eq!(
        read(&root, "new/deep/run.sh").as_deref(),
        Some("#!/usr/bin/env sh\necho two\n")
    );
    let overwritten = result
        .changes
        .first()
        .and_then(|change| change.before.bytes());
    assert_eq!(overwritten, Some(&b"kept\n"[..]));
}

#[test]
fn a_move_is_as_guarded_as_a_write_and_a_delete() {
    use super::fs_tools::ToolOutcome;
    let moving = |from: &str, to: &str| {
        format!("*** Update File: {from}\n*** Move to: {to}\n@@\n-echo one\n+echo two\n")
    };
    for (patch, expected) in [
        (moving("old/run.sh", ".git/config"), "refuses to modify"),
        (moving(".git/config", "stolen"), "refuses to modify"),
        (moving("old/run.sh", "../out.sh"), "escapes"),
        (moving("old/none.sh", "new.sh"), "does not exist"),
        #[cfg(unix)]
        (moving("old/run.sh", "linked.sh"), "are the same file"),
        (
            "*** Update File: old/run.sh\n*** Move to: new.sh\n".to_owned(),
            "has no `@@` hunks",
        ),
    ] {
        let (root, result) = renaming(
            "move-refused",
            |root| {
                let _ = fs::create_dir_all(root.join(".git"));
                let _ = fs::write(root.join(".git/config"), "echo one\n");
                let _ = fs::hard_link(root.join("old/run.sh"), root.join("linked.sh"));
            },
            &patch,
            None,
        );
        let (ToolOutcome::Done(text) | ToolOutcome::Denied(text) | ToolOutcome::Error(text)) =
            result.outcome;
        assert!(text.contains(expected), "{patch:?}: {text}");
        assert!(result.changes.is_empty());
        assert_eq!(
            read(&root, "old/run.sh").as_deref(),
            Some("#!/usr/bin/env sh\necho one\n")
        );
    }
    #[cfg(windows)]
    {
        let (root, _) = renaming(
            "move-linked",
            |root| {
                let _ = fs::hard_link(root.join("old/run.sh"), root.join("linked.sh"));
            },
            &moving("old/run.sh", "linked.sh"),
            None,
        );
        assert_eq!(
            read(&root, "linked.sh").as_deref(),
            Some("#!/usr/bin/env sh\necho two\n"),
            "a hard link is replaced, never lost"
        );
    }
    // Approving only one side would duplicate the file or lose it.
    let half = ["f1.h0".to_owned()];
    let (root, result) = renaming("move-half", |_| {}, RENAME, Some(&half));
    assert!(matches!(result.outcome, ToolOutcome::Error(text) if text.contains("rename")));
    assert!(read(&root, "old/run.sh").is_some());
    assert_eq!(read(&root, "new/deep/run.sh"), None);
    assert_eq!(
        crate::approval_risk::classify("edit", &format!("edit:\n{RENAME}")),
        Some(crate::approval_risk::ApprovalRisk::Delete)
    );
}
