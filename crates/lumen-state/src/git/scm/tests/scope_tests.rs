//! The change scope of the Changes list against real repositories: uncommitted only, the last
//! commit, a picked commit and a range, each with the diff source its files open.

use std::path::Path;

use super::{git, open_panel, seeded, settle, wait_until, write};
use crate::State;
use crate::git::scm::{ChangeScope, ScmRow};
use lumen_git::diff::DiffSource;
use lumen_git::scm::ScmArea;
use lumen_git::scm::history::{HistoryLoad, ScmView};

fn commit_file(dir: &Path, name: &str, text: &str, message: &str) {
    write(dir, name, text);
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", message]);
}

fn scope_ready(state: &State) -> bool {
    state
        .scm_scope_files()
        .is_some_and(|files| files.load == HistoryLoad::Ready)
}

fn listed(state: &State) -> Vec<String> {
    state
        .scm_rows()
        .iter()
        .filter_map(|row| match row {
            ScmRow::Entry { entry, .. } => Some(entry.path.clone()),
            _ => None,
        })
        .collect()
}

fn areas(state: &State) -> Vec<ScmArea> {
    state
        .scm_rows()
        .iter()
        .filter_map(|row| match row {
            ScmRow::Section { area, .. } => Some(*area),
            _ => None,
        })
        .collect()
}

#[test]
fn scopes_narrow_the_list_and_pick_the_diff_source() {
    let (repo, _data, mut state) = seeded();
    commit_file(&repo.0, "one.txt", "1\n", "add one");
    commit_file(&repo.0, "two.txt", "2\n", "add two");
    commit_file(&repo.0, "three.txt", "3\nmore\n", "add three");
    write(&repo.0, "work.txt", "wip\n");
    open_panel(&mut state);
    settle(&mut state);
    assert_eq!(state.scm_scope(), &ChangeScope::All);
    assert!(areas(&state).contains(&ScmArea::Untracked));

    state.scm_set_scope(ChangeScope::Uncommitted);
    assert_eq!(listed(&state), ["work.txt"]);
    assert!(!areas(&state).contains(&ScmArea::Branch));
    assert_eq!(state.scm_scope_summary().map(|s| s.0), Some(1));

    state.scm_set_scope(ChangeScope::LastCommit);
    wait_until(&mut state, "last commit", scope_ready);
    assert_eq!(listed(&state), ["three.txt"]);
    assert_eq!(areas(&state), [ScmArea::Branch]);
    assert_eq!(
        state.scm_scope_summary(),
        Some((1, Some((2, 0)))),
        "counts of the commit"
    );
    let entry = state.scm_branch_entries()[0].clone();
    state.scm_open_entry(&entry);
    wait_until(&mut state, "diff", |s| {
        s.diff().is_some_and(|d| {
            d.source == DiffSource::Commit("HEAD".to_owned())
                && d.load == lumen_git::diff::DiffLoad::Ready
        })
    });
    assert!(
        state
            .diff()
            .expect("diff")
            .lines
            .iter()
            .any(|l| l.text.contains("more"))
    );
}

#[test]
fn last_turn_lists_its_files_and_a_viewed_mark_drops_when_the_file_changes() {
    let (repo, _data, mut state) = seeded();
    open_panel(&mut state);
    state.new_session();
    let session = state.active_session().expect("session").id.clone();
    let cwd = state.ws.cwd.clone();
    state.chat.checkpoints.begin_turn(&session, 0, &cwd);
    state.chat.checkpoints.record_change(
        &session,
        lumen_provider::FileChange {
            path: "turn.txt".into(),
            before: Some(b"old\n".to_vec()).into(),
            after: Some(b"new\n".to_vec()).into(),
            added: 1,
            removed: 1,
            executable: false,
        },
    );
    state.chat.checkpoints.commit_turn(&session);
    write(&repo.0, "turn.txt", "new\n");
    settle(&mut state);
    state.scm_set_scope(ChangeScope::LastTurn);
    assert_eq!(listed(&state), ["turn.txt"]);
    assert_eq!(areas(&state), [ScmArea::Branch]);
    let entry = state.scm_branch_entries()[0].clone();
    state.scm_toggle_viewed(entry.area, &entry.path);
    assert!(state.scm_is_viewed(&entry));
    assert!(!state.scm_prune_viewed());
    write(&repo.0, "turn.txt", "changed again\n");
    assert!(state.scm_prune_viewed());
    assert!(!state.scm_is_viewed(&entry));
    state.scm_open_entry(&entry);
    wait_until(&mut state, "turn diff", |s| {
        s.diff().is_some_and(|d| {
            matches!(d.source, DiffSource::Turn(_)) && d.load == lumen_git::diff::DiffLoad::Ready
        })
    });
    let lines = &state.diff().expect("diff").lines;
    assert!(lines.iter().any(|line| line.text == "old"), "{lines:?}");
}

#[test]
fn a_range_of_commits_lists_their_combined_files() {
    let (repo, _data, mut state) = seeded();
    commit_file(&repo.0, "one.txt", "1\n", "add one");
    commit_file(&repo.0, "two.txt", "2\n", "add two");
    commit_file(&repo.0, "three.txt", "3\n", "add three");
    open_panel(&mut state);
    state.scm_set_view(ScmView::History);
    wait_until(&mut state, "history", |s| {
        s.scm_depth().commits().len() >= 4
    });
    let ids: Vec<String> = state
        .scm_depth()
        .commits()
        .iter()
        .map(|c| c.id.clone())
        .collect();
    // newest first: three, two, one, seed
    state.scm_set_view(ScmView::Changes);
    state.scm_scope_pick_commit(&ids[2], false);
    wait_until(&mut state, "commit", scope_ready);
    assert_eq!(listed(&state), ["one.txt"]);
    state.scm_scope_pick_commit(&ids[0], true);
    assert_eq!(
        state.scm_scope(),
        &ChangeScope::Range {
            from: ids[2].clone(),
            to: ids[0].clone()
        }
    );
    wait_until(&mut state, "range", scope_ready);
    let mut names = listed(&state);
    names.sort();
    assert_eq!(names, ["one.txt", "three.txt", "two.txt"]);
    let entry = state.scm_branch_entries()[1].clone();
    state.scm_open_entry(&entry);
    wait_until(&mut state, "range diff", |s| {
        s.diff().is_some_and(|d| {
            matches!(d.source, DiffSource::Range { .. })
                && d.load == lumen_git::diff::DiffLoad::Ready
        })
    });
    // Back to everything: the sections return and the commit scope's files are gone.
    state.scm_set_scope(ChangeScope::All);
    assert!(state.scm_scope_files().is_none());
}

#[test]
fn a_range_starting_at_the_root_commit_compares_with_the_empty_tree() {
    let (repo, _data, mut state) = seeded();
    commit_file(&repo.0, "one.txt", "1\n", "add one");
    open_panel(&mut state);
    state.scm_set_view(ScmView::History);
    wait_until(&mut state, "history", |s| {
        s.scm_depth().commits().len() >= 2
    });
    let ids: Vec<String> = state
        .scm_depth()
        .commits()
        .iter()
        .map(|c| c.id.clone())
        .collect();
    state.scm_set_scope(ChangeScope::Range {
        from: ids[1].clone(),
        to: ids[0].clone(),
    });
    wait_until(&mut state, "range", scope_ready);
    assert!(listed(&state).contains(&"one.txt".to_owned()));
    assert!(listed(&state).contains(&"a.txt".to_owned()));
}
