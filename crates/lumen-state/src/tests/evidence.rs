//! The ledger through real turns of a fake model.

use std::fs;
use std::sync::{Arc, Mutex, PoisonError};

use lumen_provider::{ChatEvent, FileChange, FileContent, ToolActivity};

use lumen_common::ToolStatus;

use super::support::*;
use crate::evidence::{SESSION_MAX_RECORDS, TRASH, ledger_path, read_records};
use crate::{EvidenceItem, PageKind, RoutedWork, State, Verdict};

/// What the fake model does in one turn.
type Script = Vec<ChatEvent>;

/// A state whose fake model plays the queued scripts, one per turn.
fn scripted(tag: &str, scripts: Vec<Script>) -> (State, TestDir) {
    let (mut state, dir) = fresh_state(tag);
    let queue = Arc::new(Mutex::new(scripts.into_iter()));
    assert!(state.add_fake_model("fake", "main", move |_, emit| {
        let next = queue.lock().unwrap_or_else(PoisonError::into_inner).next();
        for event in next.unwrap_or_default() {
            emit(event);
        }
    }));
    state.models.provider = "fake".into();
    state.models.model = "main".into();
    state.new_session();
    (state, dir)
}

fn turn(state: &mut State, prompt: &str) {
    state.composer.draft = prompt.into();
    state.submit();
    wait_for(state, |state| !state.busy());
}

fn says(text: &str) -> ChatEvent {
    ChatEvent::Done { text: text.into() }
}

fn command(line: &str, status: ToolStatus, output: &str) -> ChatEvent {
    ChatEvent::Tool(ToolActivity {
        id: String::new(),
        parent: String::new(),
        name: "run_command".into(),
        detail: format!("run_command {line}"),
        status,
        result: output.into(),
    })
}

fn verdicts(state: &State, reply: &str) -> Vec<Verdict> {
    state
        .evidence_claims(&state.active_session_id(), reply)
        .into_iter()
        .map(|claim| claim.verdict)
        .collect()
}

#[test]
fn what_a_credential_file_held_is_not_recorded() {
    let (mut state, _dir) = scripted(
        "evidence-credentials",
        vec![vec![
            command("cat .env", ToolStatus::Running, ""),
            command(
                "cat .env",
                ToolStatus::Done,
                "exit code: 0\nDB_PASSWORD=hunter2marker",
            ),
            says("Read it."),
        ]],
    );
    turn(&mut state, "what is configured?");
    let ledger = fs::read_to_string(ledger_path(
        &state.host.data_dir,
        &state.active_session_id(),
    ))
    .expect("ledger");
    assert!(ledger.contains("cat .env"), "{ledger}");
    assert!(!ledger.contains("hunter2marker"), "{ledger}");
}

#[test]
fn replies_are_judged_against_what_their_chat_really_ran() {
    let edit = ChatEvent::FileChange(FileChange {
        path: "src/lib.rs".into(),
        before: FileContent::Absent,
        after: FileContent::Bytes(b"x".to_vec()),
        added: 1,
        removed: 0,
        executable: false,
    });
    let (mut state, _dir) = scripted(
        "evidence-claims",
        vec![
            vec![says("All tests pass.")],
            vec![
                command("cargo test", ToolStatus::Running, ""),
                command("cargo test", ToolStatus::Done, "exit code: 0\nok"),
                says("I ran them: the tests pass."),
            ],
            vec![edit, says("Done, and the tests still pass.")],
            vec![
                command("cargo test", ToolStatus::Error, "exit code: 101\nboom"),
                says("테스트가 모두 통과했습니다."),
            ],
        ],
    );
    turn(&mut state, "are the tests fine?");
    assert_eq!(verdicts(&state, "All tests pass."), [Verdict::Missing]);
    turn(&mut state, "run them");
    // A claim the record backs up marks nothing under the reply.
    assert!(verdicts(&state, "I ran them: the tests pass.").is_empty());
    state.open_evidence_page();
    let proven = state.evidence_records().iter().any(|record| {
        matches!(&record.item, EvidenceItem::Reply { claims, .. }
            if claims.iter().any(|claim| claim.verdict == Verdict::Proven))
    });
    assert!(proven, "{:?}", state.evidence_records());
    state.close_open_page();
    turn(&mut state, "change the code");
    assert_eq!(
        verdicts(&state, "Done, and the tests still pass."),
        [Verdict::Stale]
    );
    turn(&mut state, "again");
    assert_eq!(
        verdicts(&state, "테스트가 모두 통과했습니다."),
        [Verdict::Failed]
    );

    state.open_evidence_page();
    assert_eq!(state.page(), Some(PageKind::Evidence));
    let tested = state.evidence_records().iter().any(|record| {
        matches!(&record.item, EvidenceItem::Tool { command, exit: Some(101), passed: Some(false), .. }
            if command == "cargo test")
    });
    assert!(tested, "{:?}", state.evidence_records());
    let prompts = state
        .evidence_records()
        .iter()
        .filter(|record| matches!(record.item, EvidenceItem::Prompt { .. }))
        .count();
    assert_eq!(prompts, 4);
}

#[test]
fn the_ledger_is_redacted_private_and_exportable() {
    let secret = "sk-proj-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789";
    let (mut state, _dir) = scripted(
        "evidence-redact",
        vec![vec![
            command(
                "deploy",
                ToolStatus::Done,
                &format!("exit code: 0\nOPENAI_API_KEY={secret}"),
            ),
            says("deployed"),
        ]],
    );
    turn(&mut state, &format!("use the key {secret}"));
    let path = ledger_path(&state.host.data_dir, &state.active_session_id());
    let written = fs::read_to_string(&path).expect("ledger");
    assert!(!written.contains(secret), "{written}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = fs::metadata(&path).expect("metadata").permissions().mode();
        assert_eq!(mode & 0o077, 0, "{mode:o}");
    }
    state.open_evidence_page();
    let report = state.export_evidence().expect("report");
    let text = fs::read_to_string(&report).expect("read report");
    assert!(text.contains("run_command `deploy`"), "{text}");
    assert!(!text.contains(secret), "{text}");
    assert!(report.with_extension("jsonl").exists());
}

#[test]
fn turning_the_ledger_off_records_nothing() {
    let (mut state, _dir) = scripted("evidence-off", vec![vec![says("All tests pass.")]]);
    state.set_evidence_ledger(false);
    turn(&mut state, "hello");
    assert!(verdicts(&state, "All tests pass.").is_empty());
    assert!(!ledger_path(&state.host.data_dir, &state.active_session_id()).exists());
}

#[test]
fn a_deleted_chats_ledger_returns_with_undo_and_is_dropped_by_the_next_delete() {
    let (mut state, _dir) = scripted("evidence-delete", vec![vec![says("one")]]);
    turn(&mut state, "hello");
    let id = state.active_session_id();
    let path = ledger_path(&state.host.data_dir, &id);
    let other = push_session_with(&mut state, "keep");
    let index = |state: &State, id: &str| {
        state
            .chats
            .sessions
            .iter()
            .position(|session| session.id == id)
            .expect("session")
    };

    state.delete_session_now(index(&state, &id), false);
    assert!(!path.exists() && path.with_extension(TRASH).exists());
    assert!(state.undo_session_delete());
    assert!(path.exists());

    state.delete_session_now(index(&state, &id), false);
    state.delete_session_now(index(&state, &other), false);
    assert!(!path.exists() && !path.with_extension(TRASH).exists());
}

#[test]
fn a_full_ledger_keeps_its_newest_records() {
    let (mut state, _dir) = scripted("evidence-bound", Vec::new());
    let session = state.active_session_id();
    let path = ledger_path(&state.host.data_dir, &session);
    fs::create_dir_all(path.parent().expect("folder")).expect("create");
    let line = |n: usize| {
        format!("{{\"ts\":{n},\"kind\":\"file\",\"path\":\"f\",\"added\":1,\"removed\":0}}\n")
    };
    let text: String = (0..SESSION_MAX_RECORDS).map(line).collect();
    fs::write(&path, text).expect("fill");
    state.evidence_approval(&session, "run_command", "ls", true);
    let records = read_records(&path);
    assert_eq!(records.len(), SESSION_MAX_RECORDS / 4 * 3 + 1);
    assert_eq!(records.first().map(|(record, _)| record.ts), Some(5_000));
}

#[test]
fn side_requests_use_the_cheaper_model_and_escalate_when_it_fails() {
    let (mut state, _dir) = scripted("evidence-route", Vec::new());
    let asked = Arc::new(Mutex::new(Vec::new()));
    for model in ["big", "cheap", "broken"] {
        let asked = Arc::clone(&asked);
        assert!(state.add_fake_model("side", model, move |request, emit| {
            asked
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(request.model.clone());
            emit(ChatEvent::Usage {
                input_tokens: 10,
                output_tokens: 1,
                cached_input_tokens: 0,
                cost_usd: 0.5,
            });
            if request.model == "broken" {
                emit(ChatEvent::Error("no".into()));
            } else {
                emit(says("summary"));
            }
        }));
    }
    state.models.provider = "side".into();
    state.models.model = "cheap".into();
    state.set_routed_model(RoutedWork::Side, true);
    assert_eq!(
        state.routed_on(RoutedWork::Side, "side").as_deref(),
        Some("cheap")
    );
    assert_eq!(state.routed_on(RoutedWork::Side, "fake"), None);
    state.set_routed_model(RoutedWork::Side, false);
    assert_eq!(state.routed_on(RoutedWork::Side, "side"), None);

    let request = crate::chat_compact::summary_request(
        "side",
        "big",
        state.models.effort,
        &state.ws.cwd,
        &[crate::model::Msg::user("hello")],
        "",
        Arc::default(),
    );
    let ask = |side: &str, emitted: &mut Vec<String>| {
        crate::chat_compact::summarize_routed(
            &state.models.providers,
            &request,
            Some(side),
            Some(&mut |event: ChatEvent| match event {
                ChatEvent::RoutedUsage { model, .. } => emitted.push(model),
                ChatEvent::Usage { .. } => emitted.push("turn".into()),
                _ => {}
            }),
        )
        .expect("summary")
    };
    let mut emitted = Vec::new();
    let outcome = ask("cheap", &mut emitted);
    assert_eq!(emitted, ["cheap"]);
    assert_eq!(outcome.spend.len(), 1);
    let mut emitted = Vec::new();
    let outcome = ask("broken", &mut emitted);
    assert_eq!(emitted, ["broken", "turn"]);
    let models: Vec<&str> = outcome
        .spend
        .iter()
        .map(|used| used.model.as_str())
        .collect();
    assert_eq!(models, ["broken", "big"]);
    assert!(
        (outcome.cost_usd - 1.0).abs() < 1e-9,
        "both attempts are billed"
    );
    assert_eq!(
        *asked.lock().unwrap_or_else(PoisonError::into_inner),
        ["cheap", "broken", "big"]
    );
}

#[test]
fn routed_turn_usage_is_priced_and_listed_under_its_own_model() {
    let (mut state, _dir) = scripted(
        "evidence-routed",
        vec![vec![
            ChatEvent::RoutedUsage {
                model: "tiny".into(),
                purpose: lumen_provider::Purpose::Explore,
                input_tokens: 100,
                output_tokens: 10,
                cached_input_tokens: 0,
                cost_usd: 0.01,
            },
            says("done"),
        ]],
    );
    turn(&mut state, "look");
    state.open_evidence_page();
    let routed = state.evidence_records().iter().any(|record| {
        matches!(&record.item, EvidenceItem::Usage { model, purpose, .. }
            if model == "tiny" && purpose == "explore")
    });
    assert!(routed, "{:?}", state.evidence_records());
    state.stats_reload();
    assert!(
        state
            .stats_entries()
            .iter()
            .any(|entry| entry.model == "tiny")
    );
}
