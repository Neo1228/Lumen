use super::*;

#[test]
fn split_session_is_read_only_and_sidebar_overflow_counts_both_sides() {
    let dir = temp_dir("readonly_overflow");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.new_session();
    let session_id = state
        .sessions()
        .first()
        .map(|session| session.id.clone())
        .unwrap_or_default();
    state.split_tab(
        TabKind::Session(session_id),
        crate::dock::SplitAxis::Horizontal,
    );
    let text = tree(state, 1568.0, 1005.0);
    assert!(text.contains("key=chat.readonly.dock.1"), "{text}");
    assert!(
        text.contains("Read-only · open in primary to reply"),
        "{text}"
    );

    let mut overflow = State::new_with_data_dir(dir.to_path_buf());
    let first = overflow.sessions()[0].clone();
    for index in 0..29 {
        let mut extra = first.clone();
        extra.id = format!("overflow-{index}");
        extra.title = format!("Overflow session {index}");
        overflow.raw().sessions.push(extra);
    }
    *overflow.raw().sidebar_scroll = 5;
    let text = tree(overflow, 1568.0, 1005.0);
    let label = text
        .lines()
        .find(|line| line.contains("key=sessions.more"))
        .expect("sessions overflow row");
    assert!(label.contains("5 above"), "{label}");
    assert!(label.contains("below"), "{label}");
}

#[test]
fn dock_split_secondary_tabs_render_controls() {
    let dir = temp_dir("dock_split");
    let dir2 = temp_dir("dock_split2");
    let dir3 = temp_dir("dock_split3");
    let dir4 = temp_dir("dock_split4");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.toggle_split_terminal();
    let text = tree(state, 1568.0, 1005.0);
    assert!(text.contains("key=resize.split"));
    assert!(text.contains("key=dock.1.tab.terminal"));
    assert!(text.contains("key=dock.1.axis"));
    assert!(text.contains("key=dock.1.close_group"));
    assert!(text.contains("Terminal"));

    let mut state = State::new_with_data_dir(dir2.to_path_buf());
    state.split_tab(TabKind::Settings, crate::dock::SplitAxis::Vertical);
    let text = tree(state, 1568.0, 1005.0);
    assert!(text.contains("key=dock.1.tab.settings"));
    assert!(text.contains("key=resize.split"));

    let mut state = State::new_with_data_dir(dir3.to_path_buf());
    let session_id = state
        .sessions()
        .first()
        .map(|session| session.id.clone())
        .unwrap_or_default();
    // Add a second tab so the primary pane can split its sole session out.
    state.new_session();
    state.split_tab(
        TabKind::Session(session_id.clone()),
        crate::dock::SplitAxis::Horizontal,
    );
    let text = tree(state, 1568.0, 1005.0);
    assert!(text.contains(&format!("key=dock.1.tab.session.{session_id}")));

    // Nested three-group layout: split terminal group vertically with settings.
    let mut state = State::new_with_data_dir(dir4.to_path_buf());
    state.split_tab(TabKind::Terminal, crate::dock::SplitAxis::Horizontal);
    state.split_tab_at(TabKind::Settings, 1, crate::dock::DockEdge::Bottom);
    let text = tree(state, 1568.0, 1005.0);
    assert!(text.contains("key=dock.1.tab.terminal"));
    assert!(text.contains("key=dock.3.tab.settings"));
    assert_eq!(text.matches("key=dock.1.close_group").count(), 1);
    assert_eq!(text.matches("key=dock.3.close_group").count(), 1);
    assert!(
        text.lines()
            .any(|line| line.contains("key=resize.split.") && line.contains(".2 "))
    );
    assert!(
        text.lines()
            .any(|line| line.contains("key=resize.split.") && line.contains(".4 "))
    );

    // Drag preview overlay renders a split hint near a pane edge.
    let dir5 = temp_dir("dock_split5");
    let mut state = State::new_with_data_dir(dir5.to_path_buf());
    state.handle_pointer_down(540.0, 12.0, Some("tab.session.any".into()));
    // Use a real existing session key so the drag actually starts.
    if state.tab_drag().dragging.is_none() {
        let sid = state
            .sessions()
            .first()
            .map(|session| session.id.clone())
            .unwrap_or_default();
        state.handle_pointer_down(540.0, 12.0, Some(format!("tab.session.{sid}")));
    }
    let widths = state.layout_widths();
    let card_x = widths.rail + widths.sidebar;
    let card_w = widths.main - if widths.inspector > 0.0 { 0.0 } else { 6.0 };
    state.handle_pointer_move(
        card_x + card_w - 8.0,
        crate::theme_tokens::APP_HEADER_H + 120.0,
    );
    let text = tree(state, 1568.0, 1005.0);
    assert!(text.contains("Split here"));
}
