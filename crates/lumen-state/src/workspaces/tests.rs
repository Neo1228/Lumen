//! Workspace list, dialogs, ports, quick commands and blame against real git repositories and a
//! real terminal. Every wait ticks the state until the condition holds (no fixed sleeps).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use lumen_input::KeyInput;

use super::*;
use crate::State;

static COUNTER: AtomicU64 = AtomicU64::new(0);
const CEILING: Duration = Duration::from_secs(60);

/// Tick until `done`; a hang fails the test instead of passing silently.
fn wait_for(state: &mut State, mut done: impl FnMut(&State) -> bool) {
    let end = Instant::now() + CEILING;
    loop {
        state.tick();
        if done(state) {
            return;
        }
        assert!(Instant::now() < end, "timed out waiting for the state");
        std::thread::yield_now();
    }
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("lumen-nav-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        Self(std::fs::canonicalize(&dir).unwrap_or(dir))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=Ada", "-c", "user.email=ada@host.invalid"])
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(args)
        .output();
    match out {
        Ok(out) => {
            assert!(
                out.status.success(),
                "git {args:?}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            String::from_utf8_lossy(&out.stdout).into_owned()
        }
        Err(err) => panic!("cannot run git: {err}"),
    }
}

/// A repository `<scratch>/repo` on `main` with one commit.
fn repo(scratch: &Scratch) -> PathBuf {
    let root = scratch.path().join("repo");
    let _ = std::fs::create_dir_all(&root);
    git(&root, &["init", "-q", "-b", "main"]);
    assert!(std::fs::write(root.join("a.txt"), "one\ntwo\nthree\n").is_ok());
    git(&root, &["add", "."]);
    git(&root, &["commit", "-q", "-m", "first commit"]);
    std::fs::canonicalize(&root).unwrap_or(root)
}

fn worktree(root: &Path, name: &str) -> PathBuf {
    let dest = root
        .parent()
        .map(|parent| parent.join(format!("repo-{name}")))
        .unwrap_or_default();
    git(
        root,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            &format!("wt/{name}"),
            &dest.to_string_lossy(),
        ],
    );
    std::fs::canonicalize(&dest).unwrap_or(dest)
}

fn live_state(scratch: &Scratch, cwd: &Path) -> State {
    let mut state = State::new_with_data_dir(scratch.path().join("data"));
    state.provider = "missing-provider".into();
    state.model = "missing-model".into();
    state.set_workspace(cwd);
    state.enable_nav_scans();
    state
}

fn text(state: &mut State, value: &str) {
    state.handle_key(KeyInput::Text(value.to_owned()));
}

fn names(view: &WorkspaceListView) -> Vec<String> {
    view.groups
        .iter()
        .flat_map(|group| group.rows.iter().map(|row| row.name.clone()))
        .collect()
}

#[test]
fn the_list_groups_worktrees_by_repository_and_marks_the_current_one() {
    let scratch = Scratch::new("list");
    let root = repo(&scratch);
    let feat = worktree(&root, "feat");
    let mut state = live_state(&scratch, &feat);
    wait_for(&mut state, State::has_workspace_list);
    let view = state.workspace_list_view();
    assert_eq!(view.groups.len(), 1, "{view:?}");
    assert_eq!(view.groups[0].name, "repo");
    assert_eq!(view.groups[0].rows.len(), 2);
    let active: Vec<&str> = view.groups[0]
        .rows
        .iter()
        .filter(|row| row.active)
        .map(|row| row.name.as_str())
        .collect();
    assert_eq!(active, ["repo-feat"]);
    let main = view.groups[0].rows.iter().find(|row| row.main);
    assert_eq!(main.map(|row| row.branch.as_str()), Some("main"));
    // The sidebar plan accounts for the section it draws.
    let section = state.workspace_section(900.0);
    assert!(section.is_some_and(|section| section.height > 0.0 && !section.lines.is_empty()));
}

fn open_dialog_ready(state: &mut State) {
    state.open_new_workspace();
    wait_for(state, |s| {
        s.new_workspace_view()
            .is_some_and(|view| view.branch_count > 0 && !view.base.is_empty())
    });
}

#[test]
fn the_new_workspace_dialog_creates_a_worktree_with_includes_and_setup_hooks() {
    let scratch = Scratch::new("create");
    let root = repo(&scratch);
    assert!(std::fs::write(root.join(".env"), "SECRET=1\n").is_ok());
    assert!(std::fs::write(root.join(".worktreeinclude"), ".env\n").is_ok());
    assert!(std::fs::create_dir_all(root.join(".lumen")).is_ok());
    assert!(
        std::fs::write(
            root.join(".lumen/hooks.json"),
            r#"{"on_worktree_created":["touch setup-ran"]}"#
        )
        .is_ok()
    );
    let mut state = live_state(&scratch, &root);
    if let Some(pending) = lumen_workspace::hooks::pending_trust(&state.data_dir, &root) {
        assert_eq!(
            lumen_workspace::hooks::trust(&state.data_dir, &pending),
            Ok(())
        );
    }
    open_dialog_ready(&mut state);
    let view = state.new_workspace_view();
    assert_eq!(view.as_ref().map(|v| v.base.before.as_str()), Some("main"));
    assert_eq!(
        view.as_ref().map(|v| (v.include_entries, v.hook_commands)),
        Some((1, 1))
    );
    // An empty name cannot be created and says why.
    state.handle_key(KeyInput::Enter);
    assert!(
        state
            .new_workspace_view()
            .is_some_and(|v| v.error.as_deref() == Some("Name is required"))
    );
    text(&mut state, "login-fix");
    // The prompt joins the tab order once the agent is on (`Advanced` is collapsed, so Base is
    // skipped); turning the agent on focuses it.
    state.new_workspace_toggle_agent();
    assert!(
        state
            .new_workspace_view()
            .is_some_and(|v| v.focus == CreateField::Prompt)
    );
    text(&mut state, "fix the login redirect");
    state.handle_key(KeyInput::Enter);
    assert!(state.new_workspace_view().is_some_and(|v| v.creating));
    wait_for(&mut state, |s| s.nav_overlay() == NavOverlay::None);
    let created = root
        .parent()
        .map(|p| p.join("repo-login-fix"))
        .unwrap_or_default();
    assert_eq!(
        state.cwd,
        std::fs::canonicalize(&created).unwrap_or(created.clone())
    );
    assert_eq!(
        std::fs::read_to_string(created.join(".env"))
            .ok()
            .as_deref(),
        Some("SECRET=1\n")
    );
    assert!(
        created.join("setup-ran").exists(),
        "the trusted setup hook ran in the worktree"
    );
    assert_eq!(
        git(&created, &["branch", "--show-current"]).trim(),
        "wt/login-fix"
    );
    assert_eq!(state.composer().draft, "fix the login redirect");
    assert!(state.session_title().contains("login-fix"));
    wait_for(&mut state, |s| {
        names(&s.workspace_list_view()).contains(&"repo-login-fix".to_owned())
    });
}

#[test]
fn an_existing_directory_or_a_bad_name_blocks_creation_with_a_message() {
    let scratch = Scratch::new("create-bad");
    let root = repo(&scratch);
    let _taken = worktree(&root, "taken");
    let mut state = live_state(&scratch, &root);
    open_dialog_ready(&mut state);
    text(&mut state, "taken");
    let problem = state.new_workspace_view().and_then(|view| view.problem);
    assert!(
        problem.is_some_and(|p| p.contains("already exists")),
        "name collision"
    );
    state.handle_key(KeyInput::Escape);
    assert_eq!(state.nav_overlay(), NavOverlay::None);
    open_dialog_ready(&mut state);
    text(&mut state, "bad name");
    assert!(state.new_workspace_view().and_then(|v| v.problem).is_some());
    state.handle_key(KeyInput::Enter);
    assert!(
        state
            .new_workspace_view()
            .is_some_and(|v| v.error.is_some() && !v.creating)
    );
}

#[test]
fn cleanup_lists_evidence_and_removes_only_what_was_confirmed() {
    let scratch = Scratch::new("cleanup");
    let root = repo(&scratch);
    let merged = worktree(&root, "merged");
    let dirty = worktree(&root, "dirty");
    let ahead = worktree(&root, "ahead");
    assert!(std::fs::write(dirty.join("scratch.txt"), "x").is_ok());
    assert!(std::fs::write(ahead.join("new.txt"), "n").is_ok());
    git(&ahead, &["add", "."]);
    git(&ahead, &["commit", "-q", "-m", "ahead"]);
    let mut state = live_state(&scratch, &root);
    wait_for(&mut state, |s| s.workspace_list_view().total == 4);
    state.open_cleanup();
    let view = state.cleanup_view();
    assert_eq!(
        view.as_ref().map(|v| v.total),
        Some(3),
        "main stays out: {view:?}"
    );
    let view = view.unwrap_or_else(|| panic!("cleanup view"));
    assert_eq!(
        view.safe, 1,
        "only the merged clean worktree is free to remove"
    );
    let tags = |name: &str| -> Vec<String> {
        view.rows
            .iter()
            .find(|row| row.name == name)
            .map(|row| row.tags.iter().map(|tag| tag.text.clone()).collect())
            .unwrap_or_default()
    };
    assert!(tags("repo-merged").iter().any(|t| t == "Merged into main"));
    assert!(tags("repo-merged").iter().any(|t| t == "Clean"));
    assert!(tags("repo-dirty").iter().any(|t| t == "1 uncommitted"));
    assert!(tags("repo-ahead").iter().any(|t| t == "Not merged"));
    // `a` selects the safe one; Enter asks again; Escape steps back without deleting.
    text(&mut state, "a");
    assert_eq!(state.cleanup_view().map(|v| v.selected), Some(1));
    state.handle_key(KeyInput::Enter);
    assert_eq!(
        state.cleanup_view().map(|v| v.phase),
        Some(CleanupPhase::Confirm)
    );
    state.handle_key(KeyInput::Escape);
    assert_eq!(
        state.cleanup_view().map(|v| v.phase),
        Some(CleanupPhase::Pick)
    );
    assert!(merged.exists());
    state.handle_key(KeyInput::Enter);
    state.handle_key(KeyInput::Enter);
    wait_for(&mut state, |s| {
        s.cleanup_view()
            .is_some_and(|v| v.phase == CleanupPhase::Done)
    });
    assert!(!merged.exists(), "the confirmed worktree is gone");
    assert!(
        dirty.exists() && ahead.exists(),
        "unselected worktrees stay"
    );
    assert!(
        state
            .cleanup_view()
            .is_some_and(|v| v.results == ["Removed repo-merged"])
    );
    state.handle_key(KeyInput::Enter);
    assert_eq!(state.nav_overlay(), NavOverlay::None);
    wait_for(&mut state, |s| s.workspace_list_view().total == 3);
}

#[test]
fn quick_commands_are_saved_in_the_data_dir_and_typed_into_the_terminal() {
    let scratch = Scratch::new("quick");
    let mut state = State::new_with_data_dir(scratch.path().join("data"));
    state.set_workspace(scratch.path());
    // No command yet: the menu opens the manager instead of an empty list.
    state.open_quick_menu();
    assert_eq!(state.nav_overlay(), NavOverlay::QuickManage);
    state.handle_key(KeyInput::Enter);
    assert!(
        state
            .quick_manage_view()
            .is_some_and(|v| v.error.as_deref() == Some("Command is required"))
    );
    // A failed add leaves the cursor on the command; go back to the label.
    state.quick_manage_focus(QuickField::Label);
    text(&mut state, "Sum");
    state.handle_key(KeyInput::Tab);
    text(&mut state, "echo QUICK_$((20+22))");
    state.handle_key(KeyInput::Enter);
    assert_eq!(state.quick_commands().len(), 1);
    assert_eq!(state.quick_commands()[0].label, "Sum");
    assert!(state.quick_commands()[0].enter);
    let saved = std::fs::read_to_string(scratch.path().join("data/quick-commands.json"))
        .unwrap_or_default();
    assert!(saved.contains("echo QUICK_$((20+22))"), "{saved}");
    state.handle_key(KeyInput::Escape);
    assert_eq!(
        State::new_with_data_dir(scratch.path().join("data"))
            .quick_commands()
            .len(),
        1,
        "a new run loads them"
    );
    #[cfg(unix)]
    {
        state.open_quick_menu();
        assert_eq!(state.nav_overlay(), NavOverlay::QuickMenu);
        state.handle_key(KeyInput::Enter);
        assert_eq!(state.nav_overlay(), NavOverlay::None);
        wait_for(&mut state, |s| {
            s.terminal_screen()
                .is_some_and(|(lines, ..)| lines.iter().any(|line| line.trim() == "QUICK_42"))
        });
    }
    state.remove_quick_command(0);
    assert!(state.quick_commands().is_empty());
}

#[test]
fn blame_names_the_author_of_the_line_under_the_caret() {
    let scratch = Scratch::new("blame");
    let root = repo(&scratch);
    let mut state = live_state(&scratch, &root);
    state.store.clock.freeze();
    state.open_file("a.txt");
    wait_for(&mut state, |s| s.viewer.is_some());
    state.enter_edit_mode();
    state.tick();
    state.store.clock.advance(Duration::from_millis(400));
    wait_for(&mut state, |s| s.blame_chip().is_some());
    let chip = state.blame_chip().unwrap_or_default();
    assert!(chip.starts_with("Ada"), "{chip}");
    assert!(chip.ends_with("first commit"), "{chip}");
    // Without an editor the chip goes away.
    state.exit_edit_mode();
    state.close_viewer();
    state.tick();
    assert_eq!(state.blame_chip(), None);
}

#[test]
fn repository_settings_pane_saves_and_trusts_repo_json() {
    let scratch = Scratch::new("repo-pane");
    let root = repo(&scratch);
    let data = scratch.path().join("data");
    let mut state = State::new_with_data_dir(data.clone());
    state.set_workspace(&root);
    state.settings_set_text(crate::SettingsField::RepoBase, "main");
    state.settings_set_text(crate::SettingsField::RepoScript, "echo setup");
    state.settings_set_text(crate::SettingsField::RepoTimeout, "45");
    state.settings_set_text(crate::SettingsField::RepoGlobs, "*.env, config/{a,b}.toml");
    state.settings_repo_save();
    let settings = lumen_workspace::repo_config::load(&root);
    assert_eq!(settings.default_base, "main");
    assert_eq!(settings.setup_script, "echo setup");
    assert_eq!(settings.setup_timeout_seconds, 45);
    assert_eq!(settings.include_globs, ["*.env", "config/{a,b}.toml"]);
    assert_eq!(
        lumen_workspace::repo_config::trust_state(&data, &root),
        Ok(lumen_workspace::repo_config::TrustState::Pending { changed: false })
    );
    state.repo_settings_trust_workspace();
    assert!(lumen_workspace::repo_config::load_trusted(&data, &root).is_some());
    assert_eq!(
        state.settings_repo_trust(),
        crate::WorkspaceMcpTrust::Trusted
    );
    state.repo_settings_untrust_workspace();
    assert!(lumen_workspace::repo_config::load_trusted(&data, &root).is_none());
    // An invalid timeout is refused and leaves the saved file alone.
    state.settings_set_text(crate::SettingsField::RepoTimeout, "soon");
    state.settings_repo_save();
    assert_eq!(
        lumen_workspace::repo_config::load(&root).setup_timeout_seconds,
        45
    );
}

#[test]
fn cleanup_skips_a_worktree_that_gained_work_after_the_review() {
    let scratch = Scratch::new("cleanup-recheck");
    let root = repo(&scratch);
    let late = worktree(&root, "late");
    let mut state = live_state(&scratch, &root);
    wait_for(&mut state, |s| s.workspace_list_view().total == 2);
    state.open_cleanup();
    text(&mut state, "a");
    state.handle_key(KeyInput::Enter);
    // Work lands between the review and the confirmation.
    assert!(std::fs::write(late.join("late.txt"), "new work").is_ok());
    state.handle_key(KeyInput::Enter);
    wait_for(&mut state, |s| {
        s.cleanup_view()
            .is_some_and(|v| v.phase == CleanupPhase::Done)
    });
    assert!(late.exists(), "the re-check keeps the worktree");
    assert!(state.cleanup_view().is_some_and(|v| {
        v.results
            .iter()
            .any(|line| line.starts_with("Skipped repo-late"))
    }));
}
