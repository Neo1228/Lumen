//! History, stashes, branches, bulk selection, undo, rebase, recovery and the pull-request
//! dialog against real repositories in temporary directories.

use std::path::Path;
use std::process::Command;

use super::{Dir, git, init_repo, open_panel, seeded, settle, state_in, wait_until, write};
use crate::State;
use crate::git::DiffSource;
use crate::git::scm::depth::{
    DepthConfirm, FailureKind, HistoryLoad, PrField, RecoveryAction, RefKind, ScmView,
};
use crate::git::scm::{ScmArea, ScmField};

fn depth_idle(state: &State) -> bool {
    state.scm.depth.jobs.is_empty()
}

fn settle_all(state: &mut State) {
    settle(state);
    wait_until(state, "depth reads", depth_idle);
    settle(state);
}

fn commit_file(dir: &Path, name: &str, text: &str, message: &str) {
    write(dir, name, text);
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", message]);
}

/// main: init, m1; topic branches from init with t1; merge topic into main.
fn merged_repo() -> (Dir, Dir, State) {
    let (repo, data, state) = seeded();
    git(&repo.0, &["checkout", "-q", "-b", "topic"]);
    commit_file(&repo.0, "t.txt", "topic\n", "topic work");
    git(&repo.0, &["checkout", "-q", "main"]);
    commit_file(&repo.0, "m.txt", "main\n", "main work");
    git(
        &repo.0,
        &["merge", "-q", "--no-ff", "-m", "merge topic", "topic"],
    );
    git(&repo.0, &["tag", "v1"]);
    (repo, data, state)
}

#[test]
fn history_lists_commits_with_graph_lanes_and_refs() {
    let (repo, _data, mut state) = merged_repo();
    open_panel(&mut state);
    state.scm_set_view(ScmView::History);
    wait_until(&mut state, "history", |s| {
        *s.scm_depth().history_load() == HistoryLoad::Ready
    });
    let commits = state.scm_depth().commits();
    assert_eq!(commits.len(), 4, "init, topic work, main work, merge");
    assert_eq!(commits[0].subject, "merge topic");
    assert_eq!(commits[0].parents.len(), 2);
    assert!(commits[0].graph.merge);
    assert!(
        commits[0]
            .refs
            .iter()
            .any(|r| r.kind == RefKind::Head && r.name == "main")
    );
    assert!(
        commits[0]
            .refs
            .iter()
            .any(|r| r.kind == RefKind::Tag && r.name == "v1")
    );
    assert!(
        commits
            .iter()
            .any(|c| c.refs.iter().any(|r| r.name == "topic"))
    );
    assert!(
        state.scm_depth().graph_columns() >= 2,
        "the branch gets a second lane"
    );
    let root = commits.last().map(|c| c.subject.as_str());
    assert_eq!(root, Some("init"));
    drop(repo);
}

#[test]
fn an_empty_repository_has_an_empty_history() {
    let repo = Dir::new("empty");
    let data = Dir::new("data");
    init_repo(&repo.0);
    let mut state = state_in(&repo.0, &data.0.join("state"));
    open_panel(&mut state);
    state.scm_set_view(ScmView::History);
    wait_until(&mut state, "history", |s| {
        *s.scm_depth().history_load() == HistoryLoad::Ready
    });
    assert!(state.scm_depth().commits().is_empty());
}

#[test]
fn history_pages_in_more_commits() {
    let (repo, _data, mut state) = seeded();
    let mut stream = String::new();
    for i in 0..130 {
        stream.push_str(&format!(
            "commit refs/heads/main\ncommitter T <t@lumen.test> {} +0000\ndata {}\nc{i}\n{}\n",
            1_700_000_000 + i,
            format!("c{i}").len(),
            if i == 0 {
                "from refs/heads/main^0\n"
            } else {
                ""
            }
        ));
    }
    let mut child = Command::new("git")
        .args(["fast-import", "--quiet", "--force"])
        .current_dir(&repo.0)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .expect("fast-import");
    {
        use std::io::Write as _;
        child
            .stdin
            .take()
            .expect("stdin")
            .write_all(stream.as_bytes())
            .expect("stream");
    }
    assert!(child.wait().expect("wait").success());
    git(&repo.0, &["reset", "-q", "--hard", "main"]);
    open_panel(&mut state);
    state.scm_set_view(ScmView::History);
    wait_until(&mut state, "history", |s| {
        s.scm_depth().commits().len() == 120
    });
    assert!(state.scm_depth().history_more());
    state.scm_history_more();
    wait_until(&mut state, "more", |s| s.scm_depth().commits().len() == 131);
    assert!(!state.scm_depth().history_more());
}

#[test]
fn commit_detail_lists_changed_files_and_opens_their_diff() {
    let (repo, _data, mut state) = seeded();
    write(&repo.0, "a.txt", "one\nTWO\nthree\n");
    write(&repo.0, "added.txt", "new\n");
    git(&repo.0, &["add", "-A"]);
    git(&repo.0, &["commit", "-q", "-m", "second\n\nbody line"]);
    open_panel(&mut state);
    state.scm_set_view(ScmView::History);
    wait_until(&mut state, "history", |s| {
        !s.scm_depth().commits().is_empty()
    });
    let id = state.scm_depth().commits()[0].id.clone();
    state.scm_select_commit(&id);
    wait_until(&mut state, "detail", |s| s.scm_depth().detail().is_some());
    let detail = state.scm_depth().detail().cloned().expect("detail");
    assert_eq!(detail.author, "Test");
    assert!(detail.message.contains("body line"));
    let names: Vec<&str> = detail.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(names, ["a.txt", "added.txt"]);
    assert_eq!(detail.files[0].counts, Some((1, 1)));
    state.scm_open_commit_file(0);
    wait_until(&mut state, "diff", |s| {
        s.diff().is_some_and(|d| {
            matches!(d.source, DiffSource::Commit(_)) && d.load == crate::git::DiffLoad::Ready
        })
    });
    let diff = state.diff().expect("diff");
    assert!(diff.lines.iter().any(|l| l.text.contains("TWO")));
    // The root commit has a diff too (everything is new).
    let root = state
        .scm_depth()
        .commits()
        .last()
        .map(|c| c.id.clone())
        .expect("root");
    state.scm_select_commit(&id);
    assert!(
        state.scm_depth().detail().is_none(),
        "a second click closes the detail"
    );
    state.scm_select_commit(&root);
    wait_until(&mut state, "root detail", |s| {
        s.scm_depth().detail().is_some()
    });
    assert_eq!(state.scm_depth().detail().map(|d| d.files.len()), Some(2));
}

#[test]
fn stash_push_apply_pop_and_drop() {
    let (repo, _data, mut state) = seeded();
    write(&repo.0, "a.txt", "changed\n");
    write(&repo.0, "loose.txt", "x\n");
    open_panel(&mut state);
    state.scm.filter.set_text("my stash");
    state.scm_stash_push();
    settle_all(&mut state);
    assert_eq!(
        super::count(&state, ScmArea::Changes) + super::count(&state, ScmArea::Untracked),
        0
    );
    state.scm_set_view(ScmView::Stashes);
    wait_until(&mut state, "stashes", |s| {
        !s.scm_depth().stashes().is_empty()
    });
    let stash = state.scm_depth().stashes()[0].clone();
    assert_eq!(stash.message, "my stash");
    assert_eq!(stash.branch, "main");
    state.scm_stash_apply(0);
    settle_all(&mut state);
    assert_eq!(super::count(&state, ScmArea::Changes), 1);
    assert_eq!(
        state.scm_depth().stashes().len(),
        1,
        "apply keeps the stash"
    );
    git(&repo.0, &["checkout", "-q", "--", "."]);
    git(&repo.0, &["clean", "-fdq"]);
    state.scm_stash_pop(0);
    settle_all(&mut state);
    wait_until(&mut state, "stash list", |s| {
        s.scm_depth().stashes().is_empty()
    });
    assert_eq!(super::count(&state, ScmArea::Untracked), 1);
    // Drop needs a second click.
    state.scm_stash_push();
    settle_all(&mut state);
    wait_until(&mut state, "stash list", |s| {
        s.scm_depth().stashes().len() == 1
    });
    state.scm_stash_request_drop(0);
    assert_eq!(
        state.scm_depth().confirm(),
        Some(&DepthConfirm::DropStash(0))
    );
    state.scm_depth_confirm();
    settle_all(&mut state);
    wait_until(&mut state, "stash list", |s| {
        s.scm_depth().stashes().is_empty()
    });
}

#[test]
fn stashing_a_clean_tree_says_so() {
    let (_repo, _data, mut state) = seeded();
    open_panel(&mut state);
    state.scm_stash_push();
    assert!(state.scm().notice().is_some());
    assert!(state.scm.ops.waiting.is_empty() && !state.scm.ops.running);
}

fn branch_names(state: &State) -> Vec<String> {
    state
        .scm_depth()
        .branches()
        .iter()
        .map(|b| b.name.clone())
        .collect()
}

#[test]
fn branches_create_rename_switch_and_delete() {
    let (repo, _data, mut state) = seeded();
    git(&repo.0, &["branch", "side"]);
    open_panel(&mut state);
    state.scm_set_view(ScmView::Branches);
    wait_until(&mut state, "branches", |s| {
        s.scm_depth().branches().len() == 2
    });
    assert_eq!(branch_names(&state)[0], "main", "the current branch leads");
    // Create.
    state.scm_branch_begin_create();
    state.scm.filter.set_text("feature/one");
    state.scm_branch_commit_edit();
    settle_all(&mut state);
    wait_until(&mut state, "created", |s| {
        branch_names(s).contains(&"feature/one".to_owned())
    });
    assert_eq!(
        git(&repo.0, &["branch", "--show-current"]).trim(),
        "feature/one"
    );
    // Rename.
    state.scm_branch_begin_rename("feature/one");
    state.scm.filter.set_text("feature/two");
    state.scm_branch_commit_edit();
    settle_all(&mut state);
    wait_until(&mut state, "renamed", |s| {
        branch_names(s).contains(&"feature/two".to_owned())
    });
    assert!(!branch_names(&state).contains(&"feature/one".to_owned()));
    // Switch back and delete.
    state.scm_branch_checkout("main");
    settle_all(&mut state);
    wait_until(&mut state, "switched", |s| {
        s.scm_depth()
            .branches()
            .first()
            .is_some_and(|b| b.name == "main")
    });
    state.scm_branch_request_delete("feature/two");
    assert!(matches!(
        state.scm_depth().confirm(),
        Some(DepthConfirm::DeleteBranch { force: false, .. })
    ));
    state.scm_depth_confirm();
    settle_all(&mut state);
    wait_until(&mut state, "deleted", |s| {
        !branch_names(s).contains(&"feature/two".to_owned())
    });
}

#[test]
fn deleting_an_unmerged_branch_asks_for_force() {
    let (repo, _data, mut state) = seeded();
    git(&repo.0, &["checkout", "-q", "-b", "wip"]);
    commit_file(&repo.0, "w.txt", "w\n", "wip");
    git(&repo.0, &["checkout", "-q", "main"]);
    open_panel(&mut state);
    state.scm_set_view(ScmView::Branches);
    wait_until(&mut state, "branches", |s| {
        s.scm_depth().branches().len() == 2
    });
    state.scm_branch_request_delete("wip");
    state.scm_depth_confirm();
    settle_all(&mut state);
    assert_eq!(
        state.scm_depth().confirm(),
        Some(&DepthConfirm::DeleteBranch {
            name: "wip".into(),
            force: true
        })
    );
    state.scm_depth_confirm();
    settle_all(&mut state);
    wait_until(&mut state, "deleted", |s| {
        s.scm_depth().branches().len() == 1
    });
}

#[test]
fn branch_names_are_validated_and_the_current_one_stays() {
    let (_repo, _data, mut state) = seeded();
    open_panel(&mut state);
    state.scm_set_view(ScmView::Branches);
    wait_until(&mut state, "branches", |s| {
        !s.scm_depth().branches().is_empty()
    });
    state.scm_branch_begin_create();
    for bad in ["", "has space", "-x", "a..b", "end.", "a~b", "x.lock"] {
        state.scm.filter.set_text(bad);
        state.scm_branch_commit_edit();
        assert!(
            state.scm_depth().branch_edit().is_some(),
            "{bad:?} must keep the edit open"
        );
        assert!(state.scm.ops.waiting.is_empty() && !state.scm.ops.running);
    }
    state.scm.filter.set_text("main");
    state.scm_branch_commit_edit();
    assert!(
        state.scm_depth().branch_edit().is_some(),
        "an existing name is refused"
    );
    state.scm_branch_request_delete("main");
    assert!(state.scm_depth().confirm().is_none());
}

#[test]
fn undo_last_commit_stages_its_changes_and_restores_the_message() {
    let (repo, _data, mut state) = seeded();
    commit_file(&repo.0, "b.txt", "b\n", "add b\n\nlong body");
    open_panel(&mut state);
    state.scm_request_undo_commit();
    assert_eq!(state.scm_depth().confirm(), Some(&DepthConfirm::UndoCommit));
    state.scm_depth_confirm();
    settle_all(&mut state);
    assert_eq!(super::count(&state, ScmArea::Staged), 1);
    assert!(state.scm.message.text().starts_with("add b"));
    assert!(state.scm.message.text().contains("long body"));
    assert!(!state.scm.amending);
    assert_eq!(git(&repo.0, &["log", "--format=%s"]).trim(), "init");
}

#[test]
fn undoing_the_only_commit_leaves_an_unborn_branch() {
    let repo = Dir::new("root");
    let data = Dir::new("data");
    init_repo(&repo.0);
    commit_file(&repo.0, "a.txt", "a\n", "only");
    let mut state = state_in(&repo.0, &data.0.join("state"));
    open_panel(&mut state);
    state.scm_request_undo_commit();
    state.scm_depth_confirm();
    settle_all(&mut state);
    assert_eq!(super::count(&state, ScmArea::Staged), 1);
    assert_eq!(state.scm.message.text().trim(), "only");
}

#[test]
fn bulk_selection_stages_unstages_and_discards_with_confirmation() {
    let (repo, _data, mut state) = seeded();
    write(&repo.0, "a.txt", "changed\n");
    write(&repo.0, "dir/b.txt", "changed\n");
    write(&repo.0, "u1.txt", "u\n");
    write(&repo.0, "u2.txt", "u\n");
    open_panel(&mut state);
    state.scm_select_toggle(ScmArea::Changes, "a.txt");
    state.scm_select_toggle(ScmArea::Untracked, "u1.txt");
    assert_eq!(state.scm_depth().selection_len(), 2);
    state.scm_select_toggle(ScmArea::Untracked, "u1.txt");
    assert_eq!(state.scm_depth().selection_len(), 1);
    // Shift-click extends from the anchor across the listed rows.
    state.scm_select_toggle(ScmArea::Untracked, "u1.txt");
    state.scm_select_range(ScmArea::Untracked, "u2.txt");
    assert!(state.scm_is_selected(ScmArea::Untracked, "u2.txt"));
    state.scm_bulk_stage();
    settle_all(&mut state);
    assert_eq!(super::count(&state, ScmArea::Staged), 3);
    assert_eq!(
        state.scm_depth().selection_len(),
        0,
        "the selection clears after the action"
    );
    // Unstage two of the three.
    state.scm_select_toggle(ScmArea::Staged, "u1.txt");
    state.scm_select_toggle(ScmArea::Staged, "u2.txt");
    state.scm_bulk_unstage();
    settle_all(&mut state);
    assert_eq!(super::count(&state, ScmArea::Staged), 1);
    // Discard needs a second click and removes only selected files.
    state.scm_select_toggle(ScmArea::Changes, "dir/b.txt");
    state.scm_select_toggle(ScmArea::Untracked, "u1.txt");
    state.scm_bulk_request_discard();
    assert_eq!(
        state.scm_depth().confirm(),
        Some(&DepthConfirm::DiscardSelection)
    );
    assert!(
        repo.0.join("u1.txt").exists(),
        "nothing is deleted before the confirmation"
    );
    state.scm_depth_confirm();
    settle_all(&mut state);
    assert!(!repo.0.join("u1.txt").exists());
    assert!(repo.0.join("u2.txt").exists());
    assert_eq!(
        std::fs::read_to_string(repo.0.join("dir/b.txt")).unwrap_or_default(),
        "bee\n"
    );
}

#[test]
fn selection_drops_files_that_left_the_list() {
    let (repo, _data, mut state) = seeded();
    write(&repo.0, "a.txt", "changed\n");
    open_panel(&mut state);
    state.scm_select_toggle(ScmArea::Changes, "a.txt");
    git(&repo.0, &["checkout", "-q", "--", "a.txt"]);
    state.scm_refresh_now();
    wait_until(&mut state, "read", |s| s.scm_depth().selection_len() == 0);
}

#[test]
fn a_rejected_push_offers_pull_and_force_with_lease() {
    let (repo, _data, mut state) = seeded();
    let remote = Dir::new("remote");
    git(&remote.0, &["init", "-q", "--bare", "-b", "main"]);
    let url = remote.0.to_string_lossy().into_owned();
    git(&repo.0, &["remote", "add", "origin", &url]);
    git(&repo.0, &["push", "-q", "-u", "origin", "main"]);
    // Another clone pushes first.
    let other = Dir::new("other");
    Command::new("git")
        .args(["clone", "-q", &url, "."])
        .current_dir(&other.0)
        .output()
        .expect("clone");
    git(&other.0, &["config", "user.email", "o@lumen.test"]);
    git(&other.0, &["config", "user.name", "Other"]);
    git(&other.0, &["config", "commit.gpgsign", "false"]);
    commit_file(&other.0, "o.txt", "o\n", "other work");
    git(&other.0, &["push", "-q"]);
    commit_file(&repo.0, "m.txt", "m\n", "my work");
    open_panel(&mut state);
    state.scm_push(false);
    settle_all(&mut state);
    let recovery = state
        .scm_depth()
        .recovery()
        .cloned()
        .expect("recovery after the rejected push");
    assert_eq!(recovery.kind, FailureKind::Diverged);
    assert_eq!(recovery.actions[0], RecoveryAction::Pull);
    assert!(recovery.actions.contains(&RecoveryAction::FixWithAi));
    assert!(state.recovery_prompt(&recovery).contains("Git said:"));
    // Pull, then the push goes through and the notice is gone.
    state.scm_recover(RecoveryAction::Pull);
    settle_all(&mut state);
    assert!(state.scm_depth().recovery().is_none());
    state.scm_push(false);
    settle_all(&mut state);
    assert!(state.scm_depth().recovery().is_none());
    let remote_log = git(&remote.0, &["log", "--format=%s", "main"]);
    assert!(remote_log.contains("my work") && remote_log.contains("other work"));
}

#[test]
fn a_conflicting_merge_can_be_aborted_from_the_panel() {
    let (repo, _data, mut state) = seeded();
    git(&repo.0, &["checkout", "-q", "-b", "other"]);
    commit_file(&repo.0, "a.txt", "other\n", "other edit");
    git(&repo.0, &["checkout", "-q", "main"]);
    commit_file(&repo.0, "a.txt", "main\n", "main edit");
    let merged = Command::new("git")
        .args(["merge", "other"])
        .current_dir(&repo.0)
        .output()
        .expect("merge");
    assert!(!merged.status.success());
    open_panel(&mut state);
    assert_eq!(
        state.scm_operation(),
        Some(crate::git::OperationKind::Merge)
    );
    state.scm_operation_step(crate::git::OperationStep::Continue);
    assert!(
        state.scm.ops.waiting.is_empty() && !state.scm.ops.running,
        "conflicts block continue"
    );
    state.scm_operation_step(crate::git::OperationStep::Abort);
    settle_all(&mut state);
    assert_eq!(state.scm_operation(), None);
    assert_eq!(
        std::fs::read_to_string(repo.0.join("a.txt")).unwrap_or_default(),
        "main\n"
    );
}

#[test]
fn rebase_onto_the_base_replays_the_branch_and_a_stop_can_be_aborted() {
    let (repo, _data, mut state) = seeded();
    git(&repo.0, &["checkout", "-q", "-b", "topic"]);
    commit_file(&repo.0, "t.txt", "t\n", "topic");
    git(&repo.0, &["checkout", "-q", "main"]);
    commit_file(&repo.0, "m.txt", "m\n", "main moves");
    git(&repo.0, &["checkout", "-q", "topic"]);
    open_panel(&mut state);
    state.scm_rebase_onto_base();
    settle_all(&mut state);
    let log = git(&repo.0, &["log", "--format=%s"]);
    assert_eq!(
        log.lines().collect::<Vec<_>>(),
        ["topic", "main moves", "init"]
    );

    // A conflicting rebase stops; abort restores the branch.
    git(&repo.0, &["checkout", "-q", "main"]);
    commit_file(&repo.0, "t.txt", "main version\n", "main takes t");
    git(&repo.0, &["checkout", "-q", "topic"]);
    state.scm_refresh_now();
    settle_all(&mut state);
    state.scm_rebase_onto_base();
    settle_all(&mut state);
    assert_eq!(
        state.scm_operation(),
        Some(crate::git::OperationKind::Rebase)
    );
    state.scm_operation_step(crate::git::OperationStep::Abort);
    settle_all(&mut state);
    assert_eq!(state.scm_operation(), None);
    assert_eq!(git(&repo.0, &["log", "-1", "--format=%s"]).trim(), "topic");
}

#[test]
fn pull_request_dialog_generates_a_description_from_the_branch() {
    let (repo, _data, mut state) = seeded();
    git(&repo.0, &["checkout", "-q", "-b", "feat/search-box"]);
    commit_file(&repo.0, "s.txt", "s\n", "Add search box");
    commit_file(&repo.0, "s2.txt", "s\n", "Wire the search box");
    open_panel(&mut state);
    state.scm_pr_open();
    wait_until(&mut state, "facts", |s| {
        s.scm_depth().pr().is_some_and(|d| d.generated)
    });
    let dialog = state.scm_depth().pr().cloned().expect("dialog");
    assert_eq!(dialog.base, "main");
    assert_eq!(dialog.title, "Feat search box");
    assert_eq!(dialog.commits.len(), 2);
    assert!(
        state
            .scm
            .note
            .text()
            .contains("- Add search box\n- Wire the search box")
    );
    assert!(state.scm.note.text().contains("`s.txt`"));
    assert_eq!(state.scm.filter.text(), "Feat search box");
    // Reviewers share the single-line field.
    state.scm_pr_focus(PrField::Reviewers);
    assert_eq!(state.scm.filter.text(), "");
    state.scm.filter.set_text("alice, bob");
    state.scm_pr_focus(PrField::Title);
    assert_eq!(state.scm.filter.text(), "Feat search box");
    state.scm_pr_toggle_draft();
    assert!(state.scm_depth().pr().is_some_and(|d| d.draft));
    // An empty title blocks creating.
    state.scm.filter.set_text("");
    assert_eq!(state.scm_pr_blocker(), Some("git.pr.title_empty"));
    state.scm_pr_cancel();
    assert!(state.scm_depth().pr().is_none());
    assert_eq!(state.scm.filter.text(), "");
    let _ = ScmField::Filter;
}

#[test]
fn a_detached_head_cannot_open_the_dialog() {
    let (repo, _data, mut state) = seeded();
    git(&repo.0, &["checkout", "-q", "--detach"]);
    open_panel(&mut state);
    state.scm_pr_open();
    assert!(state.scm_depth().pr().is_none());
}
