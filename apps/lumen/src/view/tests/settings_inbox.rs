use super::*;

#[test]
fn settings_page_uses_group_cards_with_sentence_case_headings() {
    let dir = temp_dir("settings-groups");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.show_settings();
    let text = tree(state, 1512.0, 948.0);
    assert!(text.contains("\"Appearance\""), "{text}");
    assert!(!text.contains("\"APPEARANCE\""));
    assert!(!text.contains(SETTINGS_GROUP_MARKER));
}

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
fn inbox_rows_keep_keys_and_reveal_the_read_toggle_on_hover() {
    let dir = temp_dir("inboxrow");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("inbox-populated");
    let entry = state.inbox()[0].clone();
    let transparent_icons = |state: &State| {
        let el = inbox_row(state, 0, &entry, 700.0, "", 0);
        fn walk(el: &El, hidden: &mut usize) {
            if let lumen_framework::NodeKind::Icon(spec) = &el.kind {
                *hidden += usize::from(spec.color.a == 0);
            }
            for child in &el.children {
                walk(child, hidden);
            }
        }
        let mut hidden = 0;
        walk(&el, &mut hidden);
        hidden
    };
    let idle = transparent_icons(&state);
    *state.raw().hovered = Some("inbox.entry.0".into());
    assert!(
        transparent_icons(&state) < idle,
        "hover shows the toggle glyph"
    );
    let text = tree(state, 1512.0, 948.0);
    assert!(text.contains("key=inbox.entry.0"));
    assert!(text.contains("key=inbox.toggle.0"));
    assert!(text.contains("key=inbox.clear.0"));
}

#[test]
fn toast_stack_renders_cards_grouping_and_actions() {
    let dir = temp_dir("toast-view");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("toasts");
    state.handle_resize(1512.0, 948.0);
    let mut runtime = runtime_for(state, (1512.0, 948.0));
    let text = runtime.tree_text().to_owned();
    assert!(text.contains("key=toast.stack"), "{text}");
    let (sx, sy, sw, sh) = tree_rect(&text, "key=toast.stack ");
    assert!((sw - 416.0).abs() <= 1.0, "toast stack width {sw}");
    assert!(
        ((1512.0 - 16.0) - (sx + sw)).abs() <= 1.0,
        "right inset {}",
        sx + sw
    );
    assert!(
        ((948.0 - 40.0) - (sy + sh)).abs() <= 1.0,
        "bottom inset {}",
        sy + sh
    );
    assert!(text.contains("Approval needed · run_command"), "{text}");
    assert!(text.contains("Reviewer #1 done ×2"), "{text}");
    assert!(text.contains("Background command failed"), "{text}");
    let approve = first_key(&runtime, "toast.approve.").expect("approve action");
    let open = first_key(&runtime, "toast.open.").expect("open action");
    let dismiss = first_key(&runtime, "toast.dismiss.").expect("dismiss action");
    assert!(is_pressable(&runtime, &approve));
    assert!(is_pressable(&runtime, &open));
    assert!(is_pressable(&runtime, &dismiss));
    assert_eq!(runtime.state().pending_approvals().len(), 1);
    click(&mut runtime, &approve);
    assert!(
        runtime.state().pending_approvals().is_empty(),
        "approve decides the call"
    );
    assert!(
        runtime
            .state()
            .toasts()
            .iter()
            .all(|toast| toast.kind != crate::state::ToastKind::Approval),
        "approved card closes"
    );
    // The stack shows its front card; dismissing it removes exactly that card.
    let before = runtime.state().toasts().len();
    let dismiss = first_key(&runtime, "toast.dismiss.").expect("front card dismiss");
    click(&mut runtime, &dismiss);
    assert!(
        runtime.state().toasts().len() < before,
        "dismiss removes a card"
    );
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

#[test]
fn inbox_page_shows_filters_clear_read_and_open_action() {
    let dir = temp_dir("inbox-filter-view");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("inbox-populated");
    state.toggle_inbox_unread(0);
    state.open_inbox();
    state.handle_resize(1512.0, 1005.0);
    *state.raw().hovered = Some("inbox.entry.0".into());
    let text = tree(state, 1512.0, 1005.0);
    assert!(text.contains("key=inbox.filter.all"), "{text}");
    assert!(text.contains("key=inbox.filter.agent"), "{text}");
    assert!(text.contains("key=inbox.filter.unread"), "{text}");
    assert!(text.contains("key=inbox.clearread"), "{text}");
    assert!(text.contains("key=inbox.open.0"), "{text}");

    let dir = temp_dir("inbox-filter-click");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("inbox-populated");
    state.toggle_inbox_unread(0);
    state.open_inbox();
    state.handle_resize(1512.0, 1005.0);
    let mut runtime = runtime_for(state, (1512.0, 1005.0));
    click(&mut runtime, "inbox.filter.agent");
    assert_eq!(
        runtime.state().inbox_filter(),
        crate::state::InboxFilter::Agent
    );
    let filtered = runtime.tree_text().to_owned();
    assert!(filtered.contains("Worker #2 Done"), "{filtered}");
    assert!(!filtered.contains("Turn complete ·"), "{filtered}");
    click(&mut runtime, "inbox.filter.all");
    assert_eq!(
        runtime.state().inbox_filter(),
        crate::state::InboxFilter::All
    );
    let before = runtime.state().inbox().len();
    click(&mut runtime, "inbox.clearread");
    assert_eq!(runtime.state().inbox().len(), before - 1);
    assert!(runtime.state().inbox().iter().all(|entry| !entry.read));
}
