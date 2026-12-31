use super::*;

#[test]
fn approval_cards_are_titled_by_their_subject() {
    use crate::view::approval::ApprovalKind;
    let cases = [
        (
            "run_command",
            "ls",
            ApprovalKind::Tool,
            "Allow Run command?",
            ("Allow", "Deny"),
        ),
        (
            "plan_review",
            "Edit files",
            ApprovalKind::Plan,
            "Review proposed plan",
            ("Approve plan", "Keep planning"),
        ),
        (
            "auth",
            "https://app.internal/login",
            ApprovalKind::SignIn,
            "Sign-in requested",
            ("Open sign-in page", "Decline"),
        ),
        (
            "ask",
            "Pick one in the terminal",
            ApprovalKind::Terminal,
            "Ask needs you to pick an option in the terminal",
            ("Allow", "Deny"),
        ),
        (
            "question",
            "Which one?",
            ApprovalKind::Question,
            "Question needs an answer",
            ("Allow", "Deny"),
        ),
    ];
    for (tool, detail, kind, title, answers) in cases {
        assert_eq!(ApprovalKind::of(tool, detail), kind, "{tool}");
        let name = crate::view::text::humanize_tool(tool);
        assert_eq!(kind.title(&name), title, "{tool}");
        let (allow, deny) = kind.answers();
        assert_eq!((allow.as_str(), deny.as_str()), answers, "{tool}");
        assert_eq!(kind.is_full(), kind != ApprovalKind::Tool, "{tool}");
    }
}

#[test]
fn widen_is_offered_only_when_the_panel_can_grow() {
    use crate::view::inspector::viewer_header::can_widen;
    // Plenty of centre room: Widen takes everything above the 320px chat column.
    assert!(can_widen(800.0));
    assert!(can_widen(344.0));
    // A few pixels of spare room are not worth a button; none at all is a no-op.
    assert!(!can_widen(340.0));
    assert!(!can_widen(320.0));
    assert!(!can_widen(0.0));
}

#[test]
fn context_menu_rows_show_keymap_shortcut_labels() {
    let dir = temp_dir("context_shortcuts");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.handle_context(700.0, 180.0, Some("tab.settings".into()));
    let close = state.shortcut_label("tab.close");
    assert!(!close.is_empty());
    let horizontal = state.shortcut_label("terminal.splitRight");
    assert!(!horizontal.is_empty());
    let text = tree(state, 1568.0, 1005.0);
    assert!(text.contains(&close), "missing {close} in {text}");
    assert!(text.contains(&horizontal), "missing {horizontal} in {text}");
}

#[test]
fn model_popover_carries_search_groups_rail_and_effort_slider() {
    let dir = temp_dir("modelpop");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.assume_connected();
    state.select_center_chat();
    state.set_picker(PickerKind::Models);
    let text = tree(state, 1512.0, 948.0);
    for key in [
        "key=picker.query",
        "key=picker.list",
        "key=picker.agents",
        "key=effort.slider",
    ] {
        assert!(text.contains(key), "missing {key}");
    }
}
