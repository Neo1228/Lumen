use super::*;

#[test]
fn scenes_have_no_duplicate_keys() {
    let dir = temp_dir("dupkeys");
    let fresh = || State::new_with_data_dir(dir.to_path_buf());
    assert_unique_keys("home", fresh());
    let mut settings = fresh();
    settings.show_settings();
    assert_unique_keys("settings", settings);
    let mut inbox = fresh();
    inbox.apply_scene("inbox-populated");
    inbox.toggle_inbox();
    assert_unique_keys("inbox", inbox);
    let mut approval = fresh();
    approval.apply_scene("approval");
    assert_unique_keys("approval", approval);
    let mut worker = fresh();
    worker.apply_scene("worker");
    assert_unique_keys("worker", worker);
    let mut menu = fresh();
    menu.apply_scene("context");
    assert_unique_keys("context", menu);
    let mut agents = fresh();
    agents.apply_scene("agents");
    assert_unique_keys("agents", agents);
}

#[test]
fn strong_text_measures_at_the_painted_semibold_weight() {
    // native-chat-markdown.css:11 paints strong at 600; measuring at 700 left a gap.
    let measured = text_width("seconds", 13.0, true);
    let semibold = lumen_framework::render::measure_text_weight(
        "seconds",
        13.0,
        false,
        lumen_framework::FontWeight::SemiBold,
    );
    assert!(
        (measured - semibold).abs() < 0.01,
        "{measured} vs {semibold}"
    );
}

#[test]
fn shell_has_rail_header_and_resize_seams() {
    let dir = temp_dir("shell");
    let state = State::new_with_data_dir(dir.to_path_buf());
    let text = tree(state, 1568.0, 1005.0);
    assert!(text.contains("key=rail.workspaces"));
    assert!(text.contains("key=rail.inbox"));
    assert!(text.contains("key=rail.tasks"));
    assert!(text.contains("key=rail.automations"));
    assert!(text.contains("key=rail.more"));
    assert!(text.contains("key=nav.sidebar_toggle"));
    assert!(text.contains("key=resize.left"));
    assert!(text.contains("key=resize.right"));
    assert!(text.contains("key=chat.flow"));
    assert!(text.contains("key=chat.transcript"));
    assert!(text.contains("Icon \""));
}

#[test]
fn tab_pill_widths_are_content_sized_and_clamped() {
    assert_eq!(tab_desired_width("", false), 88.0);
    let mid = tab_desired_width("Claude Chat", false);
    assert!((88.0..220.0).contains(&mid), "{mid}");
    assert_eq!(
        tab_desired_width("A very long session title that exceeds the tab cap", false),
        220.0
    );
    assert_eq!(
        distribute_tab_widths(&[100.0, 200.0], 400.0),
        vec![100.0, 200.0]
    );
    assert_eq!(
        distribute_tab_widths(&[220.0, 220.0], 200.0),
        vec![100.0, 100.0]
    );
    assert_eq!(
        distribute_tab_widths(&[90.0, 220.0], 220.0),
        vec![90.0, 130.0]
    );
}

#[test]
fn tab_pills_size_to_content_with_outer_padding() {
    let dir = temp_dir("tab_sizes");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    let session = state
        .sessions()
        .iter()
        .find(|s| s.title.len() > 20)
        .or_else(|| state.sessions().first())
        .map(|s| (s.id.clone(), s.title.clone()))
        .unwrap_or_else(|| (String::new(), String::new()));
    state.seed_tabs(
        vec![
            TabKind::Session(session.0),
            TabKind::Settings,
            TabKind::Inbox,
            TabKind::Terminal,
        ],
        TabKind::Inbox,
    );
    let tabs = state.tabs().tabs.clone();
    let text = tree(state, 1568.0, 1005.0);
    // Settings is a full-window page now, so the measured tab is the active Inbox tab.
    let (tx, _, tw, th) = tree_rect(&text, "key=tab.inbox");
    assert_eq!(th, 26.0);
    let want = tab_desired_width("Inbox", true);
    assert!((tw - want).abs() <= 1.5, "inbox tab {tw} vs {want}");
    assert!((88.0..220.0).contains(&tw), "{tw}");
    let (cx, _, cw, _) = tree_rect(&text, "key=tab.close.__inbox__");
    assert!(
        // px-2 (8) + 1px transparent border.
        ((tx + tw) - (cx + cw) - 9.0).abs() <= 1.5,
        "close right padding: tab_end={} close_end={}",
        tx + tw,
        cx + cw
    );

    // Narrow width keeps tabs within the strip and shrinks longer pills.
    let mut narrow_state = State::new_with_data_dir(dir.to_path_buf());
    narrow_state.seed_tabs(tabs, TabKind::Inbox);
    narrow_state.set_hover(Some("tab.close.__terminal__".into()));
    let narrow = tree(narrow_state, 900.0, 640.0);
    let (_, _, nw, _) = tree_rect(&narrow, "key=tab.inbox");
    assert!((88.0..=220.0).contains(&nw), "{nw}");
    // Hovering an inactive tab's close target keeps that close button rendered.
    let (_, _, ch, _) = tree_rect(&narrow, "key=tab.close.__terminal__");
    assert_eq!(ch, 24.0, "close target meets the 24px minimum");

    // Group split strip sizes its Terminal tab to content, not the full pane.
    let mut split = State::new_with_data_dir(dir.to_path_buf());
    split.toggle_split_terminal();
    let split_text = tree(split, 1568.0, 1005.0);
    let (dx, _, dw, dh) = tree_rect(&split_text, "key=dock.1.tab.terminal");
    assert_eq!(dh, 26.0);
    let want_dock = tab_desired_width("Terminal", true);
    assert!(
        (dw - want_dock).abs() <= 1.5,
        "dock tab {dw} vs {want_dock}"
    );
    let (dcx, _, dcw, _) = tree_rect(&split_text, "key=dock.1.close.terminal");
    assert!(
        ((dx + dw) - (dcx + dcw) - 8.0).abs() <= 1.5,
        "dock close padding"
    );
}

#[test]
fn shell_status_bar_spans_global_bottom_band() {
    let dir = temp_dir("status_band");
    let state = State::new_with_data_dir(dir.to_path_buf());
    let text = tree(state, 1568.0, 1005.0);
    let status_line = text
        .lines()
        .find(|line| line.contains("key=status.files"))
        .expect("status bar workspace button");
    // 1568x1005 canvas: global 24px status band starts at y=981; its 24px icon button fills the band.
    assert!(status_line.contains(",981 "), "{status_line}");
    let inspector_line = text
        .lines()
        .find(|line| line.contains("key=inspector.close"))
        .expect("inspector close button");
    // The 26px in-window menu bar shifts the 36px header down: close button y = 6 + 26.
    assert!(inspector_line.contains(",32 "), "{inspector_line}");
}

#[test]
fn polish_labels_helpers_and_table_widths_hold() {
    let fitted = fit_mono_left("a/very/long/path/to/some/file.rs", 12.5, 72.0);
    assert!(fitted.starts_with('…'), "{fitted}");
    assert!(fitted.ends_with("file.rs"), "{fitted}");
    assert!(mono_width(&fitted, 12.5) <= 72.0, "{fitted}");

    let widths = distribute_table_widths(&[220.0; 8], 200.0);
    assert!(
        (widths.iter().sum::<f32>() - 200.0).abs() <= 0.1,
        "{widths:?}"
    );
    assert!(widths.iter().all(|width| *width > 0.0), "{widths:?}");

    let dir = temp_dir("polish_labels");
    let mut state = State::new_with_data_dir(dir.to_path_buf());
    *state.raw().sample_data = false;
    state.seed_tabs(vec![TabKind::Settings, TabKind::Inbox], TabKind::Inbox);
    state.set_hover(Some("tab.close.__settings__".into()));
    let text = tree(state, 1568.0, 1005.0);
    assert!(text.contains("Close tab Settings"), "{text}");
    assert!(text.contains("Close tab Inbox"), "{text}");
    assert!(
        !text.contains("Text \"Seed data\""),
        "seed-data badge leaked"
    );

    let mut seeded = State::new_with_data_dir(dir.to_path_buf());
    *seeded.raw().sample_data = true;
    let seeded_text = tree(seeded, 1568.0, 1005.0);
    assert!(
        !seeded_text.contains("Seed data"),
        "dataset badge must not appear in the status bar"
    );

    let mut inbox = State::new_with_data_dir(dir.to_path_buf());
    inbox.apply_scene("inbox-populated");
    let text = tree(inbox, 1568.0, 1005.0);
    assert!(
        !text.contains("Mark read") && !text.contains("Mark unread"),
        "hidden row actions must not be in the tree"
    );
    assert!(text.contains("Mark all read"), "{text}");
    let mut hovered = State::new_with_data_dir(dir.to_path_buf());
    hovered.apply_scene("inbox-populated");
    hovered.set_hover(Some("inbox.entry.0".into()));
    let text = tree(hovered, 1568.0, 1005.0);
    assert!(
        text.contains("Mark read") || text.contains("Mark unread"),
        "hovered row shows its actions: {text}"
    );
}
