//! The panel against real repositories in temporary directories: reads, staging, hunks, commit,
//! remote commands and review notes. Waits tick the state until a condition holds; none sleep a
//! fixed time.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use super::{InspectorTab, ScmArea, ScmField, ScmLoad};
use crate::State;
use crate::git::diff::{DiffLoad, DiffSource};
use crate::git::scm::ScmConfirm;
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
            let root = root.canonicalize().unwrap_or_else(|_| root.clone());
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
        Self(dir.canonicalize().unwrap_or(dir))
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .unwrap_or_else(|e| panic!("git {args:?} cannot run: {e}"));
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn init_repo(dir: &Path) {
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["config", "user.email", "t@host.invalid"]);
    git(dir, &["config", "user.name", "Test"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
}

fn write(dir: &Path, name: &str, text: &str) {
    if let Some(parent) = dir.join(name).parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(dir.join(name), text).unwrap_or_else(|e| panic!("write {name}: {e}"));
}

fn state_in(dir: &Path, data: &Path) -> State {
    let mut state = State::new_with_data_dir(data.to_path_buf());
    state.cwd = dir.to_path_buf();
    state.shell_timeout = Duration::from_secs(300);
    // The panel tests drive dozens of actions each; with immediate saves every action fsyncs the
    // store, and 45 tests doing that at once starves the git subprocesses. The panel reads git
    // directly, and `State::drop` flushes whatever was deferred.
    state.store.save_debounce = Duration::from_secs(60);
    state
}

/// Tick until `done` holds; a hang fails the test instead of passing silently.
fn wait_until(state: &mut State, what: &str, mut done: impl FnMut(&State) -> bool) {
    let end = Instant::now() + Duration::from_secs(240);
    loop {
        state.tick();
        if done(state) {
            return;
        }
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn idle(state: &State) -> bool {
    state.scm.refresh.is_none()
        && !state.scm.ops.running
        && state.scm.ops.waiting.is_empty()
        && state.tasks.is_empty()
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
            area: ScmArea::Staged,
            ..
        }
    ));
}

#[test]
fn a_workspace_subdirectory_reads_the_whole_repository() {
    let (repo, _data, mut state) = seeded();
    write(&repo.0, "dir/b.txt", "changed\n");
    state.cwd = repo.0.join("dir");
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
fn base_picker_changes_the_comparison() {
    let (repo, _data, mut state) = seeded();
    git(&repo.0, &["checkout", "-q", "-b", "other"]);
    write(&repo.0, "o.txt", "o\n");
    git(&repo.0, &["add", "o.txt"]);
    git(&repo.0, &["commit", "-q", "-m", "o"]);
    git(&repo.0, &["checkout", "-q", "-b", "topic"]);
    write(&repo.0, "t.txt", "t\n");
    git(&repo.0, &["add", "t.txt"]);
    git(&repo.0, &["commit", "-q", "-m", "t"]);
    open_panel(&mut state);
    assert_eq!(state.scm.compare.as_ref().map(|c| c.entries.len()), Some(2));
    state.scm_toggle_menu(super::ScmMenu::BaseRef);
    wait_until(&mut state, "the refs", |s| {
        s.scm.refs.iter().any(|r| r == "other")
    });
    state.scm_pick_base(Some("other".to_owned()));
    settle(&mut state);
    assert_eq!(state.scm_base(), Some("other"));
    assert_eq!(state.scm.compare.as_ref().map(|c| c.entries.len()), Some(1));
    // A base that does not resolve is reported, not hidden.
    state.scm_pick_base(Some("no-such-ref".to_owned()));
    settle(&mut state);
    assert!(
        state
            .scm
            .compare
            .as_ref()
            .is_some_and(|c| c.error.is_some())
    );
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
fn typing_goes_to_the_focused_field_only() {
    let (repo, _data, mut state) = seeded();
    write(&repo.0, "a.txt", "x\n");
    open_panel(&mut state);
    // With no field focused, typed text is not taken by the panel.
    assert!(!state.scm_key(&KeyInput::Text("z".to_owned())));
    state.scm_focus_field(ScmField::Message);
    assert!(state.wants_text_input());
    state.handle_key(KeyInput::Text("fix: ".to_owned()));
    state.handle_key(KeyInput::Newline);
    state.handle_key(KeyInput::Text("body".to_owned()));
    state.handle_key(KeyInput::Backspace);
    assert_eq!(state.scm.message.text(), "fix: \nbod");
    // Moving focus elsewhere hands typing back.
    state.on_focus_key(Some("composer"));
    assert!(!state.scm_input_active());
    assert_eq!(state.scm.message.text(), "fix: \nbod");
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

#[test]
fn full_file_diff_folds_unchanged_regions_and_expands_them() {
    let (repo, _data, mut state) = seeded();
    let mut content = String::new();
    for i in 1..=30 {
        content.push_str(&format!("line {i}\n"));
    }
    write(&repo.0, "a.txt", &content);
    git(&repo.0, &["add", "a.txt"]);
    git(&repo.0, &["commit", "-q", "-m", "base"]);
    write(
        &repo.0,
        "a.txt",
        &content.replace("line 15\n", "line fifteen\n"),
    );
    open_panel(&mut state);
    let entry = state
        .scm_snapshot()
        .and_then(|s| s.entries.iter().find(|e| e.path == "a.txt").cloned())
        .unwrap_or_else(|| panic!("a.txt changed"));
    state.scm_open_entry(&entry);
    wait_until(&mut state, "the diff", |s| {
        s.diff().is_some_and(|d| d.load == DiffLoad::Ready)
    });
    assert!(
        state.diff().map_or(0, |d| d.lines.len()) < 10,
        "a hunk diff only shows lines around the change"
    );
    state.diff_toggle_full_file();
    wait_until(&mut state, "the full-file diff", |s| {
        s.diff()
            .is_some_and(|d| d.load == DiffLoad::Ready && d.lines.len() >= 30)
    });
    let (folds, changed_idx) = {
        let diff = state.diff().unwrap_or_else(|| panic!("diff is open"));
        let folds: Vec<(usize, usize)> = diff
            .rows
            .iter()
            .filter_map(|row| match row {
                crate::DiffRow::Fold(a, b) => Some((*a, *b)),
                _ => None,
            })
            .collect();
        let changed = diff
            .lines
            .iter()
            .position(|l| l.text == "line fifteen")
            .unwrap_or_else(|| panic!("changed line is in the full diff"));
        (folds, changed)
    };
    assert!(
        folds.len() >= 2,
        "leading and trailing unchanged regions fold: {folds:?}"
    );
    assert!(
        folds
            .iter()
            .all(|(a, b)| !(*a <= changed_idx && changed_idx < *b)),
        "the changed line is never folded"
    );
    let (start, end) = folds[0];
    let lines_before = state.diff().map_or(0, |d| {
        d.rows
            .iter()
            .filter(|r| matches!(r, crate::DiffRow::Line(_)))
            .count()
    });
    state.diff_expand_fold(start);
    let lines_after = state.diff().map_or(0, |d| {
        d.rows
            .iter()
            .filter(|r| matches!(r, crate::DiffRow::Line(_)))
            .count()
    });
    assert!(
        lines_after > lines_before,
        "expanding the fold shows its {} lines",
        end - start
    );
    assert!(
        !state.diff().is_some_and(|d| d
            .rows
            .iter()
            .any(|r| matches!(r, crate::DiffRow::Fold(a, _) if *a == start))),
        "the expanded fold is gone"
    );
}

#[test]
fn wrap_toggle_wraps_long_diff_lines_and_rewraps_on_resize() {
    let (repo, _data, mut state) = seeded();
    let long = format!("{}\n", "x".repeat(140));
    write(&repo.0, "a.txt", &long);
    state.inspector_wide = false;
    open_panel(&mut state);
    let entry = state
        .scm_snapshot()
        .and_then(|s| s.entries.iter().find(|e| e.path == "a.txt").cloned())
        .unwrap_or_else(|| panic!("a.txt changed"));
    state.scm_open_entry(&entry);
    wait_until(&mut state, "the diff", |s| {
        s.diff().is_some_and(|d| d.load == DiffLoad::Ready)
    });
    state
        .diff()
        .unwrap_or_else(|| panic!("diff"))
        .report_wrap_metrics(20, 10);
    state.diff_toggle_wrap();
    let height = {
        let diff = state.diff().unwrap_or_else(|| panic!("diff"));
        assert!(diff.wrap);
        assert_eq!(
            diff.layout_cols, 20,
            "inline layout wraps at the reported columns"
        );
        diff.rows
            .iter()
            .enumerate()
            .find_map(|(index, r)| match r {
                crate::DiffRow::Line(l) if diff.lines[*l].text.len() > 100 => {
                    Some(diff.row_height(index))
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("the long line has a row"))
    };
    assert!(
        height >= crate::LINE_H * 4.0,
        "140 chars at 20 columns wrap into 7 rows, got {height}"
    );
    // A narrower width reported by the next frame rewraps on the next tick.
    state
        .diff()
        .unwrap_or_else(|| panic!("diff"))
        .report_wrap_metrics(10, 10);
    state.tick();
    let diff = state.diff().unwrap_or_else(|| panic!("diff"));
    assert_eq!(diff.layout_cols, 10);
    let row = diff
        .rows
        .iter()
        .enumerate()
        .find_map(|(index, r)| match r {
            crate::DiffRow::Line(l) if diff.lines[*l].text.len() > 100 => {
                Some(diff.row_height(index))
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("the long line has a row"));
    assert!(row > height, "narrower columns make the row taller");
}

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
    let output = Command::new("git")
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

#[test]
fn tree_view_nests_directories_and_collapses_them() {
    let (repo, _data, mut state) = seeded();
    write(&repo.0, "dir/b.txt", "changed\n");
    write(&repo.0, "top.txt", "top\n");
    open_panel(&mut state);
    assert!(!state.scm().tree_mode());
    assert!(
        state
            .scm_rows()
            .iter()
            .all(|r| !matches!(r, crate::ScmRow::Dir { .. }))
    );
    state.scm_toggle_tree();
    assert!(state.scm().tree_mode());
    let rows = state.scm_rows();
    assert!(
        rows.iter()
            .any(|r| matches!(r, crate::ScmRow::Dir { path, depth: 0, .. } if path == "dir")),
        "the directory row is in the tree: {rows:?}"
    );
    assert!(rows.iter().any(|r| matches!(
        r,
        crate::ScmRow::Entry { entry, depth: 1 } if entry.path == "dir/b.txt"
    )));
    assert!(rows.iter().any(|r| matches!(
        r,
        crate::ScmRow::Entry { entry, depth: 0 } if entry.path == "top.txt"
    )));
    let before = rows.len();
    state.scm_toggle_dir(ScmArea::Changes, "dir");
    let collapsed = state.scm_rows();
    assert_eq!(
        collapsed.len(),
        before - 1,
        "the directory's file is hidden"
    );
    assert!(!collapsed.iter().any(|r| matches!(
        r,
        crate::ScmRow::Entry { entry, .. } if entry.path == "dir/b.txt"
    )));
    state.scm_toggle_dir(ScmArea::Changes, "dir");
    assert_eq!(state.scm_rows().len(), before);
    state.scm_toggle_tree();
    assert!(state.scm_rows().iter().all(|r| matches!(
        r,
        crate::ScmRow::Entry { depth: 0, .. }
            | crate::ScmRow::Section { .. }
            | crate::ScmRow::More { .. }
    )));
}

#[test]
fn selected_inspector_tab_persists_across_restart() {
    let (repo, data, mut state) = seeded();
    assert_eq!(state.inspector_tab(), InspectorTab::Files);
    state.set_inspector_tab(InspectorTab::SourceControl);
    state.flush_saves();
    let reloaded = state_in(&repo.0, &data.0.join("state"));
    assert_eq!(reloaded.inspector_tab(), InspectorTab::SourceControl);
    let mut state = state_in(&repo.0, &data.0.join("state"));
    state.set_inspector_tab(InspectorTab::Search);
    state.flush_saves();
    let reloaded = state_in(&repo.0, &data.0.join("state"));
    assert_eq!(reloaded.inspector_tab(), InspectorTab::Search);
}

#[test]
fn ai_commit_reply_fills_the_message_box() {
    let (_repo, _data, mut state) = seeded();
    open_panel(&mut state);
    state.new_session();
    let index = state.active_index();
    state.sessions[index]
        .messages
        .push(crate::model::Msg::assistant(
            "```\nfeat: add retry jitter\n\nExplain the backoff change.\n```",
        ));
    let message = state.sessions[index].messages.len() - 1;
    state.scm.ai_commit = Some(super::AiCommitPending {
        session: index,
        message,
    });
    state.tick();
    assert_eq!(
        state.scm.message.text(),
        "feat: add retry jitter\n\nExplain the backoff change."
    );
    assert!(
        state
            .scm
            .notice
            .as_ref()
            .is_some_and(|n| n.kind == super::NoticeKind::Info)
    );
}

#[test]
fn ai_commit_requires_staged_changes_and_reads_the_staged_diff() {
    let (repo, _data, mut state) = seeded();
    open_panel(&mut state);
    write(&repo.0, "a.txt", "unstaged\n");
    settle(&mut state);
    state.scm_ai_commit();
    assert!(
        state
            .scm
            .notice
            .as_ref()
            .is_some_and(|n| n.kind == super::NoticeKind::Error && n.text.contains("Stage changes")),
        "unstaged changes do not trigger a prompt: {:?}",
        state.scm.notice
    );
    git(&repo.0, &["add", "a.txt"]);
    settle(&mut state);
    state.provider = "missing".into();
    state.model = "missing".into();
    state.scm_ai_commit();
    wait_until(&mut state, "the staged diff read", |s| {
        s.tasks.is_empty()
            && s.scm
                .notice
                .as_ref()
                .is_some_and(|n| n.text != "Reading staged changes…")
    });
    assert!(
        state
            .scm
            .notice
            .as_ref()
            .is_some_and(|n| n.kind == super::NoticeKind::Error
                && n.text.contains("Could not start the agent")),
        "no agent available: {:?}",
        state.scm.notice
    );
    assert!(state.scm.ai_commit.is_none());
}

#[test]
fn dragging_and_double_clicking_a_panel_field_selects() {
    let (_repo, _data, mut state) = seeded();
    open_panel(&mut state);
    state.scm.message.set_text("alpha beta gamma");
    state.viewport = (1568.0, 1005.0);
    state.inspector_open = true;
    state.inspector_width = 350.0;
    state.inspector_wide = false;
    let widths = state.layout_widths();
    let origin_x = 1568.0 - widths.inspector;
    state.report_scm_field_rect(ScmField::Message, 12.0, 80.0, 326.0, 56.0);
    let x =
        |text: &str| origin_x + 12.0 + 8.0 + lumen_input::measure_text(text, 12.0, false, false);
    let y = 36.0 + 80.0 + 6.0 + 4.0;
    state.pointer = (x("alpha "), y);
    state.scm_pointer_down(ScmField::Message, false, 1);
    assert!(state.scm_pointer_drag(ScmField::Message, x("alpha beta"), y));
    assert_eq!(state.scm.message.selection(), Some(6..10));
    state.pointer = (x("alpha beta "), y);
    state.scm_pointer_down(ScmField::Message, false, 2);
    assert_eq!(state.scm.message.selection(), Some(11..16));
    assert_eq!(state.scm.message.caret(), 16);
}

#[test]
fn clicking_a_panel_field_moves_the_caret() {
    let (_repo, _data, mut state) = seeded();
    open_panel(&mut state);
    state.scm.message.set_text("hello world");
    state.viewport = (1568.0, 1005.0);
    state.inspector_open = true;
    state.inspector_width = 350.0;
    state.inspector_wide = false;
    let widths = state.layout_widths();
    assert!(widths.inspector > 0.0);
    let origin_x = 1568.0 - widths.inspector;
    let origin_y = 36.0;
    state.report_scm_field_rect(ScmField::Message, 12.0, 80.0, 326.0, 56.0);
    let char_x = lumen_input::measure_text("hello", 12.0, false, false);
    state.pointer = (origin_x + 12.0 + 8.0 + char_x, origin_y + 80.0 + 6.0 + 4.0);
    state.scm_focus_field(ScmField::Message);
    assert_eq!(state.scm.message.caret(), 5);
    // A press outside the field keeps the caret where it was.
    state.pointer = (10.0, 10.0);
    state.scm_focus_field(ScmField::Message);
    assert_eq!(state.scm.message.caret(), 5);
}

#[test]
fn a_review_note_is_edited_in_place_and_saved() {
    let (repo, _data, mut state) = seeded();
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
    state.handle_key(KeyInput::Text("first draft".to_owned()));
    state.handle_key(KeyInput::Enter);
    let id = state.scm.notes.all()[0].id;
    state.notes_send();
    state.note_edit(id);
    // The card turns into the draft with the text in the field; the note card is hidden.
    assert_eq!(state.scm.note.text(), "first draft");
    assert!(state.diff().is_some_and(|d| {
        d.rows.contains(&crate::DiffRow::Draft)
            && !d.rows.iter().any(|r| matches!(r, crate::DiffRow::Note(_)))
    }));
    assert!(state.diff_notes().is_empty());
    state.scm.note.set_text("second draft");
    state.note_submit();
    assert_eq!(state.scm.notes.all().len(), 1);
    let note = &state.scm.notes.all()[0];
    assert_eq!((note.id, note.body.as_str()), (id, "second draft"));
    assert!(!note.sent, "an edited note is sent again");
    assert_eq!(state.diff_notes().len(), 1);
    // Cancelling an edit keeps the note.
    state.note_edit(id);
    state.note_cancel();
    assert_eq!(state.diff_notes().len(), 1);
}

#[test]
fn folder_actions_stage_unstage_and_discard_the_files_below_one_folder() {
    let (repo, _data, mut state) = seeded();
    write(&repo.0, "dir/b.txt", "bee two\n");
    write(&repo.0, "dir/sub/c.txt", "see\n");
    write(&repo.0, "dir2/d.txt", "dee\n");
    open_panel(&mut state);
    assert_eq!(state.scm_dir_count(ScmArea::Untracked, "dir"), 1);
    assert_eq!(state.scm_dir_count(ScmArea::Changes, "dir"), 1);
    // `dir2` does not sit below `dir`.
    assert_eq!(state.scm_dir_count(ScmArea::Untracked, "dir2"), 1);
    state.scm_stage_dir(ScmArea::Changes, "dir");
    state.scm_stage_dir(ScmArea::Untracked, "dir");
    settle(&mut state);
    assert_eq!(count(&state, ScmArea::Staged), 2);
    assert_eq!(count(&state, ScmArea::Untracked), 1);
    state.scm_unstage_dir("dir");
    settle(&mut state);
    assert_eq!(count(&state, ScmArea::Staged), 0);
    state.scm_request_discard_dir(ScmArea::Untracked, "dir");
    assert!(matches!(
        state.scm.confirm,
        Some(ScmConfirm::Discard { ref paths, .. }) if paths == &["dir/sub/c.txt".to_owned()]
    ));
    state.scm_confirm();
    settle(&mut state);
    assert!(!repo.0.join("dir/sub/c.txt").exists());
    assert!(repo.0.join("dir2/d.txt").exists());
}

#[test]
fn a_file_row_menu_offers_view_stage_discard_and_the_path_actions() {
    use crate::menus::MenuAction;
    let (repo, _data, mut state) = seeded();
    write(&repo.0, "a.txt", "changed\n");
    write(&repo.0, "fresh.txt", "new\n");
    open_panel(&mut state);
    let labels = |state: &State, key: &str| -> Vec<String> {
        state
            .context_menu_entries(key)
            .into_iter()
            .map(|row| row.label)
            .collect()
    };
    assert_eq!(
        labels(&state, "scm.row.Changes.a.txt")[..4],
        ["View Changes", "Open File", "Stage", "Discard Changes"]
    );
    assert_eq!(
        labels(&state, "scm.row.Untracked.fresh.txt")[3],
        "Delete Untracked File"
    );
    // Unknown rows fall back to the app menu instead of an empty menu.
    assert!(
        !state
            .context_menu_entries("scm.row.Changes.gone.txt")
            .is_empty()
    );
    state.scm_stage("a.txt");
    settle(&mut state);
    let staged = labels(&state, "scm.row.Staged.a.txt");
    assert_eq!(staged[2], "Unstage");
    assert!(!staged.iter().any(|l| l.contains("Discard")));
    let rows = state.context_menu_entries("scm.row.Staged.a.txt");
    let unstage = rows
        .iter()
        .find(|row| row.label == "Unstage")
        .map(|row| row.action.clone())
        .unwrap_or_else(|| panic!("an Unstage row"));
    state.run_menu_action(unstage);
    settle(&mut state);
    assert_eq!(count(&state, ScmArea::Changes), 1);
    // A directory row only carries path actions.
    let dir_rows = labels(&state, "scm.dir.Changes.dir");
    assert_eq!(dir_rows.len(), 3);
    assert_eq!(dir_rows[..2], ["Copy Path", "Copy Relative Path"]);
    let discard = state
        .context_menu_entries("scm.row.Changes.a.txt")
        .into_iter()
        .find(|row| row.destructive)
        .map(|row| row.action);
    assert!(matches!(discard, Some(MenuAction::ScmRow { .. })));
    if let Some(action) = discard {
        state.run_menu_action(action);
    }
    assert!(matches!(
        state.scm.confirm,
        Some(ScmConfirm::Discard { .. })
    ));
}

mod depth_tests;
mod scope_tests;
