//! State tests: git, worktree and diff commands.

use std::fs;

use super::support::*;
use crate::util::*;
use crate::*;
use lumen_editor::diagnostics::Diagnostic;

#[test]
fn git_worktree_diff_and_commit_commands_work() {
    let dir = fresh_dir("git-wt");
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    let repo = dir.join("repo");
    let _ = fs::create_dir_all(&repo);
    // A missing or broken `git` is an environment error, not a pass.
    let init = |args: &[&str]| {
        let output = std::process::Command::new("git")
            .args(args)
            .current_dir(&repo)
            .output()
            .unwrap_or_else(|error| panic!("git {args:?} cannot run: {error}"));
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    init(&["init", "-q"]);
    init(&["config", "user.email", "test@host.invalid"]);
    init(&["config", "user.name", "Test"]);
    let _ = fs::write(repo.join("file.txt"), "one\n");
    let _ = fs::write(repo.join("include.txt"), "copied include\n");
    let _ = fs::write(repo.join(".worktreeinclude"), "include.txt\n");
    init(&["add", "file.txt", ".worktreeinclude"]);
    init(&["commit", "-q", "-m", "init"]);
    let mut state = State::new_with_data_dir(dir.join("data"));
    state.cwd = repo.clone();
    // A busy machine can take seconds to start `git`; only a real hang may hit this bound.
    state.shell_timeout = Duration::from_secs(300);
    state.handle_command("/git status");
    settle(&mut state);
    state.handle_command("/worktree new feature");
    settle(&mut state);
    let wt = dir.join("repo-feature");
    assert!(wt.is_dir(), "worktree missing at {}", wt.display());
    assert_eq!(
        fs::canonicalize(&state.cwd).unwrap_or_default(),
        fs::canonicalize(&wt).unwrap_or_default()
    );
    assert_eq!(
        fs::read_to_string(wt.join("include.txt")).unwrap_or_default(),
        "copied include\n"
    );
    let _ = fs::write(wt.join("file.txt"), "two\n");
    state.handle_command("/diff");
    settle(&mut state);
    let viewer = state.viewer.as_ref();
    assert!(viewer.is_some());
    if let Some(viewer) = viewer {
        assert!(viewer.path.contains("git diff"));
        assert!(viewer.lines.iter().any(|line| line.starts_with("-one")));
        assert!(viewer.lines.iter().any(|line| line.starts_with("+two")));
    }
    state.handle_command("/git stage file.txt");
    settle(&mut state);
    state.handle_command("/git commit worktree change");
    settle(&mut state);
    let log = state
        .git_output(&["log", "--oneline", "-2"])
        .unwrap_or_default();
    assert!(log.contains("worktree change"), "log={log}");
    state.handle_command(
        "/worktree set --comment \"ready for review\" --workspace-status in-review",
    );
    let key = state.cwd.to_string_lossy().into_owned();
    let meta = state.workspace_meta.get(&key).cloned().unwrap_or_default();
    assert_eq!(meta.status, "in-review");
    assert_eq!(meta.comment, "ready for review");
    state.handle_command("/checkpoint");
    let last = state
        .active_session()
        .and_then(|session| session.messages.last())
        .map(|msg| msg.text.clone())
        .unwrap_or_default();
    assert!(last.contains("ready for review"), "last={last}");
    state.handle_command("/git amend amended message");
    settle(&mut state);
    let log = state
        .git_output(&["log", "--oneline", "-2"])
        .unwrap_or_default();
    assert!(log.contains("amended message"), "log={log}");
    let _ = fs::write(wt.join("file.txt"), "three\n");
    state.handle_command("/git stage file.txt");
    settle(&mut state);
    state.handle_command("/git unstage file.txt");
    settle(&mut state);
    let status = state.git_output(&["status", "--short"]).unwrap_or_default();
    assert!(status.contains("file.txt"), "status={status}");
    assert!(!status.contains("M  file.txt"), "status={status}");
    state.handle_command("/worktree list");
    settle(&mut state);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn git_keyword_boundaries_diagnostics_match_and_inspector_min_width() {
    assert_eq!(keyword_arg("commit message", "commit"), Some("message"));
    assert_eq!(keyword_arg("commit", "commit"), Some(""));
    assert_eq!(keyword_arg("committed message", "commit"), None);
    assert_eq!(keyword_arg("stagefile", "stage"), None);
    assert_eq!(keyword_arg("pr title", "pr"), Some("title"));
    let dir = fresh_dir("misc-fixes");
    let _ = fs::remove_dir_all(&dir);
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.viewport = (1568.0, 1005.0);
    state.inspector_open = true;
    state.inspector_width = 220.0;
    assert!((state.layout_widths().inspector - 220.0).abs() < 0.01);
    state.diagnostics = vec![
        Diagnostic {
            path: "src/main.rs".into(),
            line: 1,
            column: 1,
            severity: "error".into(),
            message: "a".into(),
            code: None,
        },
        Diagnostic {
            path: "domain.rs".into(),
            line: 2,
            column: 1,
            severity: "error".into(),
            message: "b".into(),
            code: None,
        },
    ];
    assert_eq!(state.diagnostics_for("main.rs").len(), 1);
    assert!(state.diagnostics_for("ain.rs").is_empty());
    state.handle_command("/browser open --headless");
    assert!(state.browser_profile.is_none());
    assert!(state.status.contains("Usage: /browser"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn worktree_set_clears_comment_with_empty_quoted_value() {
    let (mut state, _dir) = fresh_state("wt-clear");
    state.handle_command("/worktree set --comment \"first note\"");
    state.handle_command("/worktree set --comment \"\"");
    let meta = state
        .workspace_meta
        .get(&state.cwd.to_string_lossy().to_string());
    assert!(
        meta.is_none_or(|meta| meta.comment.is_empty()),
        "comment must be cleared, status: {}",
        state.status
    );
}
