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
