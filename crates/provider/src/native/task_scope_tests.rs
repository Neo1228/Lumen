//! The permission boundary of a task across repositories: the built-in agent reaches the working
//! directory and the chosen extra roots, and nothing else.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use lumen_common::ToolStatus;
use lumen_common::testutil::TestDir;
use serde_json::{Value, json};

use super::agent_loop::send_native;
use super::tests::recording_stub_server;
use crate::types::{ApprovalDecision, ApprovalHook, ChatEvent, ChatRequest, Effort, HarnessMode};

/// `primary` and `sibling` are chosen; `other` is not.
struct Roots {
    _dir: TestDir,
    primary: PathBuf,
    sibling: PathBuf,
    other: PathBuf,
}

fn roots(tag: &str) -> Roots {
    let dir = TestDir::with_prefix("lumen-task-scope", tag).canonical();
    let make = |name: &str| {
        let path = dir.join(name);
        assert!(fs::create_dir_all(path.join(".git")).is_ok());
        assert!(fs::write(path.join("a.txt"), "one\n").is_ok());
        path
    };
    let (primary, sibling, other) = (make("primary"), make("sibling"), make("other"));
    Roots {
        _dir: dir,
        primary,
        sibling,
        other,
    }
}

/// What one tool call did: its final status, the text shown, the files changed and the paths the
/// approval preview named.
struct Ran {
    status: ToolStatus,
    result: String,
    changed: Vec<String>,
    previewed: Vec<String>,
}

fn call(at: &Roots, extra: &[PathBuf], name: &str, args: Value) -> Option<Ran> {
    let reply = json!({"choices": [{"message": {
        "content": "",
        "tool_calls": [{"id": "c1", "type": "function",
            "function": {"name": name, "arguments": args.to_string()}}]
    }}]})
    .to_string();
    let done = json!({"choices": [{"message": {"content": "done"}}]}).to_string();
    let (base, _requests) = recording_stub_server(vec![(200, reply), (200, done)])?;
    let previewed = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&previewed);
    let hook: ApprovalHook = Arc::new(move |request| {
        if let (Some(preview), Ok(mut seen)) = (&request.preview, seen.lock()) {
            seen.extend(preview.files.iter().map(|file| file.path.clone()));
        }
        ApprovalDecision::Approve
    });
    let request = ChatRequest {
        provider: "lumen-native".into(),
        effort: Effort::Medium,
        mode: HarnessMode::Build,
        cwd: at.primary.clone(),
        extra_roots: extra.to_vec(),
        approval: Some(hook),
        ..ChatRequest::for_test()
    };
    let mut events = Vec::new();
    let sent = send_native(
        &lumen_common::testutil::http_agent(),
        &base,
        "k",
        &request,
        &mut |event| events.push(event),
    );
    assert!(sent.is_ok(), "{sent:?}");
    let last = events.iter().rev().find_map(|event| match event {
        ChatEvent::Tool(tool) => Some((tool.status, tool.result.clone())),
        _ => None,
    });
    let (status, result) = last?;
    let changed = events
        .iter()
        .filter_map(|event| match event {
            ChatEvent::FileChange(change) => Some(change.path.clone()),
            _ => None,
        })
        .collect();
    let previewed = previewed
        .lock()
        .map(|seen| seen.clone())
        .unwrap_or_default();
    Some(Ran {
        status,
        result,
        changed,
        previewed,
    })
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn write(path: &str) -> Value {
    json!({"path": path, "content": "new\n"})
}

#[test]
fn a_chosen_repository_is_readable_and_writable_and_named_in_full() {
    let at = roots("allowed");
    let extra = [at.sibling.clone()];
    let target = at.sibling.join("a.txt");
    let Some(ran) = call(&at, &extra, "write_file", write(&text(&target))) else {
        return;
    };
    assert_eq!(ran.status, ToolStatus::Done, "{}", ran.result);
    assert_eq!(fs::read_to_string(&target).ok().as_deref(), Some("new\n"));
    assert_eq!(ran.changed, vec![text(&target)]);
    assert_eq!(ran.previewed, vec![text(&target)]);

    let Some(ran) = call(&at, &extra, "list_dir", json!({"path": text(&at.sibling)})) else {
        return;
    };
    assert!(ran.result.contains(&text(&at.sibling)), "{}", ran.result);
}

#[test]
fn nothing_outside_the_chosen_roots_is_reachable() {
    let at = roots("outside");
    let extra = [at.sibling.clone()];
    let outside = at.other.join("a.txt");
    for (name, args) in [
        ("write_file", write(&text(&outside))),
        ("read_file", json!({"path": text(&outside)})),
        // A relative path always means the working directory, even towards a chosen root.
        ("write_file", write("../sibling/a.txt")),
        // Out of a chosen root again.
        (
            "write_file",
            write(&text(&at.sibling.join("..").join("other").join("a.txt"))),
        ),
    ] {
        let Some(ran) = call(&at, &extra, name, args.clone()) else {
            return;
        };
        assert_eq!(
            ran.status,
            ToolStatus::Error,
            "{name} {args}: {}",
            ran.result
        );
        assert!(ran.changed.is_empty());
    }
    assert_eq!(fs::read_to_string(&outside).ok().as_deref(), Some("one\n"));
    assert_eq!(
        fs::read_to_string(at.sibling.join("a.txt")).ok().as_deref(),
        Some("one\n")
    );
    // Without the task, the sibling is as far away as any other folder.
    let sibling = at.sibling.join("a.txt");
    let Some(ran) = call(&at, &[], "write_file", write(&text(&sibling))) else {
        return;
    };
    assert_eq!(ran.status, ToolStatus::Error, "{}", ran.result);
}

#[test]
fn a_chosen_root_keeps_its_own_protected_files() {
    let at = roots("protected");
    let extra = [at.sibling.clone()];
    let config = at.sibling.join(".git").join("config");
    let Some(ran) = call(&at, &extra, "write_file", write(&text(&config))) else {
        return;
    };
    assert_ne!(ran.status, ToolStatus::Done, "{}", ran.result);
    assert!(!config.exists());
}

#[test]
fn one_patch_cannot_span_two_repositories() {
    let at = roots("span");
    let extra = [at.sibling.clone()];
    let patch = format!(
        "*** Update File: a.txt\n<<<<<<< SEARCH\none\n=======\ntwo\n>>>>>>> REPLACE\n*** Update File: {}\n<<<<<<< SEARCH\none\n=======\ntwo\n>>>>>>> REPLACE\n",
        text(&at.sibling.join("a.txt"))
    );
    let Some(ran) = call(&at, &extra, "apply_patch", json!({"patch": patch})) else {
        return;
    };
    assert_eq!(ran.status, ToolStatus::Error, "{}", ran.result);
    for root in [&at.primary, &at.sibling] {
        assert_eq!(
            fs::read_to_string(root.join("a.txt")).ok().as_deref(),
            Some("one\n")
        );
    }
}
