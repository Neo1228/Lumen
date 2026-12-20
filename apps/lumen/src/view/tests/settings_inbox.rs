use super::*;

#[test]
fn short_time_ago_matches_compact_ages() {
    assert_eq!(short_time_ago(100, 100), "now");
    assert_eq!(short_time_ago(100, 159), "now");
    assert_eq!(short_time_ago(0, 60), "1m");
    assert_eq!(short_time_ago(0, 3 * 3600 + 5), "3h");
    assert_eq!(short_time_ago(0, 2 * 86_400), "2d");
    assert_eq!(short_time_ago(500, 100), "now");
}

#[test]
fn toast_open_jumps_to_the_source_session() {
    let dir = temp_dir("toast-open");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let first = state
        .active_session()
        .map(|session| session.id.clone())
        .unwrap_or_default();
    state.new_session();
    let second = state
        .active_session()
        .map(|session| session.id.clone())
        .unwrap_or_default();
    assert_ne!(first, second);
    state.push_toast(
        crate::state::ToastKind::Turn,
        "Turn complete",
        "done",
        &first,
        None,
    );
    state.handle_resize(1512.0, 948.0);
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    let open = first_key(&runtime, "toast.open.").expect("open action");
    click(&mut runtime, &open);
    assert_eq!(
        runtime.state().active_session().map(|s| s.id.clone()),
        Some(first)
    );
    assert!(runtime.state().toasts().is_empty());
}
