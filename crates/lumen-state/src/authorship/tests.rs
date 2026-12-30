//! Attribution end to end against real repositories: agent tool changes, editor saves, outside
//! changes, moves, commits, reverts and restores, read back through the diff view's model.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use lumen_common::testutil::{TestDir, git, init_repo};
use lumen_provider::FileChange;

use super::{AuthorFilter, LineAuthor, Tracker};
use crate::State;
use lumen_git::diff::{DiffLoad, DiffRow, DiffSource, LineKind};

use LineAuthor::{Agent, Human, Unknown};

#[test]
fn marked_files_have_the_line_hashes_of_their_text() {
    use lumen_common::text_encoding::{Encoding, encode};
    let text = "one\r\ntwo 😀\n";
    let plain = lumen_git::authorship::line_hashes(text.as_bytes());
    assert!(plain.is_some());
    for encoding in [Encoding::Utf16Le, Encoding::Utf16Be, Encoding::Utf8Bom] {
        assert_eq!(
            lumen_git::authorship::line_hashes(&encode(text, encoding)),
            plain,
            "{encoding:?}"
        );
    }
    assert_eq!(
        lumen_git::authorship::line_hashes(&encode("a\0", Encoding::Utf16Le)),
        None
    );
}

struct Fixture {
    state: State,
    repo: TestDir,
    data: TestDir,
}

fn fixture(tag: &str, content: &str) -> Fixture {
    let repo = TestDir::with_prefix("lumen-author-repo", tag).canonical();
    let data = TestDir::with_prefix("lumen-author-data", tag);
    init_repo(&repo);
    let _ = fs::write(repo.join("a.txt"), content);
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let mut state = State::new_with_data_dir(data.to_path_buf());
    state.set_workspace(&repo);
    state.ws.shell_timeout = Duration::from_secs(300);
    state.store.save_debounce = Duration::from_secs(60);
    Fixture { state, repo, data }
}

impl Fixture {
    fn read(&self, path: &str) -> Option<String> {
        fs::read_to_string(self.repo.join(path)).ok()
    }

    /// What an agent file tool does: write, then report the change.
    fn agent_writes(&mut self, path: &str, content: &str) {
        let before = self.read(path);
        assert!(fs::write(self.repo.join(path), content).is_ok());
        let session = self
            .state
            .active_session()
            .map(|session| session.id.clone())
            .unwrap_or_default();
        self.state.checkpoint_record_change(
            &session,
            FileChange {
                path: path.to_owned(),
                before: before.map(String::into_bytes).into(),
                after: Some(content.as_bytes().to_vec()).into(),
                added: 1,
                removed: 0,
                executable: false,
            },
        );
    }

    /// The user types in the editor and saves.
    fn user_saves(&mut self, path: &str, content: &str) {
        self.state.open_file(path);
        self.wait(|s| {
            s.preview
                .viewer
                .as_ref()
                .is_some_and(|v| !v.lines.is_empty())
        });
        self.state.enter_edit_mode();
        if let Some(editor) = self.state.code.editor.as_mut() {
            editor.text = content.into();
            editor.dirty = true;
        }
        self.state.save_editor(true);
        assert_eq!(self.read(path).as_deref(), Some(content));
        self.state.exit_edit_mode();
    }

    fn outside_writes(&self, path: &str, content: &str) {
        assert!(fs::write(self.repo.join(path), content).is_ok());
    }

    fn wait(&mut self, done: impl Fn(&State) -> bool) {
        let end = Instant::now() + Duration::from_secs(120);
        while !done(&self.state) {
            self.state.tick();
            assert!(
                Instant::now() < end,
                "timed out: {:?} viewer={} status={:?}",
                self.state.diff(),
                self.state.preview.viewer.is_some(),
                self.state.status
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn open(&mut self, path: &str, old: Option<&str>, source: DiffSource) {
        // As in the app: the panel has read the repository before a diff is opened from it.
        self.state
            .set_inspector_tab(crate::InspectorTab::SourceControl);
        self.state.scm_refresh_now();
        self.wait(|s| s.scm_snapshot().is_some() && s.scm.refresh.is_none());
        self.state.close_diff();
        self.state.open_diff_for(path, old, source, None);
        self.wait(|s| {
            s.diff()
                .is_some_and(|d| d.job.is_none() && d.load != DiffLoad::Loading)
        });
    }

    /// The changed lines of the open diff with their authors (`+text` / `-text`).
    fn marks(&self) -> Vec<(String, LineAuthor)> {
        let Some(diff) = self.state.diff() else {
            return Vec::new();
        };
        diff.lines
            .iter()
            .enumerate()
            .filter_map(|(index, line)| {
                let sign = match line.kind {
                    LineKind::Added => '+',
                    LineKind::Removed => '-',
                    _ => return None,
                };
                Some((
                    format!("{sign}{}", line.text),
                    diff.author_of(index).unwrap_or_default(),
                ))
            })
            .collect()
    }

    fn unstaged(&mut self, path: &str) -> Vec<(String, LineAuthor)> {
        self.open(path, None, DiffSource::Unstaged);
        self.marks()
    }
}

fn marks(expected: &[(&str, LineAuthor)]) -> Vec<(String, LineAuthor)> {
    expected
        .iter()
        .map(|(text, author)| ((*text).to_owned(), *author))
        .collect()
}

const BASE: &str = "one\ntwo\nthree\n";

#[test]
fn agent_edits_are_marked_on_added_and_removed_lines() {
    let mut f = fixture("agent", BASE);
    f.agent_writes("a.txt", "one\nTWO\nthree\nfour\n");
    assert_eq!(
        f.unstaged("a.txt"),
        marks(&[("-two", Agent), ("+TWO", Agent), ("+four", Agent)])
    );
}

#[test]
fn a_user_edit_over_agent_lines_is_theirs_and_the_rest_stays_the_agents() {
    let mut f = fixture("user", BASE);
    f.agent_writes("a.txt", "one\ntwo\nthree\nfour\nfive\n");
    f.user_saves("a.txt", "one\ntwo\nthree\nfour\nmine\n");
    assert_eq!(
        f.unstaged("a.txt"),
        marks(&[("+four", Agent), ("+mine", Human)])
    );
}

#[test]
fn an_outside_change_is_unknown_even_after_a_later_save() {
    let mut f = fixture("outside", BASE);
    f.agent_writes("a.txt", "one\ntwo\nthree\nfour\n");
    f.outside_writes("a.txt", "one\ntwo\nthree\nfour\nshell\n");
    assert_eq!(
        f.unstaged("a.txt"),
        marks(&[("+four", Agent), ("+shell", Unknown)])
    );
    f.user_saves("a.txt", "one\ntwo\nthree\nfour\nshell\nmine\n");
    assert_eq!(
        f.unstaged("a.txt"),
        marks(&[("+four", Agent), ("+shell", Unknown), ("+mine", Human)])
    );
}

#[test]
fn nothing_known_means_no_authorship_at_all() {
    let mut f = fixture("unknown", BASE);
    f.outside_writes("a.txt", "one\ntwo\nthree\nfour\n");
    f.unstaged("a.txt");
    assert!(f.state.diff().is_some_and(|d| d.authors.is_empty()));
}

#[test]
fn a_moved_file_keeps_its_authors() {
    let mut f = fixture("move", BASE);
    f.agent_writes("new.txt", "alpha\nbeta\n");
    assert!(fs::rename(f.repo.join("new.txt"), f.repo.join("renamed.txt")).is_ok());
    f.open("renamed.txt", None, DiffSource::Untracked);
    assert_eq!(f.marks(), marks(&[("+alpha", Agent), ("+beta", Agent)]));
    // A later save of the new name carries the record over.
    f.user_saves("renamed.txt", "alpha\nbeta\nmine\n");
    f.open("renamed.txt", None, DiffSource::Untracked);
    assert_eq!(
        f.marks(),
        marks(&[("+alpha", Agent), ("+beta", Agent), ("+mine", Human)])
    );
}

#[test]
fn a_staged_rename_marks_only_what_changed() {
    let mut f = fixture("staged-rename", "one\ntwo\nthree\nfour\nfive\n");
    git(&f.repo, &["mv", "a.txt", "b.txt"]);
    f.agent_writes("b.txt", "one\ntwo\nthree\nfour\nfive\nsix\n");
    git(&f.repo, &["add", "-A"]);
    f.open("b.txt", Some("a.txt"), DiffSource::Staged);
    assert_eq!(f.marks(), marks(&[("+six", Agent)]));
}

#[test]
fn authors_survive_staging_and_commit() {
    let mut f = fixture("commit", BASE);
    f.agent_writes("a.txt", "one\ntwo\nthree\nfour\n");
    f.user_saves("a.txt", "one\ntwo\nthree\nfour\nmine\n");
    git(&f.repo, &["add", "-A"]);
    f.open("a.txt", None, DiffSource::Staged);
    assert_eq!(f.marks(), marks(&[("+four", Agent), ("+mine", Human)]));
    git(&f.repo, &["commit", "-q", "-m", "work"]);
    let head = git(&f.repo, &["rev-parse", "HEAD"]).trim().to_owned();
    f.open("a.txt", None, DiffSource::Commit(head));
    assert_eq!(f.marks(), marks(&[("+four", Agent), ("+mine", Human)]));
}

#[test]
fn reverting_brings_back_the_authors_of_that_content() {
    let mut f = fixture("revert", BASE);
    let agents = "one\ntwo\nthree\nfour\n";
    f.agent_writes("a.txt", agents);
    f.user_saves("a.txt", "one\ntwo\nthree\nmine\n");
    f.user_saves("a.txt", agents);
    assert_eq!(f.unstaged("a.txt"), marks(&[("+four", Agent)]));
    git(&f.repo, &["checkout", "--", "a.txt"]);
    assert!(f.unstaged("a.txt").is_empty());
    f.outside_writes("a.txt", agents);
    assert_eq!(f.unstaged("a.txt"), marks(&[("+four", Agent)]));
}

#[test]
fn a_checkpoint_restore_brings_back_the_authors_of_that_turn() {
    let mut f = fixture("rewind", BASE);
    f.agent_writes("a.txt", "one\ntwo\nthree\nfour\n");
    let session = f
        .state
        .active_session()
        .map(|session| session.id.clone())
        .unwrap_or_default();
    assert!(f.state.checkpoint_commit_turn(&session).is_some());
    f.outside_writes("a.txt", "rewritten\n");
    f.state.slash_rewind_files("1");
    assert!(f.state.pending_file_rewind().is_some());
    assert!(f.state.confirm_file_rewind());
    assert_eq!(f.unstaged("a.txt"), marks(&[("+four", Agent)]));
}

#[test]
fn a_terminal_agents_edit_hook_is_attributed() {
    let mut f = fixture("hook", BASE);
    f.outside_writes("a.txt", "one\ntwo\nthree\nhooked\n");
    f.state.authorship_record_hook(&serde_json::json!({
        "hook_event_name": "PostToolUse",
        "cwd": f.repo.to_path_buf(),
        "tool_name": "Edit",
        "tool_input": {
            "file_path": f.repo.join("a.txt"),
            "old_string": "three\n",
            "new_string": "three\nhooked\n",
        },
        "tool_response": {"originalFile": BASE},
    }));
    assert_eq!(f.unstaged("a.txt"), marks(&[("+hooked", Agent)]));
}

#[test]
fn replacing_across_the_workspace_is_the_users_change() {
    let mut f = fixture("replace", BASE);
    f.outside_writes("a.txt", "one\n2\nthree\n");
    Tracker::new(&f.data).record_replaced(&f.repo, "a.txt", BASE);
    assert_eq!(
        f.unstaged("a.txt"),
        marks(&[("-two", Human), ("+2", Human)])
    );
}

#[test]
fn the_filter_keeps_only_hunks_with_that_authors_lines() {
    let lines: String = (1..=30).map(|n| format!("line{n}\n")).collect();
    let mut f = fixture("filter", &lines);
    let agents = lines.replace("line3\n", "agent\n");
    f.agent_writes("a.txt", &agents);
    f.user_saves("a.txt", &agents.replace("line25\n", "mine\n"));
    f.unstaged("a.txt");
    let hunks = |state: &State| {
        state.diff().map_or(0, |d| {
            d.rows
                .iter()
                .filter(|row| matches!(row, DiffRow::Hunk(_)))
                .count()
        })
    };
    assert_eq!(hunks(&f.state), 2);
    f.state.diff_set_author_filter(AuthorFilter::Agent);
    assert_eq!(hunks(&f.state), 1);
    assert_eq!(f.state.diff().map(|d| d.change_count()), Some(1));
    f.state.diff_set_author_filter(AuthorFilter::Human);
    assert_eq!(hunks(&f.state), 1);
    // The choice carries over to the next diff that has authorship.
    f.state
        .open_diff_for("a.txt", None, DiffSource::Unstaged, None);
    f.wait(|s| s.diff().is_some_and(|d| d.job.is_none()));
    assert_eq!(
        f.state.diff().map(|d| d.author_filter),
        Some(AuthorFilter::Human)
    );
}

#[test]
fn nothing_is_recorded_while_the_setting_is_off_or_for_secret_files() {
    let mut f = fixture("off", BASE);
    f.agent_writes(".env", "TOKEN=1\n");
    assert!(!f.data.join("authorship").exists());
    f.state.set_diff_authorship(false);
    f.agent_writes("a.txt", "one\ntwo\nthree\nfour\n");
    assert!(!f.data.join("authorship").exists());
}

#[test]
fn storage_holds_no_file_contents_and_stays_bounded() {
    let repo = TestDir::with_prefix("lumen-author-repo", "bounds").canonical();
    let data = TestDir::with_prefix("lumen-author-data", "bounds");
    let tracker = Tracker::new(&data);
    let mut text = String::from("secret sentence\n");
    for n in 0..40 {
        let next = format!("{text}step{n}\n");
        tracker.record(
            &repo,
            Path::new("f.txt"),
            Some(text.as_bytes()),
            Some(next.as_bytes()),
            Agent,
        );
        text = next;
    }
    let stored: Vec<String> = fs::read_dir(data.join("authorship"))
        .into_iter()
        .flatten()
        .flatten()
        .flat_map(|dir| fs::read_dir(dir.path()).into_iter().flatten().flatten())
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
        .filter_map(|entry| fs::read_to_string(entry.path()).ok())
        .collect();
    assert_eq!(stored.len(), 1);
    assert!(!stored[0].contains("secret sentence"));
    assert_eq!(
        stored[0].matches("\"by\"").count(),
        lumen_git::authorship::MAX_VERSIONS
    );
}
