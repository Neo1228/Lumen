//! The turn recorder: ledger records, changed files and restore points of a turn.

use std::path::Path;
use std::sync::Arc;

use lumen_common::testutil::TestDir;
use serde_json::Value;

use super::ProviderRegistry;
use crate::native::line_counts;
use crate::record::{self, Recording, restore_turn};
use crate::types::{
    ApprovalDecision, ApprovalRequest, ChatEvent, ChatMessage, ChatRequest, FileChange,
    FileContent, ModelSpec, Role, ToolActivity,
};
use crate::{Effort, FakeResponder};

fn registry(dir: &Path, provider: &str, responder: FakeResponder) -> ProviderRegistry {
    let mut registry = ProviderRegistry::discover_in(&dir.join("data"));
    registry.add_fake_model(
        ModelSpec {
            provider: provider.to_owned(),
            provider_label: provider.to_owned(),
            id: "recorded".to_owned(),
            label: "recorded".to_owned(),
            efforts: Effort::for_provider(provider),
            available: true,
            note: String::new(),
            agentic: true,
        },
        responder,
    );
    registry
}

/// An agent CLI that writes one file itself and reports it, and one through its shell.
fn agent() -> FakeResponder {
    Arc::new(|request, emit| {
        std::fs::write(request.cwd.join("reported.txt"), "after\n").unwrap();
        std::fs::write(request.cwd.join("shell.txt"), "from a shell\n").unwrap();
        let allowed = request
            .approval
            .as_ref()
            .map(|ask| ask(ApprovalRequest::tool("run_command", "echo sk-secret")));
        assert_eq!(allowed, Some(ApprovalDecision::Approve));
        emit(ChatEvent::Tool(ToolActivity {
            name: "Bash".into(),
            detail: "echo sk-secret".into(),
            status: lumen_common::ToolStatus::Done,
            result: "sk-secret".into(),
            id: "c1".into(),
            parent: String::new(),
        }));
        let (added, removed) = line_counts(b"before\n", Some(b"after\n"));
        emit(ChatEvent::FileChange(FileChange {
            path: "reported.txt".into(),
            before: FileContent::Bytes(b"before\n".to_vec()),
            after: FileContent::Bytes(b"after\n".to_vec()),
            added,
            removed,
            executable: false,
        }));
        emit(ChatEvent::Usage {
            input_tokens: 10,
            output_tokens: 4,
            cached_input_tokens: 2,
            cost_usd: 0.25,
        });
        emit(ChatEvent::Done {
            text: "done".into(),
        });
    })
}

fn turn(cwd: &Path) -> ChatRequest {
    ChatRequest {
        provider: "codex-cli".into(),
        model: "recorded".into(),
        cwd: cwd.to_path_buf(),
        messages: vec![ChatMessage {
            role: Role::User,
            content: "fix it with sk-secret".into(),
            images: Vec::new(),
            rounds: Vec::new(),
        }],
        approval: Some(Arc::new(|_| ApprovalDecision::Approve)),
        ..ChatRequest::for_test()
    }
}

fn workspace(dir: &TestDir) -> std::path::PathBuf {
    let ws = dir.join("ws");
    std::fs::create_dir_all(&ws).unwrap();
    std::fs::write(ws.join("reported.txt"), "before\n").unwrap();
    lumen_common::paths::canonicalize(&ws).unwrap()
}

fn records(path: &Path) -> Vec<Value> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn a_recorded_turn_keeps_its_ledger_files_and_a_restore_point() {
    record::set_ledger_redactor(|text| text.replace("sk-secret", "[key]"));
    let dir = TestDir::with_prefix("lumen-record", "turn");
    let ws = workspace(&dir);
    let data = dir.join("data");
    let registry = registry(&dir, "codex-cli", agent());
    let recording = Recording {
        data_dir: Some(data.clone()),
        session: "bot-ada/chat".into(),
        restore_point: true,
    };
    let mut seen = Vec::new();
    let (result, done) =
        registry.send_recorded(&turn(&ws), &recording, &mut |event| seen.push(event));
    result.unwrap();
    assert!(seen.iter().any(|e| matches!(e, ChatEvent::Done { .. })));
    assert_eq!((done.input_tokens, done.output_tokens), (10, 4));
    assert!((done.cost_usd - 0.25).abs() < 1e-9);
    let files: Vec<(&str, bool)> = done
        .files
        .iter()
        .map(|file| (file.change.path.as_str(), file.during_turn))
        .collect();
    assert_eq!(files, [("reported.txt", false), ("shell.txt", true)]);

    let ledger = records(&record::ledger_path(&data, "bot-ada/chat"));
    let kinds: Vec<&str> = ledger.iter().map(|r| r["kind"].as_str().unwrap()).collect();
    assert_eq!(
        kinds,
        [
            "prompt", "approval", "tool", "file", "usage", "file", "reply"
        ]
    );
    assert!(ledger.iter().all(|r| !r.to_string().contains("sk-secret")));
    assert_eq!(ledger[0]["text"], "fix it with [key]");
    assert_eq!(ledger[5]["path"], "shell.txt");
    assert_eq!(ledger[5]["during_turn"], true);
    assert_eq!(ledger[6]["ok"], true);

    let outcome = restore_turn(&done.restore_point.unwrap()).unwrap();
    assert_eq!(outcome.restored, [ws.join("reported.txt")]);
    assert_eq!(outcome.skipped, [ws.join("shell.txt")]);
    assert_eq!(
        std::fs::read_to_string(ws.join("reported.txt")).unwrap(),
        "before\n"
    );
    assert!(ws.join("shell.txt").exists());
}

#[test]
fn the_ledger_keeps_cache_breaks_cache_writes_and_auxiliary_calls_apart() {
    let dir = TestDir::with_prefix("lumen-record", "cache");
    let ws = workspace(&dir);
    let data = dir.join("data");
    let responder: FakeResponder = Arc::new(|_, emit| {
        emit(ChatEvent::CacheBreak {
            cause: crate::CacheBreakCause::ToolsChanged,
            prefix: "0123456789abcdef".into(),
        });
        emit(ChatEvent::CacheWrite { tokens: 7 });
        emit(ChatEvent::Usage {
            input_tokens: 10,
            output_tokens: 4,
            cached_input_tokens: 2,
            cost_usd: 0.25,
        });
    });
    let registry = registry(&dir, "codex-cli", responder);
    let recording = Recording {
        data_dir: Some(data.clone()),
        session: "cache".into(),
        restore_point: false,
    };
    let mut asked = turn(&ws);
    asked.side = true;
    let (result, done) = registry.send_recorded(&asked, &recording, &mut |_| {});
    result.unwrap();
    assert_eq!(done.cache_write_tokens, 7);
    let ledger = records(&record::ledger_path(&data, "cache"));
    let row = |kind: &str| ledger.iter().find(|r| r["kind"] == kind).cloned().unwrap();
    assert_eq!(row("cache_break")["cause"], "tools");
    assert_eq!(row("cache_break")["prefix"], "0123456789abcdef");
    assert_eq!(row("usage")["purpose"], "side");
    assert_eq!(row("usage")["cache_write_tokens"], 7);
}

/// The turn compares the whole folder before and after: it must stay quick on a big checkout,
/// and name neither ignored folders, link targets nor the bytes of a large binary.
#[test]
fn a_large_folder_is_compared_in_bounded_time() {
    let dir = TestDir::with_prefix("lumen-record", "large");
    let ws = workspace(&dir);
    for folder in ["src", "node_modules", "target"] {
        for part in 0..30 {
            let sub = ws.join(folder).join(format!("p{part}"));
            std::fs::create_dir_all(&sub).unwrap();
            for file in 0..100 {
                std::fs::write(sub.join(format!("f{file}.txt")), "x\n").unwrap();
            }
        }
    }
    std::fs::write(ws.join("image.bin"), vec![0_u8; 3 * 1024 * 1024]).unwrap();
    let outside = dir.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("secret.txt"), "mine\n").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, ws.join("linked")).unwrap();
    let elsewhere = outside;
    let responder: FakeResponder = Arc::new(move |request, emit| {
        std::fs::write(request.cwd.join("src/p0/f0.txt"), "changed\n").unwrap();
        std::fs::write(request.cwd.join("node_modules/p0/f0.txt"), "built\n").unwrap();
        std::fs::write(
            request.cwd.join("image.bin"),
            vec![1_u8; 3 * 1024 * 1024 + 1],
        )
        .unwrap();
        std::fs::write(elsewhere.join("secret.txt"), "edited elsewhere\n").unwrap();
        emit(ChatEvent::Done {
            text: "done".into(),
        });
    });
    let registry = registry(&dir, "codex-cli", responder);
    let recording = Recording {
        data_dir: Some(dir.join("data")),
        session: "large".into(),
        restore_point: true,
    };
    let started = std::time::Instant::now();
    let (result, done) = registry.send_recorded(&turn(&ws), &recording, &mut |_| {});
    result.unwrap();
    // Generous for a loaded machine: a walk that is not bounded takes far longer.
    assert!(
        started.elapsed() < std::time::Duration::from_secs(60),
        "{:?}",
        started.elapsed()
    );
    let names: Vec<&str> = done
        .files
        .iter()
        .map(|file| file.change.path.as_str())
        .collect();
    assert_eq!(names, ["image.bin", "src/p0/f0.txt"]);
    assert_eq!(done.files[0].change.after, FileContent::Unknown);
}

#[test]
fn a_file_edited_after_the_turn_is_not_put_back() {
    let dir = TestDir::with_prefix("lumen-record", "edited");
    let ws = workspace(&dir);
    let registry = registry(&dir, "codex-cli", agent());
    let recording = Recording {
        data_dir: Some(dir.join("data")),
        session: "s".into(),
        restore_point: true,
    };
    let (_, done) = registry.send_recorded(&turn(&ws), &recording, &mut |_| {});
    std::fs::write(ws.join("reported.txt"), "my own edit\n").unwrap();
    let outcome = restore_turn(&done.restore_point.unwrap()).unwrap();
    assert!(outcome.restored.is_empty());
    assert_eq!(
        std::fs::read_to_string(ws.join("reported.txt")).unwrap(),
        "my own edit\n"
    );
}

#[test]
fn nothing_is_recorded_without_a_folder_or_with_the_ledger_off() {
    let dir = TestDir::with_prefix("lumen-record", "off");
    let ws = workspace(&dir);
    let data = dir.join("data");
    let registry = registry(&dir, "codex-cli", agent());
    let (result, done) = registry.send_recorded(&turn(&ws), &Recording::default(), &mut |_| {});
    result.unwrap();
    assert_eq!(done, record::TurnRecord::default());
    assert!(!data.join("evidence").exists() && !data.join("restore").exists());

    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("pane_prefs.json"), r#"{"evidence_ledger":false}"#).unwrap();
    let recording = Recording {
        data_dir: Some(data.clone()),
        session: "s".into(),
        restore_point: false,
    };
    let (result, _) = registry.send_recorded(&turn(&ws), &recording, &mut |_| {});
    result.unwrap();
    assert!(!data.join("evidence").exists());
}
