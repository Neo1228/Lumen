use std::path::Path;
use std::time::{Duration, Instant};

use lumen_provider::{ApprovalDecision, ApprovalKind, ApprovalRequest, SecretAsk, SecretSlot};

use super::*;
use crate::approvals::{ApprovalMode, MAIN_TURN_OWNER};

const CANARY: &str = "canary-Zx9Qw7Lm2Pd4Rt6Yh1Kb8";

#[test]
fn masked_edits_keep_what_was_typed() {
    for (value, shown, want) in [
        ("", "abc", "abc"),
        ("abc", "•••d", "abcd"),
        ("abc", "d•••", "dabc"),
        ("abcd", "••X••", "abXcd"),
        ("abc", "••", "ab"),
        ("abc", "", ""),
        ("abc", "xyz", "xyz"),
    ] {
        assert_eq!(edited(value, shown), want, "{value}/{shown}");
    }
}

fn wait_pending(state: &State) -> u64 {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(item) = state.pending_approvals().first() {
            return item.id;
        }
        assert!(Instant::now() < deadline, "no request became pending");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Raise a card through the hook a built-in turn gets, as the tool does.
fn raise(
    state: &State,
    kind: ApprovalKind,
    detail: &str,
) -> std::thread::JoinHandle<ApprovalDecision> {
    let hook = state.approval_hook(MAIN_TURN_OWNER).expect("hook");
    let request = ApprovalRequest {
        kind,
        ..ApprovalRequest::tool("request_secret", detail)
    };
    std::thread::spawn(move || hook(request))
}

fn secret_kind(slot: &SecretSlot) -> ApprovalKind {
    ApprovalKind::Secret(SecretAsk {
        name: "TOKEN".into(),
        reason: "to deploy".into(),
        as_file: false,
        slot: slot.clone(),
    })
}

fn files_holding(dir: &Path, needle: &str) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(files_holding(&path, needle));
        } else if std::fs::read(&path)
            .is_ok_and(|bytes| String::from_utf8_lossy(&bytes).contains(needle))
        {
            found.push(path);
        }
    }
    found
}

#[test]
fn a_secret_card_is_approved_only_with_its_value_and_keeps_it_nowhere() {
    let dir = lumen_common::testutil::TestDir::with_prefix("lumen-secret-card", "value");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    // Even with approvals on auto, the person is asked.
    state.chat.approval_mode = ApprovalMode::Auto;
    let slot = SecretSlot::default();
    let asked = raise(&state, secret_kind(&slot), "request_secret TOKEN");
    let id = wait_pending(&state);

    // Nothing but the value answers it: not the key, not "approve", not the composer.
    state.decide_approval(id, ApprovalDecision::Approve);
    state.decide_pending_approval(true);
    state.composer.draft = CANARY.into();
    assert!(state.answer_pending_with_draft(CANARY));
    assert_eq!(
        state.composer.draft, CANARY,
        "the words stay where they were typed"
    );
    state.composer.draft.clear();
    assert_eq!(state.pending_approvals().len(), 1);

    state.secret_field_edit(id, "abc");
    state.secret_submit(id);
    assert_eq!(state.pending_approvals().len(), 1, "too short to mask");
    state.secret_field_edit(id, CANARY);
    let shown = state.secret_field_shown(id);
    assert_eq!(shown, "•".repeat(CANARY.len()));
    assert!(!format!("{:?}", state.chat.approval.ui.secret).contains(CANARY));
    let phone = state.companion_json().expect("snapshot");
    assert!(phone.contains("\"secret\": \"TOKEN\"") && !phone.contains(CANARY));

    state.secret_submit(id);
    assert_eq!(asked.join().expect("hook"), ApprovalDecision::Approve);
    assert!(slot.take().is_some_and(|value| value == CANARY));
    assert_eq!(state.secret_field_shown(id), "");
    state.save_now_blocking();
    assert_eq!(
        files_holding(&dir, CANARY),
        Vec::<std::path::PathBuf>::new()
    );
    assert!(!state.status().to_string().contains(CANARY));
}

#[test]
fn a_value_from_a_paired_phone_answers_the_card() {
    let dir = lumen_common::testutil::TestDir::with_prefix("lumen-secret-card", "phone");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let slot = SecretSlot::default();
    let asked = raise(&state, secret_kind(&slot), "request_secret TOKEN");
    let id = wait_pending(&state);
    state.provide_secret(id, Secret::new(CANARY));
    assert_eq!(asked.join().expect("hook"), ApprovalDecision::Approve);
    assert!(slot.is_filled());
    state.save_now_blocking();
    assert_eq!(
        files_holding(&dir, CANARY),
        Vec::<std::path::PathBuf>::new()
    );
}

#[test]
fn declining_sends_no_typed_words_and_a_step_takes_a_reply() {
    let dir = lumen_common::testutil::TestDir::with_prefix("lumen-secret-card", "decline");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let slot = SecretSlot::default();
    let asked = raise(&state, secret_kind(&slot), "request_secret TOKEN");
    let id = wait_pending(&state);
    state.composer.draft = CANARY.into();
    state.deny_with_draft(id);
    assert_eq!(
        asked.join().expect("hook"),
        ApprovalDecision::DenyWith("they declined".into())
    );
    assert!(!slot.is_filled());

    let step = ApprovalKind::ManualStep {
        instructions: "Approve the sign-in on your laptop".into(),
    };
    let asked = raise(&state, step.clone(), "wait_for_user");
    wait_pending(&state);
    assert!(state.answer_pending_with_draft("the prompt never arrived"));
    assert_eq!(
        asked.join().expect("hook"),
        ApprovalDecision::DenyWith("the prompt never arrived".into())
    );
    let asked = raise(&state, step, "wait_for_user");
    wait_pending(&state);
    state.decide_pending_approval(true);
    assert_eq!(asked.join().expect("hook"), ApprovalDecision::Approve);
}
