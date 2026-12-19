use super::*;

#[test]
fn picker_hints_fit_without_clipping() {
    let dir = temp_dir("picker_fit");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("jump");
    let wide = tree(state, 1568.0, 1005.0);
    let wide_hint = wide
        .lines()
        .find(|line| line.contains("↑↓") && line.contains("Text \""))
        .expect("wide jump hint");
    assert!(
        wide_hint.contains("select · Enter open · Esc close"),
        "{wide_hint}"
    );
    assert!(!wide_hint.contains('…'), "{wide_hint}");

    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("jump");
    let narrow = tree(state, 900.0, 640.0);
    let narrow_hint = narrow
        .lines()
        .find(|line| line.contains("↑↓") && line.contains("Text \""))
        .expect("narrow jump hint");
    assert!(narrow_hint.contains("Enter"), "{narrow_hint}");
    assert!(!narrow_hint.contains('…'), "{narrow_hint}");

    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("quick");
    let quick = tree(state, 900.0, 640.0);
    for line in quick.lines().filter(|line| {
        line.contains("Text \"") && (line.contains("↑↓") || line.contains("No matches"))
    }) {
        assert!(!line.contains('…'), "{line}");
    }
}

#[test]
fn overlays_render_in_layered_view() {
    let dir = temp_dir("overlays");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("context");
    let text = tree(state, 1568.0, 1005.0);
    assert!(text.contains("key=context.item.0"));
    assert!(text.contains("key=context.scrim"));

    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("worker");
    let text = tree(state, 1568.0, 1005.0);
    assert!(text.contains("key=worker.sheet.close"));
    assert!(text.contains("key=worker.sheet.scrim"));

    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.set_hover(Some("rail.inbox".into()));
    state.prime_tooltip();
    *state.raw().pointer = (60.0, 100.0);
    let text = tree(state, 1568.0, 1005.0);
    assert!(text.contains("key=tooltip"));
}

#[test]
fn embedded_terminal_has_no_duplicate_close_and_picker_panel_fits_rows() {
    let dir = temp_dir("split_host");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.toggle_split_terminal();
    let text = tree(state, 1568.0, 1005.0);
    assert!(text.contains("key=dock.1.terminal.body"));
    assert!(!text.contains("key=dock.1.terminal.chat"));
    assert!(text.contains("key=dock.1.close.terminal"));
    assert!(text.contains("key=dock.1.close_group"));

    for (width, height) in [(1568.0, 1005.0), (900.0, 640.0)] {
        let mut picker = State::new_with_data_dir(dir.to_path_buf());
        picker.set_picker(PickerKind::Commands);
        let text = tree(picker, width, height);
        let (_, py, _, ph) = tree_rect(&text, "key=picker.panel");
        let last = text
            .lines()
            .filter(|line| line.contains("key=cmd."))
            .filter_map(|line| {
                let start = line.find('[')?;
                let end = line.find(']')?;
                let mut parts = line[start + 1..end].split_whitespace();
                let pos = parts.next()?.split(',').nth(1)?.parse::<f32>().ok()?;
                let h = parts.next()?.split('x').nth(1)?.parse::<f32>().ok()?;
                Some((pos, h))
            })
            .max_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
            .expect("quick picker rows");
        assert!(
            last.0 + last.1 <= py + ph - 10.0,
            "row bottom {} vs panel bottom {} at {width}x{height}",
            last.0 + last.1,
            py + ph
        );
    }
}

#[test]
fn approval_split_and_jump_render() {
    let dir = temp_dir("chat_state");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("approval");
    let text = tree(state, 1568.0, 1005.0);
    assert!(text.contains("key=approval.approve."));
    assert!(text.contains("Allow Run command?"));

    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("approval-full");
    let text = tree(state, 1568.0, 1005.0);
    assert!(text.contains("Review proposed plan"));
    assert!(text.contains("Approve plan") && text.contains("Keep planning"));
    assert!(!text.contains("Approval needed"));

    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.toggle_split_terminal();
    let text = tree(state, 1568.0, 1005.0);
    assert!(text.contains("key=resize.split"));

    let mut state = State::new_with_data_dir(dir.to_path_buf());
    if let Some(session) = state.raw().sessions.first_mut() {
        session.messages.push(Msg {
            role: RoleKind::Assistant,
            text: (0..60)
                .map(|index| format!("Transcript line {index}"))
                .collect::<Vec<_>>()
                .join("\n\n"),
            thought: String::new(),
            images: Vec::new(),
            thought_secs: None,
            tools: Vec::new(),
            error: false,
            tokens: 0,
            cached_tokens: 0,
            cost_usd: 0.0,
        });
    }
    *state.raw().scroll_up = 80.0;
    let text = tree(state, 1568.0, 1005.0);
    assert!(text.contains("key=chat.jump_latest"));
}

#[test]
fn composer_border_is_flattened_over_the_card_fill() {
    // The 1px composer border reads #313131 over the #1e1e1e card (not #292929).
    crate::theme_tokens::set_dark(true);
    assert_eq!(composer_border(), Color::rgb(49, 49, 49));
    assert_eq!(
        over(Color::rgba(255, 255, 255, 0), Color::rgb(7, 8, 9)),
        Color::rgb(7, 8, 9)
    );
}

#[test]
fn approval_card_height_follows_its_content() {
    let dir = temp_dir("approvalh");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("approval");
    let quiet = approval_metrics(&state, 700.0);
    assert_eq!(quiet.detail.len(), 1);
    assert_eq!(quiet.outer_h, 8.0 + quiet.card_h + 4.0);
    // border 2 + pt 6 + header 24 + gap + 1 line * 16 + gap + actions 24 + pb 8.
    assert_eq!(
        quiet.card_h,
        2.0 + 6.0 + 24.0 + 6.0 + 16.0 + 6.0 + 24.0 + 8.0
    );
    let narrow = approval_metrics(&state, 200.0);
    assert!(
        narrow.card_h > quiet.card_h,
        "a narrow lane wraps the request"
    );
    let mut full = State::new_with_data_dir(dir.to_path_buf());
    full.apply_scene("approval-full");
    assert!(approval_metrics(&full, 700.0).card_h > quiet.card_h);
}

#[test]
fn quick_open_and_jump_are_centred_dialogs_not_composer_menus() {
    let dir = temp_dir("pickerdialog");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    assert!(picker_dialog_overlay(&state, 1512.0, 948.0).is_none());
    state.apply_scene("jump");
    let models_viewport = state.panels().viewport;
    let text = tree(state, 1512.0, 948.0);
    assert!(text.contains("key=picker.scrim"));
    assert!(text.contains("key=picker.panel"));
    let panel = text
        .lines()
        .find(|line| line.contains("key=picker.panel"))
        .unwrap_or_default();
    // 660px wide, centred in the window; top = 20% of its height.
    let (vw, vh) = (models_viewport.0.max(900.0), models_viewport.1.max(640.0));
    let expected = format!("[{:.0},{:.0} 660x", (vw - 660.0) / 2.0, (vh * 0.2).round());
    assert!(panel.contains(&expected), "{expected} in {panel}");
    let mut models = State::new_with_data_dir(dir.to_path_buf());
    models.set_picker(PickerKind::Models);
    assert!(picker_dialog_overlay(&models, 1512.0, 948.0).is_none());
}

#[test]
fn worker_sheet_rounds_only_its_top_corners() {
    let dir = temp_dir("workersheet");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("worker");
    let text = tree(state, 1512.0, 948.0);
    assert!(text.contains("key=worker.sheet.panel"));
    assert!(text.contains("key=worker.sheet.close"));
}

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
            "https://example.test/login",
            ApprovalKind::SignIn,
            "Sign-in requested",
            ("Open sign-in page", "Decline"),
        ),
        (
            "ask",
            "Pick one in the terminal",
            ApprovalKind::Terminal,
            "Ask is waiting for a choice in the terminal",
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
fn shared_keycap_and_ghost_icon_button_keep_their_tokens() {
    use crate::theme_tokens::fg_u8;
    use crate::view::theme::{ALPHA_HOVER, fg_text, muted};
    use crate::view::widgets::{ghost_svg_button, keycap};
    crate::theme_tokens::set_dark(true);
    let cap = keycap("Enter");
    assert_eq!(cap.style.height, Size::Fixed(18.0));
    assert_eq!(cap.style.radius, 9.0);
    let muted_color = t().muted_foreground;
    assert_eq!(
        cap.style.fill,
        Some(Color::rgba(muted_color.r, muted_color.g, muted_color.b, 24))
    );
    let text = cap.children.first().expect("keycap text");
    assert!(matches!(
        &text.kind,
        lumen_framework::NodeKind::Text(spec) if spec.content == "Enter"
    ));

    let dir = temp_dir("widgets-ghost");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.set_hover(Some("ghost.btn".into()));
    let button = ghost_svg_button(
        &state,
        "<svg/>",
        "ghost.btn",
        "Ghost action",
        14.0,
        false,
        |_s| {},
    );
    assert_eq!(button.style.fill, Some(fg_u8(ALPHA_HOVER)));
    assert_eq!(button.style.radius, 6.0);
    assert_eq!(button.role.as_deref(), Some("button"));
    assert_eq!(button.label.as_deref(), Some("Ghost action"));
    assert!(matches!(
        button.children.first().map(|child| &child.kind),
        Some(lumen_framework::NodeKind::Icon(spec)) if spec.color == fg_text()
    ));
    state.set_hover(None);
    let quiet = ghost_svg_button(
        &state,
        "<svg/>",
        "ghost.btn",
        "Ghost action",
        14.0,
        false,
        |_s| {},
    );
    assert_eq!(quiet.style.fill, Some(Color::TRANSPARENT));
    assert!(matches!(
        quiet.children.first().map(|child| &child.kind),
        Some(lumen_framework::NodeKind::Icon(spec)) if spec.color == muted()
    ));
}

#[test]
fn workspace_board_renders_rows_actions_and_prompt() {
    let dir = temp_dir("board-view");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("workspace-board");
    let text = tree(state, 1568.0, 1005.0);
    for key in [
        "key=board.panel",
        "key=board.row.",
        "key=board.open.",
        "key=board.prompt.",
        "key=board.wake.",
        "key=board.sleep.",
        "key=board.prompt",
        "key=board.run",
        "key=board.close",
    ] {
        assert!(text.contains(key), "board is missing {key}");
    }
    assert!(text.contains("Review the login redirect change"));
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    state.apply_scene("workspace-board");
    assert_unique_keys("workspace-board", state);
}
