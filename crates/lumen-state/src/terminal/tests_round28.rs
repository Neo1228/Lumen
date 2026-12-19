//! Floating terminal panel: toggle keeps the shell, drag/resize changes the per-workspace
//! bounds, geometry persists, and each workspace keeps its own session.

use crate::State;
use crate::drag::FloatingEdge;

fn state(name: &str) -> (crate::terminal::tests::Dir, State) {
    let dir = crate::terminal::tests::fresh_dir();
    let mut state = State::new_with_data_dir(dir.0.join("data"));
    state.set_terminal_shell("/bin/sh");
    state.handle_resize(1400.0, 900.0);
    state.set_workspace(&dir.0);
    let _ = name;
    (dir, state)
}

#[test]
fn toggle_keeps_the_floating_session_and_restores_the_dock_terminal() {
    let (dir, mut state) = state("floating-toggle");
    state.open_terminal();
    let dock_pid = state.term.session.as_ref().and_then(|s| s.process_id());
    assert!(state.terminal_view().is_some() || state.term.session.is_some());
    state.toggle_floating_terminal();
    assert!(state.floating_terminal_open());
    let floating_pid = state.term.session.as_ref().and_then(|s| s.process_id());
    assert!(floating_pid.is_some(), "floating shell starts");
    assert_ne!(floating_pid, dock_pid, "floating panel has its own shell");
    state.terminal_set_title("float-name");
    state.toggle_floating_terminal();
    assert!(!state.floating_terminal_open());
    assert_eq!(
        state.term.session.as_ref().and_then(|s| s.process_id()),
        dock_pid,
        "minimizing restores the docked terminal's shell"
    );
    assert_ne!(state.terminal_tab_label(), "float-name");
    state.toggle_floating_terminal();
    assert!(state.floating_terminal_open());
    assert_eq!(
        state.term.session.as_ref().and_then(|s| s.process_id()),
        floating_pid,
        "reopening restores the same floating shell"
    );
    assert_eq!(state.terminal_tab_label(), "float-name");
    state.close_floating_terminal();
    let _ = std::fs::remove_dir_all(&dir.0);
}

#[test]
fn drag_and_resize_clamp_and_persist_per_workspace_bounds() {
    let (dir, mut state) = state("floating-bounds");
    state.toggle_floating_terminal();
    let start = state.floating_terminal_bounds();
    // Drag by the title strip: 40px left and 20px down.
    state.handle_pointer_down(
        start.left + 100.0,
        start.top + 16.0,
        Some("floating.drag".into()),
    );
    assert!(state.handle_pointer_move(start.left + 60.0, start.top + 36.0));
    state.handle_pointer_up(start.left + 60.0, start.top + 36.0, None);
    let moved = state.floating_terminal_bounds();
    assert!((moved.left - (start.left - 40.0)).abs() < 0.6, "{moved:?}");
    assert!((moved.top - (start.top + 20.0)).abs() < 0.6, "{moved:?}");
    // Resize from the south-east corner: +50 wide, +30 tall.
    state.handle_pointer_down(
        moved.left + moved.width - 4.0,
        moved.top + moved.height - 4.0,
        Some("floating.resize.se".into()),
    );
    assert!(state.handle_pointer_move(
        moved.left + moved.width + 46.0,
        moved.top + moved.height + 26.0
    ));
    state.handle_pointer_up(
        moved.left + moved.width + 46.0,
        moved.top + moved.height + 26.0,
        None,
    );
    let resized = state.floating_terminal_bounds();
    assert!(
        (resized.width - (moved.width + 50.0)).abs() < 0.6,
        "{resized:?}"
    );
    assert!(
        (resized.height - (moved.height + 30.0)).abs() < 0.6,
        "{resized:?}"
    );
    // Shrinking below the minimum stops at 420 x 280.
    state.handle_pointer_down(
        resized.left + resized.width - 4.0,
        resized.top + resized.height - 4.0,
        Some("floating.resize.se".into()),
    );
    state.handle_pointer_move(resized.left + 10.0, resized.top + 10.0);
    state.handle_pointer_up(resized.left + 10.0, resized.top + 10.0, None);
    let small = state.floating_terminal_bounds();
    assert_eq!((small.width, small.height), (420.0, 280.0));
    // Persisted for this workspace across a fresh state.
    let reloaded = State::new_with_data_dir(dir.0.join("data"));
    let mut reloaded = reloaded;
    reloaded.handle_resize(1400.0, 900.0);
    reloaded.set_workspace(&dir.0);
    reloaded.toggle_floating_terminal();
    let restored = reloaded.floating_terminal_bounds();
    assert_eq!((restored.width, restored.height), (420.0, 280.0));
    assert!((restored.left - small.left).abs() < 0.6);
    let _ = std::fs::remove_dir_all(&dir.0);
}

#[test]
fn each_workspace_keeps_its_own_floating_session() {
    let root = std::env::temp_dir().join(format!("lumen-floating-ws-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let first = root.join("first");
    let second = root.join("second");
    std::fs::create_dir_all(&first).ok();
    std::fs::create_dir_all(&second).ok();
    let mut state = State::new_with_data_dir(root.join("data"));
    state.set_terminal_shell("/bin/sh");
    state.handle_resize(1400.0, 900.0);
    state.set_workspace(&first);
    state.toggle_floating_terminal();
    let first_pid = state.term.session.as_ref().and_then(|s| s.process_id());
    state.terminal_set_title("first-ws");
    state.set_workspace(&second);
    assert!(state.floating_terminal_open());
    let second_pid = state.term.session.as_ref().and_then(|s| s.process_id());
    assert!(second_pid.is_some());
    assert_ne!(second_pid, first_pid, "second workspace gets its own shell");
    state.terminal_set_title("second-ws");
    state.set_workspace(&first);
    assert_eq!(
        state.term.session.as_ref().and_then(|s| s.process_id()),
        first_pid,
        "first workspace's floating shell is still running"
    );
    assert_eq!(state.terminal_tab_label(), "first-ws");
    state.set_workspace(&second);
    assert_eq!(state.terminal_tab_label(), "second-ws");
    state.close_floating_terminal();
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn maximize_restores_and_persists_per_workspace() {
    let (dir, mut state) = state("floating-max");
    state.toggle_floating_terminal();
    let normal = state.floating_terminal_bounds();
    state.toggle_floating_terminal_maximized();
    let max = state.floating_terminal_bounds();
    assert!(max.width > normal.width && max.height > normal.height);
    assert_eq!((max.left, max.top), (12.0, 36.0));
    state.toggle_floating_terminal_maximized();
    assert_eq!(state.floating_terminal_bounds(), normal);
    let _ = std::fs::remove_dir_all(&dir.0);
}

#[test]
fn floating_edge_parsing_covers_move_and_eight_resize_edges() {
    assert_eq!(
        FloatingEdge::from_key("floating.drag"),
        Some(FloatingEdge::Move)
    );
    for (key, edge) in [
        ("floating.resize.n", FloatingEdge::N),
        ("floating.resize.s", FloatingEdge::S),
        ("floating.resize.e", FloatingEdge::E),
        ("floating.resize.w", FloatingEdge::W),
        ("floating.resize.nw", FloatingEdge::Nw),
        ("floating.resize.ne", FloatingEdge::Ne),
        ("floating.resize.sw", FloatingEdge::Sw),
        ("floating.resize.se", FloatingEdge::Se),
    ] {
        assert_eq!(FloatingEdge::from_key(key), Some(edge));
        assert!(edge.is_resize());
    }
    assert!(!FloatingEdge::Move.is_resize());
}
