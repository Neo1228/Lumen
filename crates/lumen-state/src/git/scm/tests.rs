//! The panel against real repositories in temporary directories: reads, staging, hunks, commit,
//! remote commands and review notes. Waits tick the state until a condition holds; none sleep a
//! fixed time.

use lumen_common::testutil::{git, init_repo};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::{InspectorTab, ScmField, ScmLoad};
use crate::State;
use crate::git::scm::ScmConfirm;
use lumen_git::diff::{DiffLoad, DiffSource};
use lumen_git::scm::ScmArea;
use lumen_input::KeyInput;

struct Dir(PathBuf);

impl Dir {
    fn new(tag: &str) -> Self {
        Self::in_root(tag, std::env::temp_dir())
    }

    /// A temporary directory outside every enclosing repository, even when `TMPDIR` is inside one.
    fn plain(tag: &str) -> Self {
        let root = [
            std::env::temp_dir(),
            PathBuf::from("/tmp"),
            PathBuf::from("/var/tmp"),
        ]
        .into_iter()
        .find(|root| {
            let root = lumen_common::paths::canonicalize(root).unwrap_or_else(|_| root.clone());
            !root.ancestors().any(|dir| dir.join(".git").exists())
        })
        .unwrap_or_else(std::env::temp_dir);
        Self::in_root(tag, root)
    }

    fn in_root(tag: &str, root: PathBuf) -> Self {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = root.join(format!(
            "lumen-scm-test-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        Self(lumen_common::paths::canonicalize(&dir).unwrap_or(dir))
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write(dir: &Path, name: &str, text: &str) {
    if let Some(parent) = dir.join(name).parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(dir.join(name), text).unwrap_or_else(|e| panic!("write {name}: {e}"));
}

fn state_in(dir: &Path, data: &Path) -> State {
    let mut state = State::new_with_data_dir(data.to_path_buf());
    state.ws.cwd = dir.to_path_buf();
    state.ws.shell_timeout = Duration::from_secs(300);
    // The panel tests drive dozens of actions each; with immediate saves every action fsyncs the
    // store, and 45 tests doing that at once starves the git subprocesses. The panel reads git
    // directly, and `State::drop` flushes whatever was deferred.
    state.store.save_debounce = Duration::from_secs(60);
    state
}

/// Tick until `done` holds; a hang fails the test instead of passing silently.
fn wait_until(state: &mut State, what: &str, mut done: impl FnMut(&State) -> bool) {
    let end = Instant::now() + Duration::from_secs(240);
    // With no command and no read left, what is awaited will not arrive: report what git said.
    let mut idle_since = None;
    loop {
        state.tick();
        if done(state) {
            return;
        }
        if idle(state) && state.scm.depth.jobs.is_empty() {
            if let ScmLoad::Failed(said) = &state.scm.load {
                panic!("waiting for {what}, but the repository read failed: {said}");
            }
            let since = *idle_since.get_or_insert_with(Instant::now);
            assert!(
                since.elapsed() < Duration::from_secs(30),
                "nothing left to run while waiting for {what}: status {:?}, notice {:?}",
                state.status,
                state.scm.notice
            );
        } else {
            idle_since = None;
        }
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn idle(state: &State) -> bool {
    state.scm.refresh.is_none()
        && !state.scm.ops.running
        && state.scm.ops.waiting.is_empty()
        && state.host.tasks.is_empty()
}

/// Finish every command and read the repository once more.
fn settle(state: &mut State) {
    wait_until(state, "commands to finish", idle);
    state.scm_refresh_now();
    wait_until(state, "the repository read", idle);
}

fn open_panel(state: &mut State) {
    state.set_inspector_tab(InspectorTab::SourceControl);
    settle(state);
}

fn count(state: &State, area: ScmArea) -> usize {
    state.scm_snapshot().map_or(0, |s| s.count(area))
}

fn seeded() -> (Dir, Dir, State) {
    let repo = Dir::new("repo");
    let data = Dir::new("data");
    init_repo(&repo.0);
    write(&repo.0, "a.txt", "one\ntwo\nthree\n");
    write(&repo.0, "dir/b.txt", "bee\n");
    git(&repo.0, &["add", "-A"]);
    git(&repo.0, &["commit", "-q", "-m", "init"]);
    let state = state_in(&repo.0, &data.0.join("state"));
    (repo, data, state)
}

#[test]
fn panel_groups_changes_into_sections() {
    let (repo, _data, mut state) = seeded();
    write(&repo.0, "a.txt", "one\nTWO\nthree\n");
    write(&repo.0, "staged.txt", "new\n");
    git(&repo.0, &["add", "staged.txt"]);
    write(&repo.0, "loose.txt", "x\n");
    open_panel(&mut state);
    assert_eq!(state.scm.load, ScmLoad::Ready);
    assert_eq!(count(&state, ScmArea::Staged), 1);
    assert_eq!(count(&state, ScmArea::Changes), 1);
    assert_eq!(count(&state, ScmArea::Untracked), 1);
    let snapshot = state.scm_snapshot().cloned().unwrap_or_default();
    assert_eq!(snapshot.branch.as_deref(), Some("main"));
    let changed = snapshot.entries.iter().find(|e| e.area == ScmArea::Changes);
    assert_eq!(changed.and_then(|e| e.counts), Some((1, 1)));
    // Sections come with their files, in the order the panel lists them.
    let rows = state.scm_rows();
    assert!(matches!(
        rows[0],
        super::ScmRow::Section {
            area: ScmArea::Changes,
            ..
        }
    ));
    state.settings_set_source_control_group_order("staged-first");
    assert!(matches!(
        state.scm_rows()[0],
        super::ScmRow::Section {
            area: ScmArea::Staged,
            ..
        }
    ));
}

#[test]
fn a_workspace_subdirectory_reads_the_whole_repository() {
    let (repo, _data, mut state) = seeded();
    write(&repo.0, "dir/b.txt", "changed\n");
    state.ws.cwd = repo.0.join("dir");
    open_panel(&mut state);
    assert_eq!(count(&state, ScmArea::Changes), 1);
    state.scm_stage("dir/b.txt");
    settle(&mut state);
    assert_eq!(count(&state, ScmArea::Staged), 1);
}

#[test]
fn outside_a_repository_the_panel_says_so() {
    // Must be a directory no enclosing repository contains, even when TMPDIR is inside one.
    let dir = Dir::plain("plain");
    let data = Dir::new("data");
    let mut state = state_in(&dir.0, &data.0.join("state"));
    open_panel(&mut state);
    assert_eq!(state.scm.load, ScmLoad::NotRepo);
    assert!(state.scm_snapshot().is_none());
}

#[test]
fn stage_unstage_and_discard_with_confirmation() {
    let (repo, _data, mut state) = seeded();
    write(&repo.0, "a.txt", "changed\n");
    write(&repo.0, "new file.txt", "fresh\n");
    open_panel(&mut state);
    state.scm_stage("a.txt");
    settle(&mut state);
    assert_eq!(
        (
            count(&state, ScmArea::Staged),
            count(&state, ScmArea::Changes)
        ),
        (1, 0)
    );
    state.scm_unstage("a.txt", None);
    settle(&mut state);
    assert_eq!(
        (
            count(&state, ScmArea::Staged),
            count(&state, ScmArea::Changes)
        ),
        (0, 1)
    );
    // Nothing is lost until the second click.
    state.scm_request_discard(ScmArea::Changes, "a.txt");
    assert!(matches!(
        state.scm.confirm,
        Some(ScmConfirm::Discard { .. })
    ));
    assert_eq!(
        fs::read_to_string(repo.0.join("a.txt")).unwrap_or_default(),
        "changed\n"
    );
    state.scm_cancel_confirm();
    settle(&mut state);
    assert_eq!(
        fs::read_to_string(repo.0.join("a.txt")).unwrap_or_default(),
        "changed\n"
    );
    state.scm_request_discard(ScmArea::Changes, "a.txt");
    state.scm_confirm();
    settle(&mut state);
    assert_eq!(
        fs::read_to_string(repo.0.join("a.txt")).unwrap_or_default(),
        "one\ntwo\nthree\n"
    );
    // Discarding an untracked file deletes it, behind the same confirmation.
    state.scm_request_discard_area(ScmArea::Untracked);
    state.scm_confirm();
    settle(&mut state);
    assert!(!repo.0.join("new file.txt").exists());
    assert_eq!(count(&state, ScmArea::Untracked), 0);
}

#[test]
fn stage_all_unstage_all_and_the_first_commit() {
    let repo = Dir::new("fresh");
    let data = Dir::new("data");
    init_repo(&repo.0);
    write(&repo.0, "x.txt", "x\n");
    write(&repo.0, "y.txt", "y\n");
    let mut state = state_in(&repo.0, &data.0.join("state"));
    open_panel(&mut state);
    assert_eq!(state.scm_primary().label, "Stage All");
    state.scm_primary_press();
    settle(&mut state);
    assert_eq!(count(&state, ScmArea::Staged), 2);
    // Before the first commit there is no HEAD: unstaging still works.
    state.scm_unstage_all();
    settle(&mut state);
    assert_eq!(
        (
            count(&state, ScmArea::Staged),
            count(&state, ScmArea::Untracked)
        ),
        (0, 2)
    );
    state.scm_stage_all_changes();
    settle(&mut state);
    assert!(
        state.scm_primary().disabled,
        "an empty message blocks the commit"
    );
    assert_eq!(state.scm_commit_blocker(), Some("Enter a commit message"));
    state.scm_focus_field(ScmField::Message);
    state.handle_key(KeyInput::Text("first commit".to_owned()));
    assert!(!state.scm_primary().disabled);
    state.scm_primary_press();
    settle(&mut state);
    assert_eq!(
        git(&repo.0, &["log", "-1", "--format=%s"]).trim(),
        "first commit"
    );
    assert!(state.scm.message.is_empty(), "a commit empties the box");
    assert!(state.scm_snapshot().is_some_and(|s| s.entries.is_empty()));
}

#[test]
fn amend_loads_the_last_message_and_rewrites_the_commit() {
    let (repo, _data, mut state) = seeded();
    write(&repo.0, "a.txt", "amended\n");
    git(&repo.0, &["add", "a.txt"]);
    open_panel(&mut state);
    state.scm_toggle_amend();
    wait_until(&mut state, "the message", |s| s.scm.amending);
    settle(&mut state);
    assert_eq!(state.scm.message.text(), "init");
    assert_eq!(state.scm_primary().label, "Amend");
    state.scm.message.set_text("reworded");
    state.scm_commit();
    settle(&mut state);
    assert_eq!(git(&repo.0, &["rev-list", "--count", "HEAD"]).trim(), "1");
    assert_eq!(
        git(&repo.0, &["log", "-1", "--format=%s"]).trim(),
        "reworded"
    );
    assert_eq!(git(&repo.0, &["show", "HEAD:a.txt"]), "amended\n");
}

#[test]
fn a_failed_commit_reports_what_git_said() {
    let (repo, _data, mut state) = seeded();
    write(&repo.0, "a.txt", "changed\n");
    git(&repo.0, &["add", "a.txt"]);
    // A hook that refuses: the panel must show its output, not pretend the commit happened.
    write(
        &repo.0.join(".git/hooks"),
        "pre-commit",
        "#!/bin/sh\necho 'lint says no' >&2\nexit 1\n",
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let hook = repo.0.join(".git/hooks/pre-commit");
        let _ = fs::set_permissions(&hook, fs::Permissions::from_mode(0o755));
    }
    open_panel(&mut state);
    state.scm.message.set_text("will fail");
    state.scm_commit();
    // Wait for the failure itself, not the quiet refresh that follows: a loaded machine can take
    // longer than the status-line lifetime to finish the refresh, and the status would age out.
    wait_until(&mut state, "commit failure", |s| {
        s.status().contains("Commit failed")
    });
    let notice = state.scm.notice.clone();
    assert!(
        notice
            .as_ref()
            .is_some_and(|n| n.kind == super::NoticeKind::Error && n.text.contains("lint says no"))
    );
    assert!(state.status().contains("Commit failed"));
    assert_eq!(count(&state, ScmArea::Staged), 1, "the file stays staged");
    assert_eq!(state.scm.message.text(), "will fail", "the message is kept");
    settle(&mut state);
}

#[test]
fn hunks_stage_unstage_and_discard_one_at_a_time() {
    let (repo, _data, mut state) = seeded();
    let body: String = (1..=40).map(|n| format!("line {n}\n")).collect();
    write(&repo.0, "big.txt", &body);
    git(&repo.0, &["add", "big.txt"]);
    git(&repo.0, &["commit", "-q", "-m", "big"]);
    let edited = body
        .replace("line 2\n", "LINE 2\n")
        .replace("line 38\n", "LINE 38\n");
    write(&repo.0, "big.txt", &edited);
    open_panel(&mut state);
    let entry = state
        .scm_snapshot()
        .and_then(|s| s.entries.iter().find(|e| e.path == "big.txt").cloned());
    let entry = entry.unwrap_or_else(|| panic!("big.txt is listed"));
    state.scm_open_entry(&entry);
    wait_until(&mut state, "the diff", |s| {
        s.diff().is_some_and(|d| d.load == DiffLoad::Ready)
    });
    assert_eq!(state.diff().map(|d| d.hunks.len()), Some(2));
    // Stage the first hunk only.
    state.diff_stage_hunk(0);
    settle(&mut state);
    let cached = git(&repo.0, &["diff", "--cached", "-U0"]);
    assert!(
        cached.contains("+LINE 2") && !cached.contains("LINE 38"),
        "{cached}"
    );
    assert_eq!(
        (
            count(&state, ScmArea::Staged),
            count(&state, ScmArea::Changes)
        ),
        (1, 1)
    );
    // The open diff followed: one hunk is left in the working tree diff.
    wait_until(&mut state, "the diff to reload", |s| {
        s.diff().is_some_and(|d| d.hunks.len() == 1)
    });
    // Unstage it again from the staged diff.
    let staged = crate::ScmEntry {
        area: ScmArea::Staged,
        ..entry.clone()
    };
    state.scm_open_entry(&staged);
    wait_until(&mut state, "the staged diff", |s| {
        s.diff()
            .is_some_and(|d| d.source == DiffSource::Staged && d.load == DiffLoad::Ready)
    });
    state.diff_unstage_hunk(0);
    settle(&mut state);
    assert!(git(&repo.0, &["diff", "--cached"]).is_empty());
    // Discard the second hunk after the confirmation.
    state.scm_open_entry(&entry);
    wait_until(&mut state, "the diff again", |s| {
        s.diff().is_some_and(|d| d.hunks.len() == 2)
    });
    state.diff_request_discard_hunk(1);
    assert!(matches!(
        state.scm.confirm,
        Some(ScmConfirm::DiscardHunk { hunk: 1 })
    ));
    state.scm_confirm();
    settle(&mut state);
    let now = fs::read_to_string(repo.0.join("big.txt")).unwrap_or_default();
    assert!(now.contains("LINE 2") && now.contains("line 38") && !now.contains("LINE 38"));
}

#[test]
fn untracked_and_branch_diffs_open() {
    let (repo, _data, mut state) = seeded();
    write(&repo.0, "u.txt", "alpha\nbeta\n");
    git(&repo.0, &["checkout", "-q", "-b", "feature"]);
    write(&repo.0, "f.txt", "feature\n");
    git(&repo.0, &["add", "f.txt"]);
    git(&repo.0, &["commit", "-q", "-m", "feat"]);
    open_panel(&mut state);
    let untracked = state.scm_snapshot().and_then(|s| {
        s.entries
            .iter()
            .find(|e| e.area == ScmArea::Untracked)
            .cloned()
    });
    state.scm_open_entry(&untracked.unwrap_or_else(|| panic!("u.txt is untracked")));
    wait_until(&mut state, "the untracked diff", |s| {
        s.diff().is_some_and(|d| d.load == DiffLoad::Ready)
    });
    assert_eq!(state.diff().map(|d| d.lines.len()), Some(2));
    // `main` is the default base: the branch's own commit is listed against it.
    assert_eq!(state.scm_base(), Some("main"));
    let compare = state.scm.compare.clone().unwrap_or_default();
    assert_eq!((compare.ahead, compare.behind), (1, 0));
    assert_eq!(compare.entries.len(), 1);
    state.scm_open_entry(&compare.entries[0]);
    wait_until(&mut state, "the branch diff", |s| {
        s.diff()
            .is_some_and(|d| matches!(d.source, DiffSource::Branch(_)) && d.load == DiffLoad::Ready)
    });
    assert_eq!(state.diff().map(|d| d.lines.len()), Some(1));
}

#[test]
fn detached_head_is_flagged() {
    let (repo, _data, mut state) = seeded();
    git(&repo.0, &["checkout", "-q", "--detach"]);
    open_panel(&mut state);
    let snapshot = state.scm_snapshot().cloned().unwrap_or_default();
    assert!(snapshot.detached && snapshot.branch.is_none());
    assert_eq!(snapshot.head.len(), 7);
    state.scm_push(false);
    assert!(state.status().contains("Check out a branch"));
}

#[test]
fn publish_push_pull_fetch_and_sync_against_a_remote() {
    let (repo, _data, mut state) = seeded();
    let remote = Dir::new("remote");
    git(&remote.0, &["init", "-q", "--bare", "-b", "main"]);
    git(
        &repo.0,
        &["remote", "add", "origin", &remote.0.to_string_lossy()],
    );
    open_panel(&mut state);
    let primary = state.scm_primary();
    assert_eq!(primary.label, "Publish Branch");
    state.scm_primary_press();
    settle(&mut state);
    assert_eq!(
        state
            .scm_snapshot()
            .and_then(|s| s.upstream.clone())
            .as_deref(),
        Some("origin/main")
    );
    // Ahead: Push.
    write(&repo.0, "a.txt", "ahead\n");
    git(&repo.0, &["commit", "-q", "-am", "ahead"]);
    state.scm_refresh_now();
    settle(&mut state);
    assert_eq!(
        state.scm_snapshot().map(|s| (s.ahead, s.behind)),
        Some((1, 0))
    );
    assert_eq!(state.scm_primary().label, "Push");
    state.scm_primary_press();
    settle(&mut state);
    assert_eq!(
        state.scm_snapshot().map(|s| (s.ahead, s.behind)),
        Some((0, 0))
    );
    // Another clone pushes: fetch shows behind, pull brings it in.
    let other = Dir::new("other");
    git(&other.0, &["clone", "-q", &remote.0.to_string_lossy(), "w"]);
    let work = other.0.join("w");
    git(&work, &["config", "user.email", "o@host.invalid"]);
    git(&work, &["config", "user.name", "Other"]);
    git(&work, &["config", "commit.gpgsign", "false"]);
    write(&work, "from-other.txt", "o\n");
    git(&work, &["add", "-A"]);
    git(&work, &["commit", "-q", "-m", "other"]);
    git(&work, &["push", "-q"]);
    state.scm_fetch();
    settle(&mut state);
    assert_eq!(
        state.scm_snapshot().map(|s| (s.ahead, s.behind)),
        Some((0, 1))
    );
    assert_eq!(state.scm_primary().label, "Pull");
    state.scm_primary_press();
    settle(&mut state);
    assert!(repo.0.join("from-other.txt").exists());
    // Diverged: Sync pulls then pushes.
    write(&repo.0, "mine.txt", "m\n");
    git(&repo.0, &["add", "-A"]);
    git(&repo.0, &["commit", "-q", "-m", "mine"]);
    write(&work, "more.txt", "m\n");
    git(&work, &["add", "-A"]);
    git(&work, &["commit", "-q", "-m", "more"]);
    git(&work, &["push", "-q"]);
    state.scm_fetch();
    settle(&mut state);
    assert_eq!(state.scm_primary().label, "Sync");
    state.scm_primary_press();
    settle(&mut state);
    assert_eq!(
        state.scm_snapshot().map(|s| (s.ahead, s.behind)),
        Some((0, 0))
    );
    assert!(git(&remote.0, &["log", "--format=%s", "main"]).contains("mine"));
}

#[test]
fn a_failed_push_is_reported_honestly() {
    let (repo, _data, mut state) = seeded();
    git(
        &repo.0,
        &["remote", "add", "origin", "/nonexistent/remote.git"],
    );
    open_panel(&mut state);
    state.scm_push(false);
    // The failure status ages out after its lifetime; wait for it before the slow refresh, so a
    // loaded machine cannot turn it into "Ready" while `settle` waits for quiet.
    wait_until(&mut state, "push failure", |s| {
        s.status().contains("Push failed")
    });
    assert!(state.status().contains("Push failed"));
    assert!(
        state
            .scm
            .notice
            .as_ref()
            .is_some_and(|n| n.kind == super::NoticeKind::Error)
    );
    assert!(state.scm.busy.is_none());
    settle(&mut state);
}

#[test]
fn review_notes_are_saved_listed_and_sent_as_a_prompt() {
    let (repo, data, mut state) = seeded();
    write(&repo.0, "a.txt", "one\nTWO\nthree\n");
    open_panel(&mut state);
    let entry = state
        .scm_snapshot()
        .and_then(|s| s.entries.first().cloned())
        .unwrap_or_else(|| panic!("a.txt changed"));
    state.scm_open_entry(&entry);
    wait_until(&mut state, "the diff", |s| {
        s.diff().is_some_and(|d| d.load == DiffLoad::Ready)
    });
    let line = state
        .diff()
        .and_then(|d| d.lines.iter().position(|l| l.text == "TWO"))
        .unwrap_or_else(|| panic!("TWO is in the diff"));
    state.note_open(line);
    assert!(
        state
            .diff()
            .is_some_and(|d| d.rows.contains(&crate::DiffRow::Draft))
    );
    assert_eq!(state.scm_focused_field(), Some(ScmField::Note));
    state.handle_key(KeyInput::Text("use a constant here".to_owned()));
    state.handle_key(KeyInput::Enter);
    assert_eq!(state.scm.notes.all().len(), 1);
    assert!(
        state
            .diff()
            .is_some_and(|d| !d.rows.contains(&crate::DiffRow::Draft))
    );
    assert!(
        state
            .diff()
            .is_some_and(|d| d.rows.iter().any(|r| matches!(r, crate::DiffRow::Note(_))))
    );
    let prompt = state.notes_prompt().unwrap_or_default();
    assert!(
        prompt.contains("File: a.txt\nLine: 2\nUser comment: \"use a constant here\""),
        "{prompt}"
    );
    wait_until(&mut state, "the notes to be written", |s| {
        !s.notes_save_pending()
    });
    // A new session of the app on the same data directory sees the note again.
    let mut again = state_in(&repo.0, &data.0.join("state"));
    open_panel(&mut again);
    assert_eq!(again.scm.notes.all().len(), 1);
    assert_eq!(again.scm.notes.all()[0].body, "use a constant here");
    again.note_delete(again.scm.notes.all()[0].id);
    wait_until(&mut again, "the delete to be written", |s| {
        !s.notes_save_pending()
    });
    assert!(again.scm.notes.all().is_empty());
}

// ---- full-file diff, wrapping, conflict view, tree, persistence and AI commit ----------------

fn conflicted_repo() -> (Dir, Dir, State) {
    let (repo, data, mut state) = seeded();
    write(&repo.0, "a.txt", "base\n");
    git(&repo.0, &["add", "a.txt"]);
    git(&repo.0, &["commit", "-q", "-m", "base"]);
    git(&repo.0, &["checkout", "-q", "-b", "side"]);
    write(&repo.0, "a.txt", "theirs\n");
    git(&repo.0, &["add", "a.txt"]);
    git(&repo.0, &["commit", "-q", "-m", "side"]);
    git(&repo.0, &["checkout", "-q", "main"]);
    write(&repo.0, "a.txt", "ours\n");
    git(&repo.0, &["add", "a.txt"]);
    git(&repo.0, &["commit", "-q", "-m", "ours"]);
    let output = lumen_common::proc::command("git")
        .args(["merge", "-q", "side"])
        .current_dir(&repo.0)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .unwrap_or_else(|e| panic!("git merge cannot run: {e}"));
    assert!(
        !output.status.success(),
        "the merge must stop on a conflict"
    );
    open_panel(&mut state);
    (repo, data, state)
}

fn accept(choice: crate::ConflictChoice, expected: &str) {
    let (repo, _data, mut state) = conflicted_repo();
    assert_eq!(count(&state, ScmArea::Conflicts), 1);
    let entry = state
        .scm_snapshot()
        .and_then(|s| {
            s.entries
                .iter()
                .find(|e| e.area == ScmArea::Conflicts)
                .cloned()
        })
        .unwrap_or_else(|| panic!("a conflicted entry"));
    assert_eq!(entry.path, "a.txt");
    state.scm_open_entry(&entry);
    wait_until(&mut state, "the conflict view", |s| {
        s.conflict()
            .is_some_and(|c| c.load == crate::ConflictLoad::Ready)
    });
    {
        let view = state.conflict().unwrap_or_else(|| panic!("conflict view"));
        assert_eq!(view.blocks.len(), 1);
        assert_eq!(view.blocks[0].ours, ["ours"]);
        assert_eq!(view.blocks[0].theirs, ["theirs"]);
    }
    state.conflict_accept(0, choice);
    wait_until(&mut state, "the resolution", |s| {
        s.conflict()
            .is_some_and(|c| c.load == crate::ConflictLoad::Resolved)
    });
    settle(&mut state);
    assert_eq!(fs::read_to_string(repo.0.join("a.txt")).unwrap(), expected);
    assert_eq!(count(&state, ScmArea::Conflicts), 0);
    if expected == "ours\n" {
        // Resolving to HEAD leaves no change to commit; the conflict is gone.
        assert_eq!(count(&state, ScmArea::Staged), 0);
    } else {
        assert_eq!(count(&state, ScmArea::Staged), 1);
    }
}

#[test]
fn conflict_view_accepts_ours_theirs_and_both() {
    accept(crate::ConflictChoice::Ours, "ours\n");
    accept(crate::ConflictChoice::Theirs, "theirs\n");
    accept(crate::ConflictChoice::Both, "ours\ntheirs\n");
}

/// `side` deletes `a.txt` while `main` changes it: no markers, a delete/modify conflict.
fn deletion_conflict() -> (Dir, Dir, State) {
    let (repo, data, mut state) = seeded();
    write(&repo.0, "a.txt", "base\n");
    git(&repo.0, &["add", "a.txt"]);
    git(&repo.0, &["commit", "-q", "-m", "base"]);
    git(&repo.0, &["checkout", "-q", "-b", "side"]);
    git(&repo.0, &["rm", "-q", "a.txt"]);
    git(&repo.0, &["commit", "-q", "-m", "delete"]);
    git(&repo.0, &["checkout", "-q", "main"]);
    write(&repo.0, "a.txt", "changed\n");
    git(&repo.0, &["commit", "-q", "-am", "change"]);
    let merged = lumen_common::proc::command("git")
        .args(["merge", "-q", "side"])
        .current_dir(&repo.0)
        .output()
        .unwrap_or_else(|e| panic!("git merge cannot run: {e}"));
    assert!(
        !merged.status.success(),
        "the merge must stop on a conflict"
    );
    open_panel(&mut state);
    (repo, data, state)
}

#[test]
fn delete_modify_conflict_keeps_the_file_or_the_deletion() {
    let (repo, _data, mut state) = deletion_conflict();
    assert!(state.scm_conflict_is_deletion("a.txt"));
    state.scm_conflict_keep_file("a.txt");
    settle(&mut state);
    assert_eq!(count(&state, ScmArea::Conflicts), 0);
    assert_eq!(
        fs::read_to_string(repo.0.join("a.txt")).unwrap(),
        "changed\n"
    );

    let (repo, _data, mut state) = deletion_conflict();
    state.scm_conflict_keep_deletion("a.txt");
    settle(&mut state);
    assert_eq!(count(&state, ScmArea::Conflicts), 0);
    assert!(!repo.0.join("a.txt").exists());
}

#[cfg(unix)]
mod attack_tests;
mod depth_tests;
mod scope_tests;

#[test]
fn porcelain_submodule_field_is_kept_per_path() {
    let out = "1 .M SC.U 160000 160000 160000 aaaa bbbb vendor/lib\u{0}\
               1 .M N... 100644 100644 100644 aaaa bbbb plain.txt\u{0}";
    let snapshot = lumen_git::scm::parse_status(out);
    assert_eq!(snapshot.submodules.len(), 1);
    let state = snapshot.submodules["vendor/lib"];
    assert!(state.commit_changed && !state.modified && state.untracked);
}

#[test]
fn fork_sync_fast_forwards_origin_and_refuses_a_diverged_fork() {
    let (dir, data, mut state) = seeded();
    let remotes = data.0.join("remotes");
    let up = remotes.join("up.git");
    let fork = remotes.join("fork.git");
    fs::create_dir_all(&remotes).expect("remotes dir");
    let branch = git(&dir.0, &["branch", "--show-current"]).trim().to_owned();
    git(&dir.0, &["clone", "--bare", ".", &up.to_string_lossy()]);
    git(&dir.0, &["clone", "--bare", ".", &fork.to_string_lossy()]);
    git(
        &dir.0,
        &["remote", "add", "origin", &fork.to_string_lossy()],
    );
    git(
        &dir.0,
        &["remote", "add", "upstream", &up.to_string_lossy()],
    );
    git(&dir.0, &["stash", "-u"]);
    git(&dir.0, &["commit", "--allow-empty", "-m", "upstream work"]);
    git(&dir.0, &["push", "upstream", &branch]);
    let wanted = git(&up, &["rev-parse", &branch]);
    open_panel(&mut state);
    state.scm_fork_sync();
    wait_until(&mut state, "fork sync", idle);
    assert_eq!(git(&fork, &["rev-parse", &branch]), wanted);

    git(&dir.0, &["commit", "--allow-empty", "-m", "fork work"]);
    git(&dir.0, &["push", "origin", &branch]);
    let own = git(&fork, &["rev-parse", &branch]);
    state.scm_fork_sync();
    wait_until(&mut state, "diverged fork", idle);
    assert_eq!(git(&fork, &["rev-parse", &branch]), own);
}

/// An agent's edit deep inside a collapsed folder still moves the folder's change mark.
#[test]
fn a_change_under_an_unlisted_folder_reads_the_tree_marks_again() {
    let (repo, _data, mut state) = seeded();
    wait_until(&mut state, "the first marks", |state| {
        state.files.tree.explorer.git_job.is_none() && state.files.tree.explorer.git_due.is_none()
    });
    state.files.tree.explorer.git_rest = None;
    let root = lumen_common::paths::canonicalize(&repo.0).expect("root");
    state.apply_watch_events(&[lumen_workspace::watch::WatchEvent {
        path: root.join("a/b/c.rs"),
        kind: lumen_workspace::watch::WatchKind::Changed,
    }]);
    assert!(
        state.files.tree.explorer.git_job.is_some() || state.files.tree.explorer.git_due.is_some()
    );
}

/// A stalled event loop or a sleeping machine does not count as a slow repository.
#[test]
fn a_late_look_at_a_finished_read_does_not_stretch_the_refresh_gap() {
    let (_repo, _data, mut state) = seeded();
    state.layout.inspector_open = true;
    open_panel(&mut state);
    state.scm_refresh_now();
    state.scm.last_read = Instant::now().checked_sub(Duration::from_secs(3600));
    wait_until(&mut state, "the read", |state| state.scm.refresh.is_none());
    assert!(
        state.scm.read_took < Duration::from_secs(60),
        "{:?}",
        state.scm.read_took
    );
}

/// A repository whose `main` is level with a tracking ref, watched as the app watches it.
fn watched_refs() -> (Dir, Dir, State, lumen_workspace::watch::PollWatcher) {
    let (repo, data, mut state) = seeded();
    write(&repo.0, "a.txt", "second\n");
    git(&repo.0, &["commit", "-q", "-am", "second"]);
    git(
        &repo.0,
        &["remote", "add", "origin", "/nonexistent/remote.git"],
    );
    git(&repo.0, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    git(&repo.0, &["branch", "-q", "--set-upstream-to=origin/main"]);
    state.layout.inspector_open = true;
    open_panel(&mut state);
    let mut watcher = lumen_workspace::watch::PollWatcher::new(repo.0.clone());
    let _ = watcher.scan_now();
    (repo, data, state, watcher)
}

/// A push or `git branch` run elsewhere writes only loose refs.
#[test]
fn a_loose_ref_update_reloads_ahead_behind_and_the_branch_list() {
    let (repo, _data, mut state, mut watcher) = watched_refs();
    state.scm_set_view(super::ScmView::Branches);
    wait_until(&mut state, "the branches", |s| {
        !s.scm.depth.branches.is_empty()
    });
    assert_eq!(state.scm_snapshot().map(|s| s.ahead), Some(0));
    git(
        &repo.0,
        &["update-ref", "refs/remotes/origin/main", "HEAD~1"],
    );
    git(&repo.0, &["branch", "feature/x"]);
    state.apply_watch_events(&watcher.scan_now());
    wait_until(&mut state, "the new counts and branch", |s| {
        s.scm_snapshot().is_some_and(|snap| snap.ahead == 1)
            && s.scm.depth.branches.iter().any(|b| b.name == "feature/x")
    });
}

#[test]
fn a_new_tag_reloads_the_history_labels_and_the_base_picker() {
    let (repo, _data, mut state, mut watcher) = watched_refs();
    state.scm_load_refs();
    state.scm_set_view(super::ScmView::History);
    wait_until(&mut state, "the history and refs", |s| {
        !s.scm.depth.commits.is_empty() && !s.scm.refs.is_empty()
    });
    git(&repo.0, &["tag", "v9"]);
    git(&repo.0, &["branch", "later"]);
    state.apply_watch_events(&watcher.scan_now());
    wait_until(&mut state, "the tag and branch", |s| {
        s.scm
            .depth
            .commits
            .iter()
            .any(|row| row.refs.iter().any(|label| label.name == "v9"))
            && s.scm.refs.iter().any(|name| name == "later")
    });
}

/// The panel reads on observed changes and on focus, never on a timer while unfocused.
#[test]
fn automatic_reads_follow_changes_and_focus() {
    let (repo, _data, mut state) = seeded();
    state.layout.inspector_open = true;
    open_panel(&mut state);
    let long_ago = Instant::now()
        .checked_sub(Duration::from_secs(3600))
        .unwrap_or_else(Instant::now);
    // Focused and nothing observed: a fresh read is not repeated after the old three seconds.
    state.scm.last_read = Instant::now().checked_sub(Duration::from_secs(4));
    state.poll_scm();
    assert!(state.scm.refresh.is_none(), "no three-second poll");
    write(&repo.0, "a.txt", "edited outside\n");
    state.set_window_focused(false);
    state.scm_mark_stale();
    state.scm.last_read = Some(long_ago);
    state.poll_scm();
    state.poll_scm();
    assert!(
        state.scm.refresh.is_none(),
        "an unfocused window reads nothing"
    );
    state.set_window_focused(true);
    wait_until(&mut state, "the read after focus", |state| {
        count(state, ScmArea::Changes) == 1
    });
    // A change observed while focused is read without any command.
    write(&repo.0, "dir/b.txt", "also edited\n");
    state.scm_mark_stale();
    state.scm.last_read = Some(long_ago);
    wait_until(&mut state, "the read after a change", |state| {
        count(state, ScmArea::Changes) == 2
    });
    assert!(!state.scm.stale);
}
