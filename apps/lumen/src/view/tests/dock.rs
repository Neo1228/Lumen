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
