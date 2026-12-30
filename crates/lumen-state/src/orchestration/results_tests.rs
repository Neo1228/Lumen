//! Applying a run's results to a real repository and taking them back.

use std::path::{Path, PathBuf};

use lumen_common::testutil::{TestDir, git, init_repo};
use lumen_orchestration::model::{Event, RunMeta, Task, TaskResult, TaskState};
use lumen_orchestration::store::Store;

use super::*;

fn write(repo: &Path, path: &str, text: &str) {
    std::fs::write(repo.join(path), text).unwrap();
}

fn read(repo: &Path, path: &str) -> String {
    std::fs::read_to_string(repo.join(path)).unwrap()
}

fn commit(repo: &Path, message: &str) -> String {
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-qm", message]);
    git(repo, &["rev-parse", "HEAD"]).trim().to_owned()
}

/// A repository on `main` and a stored run whose two finished tasks each committed a change.
fn finished_run() -> (TestDir, PathBuf, PathBuf) {
    let dir = TestDir::with_prefix("lumen-apply", "repo");
    let repo = dir.join("repo");
    let data = dir.join("data");
    std::fs::create_dir_all(&repo).unwrap();
    init_repo(&repo);
    write(&repo, "a.txt", "one\n");
    write(&repo, "gone.txt", "old\n");
    let base = commit(&repo, "base");
    git(&repo, &["checkout", "-qb", "first"]);
    write(&repo, "a.txt", "one\ntwo\n");
    std::fs::remove_file(repo.join("gone.txt")).unwrap();
    let first = commit(&repo, "first");
    git(&repo, &["checkout", "-qb", "second", &base]);
    write(&repo, "c.txt", "new\n");
    let second = commit(&repo, "second");
    git(&repo, &["checkout", "-q", "main"]);

    let store = Store::new(&data);
    store
        .create_run(&RunMeta {
            id: "r-1".to_owned(),
            repo: Some(repo.display().to_string()),
            base_commit: Some(base.clone()),
            ..RunMeta::default()
        })
        .unwrap();
    for (id, commit) in [("a", first), ("b", second)] {
        let task = Task {
            id: id.to_owned(),
            state: TaskState::Passed,
            result: Some(TaskResult {
                start: base.clone(),
                commit,
                ..TaskResult::default()
            }),
            ..Task::default()
        };
        store
            .append_event("r-1", &Event::TaskAdded { task })
            .unwrap();
    }
    (dir, repo, data)
}

#[test]
fn applying_puts_every_result_in_the_files_and_undo_refuses_after_an_edit() {
    let (_dir, repo, data) = finished_run();
    assert_eq!(apply(&data, "r-1").unwrap(), 3);
    assert_eq!(read(&repo, "a.txt"), "one\ntwo\n");
    assert_eq!(read(&repo, "c.txt"), "new\n");
    assert!(!repo.join("gone.txt").exists());
    // The index and HEAD are the person's: nothing was staged or committed.
    assert_eq!(git(&repo, &["diff", "--cached", "--name-only"]), "");

    write(&repo, "c.txt", "new\nmine\n");
    let refused = undo(&data, "r-1").unwrap_err();
    assert!(
        matches!(&refused, Refusal::Git(Refused::Edited(files)) if files == &["c.txt"]),
        "{refused:?}"
    );
    assert_eq!(read(&repo, "a.txt"), "one\ntwo\n");

    write(&repo, "c.txt", "new\n");
    assert_eq!(undo(&data, "r-1").unwrap(), 3);
    assert_eq!(read(&repo, "a.txt"), "one\n");
    assert_eq!(read(&repo, "gone.txt"), "old\n");
    assert!(!repo.join("c.txt").exists());
    assert!(undo(&data, "r-1").is_err(), "undone once");
}

#[test]
fn applying_changes_nothing_when_the_files_differ() {
    let (_dir, repo, data) = finished_run();
    write(&repo, "a.txt", "mine\n");
    let refused = apply(&data, "r-1").unwrap_err();
    assert!(
        matches!(refused, Refusal::Git(Refused::Differs(_))),
        "{refused:?}"
    );
    assert_eq!(read(&repo, "a.txt"), "mine\n");
    assert!(repo.join("gone.txt").exists() && !repo.join("c.txt").exists());
}

#[test]
fn an_unfinished_run_nothing_drives_shows_as_interrupted() {
    let (_dir, _repo, data) = finished_run();
    let mut state = State::new_with_data_dir(data);
    state.orchestration_refresh();
    // Both tasks passed but the log never closed the run.
    assert!(state.orchestration_interrupted());
    assert!(!state.orchestration_applied());
}

fn close(data: &Path) {
    Store::new(data)
        .append_event(
            "r-1",
            &Event::RunUpdated {
                state: RunState::Completed,
                cancelled: false,
                at: 1,
            },
        )
        .unwrap();
}

#[test]
fn an_ended_run_previews_a_conflict_off_the_ui_thread_and_refuses_to_apply() {
    let (_dir, repo, data) = finished_run();
    git(&repo, &["checkout", "-q", "second"]);
    write(&repo, "a.txt", "one\nother\n");
    let commit = commit(&repo, "clash");
    git(&repo, &["checkout", "-q", "main"]);
    let store = Store::new(&data);
    let mut task = store.load_run("r-1").unwrap().task("b").unwrap().clone();
    task.result.as_mut().unwrap().commit = commit;
    store
        .append_event("r-1", &Event::TaskUpdated { task })
        .unwrap();
    close(&data);

    let mut state = State::new_with_data_dir(data.clone());
    state.orchestration_refresh();
    lumen_common::testutil::wait_for("the preview", || {
        state.orchestration_finish_results();
        !state.orchestration_results_busy()
    });
    let preview = state.orchestration_preview().expect("a preview").unwrap();
    let (by, files) = preview.conflict.as_ref().expect("a conflict");
    assert_eq!(by, "b");
    assert_eq!(files, &["a.txt".to_owned()]);
    let refused = apply(&data, "r-1").unwrap_err();
    assert!(matches!(refused, Refusal::Conflict(_)), "{refused:?}");
    assert_eq!(read(&repo, "a.txt"), "one\n");
}
