//! A checkout that is cancelled leaves nothing behind, a slow one succeeds, and the person's
//! ignore rules are only ever added to.

#[cfg(unix)]
use std::sync::Arc;
#[cfg(unix)]
use std::sync::atomic::{AtomicBool, Ordering};

use lumen_common::testutil::{TestDir, git, init_repo};

use super::*;

/// A repository whose checkout waits `seconds` in a filter.
fn slow_repo(dir: &TestDir, seconds: u32) -> PathBuf {
    let repo = dir.join("repo");
    fs::create_dir_all(&repo).expect("repo");
    fs::write(repo.join("a.txt"), "a\n").expect("file");
    fs::write(repo.join(".gitattributes"), "*.txt filter=slow\n").expect("attributes");
    init_repo(&repo);
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let smudge = format!("sleep {seconds}; cat");
    git(&repo, &["config", "filter.slow.smudge", &smudge]);
    repo
}

fn spec() -> CreateSpec {
    CreateSpec {
        name: "slow".to_owned(),
        branch: "slow".to_owned(),
        ..CreateSpec::default()
    }
}

fn branches_and_worktrees(repo: &Path) -> (bool, usize) {
    let branch = git_ok(
        repo,
        &["rev-parse", "--verify", "--quiet", "refs/heads/slow"],
    )
    .is_ok();
    (branch, list(repo).expect("list").len())
}

#[cfg(unix)]
#[test]
fn a_cancelled_checkout_leaves_nothing_and_the_next_one_succeeds() {
    let dir = TestDir::new("add-cancelled");
    let repo = slow_repo(&dir, 3);
    let dest = spec().destination(&repo).expect("destination");
    let cancel = Arc::new(AtomicBool::new(false));
    let (asked, later) = (Arc::clone(&cancel), Arc::clone(&cancel));
    let timer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(700));
        later.store(true, Ordering::SeqCst);
    });
    let made = cancellable(
        move || asked.load(Ordering::SeqCst),
        || create(&repo, &spec()),
    );
    timer.join().expect("timer");
    assert!(made.is_err(), "{made:?}");
    assert!(!dest.exists(), "the folder stayed");
    assert_eq!(branches_and_worktrees(&repo), (false, 1));
    create(&repo, &spec()).expect("a slow checkout succeeds");
    assert_eq!(branches_and_worktrees(&repo), (true, 2));
}

#[test]
fn a_failed_add_keeps_a_branch_and_a_folder_that_were_there() {
    let dir = TestDir::new("add-kept");
    let repo = slow_repo(&dir, 0);
    git(&repo, &["branch", "slow"]);
    let dest = spec().destination(&repo).expect("destination");
    fs::create_dir_all(&dest).expect("folder");
    fs::write(dest.join("mine.txt"), "mine").expect("file");
    assert!(create(&repo, &spec()).is_err());
    assert!(dest.join("mine.txt").is_file());
    assert_eq!(branches_and_worktrees(&repo), (true, 1));
}

#[test]
fn the_exclude_file_is_appended_to_whatever_its_encoding() {
    let dir = TestDir::new("exclude");
    let repo = slow_repo(&dir, 0);
    let path = repo.join(".git/info/exclude");
    fs::create_dir_all(repo.join(".git/info")).expect("info");
    fs::write(&path, b"# \xc7\xd1\n/mine\n").expect("rules");
    exclude_folder(&repo, "trees");
    exclude_folder(&repo, "trees");
    assert_eq!(
        fs::read(&path).expect("read"),
        b"# \xc7\xd1\n/mine\n/trees/\n"
    );
}
