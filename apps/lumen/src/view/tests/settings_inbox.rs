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
