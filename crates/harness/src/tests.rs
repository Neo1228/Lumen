#![allow(clippy::unwrap_used)]
use super::*;
use hearth_core::{Fact, Instance, MAX_RECEIPT_BYTES, Proposal, Reason, Receipt, State};
use std::{
    cell::Cell,
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::PathBuf,
    sync::{Arc, Barrier},
    thread,
};
use tempfile::{TempDir, tempdir};

const ID: &str = "10000000000000000000000000000001";
const WORKER: &str = "20000000000000000000000000000002";
const PIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
thread_local! { static CLOCK: Cell<u64> = const { Cell::new(100) }; }
fn at(tick: u64) {
    CLOCK.set(tick);
}
fn clock() -> Result<u64> {
    Ok(CLOCK.get())
}
fn queue() -> (TempDir, PathBuf, Scheduler) {
    at(100);
    let root = tempdir().unwrap();
    let path = root.path().join("q");
    let mut q = Scheduler::init(&path).unwrap();
    q.now = clock;
    (root, path, q)
}
fn reopen(path: &Path) -> Scheduler {
    let mut q = Scheduler::open(path).unwrap();
    q.now = clock;
    q
}

fn recorded_unknown() -> (Vec<u8>, String) {
    let instance = Instance {
        id: "e".repeat(32),
        uid: 1,
        root_device: 4,
        root_inode: 6,
        stage_inode: 7,
        witness_inode: 8,
        location_sha256: "f".repeat(64),
    };
    let proposal = Proposal::new(
        instance,
        "b".repeat(32),
        "private-unpublished.txt".into(),
        b"ok",
        1,
        30,
    )
    .unwrap();
    let mut receipt = Receipt::start(proposal).unwrap();
    receipt
        .append(
            2,
            Fact::Approved {
                digest: receipt.proposal_digest.clone(),
            },
        )
        .unwrap();
    receipt
        .append(
            3,
            Fact::Intent {
                grant_tip: receipt.tip().into(),
            },
        )
        .unwrap();
    receipt
        .append(4, Fact::Unknown(Reason::Interrupted))
        .unwrap();
    (
        serde_json::to_vec(&receipt).unwrap(),
        receipt.tip().to_owned(),
    )
}

fn malformed() -> Evidence<'static> {
    Evidence::new(b"{}", PIN).unwrap()
}

fn claimed(q: &mut Scheduler) -> Lease {
    q.schedule(ID, malformed(), 100, 500).unwrap();
    q.claim(WORKER).unwrap().unwrap()
}

#[test]
fn matching_inconclusive_receipt_is_not_file_verification_and_leaves_no_raw_evidence() {
    let (_root, path, mut q) = queue();
    let (bytes, pin) = recorded_unknown();
    let input = Evidence::new(&bytes, &pin).unwrap();
    let task = q.schedule(ID, input, 100, 200).unwrap();
    assert!(matches!(
        task.verify(task.tip(), input),
        Err(Error::NotChecked)
    ));
    let lease = q.claim(WORKER).unwrap().unwrap();
    assert_eq!(lease.job(), ID);
    assert_eq!(lease.commitment(), input.commitment());
    let done = q.check(&lease, input).unwrap();
    let tip = done.tip().to_owned();
    drop(q);
    let history = reopen(&path).history(ID).unwrap();
    assert_eq!(done, history);
    assert_eq!(
        history.verify(&tip, input).unwrap(),
        Outcome::Consistent {
            recorded: State::Unknown
        }
    );
    let database = fs::read(path.join("queue.sqlite3")).unwrap();
    for literal in ["private-unpublished.txt", pin.as_str(), &"b".repeat(32)] {
        assert!(
            !database
                .windows(literal.len())
                .any(|part| part == literal.as_bytes())
        );
        assert!(!serde_json::to_string(&history).unwrap().contains(literal));
    }
}

#[test]
fn malformed_receipt_and_separate_pin_mismatch_are_distinct_terminal_results() {
    let (bytes, _) = recorded_unknown();
    let wrong = Evidence::new(&bytes, PIN).unwrap();
    for (input, expected) in [
        (malformed(), Outcome::InvalidReceipt),
        (wrong, Outcome::WrongPin),
    ] {
        let (_root, _path, mut q) = queue();
        q.schedule(ID, input, 0, 101).unwrap();
        let lease = q.claim(WORKER).unwrap().unwrap();
        let result = q.check(&lease, input).unwrap();
        assert_eq!(result.verify(result.tip(), input).unwrap(), expected);
        assert!(matches!(q.check(&lease, input), Err(Error::Stale)));
        assert!(matches!(q.cancel(ID), Err(Error::Terminal)));
        at(200);
        assert!(q.claim(WORKER).unwrap().is_none());
        assert_eq!(q.schedule(ID, input, 0, 101).unwrap(), result);
    }
}

#[test]
fn input_bounds_and_private_location_are_enforced_before_scheduling() {
    assert!(Evidence::new(b"", PIN).is_err());
    assert!(Evidence::new(&vec![b'?'; MAX_RECEIPT_BYTES], PIN).is_ok());
    assert!(Evidence::new(&vec![b'?'; MAX_RECEIPT_BYTES + 1], PIN).is_err());
    assert!(Evidence::new(b"{}", &PIN.to_uppercase()).is_err());
    let (root, path, mut q) = queue();
    for (id, due, deadline) in [
        ("name", 100, 200),
        (ID, 100, 100),
        (ID, 0, 99),
        (ID, 99, 100),
    ] {
        assert!(matches!(
            q.schedule(id, malformed(), due, deadline),
            Err(Error::Input)
        ));
    }
    assert!(matches!(q.claim("bad"), Err(Error::Input)));
    assert!(matches!(q.cancel(ID), Err(Error::NotFound)));
    assert!(matches!(q.history(ID), Err(Error::NotFound)));
    drop(q);
    assert!(Scheduler::init(&path).is_err());
    let alias = root.path().join("alias");
    symlink(&path, &alias).unwrap();
    assert!(matches!(Scheduler::open(&alias), Err(Error::UnsafeStore)));
    let file = path.join("queue.sqlite3");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(matches!(Scheduler::open(&path), Err(Error::UnsafeStore)));
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    fs::hard_link(&file, root.path().join("copy")).unwrap();
    assert!(matches!(Scheduler::open(&path), Err(Error::UnsafeStore)));
}

#[test]
fn duplicate_key_requires_exact_bytes_pin_and_window_even_after_restart() {
    let (_root, path, mut q) = queue();
    let first = q.schedule(ID, malformed(), 100, 500).unwrap();
    drop(q);
    let mut q = reopen(&path);
    assert_eq!(q.schedule(ID, malformed(), 100, 500).unwrap(), first);
    let other_bytes = Evidence::new(b"{} ", PIN).unwrap();
    let pin = "b".repeat(64);
    let other_pin = Evidence::new(b"{}", &pin).unwrap();
    for (input, due, deadline) in [
        (other_bytes, 100, 500),
        (other_pin, 100, 500),
        (malformed(), 101, 500),
        (malformed(), 100, 501),
    ] {
        assert!(matches!(
            q.schedule(ID, input, due, deadline),
            Err(Error::Conflict)
        ));
    }
    let lease = q.claim(WORKER).unwrap().unwrap();
    for input in [other_bytes, other_pin] {
        assert!(matches!(q.check(&lease, input), Err(Error::Conflict)));
    }
    let result = q.check(&lease, malformed()).unwrap();
    assert!(matches!(
        result.verify(result.tip(), other_pin),
        Err(Error::Conflict)
    ));
}

#[test]
fn exact_deadline_beats_lease_and_regressed_clock_cannot_revive_it() {
    let (_root, path, mut q) = queue();
    q.schedule(ID, malformed(), 105, 106).unwrap();
    assert!(q.claim(WORKER).unwrap().is_none());
    at(105);
    let lease = q.claim(WORKER).unwrap().unwrap();
    assert_eq!(lease.until(), 106);
    at(106);
    assert!(matches!(q.check(&lease, malformed()), Err(Error::Stale)));
    drop(q);
    at(105);
    let mut next = reopen(&path);
    assert!(matches!(next.claim(WORKER), Err(Error::Clock)));
    let h = next.history(ID).unwrap();
    assert_eq!(h.replay(h.tip()).unwrap(), Status::Expired);
    at(107);
    assert!(matches!(next.cancel(ID), Err(Error::Terminal)));
}

#[test]
fn worker_loss_backoff_same_label_fencing_and_attempt_limit() {
    let (_root, path, mut q) = queue();
    let first = claimed(&mut q);
    drop(q);
    let mut q = reopen(&path);
    at(129);
    assert!(q.claim(WORKER).unwrap().is_none());
    at(130);
    assert!(matches!(q.check(&first, malformed()), Err(Error::Stale)));
    assert!(q.claim(WORKER).unwrap().is_none());
    at(131);
    let second = q.claim(WORKER).unwrap().unwrap();
    assert!(matches!(q.check(&first, malformed()), Err(Error::Stale)));
    assert_eq!(second.until(), 161);
    at(162);
    assert!(q.claim(WORKER).unwrap().is_none());
    at(163);
    let third = q.claim(WORKER).unwrap().unwrap();
    assert!(matches!(q.check(&second, malformed()), Err(Error::Stale)));
    at(193);
    assert!(matches!(q.check(&third, malformed()), Err(Error::Stale)));
    assert!(q.claim(WORKER).unwrap().is_none());
    let history = q.history(ID).unwrap();
    assert_eq!(history.entries.len(), event::MAX_EVENTS);
    assert_eq!(history.replay(history.tip()).unwrap(), Status::Exhausted);
}

#[test]
fn cancelled_claim_is_fenced_and_same_identifiers_in_another_queue_are_unrelated() {
    let (_one, path, mut q) = queue();
    let (_two, _path, mut other) = queue();
    let lease = claimed(&mut q);
    let current = claimed(&mut other);
    assert!(matches!(
        other.check(&lease, malformed()),
        Err(Error::Stale)
    ));
    let cancel = reopen(&path).cancel(ID).unwrap();
    assert_eq!(q.cancel(ID).unwrap(), cancel);
    assert_eq!(cancel.replay(cancel.tip()).unwrap(), Status::Cancelled);
    assert!(matches!(q.check(&lease, malformed()), Err(Error::Stale)));
    assert!(other.check(&current, malformed()).is_ok());
}

#[test]
fn due_deadline_id_order_and_active_cap_are_preserved() {
    let (_root, _path, mut q) = queue();
    for (id, due, deadline) in [
        (4, 99, 120),
        (3, 99, 110),
        (2, 99, 110),
        (1, 98, 200),
        (5, 100, 101),
    ] {
        q.schedule(&format!("{id:032x}"), malformed(), due, deadline)
            .unwrap();
    }
    for id in 1..=4 {
        let lease = q.claim(WORKER).unwrap().unwrap();
        assert_eq!(lease.job(), format!("{id:032x}"));
    }
    assert!(q.claim(WORKER).unwrap().is_none());
    q.cancel(&format!("{:032x}", 1)).unwrap();
    assert_eq!(
        q.claim(WORKER).unwrap().unwrap().job(),
        format!("{:032x}", 5)
    );
}

#[test]
fn simultaneous_claims_on_independent_connections_have_one_winner() {
    let (_root, path, mut q) = queue();
    q.schedule(ID, malformed(), 100, 500).unwrap();
    let gate = Arc::new(Barrier::new(2));
    let handles = [WORKER, ID].map(|worker| {
        let mut contender = reopen(&path);
        let gate = Arc::clone(&gate);
        thread::spawn(move || {
            gate.wait();
            contender.claim(worker).unwrap()
        })
    });
    let wins: Vec<_> = handles
        .into_iter()
        .filter_map(|t| t.join().unwrap())
        .collect();
    assert_eq!(wins.len(), 1);
    assert_eq!(q.history(ID).unwrap().entries.len(), 2);
}

#[test]
fn racing_completion_and_cancellation_record_exactly_one_terminal_event() {
    let (_root, path, mut q) = queue();
    let lease = claimed(&mut q);
    let gate = Arc::new(Barrier::new(2));
    let mut checker = reopen(&path);
    let barrier = Arc::clone(&gate);
    let task = thread::spawn(move || {
        barrier.wait();
        checker.check(&lease, malformed())
    });
    gate.wait();
    let cancel = q.cancel(ID);
    let completion = task.join().unwrap();
    assert!(matches!(
        (cancel, completion),
        (Ok(_), Err(Error::Stale)) | (Err(Error::Terminal), Ok(_))
    ));
    assert_eq!(q.history(ID).unwrap().entries.len(), 3);
}

#[test]
fn failed_event_insert_rolls_back_the_head_and_lease_together() {
    let (_root, path, mut q) = queue();
    let before = q.schedule(ID, malformed(), 100, 200).unwrap();
    q.db.execute_batch("CREATE TEMP TRIGGER fault BEFORE INSERT ON events BEGIN SELECT RAISE(ABORT,'test write fault'); END;").unwrap();
    assert!(matches!(q.claim(WORKER), Err(Error::Journal(_))));
    drop(q);
    let mut q = reopen(&path);
    assert_eq!(q.history(ID).unwrap(), before);
    let lease = q.claim(WORKER).unwrap().unwrap();
    assert!(q.check(&lease, malformed()).is_ok());
}

#[test]
fn truncated_or_modified_chains_are_not_valid_snapshots() {
    let (_root, path, mut q) = queue();
    let lease = claimed(&mut q);
    let history = q.check(&lease, malformed()).unwrap();
    let tip = history.tip();
    for i in 0..6 {
        let mut changed = history.clone();
        match i {
            0 => {
                changed.entries.pop();
            }
            1 => changed.entries.swap(1, 2),
            2 => changed.job = WORKER.to_owned(),
            3 => changed.entries[1].at += 1,
            4 => changed.entries[1].seq = 1,
            _ => changed.schema = 2,
        }
        assert!(matches!(changed.replay(tip), Err(Error::Corrupt)));
    }
    assert!(q.db.execute("DELETE FROM events", []).is_err());
    q.db.execute("UPDATE heads SET seq=1", []).unwrap();
    assert!(matches!(q.claim(WORKER), Err(Error::Corrupt)));
    drop(q);
    assert!(matches!(Scheduler::open(&path), Err(Error::Corrupt)));
}

#[test]
fn unsupported_schema_never_triggers_automatic_repair() {
    let (_root, path, q) = queue();
    q.db.execute_batch("PRAGMA user_version=2").unwrap();
    drop(q);
    assert!(matches!(Scheduler::open(&path), Err(Error::Corrupt)));
}

#[test]
fn version_one_vector_pins_the_input_and_event_encoding() {
    let commitment = malformed().commitment();
    assert_eq!(
        commitment,
        "0f53ee34fe387745cee3b7d7702a6da0e7d5417cc20a905e22342b2e4c8a3bdb"
    );
    let mut history = History::empty("f".repeat(32), ID.into());
    history
        .append(
            100,
            Event::Scheduled {
                commitment,
                due: 100,
                deadline: 200,
            },
        )
        .unwrap();
    assert_eq!(
        history.tip(),
        "b1cbffc96001079a932456e822db3cc704552f0c7f237670150ae7bdecc88939"
    );
}

#[test]
fn freshly_hashed_bad_transitions_and_unearned_verdicts_are_rejected() {
    let (_root, _path, mut q) = queue();
    let _lease = claimed(&mut q);
    let log = q.history(ID).unwrap();
    let bogus = Outcome::Consistent {
        recorded: State::Verified,
    };
    for (time, worker, epoch) in [
        (100, WORKER, 2),
        (100, ID, 1),
        (130, WORKER, 1),
        (99, WORKER, 1),
    ] {
        let event = Event::Checked {
            worker: worker.into(),
            epoch,
            outcome: bogus,
        };
        assert!(matches!(
            log.clone().append(time, event),
            Err(Error::Corrupt)
        ));
    }
    let mut changed = log;
    changed
        .append(
            105,
            Event::Checked {
                worker: WORKER.into(),
                epoch: 1,
                outcome: bogus,
            },
        )
        .unwrap();
    // A newly computed chain can be internally consistent but factually wrong.
    assert_eq!(
        changed.replay(changed.tip()).unwrap(),
        Status::Checked(bogus)
    );
    assert!(matches!(
        changed.verify(changed.tip(), malformed()),
        Err(Error::Corrupt)
    ));
}

#[test]
fn full_queue_keeps_prior_jobs_and_honors_idempotent_retries() {
    let (_root, _path, mut q) = queue();
    for id in 0..MAX_JOBS {
        q.schedule(&format!("{id:032x}"), malformed(), 110, 120)
            .unwrap();
    }
    assert!(matches!(
        q.schedule(ID, malformed(), 110, 120),
        Err(Error::Full)
    ));
    let first = "0".repeat(32);
    at(120);
    assert!(q.claim(WORKER).unwrap().is_none());
    let recorded = q.schedule(&first, malformed(), 110, 120).unwrap();
    assert_eq!(recorded.replay(recorded.tip()).unwrap(), Status::Expired);
    assert!(matches!(
        q.schedule(ID, malformed(), 130, 150),
        Err(Error::Full)
    ));
}
