//! Workspace list, dialogs, ports, quick commands and blame against real git repositories and a
//! real terminal. Every wait ticks the state until the condition holds (no fixed sleeps).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use lumen_input::KeyInput;

use super::create::WorkspaceAgent;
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
        Self(lumen_common::paths::canonicalize(&dir).unwrap_or(dir))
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
    lumen_common::paths::canonicalize(&root).unwrap_or(root)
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
    lumen_common::paths::canonicalize(&dest).unwrap_or(dest)
}

/// Commit in `dest` and merge it into the main checkout, so it is really merged work.
fn commit_and_merge(root: &Path, dest: &Path, name: &str) {
    assert!(std::fs::write(dest.join(format!("{name}.txt")), "done\n").is_ok());
    git(dest, &["add", "."]);
    git(dest, &["commit", "-q", "-m", name]);
    let head = Command::new("git")
        .arg("-C")
        .arg(dest)
        .args(["rev-parse", "HEAD"])
        .output()
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .unwrap_or_default();
    git(root, &["merge", "-q", "--ff", "--no-edit", &head]);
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

#[test]
fn a_long_project_list_scrolls_and_pages_instead_of_dropping_rows() {
    let scratch = Scratch::new("scroll");
    let root = repo(&scratch);
    for name in [
        "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n",
    ] {
        worktree(&root, name);
    }
    let mut state = live_state(&scratch, &root);
    wait_for(&mut state, |s| {
        s.workspace_list_view()
            .groups
            .first()
            .is_some_and(|group| group.rows.len() == 15)
    });
    let first = state.workspace_section(900.0);
    let Some(first) = first else {
        panic!("a scanned repository has a section");
    };
    assert!(first.hidden > 0, "fifteen cards overflow the budget");
    assert_eq!(first.above, 0);
    let first_row = first.lines.iter().find_map(|line| match line {
        WorkspaceLine::Row(gi, ri) => Some((*gi, *ri)),
        WorkspaceLine::Group(_) => None,
    });
    state.page_workspaces();
    let paged = state.workspace_section(900.0);
    let Some(paged) = paged else {
        panic!("still a section");
    };
    assert!(paged.above > 0, "the page moved the view down");
    let paged_row = paged.lines.iter().find_map(|line| match line {
        WorkspaceLine::Row(gi, ri) => Some((*gi, *ri)),
        WorkspaceLine::Group(_) => None,
    });
    assert_ne!(first_row, paged_row);
    // Paging again until the end is in view; one more press wraps back to the top.
    for _ in 0..10 {
        let hidden = state
            .workspace_section(900.0)
            .map_or(0, |section| section.hidden);
        if hidden == 0 {
            break;
        }
        state.page_workspaces();
    }
    let end = state.workspace_section(900.0);
    assert!(end.is_some_and(|section| section.hidden == 0 && section.above > 0));
    state.page_workspaces();
    assert_eq!(state.nav.list.scroll, 0);
    let _ = state.workspace_section(900.0);
    // The wheel moves the same offset: negative deltas scroll down.
    state.scroll_workspaces(-34.0);
    assert_eq!(state.nav.list.scroll, 1);
    state.scroll_workspaces(500.0);
    assert_eq!(state.nav.list.scroll, 0);
}

#[test]
fn sleep_and_delete_reach_the_nested_worktrees_children_first() {
    let scratch = Scratch::new("nested");
    let root = repo(&scratch);
    let parent = worktree(&root, "parent");
    let child = worktree(&root, "child");
    let grandchild = worktree(&root, "grand");
    let mut state = live_state(&scratch, &root);
    wait_for(&mut state, |s| {
        s.workspace_list_view()
            .groups
            .first()
            .is_some_and(|group| group.rows.len() == 4)
    });
    let key = |path: &Path| path.to_string_lossy().into_owned();
    state.nest_workspace(&key(&child), &key(&parent));
    state.nest_workspace(&key(&grandchild), &key(&child));
    assert_eq!(
        state.workspace_descendants(&key(&parent)),
        vec![key(&grandchild), key(&child)],
        "deepest first"
    );
    // The menu offers the nested rows only for a worktree that has children.
    let labels = |s: &State, path: &Path| -> Vec<String> {
        let index = s
            .workspace_list_view()
            .groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .position(|row| row.path == key(path));
        index
            .map(|index| s.context_menu_entries(&format!("ws.card.{index}")))
            .map(|rows| rows.into_iter().map(|row| row.label).collect())
            .unwrap_or_default()
    };
    assert!(
        labels(&state, &parent)
            .iter()
            .any(|l| l == "Sleep with Nested")
    );
    assert!(
        labels(&state, &parent)
            .iter()
            .any(|l| l == "Delete with Nested")
    );
    assert!(
        !labels(&state, &grandchild)
            .iter()
            .any(|l| l.ends_with("Nested"))
    );

    state.sleep_workspace_with_nested(&key(&parent));
    let prefs = &state.nav.list.prefs;
    assert!(prefs.sleeping.contains(&key(&parent)));
    assert!(prefs.sleeping.contains(&key(&child)));
    assert!(prefs.sleeping.contains(&key(&grandchild)));

    state.open_confirm_delete_workspace_nested(&key(&parent));
    state.confirm_accept();
    wait_for(&mut state, |s| {
        s.workspace_list_view()
            .groups
            .first()
            .is_some_and(|group| group.rows.len() == 1)
    });
    assert!(!parent.exists() && !child.exists() && !grandchild.exists());
    assert!(state.nav.list.prefs.parents.is_empty());
    assert!(state.nav.list.prefs.sleeping.is_empty());
}

#[test]
fn dropping_a_card_on_its_body_nests_and_on_a_gutter_reorders_to_that_level() {
    let scratch = Scratch::new("dragnest");
    let root = repo(&scratch);
    let a = worktree(&root, "a");
    let b = worktree(&root, "b");
    let c = worktree(&root, "c");
    let mut state = live_state(&scratch, &root);
    wait_for(&mut state, |s| {
        s.workspace_list_view()
            .groups
            .first()
            .is_some_and(|group| group.rows.len() == 4)
    });
    let key = |path: &Path| path.to_string_lossy().into_owned();
    let index_of = |s: &State, path: &Path| {
        s.workspace_list_view()
            .groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .position(|row| row.path == key(path))
            .unwrap_or(usize::MAX)
    };
    // A real press, move and release: the hovered zone key decides the drop.
    let (ib, ia) = (index_of(&state, &b), index_of(&state, &a));
    state.hovered = Some(format!("ws.open.{ib}"));
    state.handle_pointer_down(10.0, 10.0, Some(format!("ws.open.{ib}")));
    state.hovered = Some(format!("ws.zone.nest.{ia}"));
    state.handle_pointer_move(10.0, 60.0);
    assert_eq!(
        state.workspace_drag_zone(),
        crate::WorkspaceDropZone::Nest,
        "the card body is the nest zone"
    );
    state.handle_pointer_up(10.0, 60.0, Some(format!("ws.zone.nest.{ia}")));
    assert_eq!(
        state.nav.list.prefs.parents.get(&key(&b)),
        Some(&key(&a)),
        "dropping on the body nests under the target"
    );
    // The top gutter of an unnested card reorders b to that card's level again.
    let (ib, ic) = (index_of(&state, &b), index_of(&state, &c));
    state.hovered = Some(format!("ws.open.{ib}"));
    state.handle_pointer_down(10.0, 10.0, Some(format!("ws.open.{ib}")));
    state.hovered = Some(format!("ws.zone.before.{ic}"));
    state.handle_pointer_move(10.0, 90.0);
    state.handle_pointer_up(10.0, 90.0, Some(format!("ws.zone.before.{ic}")));
    assert!(!state.nav.list.prefs.parents.contains_key(&key(&b)));
    let order: Vec<String> = state
        .workspace_list_view()
        .groups
        .iter()
        .flat_map(|group| group.rows.iter().map(|row| row.path.clone()))
        .collect();
    let (pos_b, pos_c) = (
        order.iter().position(|p| *p == key(&b)),
        order.iter().position(|p| *p == key(&c)),
    );
    assert!(pos_b < pos_c, "b sits in front of c: {order:?}");
    // A parent never lands inside its own subtree.
    state.drop_workspace_row(&key(&c), &key(&a), crate::WorkspaceDropZone::Nest);
    state.drop_workspace_row(&key(&a), &key(&c), crate::WorkspaceDropZone::Nest);
    assert!(!state.nav.list.prefs.parents.contains_key(&key(&a)));
}

#[test]
fn dragging_a_project_header_reorders_the_projects() {
    let scratch = Scratch::new("dragproj");
    let first = repo(&scratch);
    let second = scratch.path().join("other");
    assert!(std::fs::create_dir_all(&second).is_ok());
    git(&second, &["init", "-q", "-b", "main"]);
    assert!(std::fs::write(second.join("b.txt"), "x\n").is_ok());
    git(&second, &["add", "."]);
    git(&second, &["commit", "-q", "-m", "init"]);
    let second = lumen_common::paths::canonicalize(&second).unwrap_or(second);
    let mut state = live_state(&scratch, &first);
    state
        .recent_workspaces
        .push(second.to_string_lossy().into_owned());
    wait_for(&mut state, |s| s.workspace_list_view().groups.len() == 2);
    let roots = |s: &State| -> Vec<String> {
        s.workspace_list_view()
            .groups
            .iter()
            .map(|group| group.root.clone())
            .collect()
    };
    let before = roots(&state);
    // Press the first header, carry it over the second one and release.
    state.hovered = Some("workspaces.repo.0".to_owned());
    state.handle_pointer_down(10.0, 10.0, Some("workspaces.repo.0".to_owned()));
    state.hovered = Some("workspaces.repo.1".to_owned());
    state.handle_pointer_move(10.0, 80.0);
    assert_eq!(
        state.project_drag().and_then(|(_, over)| over),
        Some((before[1].as_str(), true)),
        "moving down lands behind the header under the pointer"
    );
    state.handle_pointer_up(10.0, 80.0, Some("workspaces.repo.1".to_owned()));
    let after = roots(&state);
    assert_eq!(after, vec![before[1].clone(), before[0].clone()]);
    assert!(state.project_drag().is_none());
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
        lumen_common::paths::canonicalize(&created).unwrap_or(created.clone())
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
    commit_and_merge(&root, &merged, "merged");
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
            .is_some_and(|v| v.results.len() == 1 && v.results[0].text == "Removed repo-merged")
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
    commit_and_merge(&root, &late, "late");
    let mut state = live_state(&scratch, &root);
    // The outcome is typed, so a translated line cannot be mistaken for a removal.
    state.set_language(crate::Lang::Ko);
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
    let results = state.cleanup_view().map(|v| v.results).unwrap_or_default();
    assert!(results.iter().any(|result| {
        result.outcome == CleanupOutcome::Skipped
            && result.name == "repo-late"
            && !result.text.starts_with("Skipped")
    }));
    assert!(state.status.text().contains('1'), "{}", state.status.text());
    assert_eq!(state.status.kind(), crate::status::StatusKind::Error);
}

#[test]
fn a_folder_project_is_no_repository_and_can_be_removed_from_above_the_open_one() {
    let scratch = Scratch::new("folder-project");
    let outer = scratch.path().join("code");
    let inner = outer.join("inner");
    assert!(std::fs::create_dir_all(&inner).is_ok());
    // A broken gitfile keeps git from answering for a checkout above the temp directory.
    for folder in [&outer, &inner] {
        assert!(std::fs::write(folder.join(".git"), "not a gitfile").is_ok());
    }
    let mut state = live_state(&scratch, &inner);
    state.remember_folder_project(&outer);
    state.remember_folder_project(&inner);
    wait_for(&mut state, |s| {
        s.is_folder_project(&outer) && s.is_folder_project(&inner)
    });
    let root = outer.to_string_lossy().into_owned();
    state.new_workspace_in_project(&root);
    assert_eq!(state.nav_overlay(), NavOverlay::None);
    let rows = state.workspace_list_view();
    assert!(
        rows.groups.iter().any(|group| group.root == root),
        "the folder is listed"
    );
    // The open workspace is its own project, so the folder above it can go.
    state.remove_project(&root);
    assert!(!state.is_folder_project(&outer));
    state.remember_folder_project(Path::new("/"));
    assert!(!state.nav.list.prefs.folders.contains("/"));
}

fn row_of(state: &State, name: &str) -> Option<WorkspaceRowView> {
    state
        .workspace_list_view()
        .groups
        .into_iter()
        .flat_map(|group| group.rows)
        .find(|row| row.name == name)
}

#[test]
fn cards_warn_when_two_worktrees_change_the_same_file() {
    let scratch = Scratch::new("overlap");
    let root = repo(&scratch);
    let a = worktree(&root, "a");
    let b = worktree(&root, "b");
    assert!(std::fs::write(a.join("a.txt"), "from a\n").is_ok());
    assert!(std::fs::write(b.join("a.txt"), "from b\n").is_ok());
    let mut state = live_state(&scratch, &root);
    wait_for(&mut state, |s| {
        row_of(s, "repo-a").is_some_and(|row| row.overlap.is_some())
    });
    let overlap = row_of(&state, "repo-a").and_then(|row| row.overlap);
    assert!(overlap.is_some_and(|o| o.with == ["repo-b"] && o.files == ["a.txt"]));
}

#[test]
fn the_new_workspace_dialog_fetches_by_default_and_remembers_the_choice() {
    let scratch = Scratch::new("fetch-default");
    let origin = repo(&scratch);
    let clone = scratch.path().join("clone");
    git(
        scratch.path(),
        &[
            "clone",
            "-q",
            &origin.to_string_lossy(),
            &clone.to_string_lossy(),
        ],
    );
    let clone = lumen_common::paths::canonicalize(&clone).unwrap_or(clone);
    git(&origin, &["commit", "-q", "--allow-empty", "-m", "ahead"]);
    git(&clone, &["fetch", "-q"]);
    let mut state = live_state(&scratch, &clone);
    wait_for(&mut state, State::has_workspace_list);
    state.open_new_workspace();
    wait_for(&mut state, |s| {
        s.new_workspace_view()
            .is_some_and(|view| view.branch_count > 0)
    });
    let view = state.new_workspace_view();
    assert!(view.is_some_and(|v| v.fetch_base && v.base_behind.is_none()));

    state.new_workspace_toggle_fetch();
    state.close_nav_overlay();
    state.open_new_workspace();
    wait_for(&mut state, |s| {
        s.new_workspace_view()
            .is_some_and(|view| view.branch_count > 0)
    });
    let view = state.new_workspace_view();
    assert!(view.is_some_and(|v| !v.fetch_base), "the choice is kept");

    // The local branch is what would be branched from, and it is one commit back.
    wait_for(&mut state, |s| {
        s.new_workspace_view()
            .is_some_and(|view| !view.base.text().is_empty())
    });
    while state
        .new_workspace_view()
        .is_some_and(|v| v.base.text() != "main")
    {
        state.new_workspace_cycle_base(1);
    }
    let view = state.new_workspace_view();
    assert_eq!(view.and_then(|v| v.base_behind), Some(1));
}

#[test]
fn a_linear_task_opens_its_page_and_seeds_a_linked_workspace() {
    use lumen_integrations::forge::{ForgeTask, TaskKind};

    let scratch = Scratch::new("tracker");
    let root = repo(&scratch);
    let mut state = live_state(&scratch, &root);
    state.forge.tasks.source = crate::forge_pages::TaskSourceFilter::Linear;
    state.forge.tasks.kind = crate::forge_pages::TaskKindFilter::Issues;
    state.forge.tasks.linear.items = vec![ForgeTask {
        id: "ENG-7".to_owned(),
        title: "Fix the loop".to_owned(),
        source: "linear".to_owned(),
        state: "open".to_owned(),
        url: "https://linear.invalid/ENG-7".to_owned(),
        kind: TaskKind::Issue,
        ..ForgeTask::default()
    }];
    state.open_forge_task(0);
    assert_eq!(state.forge.pr.source, "linear", "opened inside the app");
    assert_eq!(state.forge.pr.selector, "ENG-7");

    state.start_workspace_from_task(0);
    let view = state.new_workspace_view();
    assert!(view.is_some_and(|v| {
        v.name.text() == "eng-7-fix-the-loop" && v.prompt.text().contains("ENG-7 Fix the loop")
    }));
    state.submit_new_workspace();
    wait_for(&mut state, |s| {
        s.cwd.to_string_lossy().contains("eng-7-fix-the-loop")
    });
    let links = state.workspace_links(&state.cwd.to_string_lossy());
    assert!(links.iter().any(|link| link.number == "ENG-7"), "{links:?}");
}

#[cfg(unix)]
#[test]
fn run_starts_the_trusted_script_and_stop_ends_it() {
    let scratch = Scratch::new("run-stop");
    let root = repo(&scratch);
    let mut settings = lumen_workspace::repo_config::load(&root);
    settings.run_script = "echo \"port=$LUMEN_PORT\"; sleep 60".to_owned();
    assert!(lumen_workspace::repo_config::save(&root, &settings).is_ok());
    let mut state = live_state(&scratch, &root);
    let path = root.to_string_lossy().into_owned();

    state.run_worktree(&path);
    assert!(
        !state.worktree_running(&path),
        "an untrusted script does not run"
    );
    state.repo_settings_trust_workspace();
    state.run_worktree(&path);
    assert!(state.worktree_running(&path));
    let port = state.worktree_port(&path);
    wait_for(&mut state, |s| {
        s.term.session.as_ref().is_some_and(|session| {
            session
                .lines()
                .iter()
                .any(|line| line.contains(&format!("port={port}")))
        })
    });
    state.stop_worktree(&path);
    assert!(!state.worktree_running(&path));
}

#[test]
fn a_failed_fetch_still_creates_the_worktree_from_the_local_base() {
    let scratch = Scratch::new("fetch-fail");
    let root = repo(&scratch);
    let gone = scratch.path().join("no-such-remote");
    git(&root, &["remote", "add", "origin", &gone.to_string_lossy()]);
    let mut state = live_state(&scratch, &root);
    wait_for(&mut state, State::has_workspace_list);
    state.open_new_workspace();
    wait_for(&mut state, |s| {
        s.new_workspace_view()
            .is_some_and(|view| view.branch_count > 0)
    });
    assert!(state.new_workspace_view().is_some_and(|v| v.fetch_base));
    text(&mut state, "offline");
    state.submit_new_workspace();
    wait_for(&mut state, |s| {
        s.cwd.to_string_lossy().ends_with("repo-offline")
    });
}

#[test]
fn cleanup_locks_a_worktree_a_queued_prompt_works_in_and_never_calls_a_new_one_safe() {
    let scratch = Scratch::new("cleanup-live");
    let root = repo(&scratch);
    let fresh = worktree(&root, "fresh");
    let mut state = live_state(&scratch, &root);
    state.open_cleanup();
    wait_for(&mut state, |s| {
        s.cleanup_view()
            .is_some_and(|v| v.total == 1 && !v.scanning)
    });
    let view = state
        .cleanup_view()
        .unwrap_or_else(|| panic!("cleanup view"));
    assert_eq!(view.safe, 0, "a branch with no commits is not safe");
    assert!(view.rows.iter().all(|row| row.blocked.is_none()));
    assert!(state.queue_prompt("work".into(), None, Vec::new()));
    if let Some(pending) = state.turn.queue.back_mut() {
        pending.workspace = Some(fresh.to_string_lossy().into_owned());
        pending.held = true;
    }
    state.open_cleanup();
    wait_for(&mut state, |s| {
        s.cleanup_view()
            .is_some_and(|v| v.total == 1 && !v.scanning)
    });
    let view = state
        .cleanup_view()
        .unwrap_or_else(|| panic!("cleanup view"));
    assert!(view.rows.iter().all(|row| row.blocked.is_some()));
}

#[test]
fn create_more_keeps_the_prompt_in_a_chat_of_the_new_worktree() {
    let scratch = Scratch::new("create-more");
    let root = repo(&scratch);
    let mut state = live_state(&scratch, &root);
    assert!(state.add_fake_model("fake", "fake-model", |_, emit| {
        emit(lumen_provider::ChatEvent::Done { text: "ok".into() });
    }));
    state.provider = "fake".into();
    state.model = "fake-model".into();
    open_dialog_ready(&mut state);
    text(&mut state, "fan-out");
    state.new_workspace_pick_agent(WorkspaceAgent::Chat);
    text(&mut state, "write the parser");
    state.new_workspace_toggle_create_more();
    state.handle_key(KeyInput::Enter);
    wait_for(&mut state, |s| {
        s.sessions.iter().any(|session| {
            session
                .messages
                .iter()
                .any(|message| message.text == "write the parser")
        }) && !s.busy()
    });
    assert_eq!(state.cwd, root, "the view stayed");
    assert_eq!(state.nav_overlay(), NavOverlay::NewWorkspace);
}

/// A repository that ignores `.env` and databases, with a merged, clean worktree holding both.
fn ignoring_worktree(scratch: &Scratch) -> (PathBuf, PathBuf) {
    let root = repo(scratch);
    assert!(std::fs::write(root.join(".gitignore"), ".env\n*.db\n").is_ok());
    git(&root, &["add", "."]);
    git(&root, &["commit", "-q", "-m", "ignore local files"]);
    let dest = worktree(&root, "local");
    commit_and_merge(&root, &dest, "local");
    assert!(std::fs::write(dest.join(".env"), "KEY=1\n").is_ok());
    assert!(std::fs::write(dest.join("dev.db"), "rows").is_ok());
    (root, dest)
}

#[test]
fn cleanup_lists_ignored_files_and_does_not_call_the_worktree_safe() {
    let scratch = Scratch::new("cleanup-ignored");
    let (root, dest) = ignoring_worktree(&scratch);
    let mut state = live_state(&scratch, &root);
    wait_for(&mut state, |s| s.workspace_list_view().total == 2);
    state.open_cleanup();
    let view = state
        .cleanup_view()
        .unwrap_or_else(|| panic!("cleanup view"));
    assert_eq!(view.safe, 0, "{view:?}");
    assert!(
        view.rows[0]
            .tags
            .iter()
            .any(|tag| tag.text == "Ignored files: 2"),
        "{view:?}"
    );
    text(&mut state, "a");
    assert_eq!(state.cleanup_view().map(|v| v.selected), Some(0));
    text(&mut state, " ");
    state.handle_key(KeyInput::Enter);
    let listed = state.cleanup_view().map(|v| v.ignored).unwrap_or_default();
    assert_eq!(listed, ["repo-local/.env", "repo-local/dev.db"]);
    // A file that appears after the review keeps the worktree.
    assert!(std::fs::write(dest.join("late.db"), "new").is_ok());
    state.handle_key(KeyInput::Enter);
    wait_for(&mut state, |s| {
        s.cleanup_view()
            .is_some_and(|v| v.phase == CleanupPhase::Done)
    });
    assert!(dest.join("late.db").exists(), "kept");
}

#[test]
fn deleting_a_worktree_asks_before_it_destroys_ignored_files() {
    let scratch = Scratch::new("delete-ignored");
    let (root, dest) = ignoring_worktree(&scratch);
    let mut state = live_state(&scratch, &root);
    wait_for(&mut state, |s| s.workspace_list_view().total == 2);
    let path = dest.to_string_lossy().into_owned();
    state.remove_workspace_row(&path);
    wait_for(&mut state, |s| s.confirm_state().is_some());
    assert!(dest.join(".env").exists(), "nothing went yet");
    let kind = state.confirm_state().map(|c| c.kind.clone());
    assert_eq!(
        kind,
        Some(crate::ConfirmKind::DeleteWorkspaceIgnored {
            path,
            tree: false,
            files: vec![".env".to_owned(), "dev.db".to_owned()],
        })
    );
    state.confirm_accept();
    wait_for(&mut state, |_| !dest.exists());
}

#[test]
fn the_worktree_command_names_ignored_files_instead_of_removing() {
    let scratch = Scratch::new("command-ignored");
    let (root, dest) = ignoring_worktree(&scratch);
    let mut state = live_state(&scratch, &root);
    let said = |s: &State, needle: &str| {
        s.sessions
            .iter()
            .flat_map(|session| &session.messages)
            .any(|message| message.text.contains(needle))
    };
    state.handle_worktree_command(&format!("remove {}", dest.display()));
    wait_for(&mut state, |s| said(s, "--delete-ignored"));
    assert!(dest.join(".env").exists());
    state.handle_worktree_command(&format!("remove {} --delete-ignored", dest.display()));
    wait_for(&mut state, |_| !dest.exists());
}
