//! `cargo test` runs the tests of a crate as threads of one process, so each holds several
//! windows' states side by side. What concerns one data folder must not reach another's state.

use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use lumen_bots::owner_approval::PendingApprovals;
use lumen_provider::ApprovalRequest;

use super::support::*;

#[test]
fn a_damaged_store_is_told_to_the_state_of_its_data_folder_only() {
    let (mut owner, owner_dir) = fresh_state("shared-store-owner");
    let (mut other, _other_dir) = fresh_state("shared-store-other");
    let store = owner_dir.join("data/shared-process-check.json");
    assert!(fs::write(&store, "{").is_ok());
    lumen_core::fsutil::preserve_corrupt(&store);
    other.tick();
    assert!(
        !other.status.contains("shared-process-check"),
        "{}",
        other.status
    );
    owner.tick();
    assert!(
        owner.status.contains("shared-process-check"),
        "{}",
        owner.status
    );
}

#[test]
fn a_bot_question_is_listed_by_the_state_of_its_data_folder_only() {
    let (mut owner, _owner_dir) = fresh_state("shared-bot-owner");
    let (mut other, _other_dir) = fresh_state("shared-bot-other");
    let pending = Arc::new(PendingApprovals::in_data_dir(&owner.host.data_dir));
    let cancel = Arc::new(AtomicBool::new(false));
    let hook = pending.hook(
        "shared:1".into(),
        "owner".into(),
        Box::new(|_| true),
        Arc::clone(&cancel),
        Duration::from_secs(30),
    );
    let waiter = std::thread::spawn(move || hook(ApprovalRequest::tool("run_command", "ls")));
    assert!(wait_until(|| {
        owner.poll_companion_approvals();
        !owner.attention().is_empty()
    }));
    other.poll_companion_approvals();
    assert!(other.attention().is_empty(), "{:?}", other.attention());
    cancel.store(true, Ordering::SeqCst);
    assert!(waiter.join().is_ok());
}

#[test]
fn a_turn_reads_its_gates_from_the_data_folder_of_its_state() {
    let (mut state, dir) = fresh_state("gate-folder");
    let read = Arc::new(std::sync::Mutex::new(None));
    let seen = Arc::clone(&read);
    assert!(state.add_fake_model("fake", "fake-model", move |_, emit| {
        if let Ok(mut seen) = seen.lock() {
            *seen = Some(lumen_provider::gate_folder());
        }
        emit(lumen_provider::ChatEvent::Done {
            text: String::new(),
        });
    }));
    state.models.provider = "fake".into();
    state.models.model = "fake-model".into();
    state.set_workspace(&dir);
    state.composer.draft = "hello".into();
    state.submit();
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let folder = || read.lock().ok().and_then(|read| read.clone());
    while folder().is_none() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(folder(), Some(state.host.data_dir.clone()));
}

#[test]
fn a_damaged_store_of_another_tests_folder_reaches_no_state() {
    let (mut state, _dir) = fresh_state("shared-store-none");
    let loose = lumen_common::testutil::TestDir::new("shared-store-loose");
    let store = loose.join("loose-check.json");
    assert!(fs::write(&store, "{").is_ok());
    lumen_core::fsutil::preserve_corrupt(&store);
    state.tick();
    assert!(!state.status.contains("loose-check"), "{}", state.status);
}
