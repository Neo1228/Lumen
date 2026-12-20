//! Workspace list, dialogs, ports, quick commands and blame against real git repositories and a
//! real terminal. Every wait ticks the state until the condition holds (no fixed sleeps).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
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

#[test]
fn search_sort_group_and_fold_change_what_the_list_shows() {
    let scratch = Scratch::new("filter");
    let root = repo(&scratch);
    let alpha = worktree(&root, "alpha");
    let _zeta = worktree(&root, "zeta");
    let mut state = live_state(&scratch, &root);
    wait_for(&mut state, |s| s.workspace_list_view().total == 3);
    state.cycle_workspace_sort();
    assert_eq!(state.workspace_list_view().sort, SortBy::Name);
    assert_eq!(
        names(&state.workspace_list_view()),
        ["repo", "repo-alpha", "repo-zeta"]
    );
    state.search = "zet".to_owned();
    assert_eq!(names(&state.workspace_list_view()), ["repo-zeta"]);
    state.search.clear();
    state.toggle_workspace_group_by();
    let flat = state.workspace_list_view();
    assert_eq!(flat.group_by, GroupBy::None);
    assert_eq!(flat.groups.len(), 1);
    assert!(flat.groups[0].name.is_empty());
    state.toggle_workspace_group_by();
    assert_eq!(state.workspace_list_view().group_by, GroupBy::Status);
    state.toggle_workspace_group_by();
    assert_eq!(state.workspace_list_view().group_by, GroupBy::Pr);
    state.toggle_workspace_group_by();
    assert_eq!(state.workspace_list_view().group_by, GroupBy::Repo);
    let root_text = root.to_string_lossy().into_owned();
    state.toggle_workspace_group(&root_text);
    let folded = state.workspace_list_view();
    assert!(folded.groups[0].collapsed && folded.groups[0].rows.is_empty());
    assert_eq!(folded.total, 3, "a folded group still counts its rows");
    // Clicking a row switches the workspace.
    state.toggle_workspace_group(&root_text);
    state.open_workspace_row(&alpha.to_string_lossy());
    assert_eq!(state.cwd, alpha);
}

#[test]
fn sleeping_worktrees_stay_dimmed_in_the_list_and_archived_ones_leave_it() {
    let scratch = Scratch::new("sleep");
    let root = repo(&scratch);
    let old = worktree(&root, "old");
    let gone = worktree(&root, "gone");
    let mut state = live_state(&scratch, &root);
    wait_for(&mut state, |s| s.workspace_list_view().total == 3);
    let old_text = old.to_string_lossy().into_owned();
    let gone_text = gone.to_string_lossy().into_owned();
    state.toggle_workspace_sleep(&old_text);
    state.toggle_workspace_archive(&gone_text);
    // The workspace the app is in and the main checkout cannot be hidden.
    state.toggle_workspace_sleep(&root.to_string_lossy());
    let active = state.workspace_list_view();
    // A sleeping worktree stays in the list (dimmed, with a moon); an archived one leaves it.
    assert_eq!(names(&active), ["repo", "repo-old"], "{active:?}");
    assert_eq!((active.sleeping, active.archived), (1, 1));
    state.set_workspace_view(ViewFilter::Sleeping);
    assert_eq!(names(&state.workspace_list_view()), ["repo-old"]);
    state.set_workspace_view(ViewFilter::Archived);
    assert_eq!(names(&state.workspace_list_view()), ["repo-gone"]);
    // A fresh state with the same data dir remembers both.
    let again = State::new_with_data_dir(scratch.path().join("data"));
    assert!(again.nav.list.prefs.sleeping.contains(&old_text));
    assert!(again.nav.list.prefs.archived.contains(&gone_text));
    // Opening a sleeping worktree wakes it.
    state.open_workspace_row(&old_text);
    assert!(!state.nav.list.prefs.sleeping.contains(&old_text));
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
fn removing_a_worktree_with_uncommitted_work_needs_the_review_step_and_discards_it() {
    let scratch = Scratch::new("cleanup-dirty");
    let root = repo(&scratch);
    let dirty = worktree(&root, "dirty");
    assert!(std::fs::write(dirty.join("scratch.txt"), "x").is_ok());
    let mut state = live_state(&scratch, &root);
    wait_for(&mut state, |s| s.workspace_list_view().total == 2);
    state.open_cleanup();
    state.handle_key(KeyInput::Enter);
    assert_eq!(
        state.cleanup_view().map(|v| v.phase),
        Some(CleanupPhase::Pick),
        "nothing selected"
    );
    text(&mut state, " ");
    state.handle_key(KeyInput::Enter);
    let review = state.cleanup_view();
    assert_eq!(review.as_ref().map(|v| v.discarding), Some(1));
    state.handle_key(KeyInput::Enter);
    wait_for(&mut state, |s| {
        s.cleanup_view()
            .is_some_and(|v| v.phase == CleanupPhase::Done)
    });
    assert!(!dirty.exists());
}

static OPENED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn record_open(url: &str) -> bool {
    if let Ok(mut list) = OPENED.lock() {
        list.push(url.to_owned());
    }
    true
}

#[test]
fn ports_group_by_workspace_and_open_in_the_browser() {
    let scratch = Scratch::new("ports");
    let mut state = State::new_with_data_dir(scratch.path().join("data"));
    state.set_workspace(scratch.path());
    let other = PathBuf::from("/work/other");
    state.seed_ports(vec![
        (8080, 11, "java", &other),
        (3000, 12, "node", scratch.path()),
    ]);
    let ports = state.ports_view();
    assert_eq!(
        ports
            .iter()
            .map(|p| (p.port, p.current))
            .collect::<Vec<_>>(),
        [(3000, true), (8080, false)],
        "the workspace of the app lists first"
    );
    assert_eq!(state.port_count(), 2);
    state.toggle_ports_panel();
    assert_eq!(state.nav_overlay(), NavOverlay::Ports);
    state.term.link_opener = record_open;
    state.handle_key(KeyInput::Enter);
    state.handle_key(KeyInput::Escape);
    assert_eq!(state.nav_overlay(), NavOverlay::None);
    let opened = OPENED.lock().map(|list| list.clone()).unwrap_or_default();
    assert!(
        opened.contains(&"http://localhost:3000".to_owned()),
        "{opened:?}"
    );
}

#[test]
fn a_real_listener_in_the_workspace_shows_up_in_the_ports_scan() {
    let scratch = Scratch::new("ports-live");
    let Ok(listener) = std::net::TcpListener::bind("127.0.0.1:0") else {
        return;
    };
    let Ok(addr) = listener.local_addr() else {
        return;
    };
    let cwd = std::env::current_dir().unwrap_or_default();
    let mut state = live_state(&scratch, &cwd);
    // The scan needs `lsof` (or `ss`); where neither exists there is nothing to assert.
    let has_tool = Command::new("lsof").arg("-v").output().is_ok();
    if !has_tool {
        return;
    }
    state.refresh_ports();
    wait_for(&mut state, |s| {
        s.ports_view().iter().any(|p| p.port == addr.port())
    });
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
fn tab_actions_close_others_close_all_and_move() {
    use lumen_core::tabs::TabKind;
    let scratch = Scratch::new("tabs");
    let mut state = State::new_with_data_dir(scratch.path().join("data"));
    state.show_settings();
    state.open_inbox();
    let primary = lumen_core::dock::PRIMARY_GROUP;
    let before = state.tabs().tabs.clone();
    assert!(before.len() >= 3, "{before:?}");
    let (index, count) = state
        .tab_position(primary, &TabKind::Inbox)
        .unwrap_or((0, 0));
    assert_eq!(count, before.len());
    state.move_tab(primary, &TabKind::Inbox, -1);
    assert_eq!(
        state.tab_position(primary, &TabKind::Inbox).map(|p| p.0),
        Some(index - 1)
    );
    state.close_other_tabs(primary, &TabKind::Inbox);
    // The active session always keeps its tab, so it stays beside the one that was kept.
    let active = state
        .active_session()
        .map(|s| TabKind::Session(s.id.clone()));
    assert!(
        state
            .tabs()
            .tabs
            .iter()
            .all(|tab| *tab == TabKind::Inbox || Some(tab.clone()) == active),
        "{:?}",
        state.tabs().tabs
    );
    assert!(state.tabs().tabs.contains(&TabKind::Inbox));
    state.close_all_tabs(primary);
    assert!(!state.tabs().tabs.is_empty(), "the strip never goes empty");
    assert!(state.can_reopen_closed_tab());
    state.reopen_closed_tab();
    assert!(state.tabs().tabs.contains(&TabKind::Inbox));
    state
        .check_invariants()
        .unwrap_or_else(|err| panic!("{err}"));
}

#[test]
fn the_tab_menu_offers_the_strip_actions() {
    let scratch = Scratch::new("tabmenu");
    let mut state = State::new_with_data_dir(scratch.path().join("data"));
    state.show_settings();
    let labels: Vec<String> = state
        .context_menu_entries("tab.settings")
        .into_iter()
        .map(|entry| entry.label)
        .collect();
    for wanted in [
        "Close tab",
        "Close other tabs",
        "Close all tabs",
        "Move left",
        "Move right",
        "Reopen closed tab",
    ] {
        assert!(
            labels.iter().any(|label| label == wanted),
            "{wanted} in {labels:?}"
        );
    }
}

#[test]
fn usage_reads_in_tokens_and_dollars() {
    let scratch = Scratch::new("usage");
    let mut state = State::new_with_data_dir(scratch.path().join("data"));
    state.total_tokens = 0;
    assert_eq!(state.usage_label(), None);
    state.total_tokens = 12_400;
    state.total_cost = 0.0;
    assert_eq!(state.usage_label().as_deref(), Some("12.4k tokens"));
    state.total_cost = 0.034;
    assert_eq!(state.usage_label().as_deref(), Some("12.4k tokens · $0.03"));
}

#[test]
fn workspace_card_menu_offers_actions_and_renames_removes() {
    use crate::menus::MenuAction;
    let scratch = Scratch::new("ws-menu");
    let root = repo(&scratch);
    let feat = worktree(&root, "feat");
    let other = worktree(&root, "other");
    let mut state = live_state(&scratch, &root);
    wait_for(&mut state, |s| s.workspace_list_view().total == 3);
    let rows: Vec<WorkspaceRowView> = state
        .workspace_list_view()
        .groups
        .into_iter()
        .flat_map(|group| group.rows)
        .collect();
    let feat_index = rows
        .iter()
        .position(|row| row.name == "repo-feat")
        .expect("feat row");
    let main_index = rows.iter().position(|row| row.main).expect("main row");
    let entries = state.context_menu_entries(&format!("ws.open.{feat_index}"));
    let labels: Vec<&str> = entries.iter().map(|row| row.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "Sleep",
            "Mark Unread",
            "Mute Notifications",
            "Delete",
            "Edit Details…",
            "Pin",
            "Move to Status",
            "Hand to bot…",
            "Open in",
            "Copy",
            "Parent & Children",
            "Project Group",
        ]
    );
    assert!(
        entries
            .iter()
            .find(|row| row.label == "Delete")
            .is_some_and(|row| row.enabled)
    );
    let main_entries = state.context_menu_entries(&format!("ws.open.{main_index}"));
    assert!(
        main_entries
            .iter()
            .find(|row| row.label == "Delete")
            .is_some_and(|row| !row.enabled)
    );

    // Rename prefills the command for the row and stores the new display name.
    let feat_text = feat.to_string_lossy().into_owned();
    state.rename_workspace_row(&feat_text);
    assert_eq!(state.cwd, feat);
    assert_eq!(state.draft, "/worktree rename repo-feat");
    state.draft = "/worktree rename Login flow".into();
    state.cursor = state.draft.len();
    state.handle_key(KeyInput::Enter);
    wait_for(&mut state, |s| {
        s.workspace_list_view()
            .groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .any(|row| row.name == "Login flow")
    });
    let reloaded = State::new_with_data_dir(scratch.path().join("data"));
    assert_eq!(
        reloaded
            .nav
            .list
            .prefs
            .titles
            .get(&feat_text)
            .map(String::as_str),
        Some("Login flow")
    );

    // Sleep and archive toggle from the menu actions (the active workspace cannot sleep).
    state.open_workspace_row(&root.to_string_lossy());
    state.run_menu_action(MenuAction::ToggleWorkspaceSleep(feat_text.clone()));
    assert!(state.nav.list.prefs.sleeping.contains(&feat_text));
    state.run_menu_action(MenuAction::ToggleWorkspaceSleep(feat_text.clone()));
    assert!(!state.nav.list.prefs.sleeping.contains(&feat_text));

    // Remove deletes a clean, non-active worktree off the UI thread.
    let other_text = other.to_string_lossy().into_owned();
    state.run_menu_action(MenuAction::RemoveWorkspace(other_text.clone()));
    wait_for(&mut state, |s| {
        !other.exists() && s.workspace_list_view().total == 2
    });
    assert!(state.status.text().contains("Removed workspace"));
}

#[test]
fn blame_chip_click_opens_git_show_in_the_viewer() {
    let scratch = Scratch::new("blame-show");
    let root = repo(&scratch);
    let mut state = live_state(&scratch, &root);
    state.store.clock.freeze();
    state.open_file("a.txt");
    wait_for(&mut state, |s| s.viewer.is_some());
    state.enter_edit_mode();
    state.tick();
    state.store.clock.advance(Duration::from_millis(400));
    wait_for(&mut state, |s| s.blame_chip().is_some());
    state.open_blame_commit();
    wait_for(&mut state, |s| {
        s.viewer
            .as_ref()
            .is_some_and(|viewer| viewer.path.starts_with("git show "))
    });
    let viewer = state.viewer.as_ref().expect("commit viewer");
    assert!(viewer.path.contains("git show"), "{}", viewer.path);
    let text = viewer.lines.join("\n");
    assert!(text.contains("first commit"), "{text}");
}

#[test]
fn pr_cache_badge_rides_workspace_rows_and_hides_when_unknown() {
    let scratch = Scratch::new("pr-badge");
    let root = repo(&scratch);
    let feat = worktree(&root, "feat");
    let mut state = live_state(&scratch, &root);
    wait_for(&mut state, |s| s.workspace_list_view().total == 2);
    let rows = state.workspace_list_view();
    assert!(
        rows.groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .all(|row| row.pr.is_none())
    );
    state.nav.pr.seed(
        &root,
        &[lumen_integrations::forge::PrStatus {
            number: 88,
            title: "Feature".into(),
            state: "OPEN".into(),
            url: "https://pr.internal/pull/88".into(),
            head_ref: "wt/feat".into(),
            base_ref: "main".into(),
            mergeable: "MERGEABLE".into(),
            checks: String::new(),
        }],
    );
    let rows = state.workspace_list_view();
    let feat_row = rows
        .groups
        .iter()
        .flat_map(|group| group.rows.iter())
        .find(|row| row.path == feat.to_string_lossy())
        .expect("feat row");
    let pr = feat_row.pr.as_ref().expect("pr badge");
    assert_eq!(
        (pr.number, pr.label().as_str(), pr.state.as_str()),
        (88, "#88", "open")
    );
    let main_row = rows
        .groups
        .iter()
        .flat_map(|group| group.rows.iter())
        .find(|row| row.main)
        .expect("main row");
    assert!(main_row.pr.is_none());
}

fn commit_file(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    assert!(std::fs::write(&path, text).is_ok());
    git(root, &["add", "."]);
    git(root, &["commit", "-q", "-m", "add file"]);
}

fn trust_repo_settings(scratch: &Scratch, root: &Path, script: &str) {
    assert!(std::fs::create_dir_all(root.join(".lumen")).is_ok());
    let json = format!(
        r#"{{"defaultBase":"main","setupScript":"{script}","setupTimeoutSeconds":30,"includeGlobs":[".env*"],"sparsePresets":[{{"name":"Docs","paths":["docs"]}}]}}"#
    );
    assert!(std::fs::write(root.join(".lumen/repo.json"), json).is_ok());
    let data = scratch.path().join("data");
    let pending = lumen_workspace::repo_config::pending_trust(&data, root)
        .expect("settings offered for trust");
    assert_eq!(lumen_workspace::repo_config::trust(&data, &pending), Ok(()));
}

#[test]
fn workspace_dialog_uses_repo_settings_sparse_script_and_prompt_queue() {
    let scratch = Scratch::new("repo-settings");
    let root = repo(&scratch);
    commit_file(&root, "docs/guide.md", "guide\n");
    commit_file(&root, "src/lib.rs", "pub fn x() {}\n");
    assert!(std::fs::write(root.join(".env.local"), "SECRET=1\n").is_ok());
    trust_repo_settings(&scratch, &root, "printf done > setup-marker; echo building");
    let mut state = live_state(&scratch, &root);
    state.open_new_workspace();
    wait_for(&mut state, |s| {
        s.new_workspace_view()
            .is_some_and(|view| !view.base.is_empty() && view.branch_count > 0)
    });
    let view = state.new_workspace_view().expect("dialog open");
    assert!(view.script_trusted && view.setup_script);
    assert_eq!(view.include_globs, 1);
    assert_eq!(view.preset_count, 1);
    assert_eq!(view.preset_label, "Full checkout");
    text(&mut state, "settings-test");
    // Agent on focuses the prompt, then the queue inside `More options` (focusing it opens the
    // sections).
    state.new_workspace_toggle_agent();
    text(&mut state, "first prompt");
    state.new_workspace_focus(CreateField::Queue);
    assert!(
        state
            .new_workspace_view()
            .is_some_and(|v| v.advanced_open && v.more_open)
    );
    text(&mut state, "queued second");
    state.handle_key(KeyInput::Enter);
    text(&mut state, "queued third");
    state.handle_key(KeyInput::Enter);
    let view = state.new_workspace_view().expect("dialog open");
    assert_eq!(view.queued, ["queued second", "queued third"]);
    assert!(view.queue.is_empty());
    // Queue -> Sparse
    state.handle_key(KeyInput::Tab);
    assert!(
        state
            .new_workspace_view()
            .is_some_and(|v| v.focus == CreateField::Repo)
    );
    state.new_workspace_focus(CreateField::Sparse);
    state.handle_key(KeyInput::Right);
    let view = state.new_workspace_view().expect("dialog open");
    assert_eq!(view.preset_label, "Docs — docs");
    state.submit_new_workspace();
    wait_for(&mut state, |s| s.nav_overlay() == NavOverlay::None);
    let created = scratch.path().join("repo-settings-test");
    assert!(created.join("docs/guide.md").exists());
    assert!(
        !created.join("src/lib.rs").exists(),
        "path outside the sparse preset stays out"
    );
    assert_eq!(
        std::fs::read_to_string(created.join(".env.local"))
            .ok()
            .as_deref(),
        Some("SECRET=1\n")
    );
    assert_eq!(
        std::fs::read_to_string(created.join("setup-marker"))
            .ok()
            .as_deref(),
        Some("done")
    );
    assert_eq!(state.composer().draft, "first prompt");
    // The queued prompts run in order once creation finishes.
    wait_for(&mut state, |s| s.queued_prompts().is_empty());
    assert_eq!(state.last_sent_queued_prompt(), Some("queued third"));
}

#[test]
fn setup_streams_output_and_can_be_cancelled() {
    let scratch = Scratch::new("cancel-setup");
    let root = repo(&scratch);
    trust_repo_settings(&scratch, &root, "echo starting; sleep 600");
    let mut state = live_state(&scratch, &root);
    open_dialog_ready(&mut state);
    text(&mut state, "slow-setup");
    state.submit_new_workspace();
    wait_for(&mut state, |s| {
        s.new_workspace_view()
            .is_some_and(|view| view.log.iter().any(|line| line.contains("sleep 600")))
    });
    assert!(state.new_workspace_view().is_some_and(|view| view.creating));
    state.cancel_new_workspace_setup();
    wait_for(&mut state, |s| s.nav_overlay() == NavOverlay::None);
    let created = scratch.path().join("repo-slow-setup");
    assert!(created.is_dir(), "the worktree is kept after cancel");
    let note = state
        .active_session()
        .map(|session| {
            session
                .messages
                .iter()
                .map(|msg| msg.text.clone())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    assert!(
        note.contains("cancelled"),
        "the cancelled setup is reported: {note}"
    );
}

#[test]
fn linking_an_issue_or_pull_request_prefills_the_dialog() {
    let scratch = Scratch::new("link-fields");
    let root = repo(&scratch);
    let mut state = live_state(&scratch, &root);
    open_dialog_ready(&mut state);
    state.apply_linked_item(LinkedItem {
        kind: LinkKind::Issue,
        number: 42,
        title: "Login redirect fails".into(),
        body: "Steps".into(),
        url: "https://forge.test/team/app/issues/42".into(),
        head_ref: String::new(),
        base_ref: "release".into(),
        state: "open".into(),
    });
    let view = state.new_workspace_view().expect("dialog open");
    assert_eq!(view.name.text(), "issue-42-login-redirect-fails");
    assert_eq!(view.branch, "wt/issue-42-login-redirect-fails");
    assert_eq!(view.base.text(), "release");
    assert!(view.prompt.text().contains("Resolve issue #42"));
    assert!(
        view.link_status
            .as_deref()
            .is_some_and(|label| label.starts_with("Issue #42"))
    );
    // Editing the name drops the linked branch override.
    state.new_workspace_focus(CreateField::Name);
    for _ in 0..64 {
        if state
            .new_workspace_view()
            .is_some_and(|view| view.name.is_empty())
        {
            break;
        }
        state.handle_key(KeyInput::Backspace);
    }
    text(&mut state, "custom");
    let view = state.new_workspace_view().expect("dialog open");
    assert_eq!(view.name.text(), "custom");
    assert_eq!(view.branch, "wt/custom");

    // A pull request uses its head branch and base branch.
    let mut state = live_state(&scratch, &root);
    open_dialog_ready(&mut state);
    state.apply_linked_item(LinkedItem {
        kind: LinkKind::PullRequest,
        number: 7,
        title: "Add dark theme".into(),
        body: "Theme tokens".into(),
        url: "https://forge.test/team/app/pull/7".into(),
        head_ref: "feature/dark".into(),
        base_ref: "main".into(),
        state: "open".into(),
    });
    let view = state.new_workspace_view().expect("dialog open");
    assert_eq!(view.name.text(), "pr-7-add-dark-theme");
    assert_eq!(view.branch, "feature/dark");
    assert!(view.prompt.text().starts_with("Review pull request #7"));
    // A malformed selector reports the error without starting a worker.
    state.new_workspace_focus(CreateField::Link);
    text(&mut state, "not a selector");
    state.new_workspace_lookup_link();
    assert!(
        state
            .new_workspace_view()
            .and_then(|view| view.link_error)
            .is_some()
    );
}

#[test]
fn queued_prompts_run_one_at_a_time_in_order() {
    let scratch = Scratch::new("prompt-queue");
    let mut state = State::new_with_data_dir(scratch.path().join("data"));
    state.provider = "missing-provider".into();
    state.model = "missing-model".into();
    state.set_workspace(scratch.path());
    state.nav.prompt_queue = ["one", "two", "three"]
        .iter()
        .map(|text| (*text).to_owned())
        .collect();
    assert!(state.poll_prompt_queue());
    assert_eq!(state.last_sent_queued_prompt(), Some("one"));
    assert_eq!(state.queued_prompts(), ["two", "three"]);
    assert!(state.poll_prompt_queue());
    assert_eq!(state.last_sent_queued_prompt(), Some("two"));
    assert!(state.poll_prompt_queue());
    assert_eq!(state.last_sent_queued_prompt(), Some("three"));
    assert!(state.queued_prompts().is_empty());
    assert!(!state.poll_prompt_queue());
    let refused = state
        .active_session()
        .map(|session| {
            session
                .messages
                .iter()
                .filter(|msg| msg.text.contains("No model selected"))
                .count()
        })
        .unwrap_or(0);
    assert_eq!(refused, 3);
}

#[test]
fn workspace_board_lists_state_pr_checks_and_quick_actions() {
    let scratch = Scratch::new("board");
    let root = repo(&scratch);
    let feat = worktree(&root, "feat");
    let old = worktree(&root, "old");
    let mut state = live_state(&scratch, &root);
    wait_for(&mut state, |s| s.workspace_list_view().total == 3);
    state.nav.pr.seed(
        &root,
        &[lumen_integrations::forge::PrStatus {
            number: 42,
            title: "Feature".into(),
            state: "OPEN".into(),
            url: "https://forge.test/pull/42".into(),
            head_ref: "wt/feat".into(),
            base_ref: "main".into(),
            mergeable: "MERGEABLE".into(),
            checks: "passing".into(),
        }],
    );
    let old_text = old.to_string_lossy().into_owned();
    state.toggle_workspace_sleep(&old_text);
    state.open_board();
    let view = state.board_view().expect("board open");
    assert_eq!(view.total, 3);
    let feat_row = view
        .rows
        .iter()
        .find(|row| row.path == feat.to_string_lossy())
        .expect("feat row");
    assert_eq!(feat_row.branch, "wt/feat");
    assert_eq!(feat_row.agent_state, "Idle");
    assert_eq!(feat_row.pr.as_ref().map(|pr| pr.number), Some(42));
    assert_eq!(feat_row.ci, "CI passing");
    assert_ne!(feat_row.activity_label, "no commits");
    let old_row = view
        .rows
        .iter()
        .find(|row| row.path == old_text)
        .expect("old row");
    assert!(old_row.sleeping);
    assert_eq!(old_row.agent_state, "Sleeping");

    // Typing goes to the board prompt; the prompt runs in the selected workspace.
    text(&mut state, "refactor the board");
    assert_eq!(state.board_prompt_text(), "refactor the board");
    state.board_run_prompt_path(&feat.to_string_lossy());
    assert_eq!(state.nav_overlay(), NavOverlay::None);
    assert_eq!(state.cwd, feat);
    // The prompt is handed to the chat turn; without a model it stays in the board
    // prompt field for another try.
    assert_eq!(state.board_prompt_text(), "refactor the board");
    assert!(state.last_sent_queued_prompt().is_none());
    let refused = state
        .active_session()
        .map(|session| {
            session
                .messages
                .iter()
                .any(|msg| msg.text.contains("No model selected"))
        })
        .unwrap_or(false);
    assert!(refused, "the prompt was handed to the chat turn");

    // Quick actions: wake a sleeping row, sleep it again, then open it.
    state.open_board();
    state.board_sleep_path(&old_text);
    assert!(!state.nav.list.prefs.sleeping.contains(&old_text));
    state.board_sleep_path(&old_text);
    assert!(state.nav.list.prefs.sleeping.contains(&old_text));
    state.board_open_path(&old_text);
    assert_eq!(state.nav_overlay(), NavOverlay::None);
    assert_eq!(state.cwd, old);
    assert!(!state.nav.list.prefs.sleeping.contains(&old_text));
}

#[test]
fn automations_skip_sleeping_and_archived_workspaces() {
    let scratch = Scratch::new("auto-hidden");
    let workspace = scratch.path().join("ws");
    assert!(std::fs::create_dir_all(&workspace).is_ok());
    let data = scratch.path().join("data");
    let mut state = State::new_with_data_dir(data.clone());
    state.provider = "missing-provider".into();
    state.model = "missing-model".into();
    state.set_workspace(&workspace);
    state.automations.data_dir = data.clone();
    let item = lumen_workspace::automations::add(
        &mut state.automations,
        "nightly",
        "@daily",
        &workspace.to_string_lossy(),
        "check the build",
        "",
    )
    .expect("automation added");
    assert!(
        lumen_workspace::automations::set_enabled(&mut state.automations, &item.id, true).is_ok()
    );
    assert!(lumen_workspace::automations::save(&state.automations).is_ok());
    set_hidden_kind(&data, &workspace, Some(HiddenKind::Sleeping)).expect("workspace sleeps");
    state.run_automation_now(&item.id);
    assert!(
        state.status().contains("skipped_sleeping"),
        "{}",
        state.status()
    );
    set_hidden_kind(&data, &workspace, Some(HiddenKind::Archived)).expect("workspace archived");
    state.run_automation_now(&item.id);
    assert!(
        state.status().contains("skipped_archived"),
        "{}",
        state.status()
    );
    let runs = lumen_workspace::automations::history(&data, 10);
    assert!(
        runs.iter()
            .any(|run| run.status == lumen_workspace::automations::RunStatus::SkippedSleeping)
    );
    assert!(
        runs.iter()
            .any(|run| run.status == lumen_workspace::automations::RunStatus::SkippedArchived)
    );
    set_hidden_kind(&data, &workspace, None).expect("workspace awake");
    state.run_automation_now(&item.id);
    assert!(state.status().contains("ready"), "{}", state.status());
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
fn cleanup_explains_squash_merges_and_filters_by_preset() {
    let scratch = Scratch::new("cleanup-squash");
    let root = repo(&scratch);
    let squashed = worktree(&root, "squashed");
    let open = worktree(&root, "open");
    for (file, body) in [("s1.txt", "1"), ("s2.txt", "2")] {
        assert!(std::fs::write(squashed.join(file), body).is_ok());
        git(&squashed, &["add", "."]);
        git(&squashed, &["commit", "-q", "-m", file]);
    }
    assert!(std::fs::write(open.join("o.txt"), "o").is_ok());
    git(&open, &["add", "."]);
    git(&open, &["commit", "-q", "-m", "open work"]);
    // The base takes the whole branch as one squash commit.
    git(&root, &["merge", "-q", "--squash", "wt/squashed"]);
    git(&root, &["commit", "-q", "-m", "squash the branch"]);
    let mut state = live_state(&scratch, &root);
    wait_for(&mut state, |s| s.workspace_list_view().total == 3);
    state.open_cleanup();
    let view = state
        .cleanup_view()
        .unwrap_or_else(|| panic!("cleanup view"));
    let tags = |view: &CleanupView, name: &str| -> Vec<String> {
        view.rows
            .iter()
            .find(|row| row.name == name)
            .map(|row| row.tags.iter().map(|tag| tag.text.clone()).collect())
            .unwrap_or_default()
    };
    assert!(
        tags(&view, "repo-squashed")
            .iter()
            .any(|t| t == "Squash-merged into main"),
        "{view:?}"
    );
    assert!(tags(&view, "repo-open").iter().any(|t| t == "Not merged"));
    // Counts follow `CleanupFilter::ALL`: all, merged, idle, clean, changed.
    assert_eq!(view.counts[0], 2);
    assert_eq!(view.counts[1], 1, "only the squashed branch is merged");
    state.cleanup_set_filter(CleanupFilter::Merged);
    let merged = state
        .cleanup_view()
        .unwrap_or_else(|| panic!("cleanup view"));
    assert_eq!(merged.rows.len(), 1);
    assert_eq!(merged.rows[0].name, "repo-squashed");
    // The header checkbox ticks the listed row only.
    state.cleanup_toggle_all();
    assert_eq!(
        state.cleanup_view().map(|v| (v.selected, v.all_selected)),
        Some((1, true))
    );
    state.cleanup_toggle_all();
    assert_eq!(state.cleanup_view().map(|v| v.selected), Some(0));
    // Search narrows by name, project and branch.
    state.cleanup_set_filter(CleanupFilter::All);
    state.handle_key(KeyInput::Text("/".to_owned()));
    text(&mut state, "open");
    assert_eq!(state.cleanup_view().map(|v| v.rows.len()), Some(1));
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

#[test]
fn worktrees_of_other_tools_stay_out_of_the_list_until_their_source_is_shown() {
    let scratch = Scratch::new("sources");
    let root = repo(&scratch);
    let inside = root.join(".claude").join("worktrees").join("agent-1");
    let _ = std::fs::create_dir_all(inside.parent().unwrap_or(&root));
    git(
        &root,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "wt/agent-1",
            &inside.to_string_lossy(),
        ],
    );
    let mut state = live_state(&scratch, &root);
    wait_for(&mut state, State::has_workspace_list);
    assert_eq!(names(&state.workspace_list_view()), ["repo"]);
    let hidden = state.hidden_worktrees();
    assert_eq!(hidden.len(), 1, "{hidden:?}");
    assert_eq!(hidden[0].source, "Claude Code");
    state.show_hidden_worktree_source(&hidden[0].path);
    wait_for(&mut state, |state| {
        names(&state.workspace_list_view()).len() == 2
    });
    assert!(state.hidden_worktrees().is_empty());
    // The workspace the app is in is never hidden.
    state.set_worktree_built_in_shown("claude", false);
    let cwd = std::fs::canonicalize(&inside).unwrap_or(inside);
    state.set_workspace(&cwd);
    wait_for(&mut state, |state| {
        names(&state.workspace_list_view())
            .iter()
            .any(|n| n == "agent-1")
    });
}

#[test]
fn pin_mute_and_details_are_real_state_the_menu_and_rows_read() {
    let scratch = Scratch::new("menu-state");
    let root = repo(&scratch);
    let a = worktree(&root, "alpha");
    let b = worktree(&root, "beta");
    let mut state = live_state(&scratch, &root);
    wait_for(&mut state, |s| s.workspace_list_view().total == 3);
    let row = |state: &State, path: &Path| {
        state
            .workspace_list_view()
            .groups
            .into_iter()
            .flat_map(|group| group.rows)
            .find(|row| row.path == path.to_string_lossy())
            .unwrap_or_else(|| panic!("row for {}", path.display()))
    };
    let (a_path, b_path) = (
        a.to_string_lossy().into_owned(),
        b.to_string_lossy().into_owned(),
    );
    // Pinning lifts the row above the others whatever the sort.
    state.toggle_workspace_pin(&b_path);
    assert!(row(&state, &b).pinned && !row(&state, &a).pinned);
    let order: Vec<String> = state
        .workspace_list_view()
        .groups
        .into_iter()
        .flat_map(|group| group.rows)
        .filter(|r| !r.main)
        .map(|r| r.path)
        .collect();
    assert_eq!(order.first(), Some(&b_path), "{order:?}");
    state.toggle_workspace_pin(&b_path);
    assert!(!row(&state, &b).pinned);
    // Muting routes through the notification mute list.
    state.toggle_workspace_mute(&a_path);
    assert!(row(&state, &a).muted);
    state.toggle_workspace_mute(&a_path);
    assert!(!row(&state, &a).muted);
    // Mark unread puts the unread mark on a workspace that is not open; toggling clears it.
    state.toggle_workspace_unread(&a_path);
    assert!(row(&state, &a).unread);
    state.toggle_workspace_unread(&a_path);
    assert!(!row(&state, &a).unread);
    // Edit Details saves name, notes and colour.
    state.open_confirm_rename_workspace(&a_path);
    assert!(state.confirm_state().is_some_and(|c| c.details.is_some()));
    state.confirm_set_color("#3b82f6");
    // The dialog opens with the notes field focused.
    for key in [
        KeyInput::Text("check the flaky test".to_owned()),
        KeyInput::Enter,
    ] {
        state.handle_key(key);
    }
    let saved = row(&state, &a);
    assert_eq!(saved.color, "#3b82f6");
    assert_eq!(saved.notes, "check the flaky test");
    // The menu offers the rows with the state's own labels.
    state.toggle_workspace_pin(&a_path);
    let index = state
        .workspace_list_view()
        .groups
        .into_iter()
        .flat_map(|group| group.rows)
        .position(|r| r.path == a_path)
        .unwrap_or(0);
    let labels: Vec<String> = state
        .context_menu_entries(&format!("ws.card.{index}"))
        .into_iter()
        .map(|entry| entry.label)
        .collect();
    for wanted in ["Edit Details…", "Unpin", "Mute Notifications"] {
        assert!(labels.iter().any(|l| l == wanted), "{wanted} in {labels:?}");
    }
}

#[test]
fn the_new_workspace_dialog_collapses_advanced_and_skips_hidden_fields() {
    let scratch = Scratch::new("sections");
    let root = repo(&scratch);
    let mut state = live_state(&scratch, &root);
    open_dialog_ready(&mut state);
    let view = state.new_workspace_view().expect("dialog open");
    assert!(!view.advanced_open && !view.more_open && !view.from_link);
    // Collapsed with the agent off: Tab walks Repo -> Name -> Repo, never into Prompt, Base,
    // Setup, Sparse or Queue.
    state.new_workspace_focus(CreateField::Repo);
    let mut seen = Vec::new();
    for _ in 0..3 {
        state.handle_key(KeyInput::Tab);
        seen.push(state.new_workspace_view().expect("dialog open").focus);
    }
    assert_eq!(
        seen,
        [CreateField::Name, CreateField::Repo, CreateField::Name]
    );
    // With the agent on the prompt joins the walk.
    state.new_workspace_toggle_agent();
    state.new_workspace_focus(CreateField::Name);
    state.handle_key(KeyInput::Tab);
    assert_eq!(
        state.new_workspace_view().expect("dialog open").focus,
        CreateField::Prompt
    );
    state.new_workspace_toggle_agent();
    // The issue/PR source swaps Name for Link.
    state.new_workspace_set_source(true);
    state.new_workspace_focus(CreateField::Repo);
    state.handle_key(KeyInput::Tab);
    assert_eq!(
        state.new_workspace_view().expect("dialog open").focus,
        CreateField::Link
    );
    state.new_workspace_set_source(false);
    // Opening Advanced adds Base and Setup; More options adds Queue and Sparse.
    state.new_workspace_toggle_advanced();
    state.new_workspace_focus(CreateField::Prompt);
    state.handle_key(KeyInput::Tab);
    assert_eq!(
        state.new_workspace_view().expect("dialog open").focus,
        CreateField::Base
    );
    state.new_workspace_toggle_more();
    state.new_workspace_focus(CreateField::Setup);
    state.handle_key(KeyInput::Tab);
    assert_eq!(
        state.new_workspace_view().expect("dialog open").focus,
        CreateField::Sparse
    );
    // Closing Advanced moves focus off a field that disappears.
    state.new_workspace_focus(CreateField::Base);
    state.new_workspace_toggle_advanced();
    let view = state.new_workspace_view().expect("dialog open");
    assert!(!view.advanced_open);
    assert_eq!(
        view.focus,
        CreateField::Name,
        "the prompt is hidden while the agent is off"
    );
}
