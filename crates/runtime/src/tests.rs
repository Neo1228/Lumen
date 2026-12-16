#![allow(clippy::unwrap_used)]
use super::*;
use std::{
    env, fs,
    io::{BufRead, BufReader, Write},
    os::unix::{
        fs::{MetadataExt, PermissionsExt, symlink},
        process::ExitStatusExt,
    },
    process::{self, Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};
use tempfile::{TempDir, tempdir};

// Keep the tiny process creation interval separate from assertions which depend on
// every duplicate of a dropped advisory-lock file descriptor already being closed.
static PROCESS_WINDOW: std::sync::Mutex<()> = std::sync::Mutex::new(());

const NOTE: &[u8] = b"reviewed\n";

fn fixture() -> (TempDir, PathBuf, Store) {
    let tmp = tempdir().unwrap();
    let root = tmp.path().join("store");
    let store = Store::init(&root).unwrap();
    (tmp, root, store)
}

fn approved(store: &mut Store) -> String {
    let r = store.propose("note.txt", NOTE, 600).unwrap();
    let id = r.proposal.run_id;
    store.approve(&id, &r.proposal_digest).unwrap();
    id
}

#[test]
fn no_implicit_adoption_and_private_owner_lock() {
    let (_tmp, path, store) = fixture();
    assert!(Store::init(&path).is_err());
    assert!(matches!(Store::open(&path), Err(Error::Busy)));
    let alias = path.with_file_name("other");
    symlink(&path, &alias).unwrap();
    assert!(Store::open(&alias).is_err());
    assert!(Store::open(format!("{}/", alias.display())).is_err());
    assert_eq!(path.metadata().unwrap().mode() & 0o7777, 0o700);
    drop(store);
    assert!(Store::open(&alias).is_err());
    assert!(Store::open(format!("{}/", alias.display())).is_err());
    fs::set_permissions(path.join("stage"), fs::Permissions::from_mode(0o755)).unwrap();
    assert!(matches!(Store::open(&path), Err(Error::UnsafeStore)));
}

#[test]
fn approval_bound_to_run_and_revocable_until_claim() {
    let (_tmp, path, mut store) = fixture();
    let a = store.propose("note.txt", NOTE, 600).unwrap();
    let b = store.propose("note.txt", NOTE, 600).unwrap();
    let id = &a.proposal.run_id;
    assert!(matches!(
        store.apply(id),
        Err(Error::WrongState(State::Proposed))
    ));
    assert!(matches!(
        store.approve(id, &b.proposal_digest),
        Err(Error::WrongDigest)
    ));
    store.approve(id, &a.proposal_digest).unwrap();
    assert!(store.approve(id, &a.proposal_digest).is_err());
    store.reject(id, &a.proposal_digest).unwrap();
    assert!(matches!(
        store.apply(id),
        Err(Error::WrongState(State::Rejected))
    ));
    assert_eq!(store.verify(id).unwrap().verdict, Verdict::Unverified);
    assert!(!path.join("stage/note.txt").exists());
}

#[test]
fn persisted_snapshot_matches_or_publication_stops() {
    let (_tmp, path, mut store) = fixture();
    let id = approved(&mut store);
    assert!(store.db.execute("UPDATE runs SET body=x'01'", []).is_err());
    assert!(store.db.execute("DELETE FROM events", []).is_err());
    store
        .db
        .execute_batch("DROP TRIGGER lock_run_update; UPDATE runs SET body=x'414243';")
        .unwrap();
    assert!(matches!(
        store.apply(&id),
        Err(Error::Invalid(Invalid::Content))
    ));
    assert!(!path.join("stage/note.txt").exists());
}

#[test]
fn prefix_truncation_is_not_a_second_approval() {
    let (_tmp, _path, mut store) = fixture();
    let id = approved(&mut store);
    store.apply(&id).unwrap();
    store
        .db
        .execute_batch("DROP TRIGGER lock_event_delete; DELETE FROM events WHERE seq>2;")
        .unwrap();
    assert!(matches!(store.apply(&id), Err(Error::Corrupt)));
}

#[test]
fn claim_rollback_keeps_approval_and_zero_effects() {
    let (_tmp, path, mut store) = fixture();
    let id = approved(&mut store);
    // Failure happens after event insertion but before updating its projection.
    store
        .db
        .execute_batch(
            "CREATE TRIGGER break_head BEFORE UPDATE ON heads WHEN NEW.seq=3
        BEGIN SELECT RAISE(ABORT,'simulated failure'); END;",
        )
        .unwrap();
    assert!(matches!(store.apply(&id), Err(Error::Journal(_))));
    assert!(!path.join("stage/note.txt").exists());
    assert!(!path.join("witness").join(&id).exists());
    let r = store.export(&id).unwrap();
    assert_eq!(r.state().unwrap(), State::Approved);
    assert_eq!(r.entries.len(), 2);
    store.db.execute_batch("DROP TRIGGER break_head").unwrap();
    assert_eq!(store.apply(&id).unwrap().state().unwrap(), State::Verified);
}

#[test]
fn journal_failure_after_link_does_not_authorize_a_replay() {
    let (_tmp, path, mut store) = fixture();
    let id = approved(&mut store);
    store
        .db
        .execute_batch(
            "CREATE TRIGGER break_result BEFORE INSERT ON events WHEN NEW.seq=4
        BEGIN SELECT RAISE(ABORT,'simulated failure'); END;",
        )
        .unwrap();
    assert!(matches!(store.apply(&id), Err(Error::Pending(_))));
    assert_eq!(fs::read(path.join("stage/note.txt")).unwrap(), NOTE);
    store.db.execute_batch("DROP TRIGGER break_result").unwrap();
    assert!(matches!(
        store.apply(&id),
        Err(Error::WrongState(State::Intent))
    ));
    assert_eq!(
        store.recover(&id).unwrap().state().unwrap(),
        State::ObservedMatch
    );
    assert_eq!(store.verify(&id).unwrap().verdict, Verdict::ObservedMatch);
    assert!(store.recover(&id).is_err());
}

#[test]
fn expiry_is_sampled_after_waiting_for_the_sqlite_writer() {
    let (_tmp, path, mut store) = fixture();
    let p = Proposal::new(
        store.instance.clone(),
        random_id().unwrap(),
        "note.txt".into(),
        NOTE,
        now().unwrap(),
        1,
    )
    .unwrap();
    let mut r = Receipt::start(p).unwrap();
    let tx = journal::begin(&mut store.db).unwrap();
    journal::insert(&tx, &r, NOTE).unwrap();
    r.append(
        r.proposal.created_at,
        Fact::Approved {
            digest: r.proposal_digest.clone(),
        },
    )
    .unwrap();
    journal::save_last(&tx, &r).unwrap();
    tx.commit().unwrap();
    let blocker = Connection::open(path.join("hearth.sqlite3")).unwrap();
    blocker.execute_batch("BEGIN IMMEDIATE").unwrap();
    let waiter = thread::spawn(move || {
        thread::sleep(Duration::from_millis(1100));
        blocker.execute_batch("ROLLBACK").unwrap();
    });
    let result = store.apply(&r.proposal.run_id).unwrap();
    waiter.join().unwrap();
    assert_eq!(result.state().unwrap(), State::Expired);
    assert!(!path.join("stage/note.txt").exists());
    assert!(!path.join("witness").join(&r.proposal.run_id).exists());
}

#[test]
fn refuse_directory_substitution_while_the_store_is_open() {
    let (_tmp, path, mut store) = fixture();
    let id = approved(&mut store);
    fs::rename(path.join("stage"), path.join("original")).unwrap();
    fs::create_dir(path.join("stage")).unwrap();
    fs::set_permissions(path.join("stage"), fs::Permissions::from_mode(0o700)).unwrap();
    assert!(matches!(store.apply(&id), Err(Error::UnsafeStore)));
    assert!(!path.join("stage/note.txt").exists());
    assert!(!path.join("original/note.txt").exists());
}

#[test]
fn identical_and_symlink_collisions_are_never_adopted() {
    for is_link in [true, false] {
        let (_tmp, path, mut store) = fixture();
        let id = approved(&mut store);
        let dest = path.join("stage/note.txt");
        let other = path.join("unrelated");
        if is_link {
            symlink(&other, &dest).unwrap();
        } else {
            fs::write(&dest, NOTE).unwrap();
        }
        let before = dest.symlink_metadata().unwrap().ino();
        let r = store.apply(&id).unwrap();
        assert_eq!(r.state().unwrap(), State::Conflict);
        assert_eq!(before, dest.symlink_metadata().unwrap().ino());
        assert!(!other.exists());
        assert_eq!(store.verify(&id).unwrap().verdict, Verdict::Unverified);
        assert!(store.apply(&id).is_err());
    }
}

#[test]
fn bytes_modes_link_count_and_original_inode_are_checked_live() {
    let (_tmp, path, mut store) = fixture();
    let id = approved(&mut store);
    let dest = path.join("stage/note.txt");
    let witness = path.join("witness").join(&id);
    let saved = store.apply(&id).unwrap();
    assert_eq!(store.verify(&id).unwrap().verdict, Verdict::Verified);
    fs::write(&dest, b"REVIEWED\n").unwrap();
    assert_eq!(store.verify(&id).unwrap().reason, Some(Reason::Digest));
    fs::write(&dest, NOTE).unwrap();
    fs::set_permissions(&dest, fs::Permissions::from_mode(0o640)).unwrap();
    assert_eq!(store.verify(&id).unwrap().reason, Some(Reason::Metadata));
    fs::set_permissions(&dest, fs::Permissions::from_mode(0o600)).unwrap();
    fs::hard_link(&dest, path.join("unexpected")).unwrap();
    assert_eq!(store.verify(&id).unwrap().reason, Some(Reason::Metadata));
    fs::rename(&witness, path.join("old-witness")).unwrap();
    assert_eq!(store.verify(&id).unwrap().reason, Some(Reason::Missing));
    fs::rename(&dest, path.join("old-output")).unwrap();
    fs::write(&dest, NOTE).unwrap();
    fs::set_permissions(&dest, fs::Permissions::from_mode(0o600)).unwrap();
    fs::hard_link(&dest, &witness).unwrap();
    assert_eq!(store.verify(&id).unwrap().verdict, Verdict::Refuted);
    assert_eq!(store.export(&id).unwrap(), saved);
}

#[test]
fn unknown_schema_and_moved_store_are_not_auto_migrated() {
    let (_tmp, path, store) = fixture();
    let other = path.with_file_name("moved");
    let _fork_guard = PROCESS_WINDOW.lock().unwrap();
    drop(store);
    fs::rename(&path, &other).unwrap();
    let moved = Store::open(&other).err();
    assert!(
        matches!(moved, Some(Error::UnsafeStore)),
        "moved store: {moved:?}"
    );
    fs::rename(&other, &path).unwrap();
    Connection::open(path.join("hearth.sqlite3"))
        .unwrap()
        .execute_batch("PRAGMA user_version=2")
        .unwrap();
    assert!(matches!(Store::open(&path), Err(Error::Corrupt)));
}

// Only compiled into this unit-test executable. No production flags or environment
// variables can turn a user process into a fault-injection worker.
pub(super) fn checkpoint(r: &Receipt, phase: &str) {
    if env::var("HEARTH_TEST_PHASE").as_deref() == Ok(phase)
        && env::var("HEARTH_TEST_ID").as_deref() == Ok(&r.proposal.run_id)
    {
        println!("READY:{phase}");
        io::stdout().flush().unwrap();
        thread::sleep(Duration::from_secs(15));
        process::exit(77);
    }
}

fn kill_on(path: &Path, id: &str, phase: &str) {
    let guard = PROCESS_WINDOW.lock().unwrap();
    let mut child = Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            "tests::kill_and_resume_observes_only",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("HEARTH_TEST_PHASE", phase)
        .env("HEARTH_TEST_ID", id)
        .env("HEARTH_TEST_STORE", path)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    drop(guard);
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    let reader = thread::spawn(move || {
        for line in BufReader::new(stdout)
            .lines()
            .map_while(std::result::Result::ok)
        {
            if line.contains("READY:") {
                let _ = tx.send(line);
                break;
            }
        }
    });
    let got = rx.recv_timeout(Duration::from_secs(8));
    let locked = matches!(Store::open(path), Err(Error::Busy));
    let _ = child.kill();
    let status = child.wait().unwrap();
    reader.join().unwrap();
    assert!(got.unwrap().contains(&format!("READY:{phase}")));
    assert!(locked);
    assert_eq!(status.signal(), Some(9));
}

#[test]
fn kill_and_resume_observes_only() {
    if let Some(path) = env::var_os("HEARTH_TEST_STORE") {
        let mut store = Store::open(path).unwrap();
        let id = env::var("HEARTH_TEST_ID").unwrap();
        let _ = store.apply(&id);
        process::exit(78);
    }
    for (phase, variation, expected) in [
        ("intent", "none", State::Unknown),
        ("prepared", "none", State::Unknown),
        ("prepared", "unrelated", State::Unknown),
        ("published", "none", State::ObservedMatch),
        ("published", "edited", State::Refuted),
        ("published", "missing", State::Unknown),
    ] {
        let (_tmp, path, mut store) = fixture();
        let id = approved(&mut store);
        drop(store);
        kill_on(&path, &id, phase);
        let dest = path.join("stage/note.txt");
        assert_eq!(dest.exists(), phase == "published");
        match variation {
            "unrelated" => fs::write(&dest, NOTE).unwrap(),
            "edited" => fs::write(&dest, b"altered").unwrap(),
            "missing" => fs::rename(&dest, path.join("moved")).unwrap(),
            _ => {}
        }
        let before = fs::read(&dest).ok();
        let mut store = Store::open(&path).unwrap();
        assert_eq!(store.export(&id).unwrap().state().unwrap(), State::Intent);
        assert!(matches!(
            store.apply(&id),
            Err(Error::WrongState(State::Intent))
        ));
        let result = store.recover(&id).unwrap();
        assert_eq!(result.state().unwrap(), expected);
        assert_ne!(store.verify(&id).unwrap().verdict, Verdict::Verified);
        assert_eq!(before, fs::read(&dest).ok());
        assert!(store.recover(&id).is_err());
        assert!(store.apply(&id).is_err());
        println!("SIGKILL {phase}, {variation}: {expected:?}; output unchanged");
    }
}

#[test]
fn store_capacity_is_finite_but_existing_receipts_remain_readable() {
    let (_tmp, _path, mut store) = fixture();
    let tx = journal::begin(&mut store.db).unwrap();
    for i in 0..MAX_RUNS {
        let p = Proposal::new(
            store.instance.clone(),
            format!("{i:032x}"),
            "n.txt".into(),
            NOTE,
            100,
            1,
        )
        .unwrap();
        journal::insert(&tx, &Receipt::start(p).unwrap(), NOTE).unwrap();
    }
    tx.commit().unwrap();
    assert!(matches!(
        store.propose("n.txt", NOTE, 60),
        Err(Error::Quota)
    ));
    let rows = store.list().unwrap();
    assert_eq!(rows.len(), MAX_RUNS);
    assert_eq!(rows[0].run_id, format!("{:032x}", MAX_RUNS - 1));
    assert_eq!(
        store.export(&"0".repeat(32)).unwrap().state().unwrap(),
        State::Proposed
    );
}
